//! The session: the app state plus the work that it starts. Refresh rounds, downloads and the
//! player run from here, and the messages of their tasks come back here.

mod commands;
mod desktop;
mod downloads;
mod messages;
#[cfg(test)]
mod tests;

use std::{
    collections::HashMap,
    io,
    ops::ControlFlow,
    path::PathBuf,
    time::{Instant, SystemTime},
};

use anyhow::Context;
use crossterm::event::{Event, KeyCode, KeyEventKind, KeyModifiers, MouseEventKind};
use ratatui::{DefaultTerminal, Terminal, backend::Backend};
use tokio::{
    signal::unix::{SignalKind, signal},
    sync::mpsc,
    task::JoinHandle,
};
use tuilibr::time::MinuteClock;

use crate::{
    config::Config,
    model::{Channel, VideoId, YOUTUBE_URL},
    msg::Msg,
    paths::Paths,
    pictures::kitty::query::LateAnswers,
    store::{Store, View},
    terminal::{self, answers::Filtered},
    thumbs::ThumbCache,
    tui::{
        app::{App, Command, MAX_COLUMNS, Mode},
        draw::{self, Pictures},
        frame,
    },
};

const NO_CHANNELS: &str = "no channels: run youtr import <subscriptions.csv>";
const NO_PICTURES: &str = "no pictures: the terminal has no Kitty graphics protocol";

/// The app state plus what the loop needs to start work.
pub(crate) struct Session {
    config: Config,
    paths: Paths,
    channels: Vec<Channel>,
    tx: mpsc::UnboundedSender<Msg>,
    app: App,
    /// The running avatar pass.
    avatars: Option<JoinHandle<()>>,
    /// The task of the refresh round. A panic ends it without `RefreshDone`.
    round: Option<JoinHandle<()>>,
    /// The yt-dlp task of each running download, so `x` can stop it.
    download_tasks: HashMap<VideoId, JoinHandle<()>>,
    /// The site of the channel pages. A test points it at a local server.
    site: String,
    helpers: desktop::Helpers,
}

impl Session {
    pub(crate) fn new(
        config: Config,
        paths: Paths,
        channels: Vec<Channel>,
        store: Store,
        tx: mpsc::UnboundedSender<Msg>,
    ) -> Self {
        let mut app = App::new(store, config.grid_columns);
        app.panes = frame::Panes::new(config.layout, true);
        // The size of the last `+` or `-` wins over the config.
        if let Some(columns) = View::load(&paths).grid_columns {
            app.columns = usize::from(columns).clamp(1, MAX_COLUMNS);
        }
        if channels.is_empty() {
            NO_CHANNELS.clone_into(&mut app.status.text);
        }
        Self {
            config,
            paths,
            channels,
            tx,
            app,
            avatars: None,
            round: None,
            download_tasks: HashMap::new(),
            site: YOUTUBE_URL.into(),
            helpers: desktop::Helpers::default(),
        }
    }

    /// Without the Kitty protocol, the screen tells the user once why no picture comes. The
    /// status row shows it until the first refresh round ends.
    fn note_no_pictures(&mut self, thumbs: &ThumbCache) {
        if thumbs.shows_pictures() {
            return;
        }
        let text = &mut self.app.status.text;
        *text = if text.is_empty() {
            NO_PICTURES.to_owned()
        } else {
            format!("{NO_PICTURES} · {text}")
        };
    }

    /// Starts the reader thread and the first background work, then runs the loop until the user
    /// quits. The answers of the terminal come in as keys, so the reader thread filters the late
    /// answers first. The filter also drops the answers that the start still `owed`. A held key
    /// comes back after its wait.
    pub(crate) async fn event_loop(
        &mut self,
        terminal: &mut DefaultTerminal,
        thumbs: &mut ThumbCache,
        messages: mpsc::UnboundedReceiver<Msg>,
        owed: LateAnswers,
    ) -> anyhow::Result<()> {
        let events = spawn_events(owed)?;
        let mut terminate = signal(SignalKind::terminate()).context("listen for SIGTERM")?;
        let mut hangup = signal(SignalKind::hangup()).context("listen for SIGHUP")?;
        let shutdown = async move {
            tokio::select! {
                _ = terminate.recv() => {}
                _ = hangup.recv() => {}
            }
        };
        self.scan_downloads();
        self.start_round();
        self.note_no_pictures(thumbs);
        self.fetch_channel_pages(self.app.store.channels_without_page());
        self.run_loop(terminal, thumbs, messages, events, shutdown)
            .await
    }

    /// The loop draws after each event that can change the screen. It draws at each full minute
    /// for the clock of the status bar. It also draws while pictures wait for a flush, after the
    /// terminal lost a picture, and when a held loss ends. When `shutdown` ends (SIGTERM or
    /// SIGHUP), the loop quits as `q` does, so the caller restores the terminal. A test feeds the
    /// events and reads the output.
    async fn run_loop<B: Backend<Error = io::Error> + io::Write>(
        &mut self,
        terminal: &mut Terminal<B>,
        thumbs: &mut ThumbCache,
        mut messages: mpsc::UnboundedReceiver<Msg>,
        mut events: mpsc::UnboundedReceiver<io::Result<Filtered>>,
        shutdown: impl Future<Output = ()>,
    ) -> anyhow::Result<()> {
        tokio::pin!(shutdown);
        let mut changed = true;
        let mut clock = MinuteClock::drawn_at(SystemTime::now());
        loop {
            changed |= self.start_next_download();
            // One reading before the draw: a draw that crosses a minute then draws again.
            let now = SystemTime::now();
            // The sleep of the loop runs on `Instant`, which stops while the Mac sleeps. The wall
            // clock decides whether the minute of the bar changed, also after a wake or a step back.
            if changed || clock.is_due(now) {
                if let Err(error) = self.draw_frame(terminal, thumbs) {
                    // A closed terminal fails the write, and the merged feeds must not go.
                    self.save();
                    return Err(error);
                }
                clock = MinuteClock::drawn_at(now);
            }
            // A frame with more new pixels than one flush carries sends the rest with the next
            // draws. The events still get their turn between two draws.
            let waiting = thumbs.has_waiting();
            let held = thumbs.next_held_release();
            let flow = tokio::select! {
                event = events.recv() => match event {
                    Some(Ok(read)) => self.on_input(thumbs, read),
                    Some(Err(error)) => {
                        self.save();
                        return Err(error).context("read the terminal");
                    }
                    None => {
                        self.save();
                        return Ok(());
                    }
                },
                () = &mut shutdown => {
                    tracing::info!("a signal ends youtr");
                    self.run(Some(Command::Quit));
                    ControlFlow::Break(())
                }
                Some(message) = messages.recv() => {
                    ControlFlow::Continue(self.drain_messages(message, &mut messages))
                }
                () = tokio::time::sleep(frame::until_next_minute(SystemTime::now())) => {
                    ControlFlow::Continue(true)
                }
                // The draw releases the held loss, and its flush sends the picture again.
                () = tokio::time::sleep_until(held.unwrap_or_else(Instant::now).into()),
                    if held.is_some() => ControlFlow::Continue(true),
                () = std::future::ready(()), if waiting => ControlFlow::Continue(true),
            };
            let ControlFlow::Continue(draw) = flow else {
                return Ok(());
            };
            changed = draw;
        }
    }

    /// The pictures go out after the text, as direct placements on their cells.
    fn draw_frame<B: Backend<Error = io::Error> + io::Write>(
        &mut self,
        terminal: &mut Terminal<B>,
        thumbs: &mut ThumbCache,
    ) -> anyhow::Result<()> {
        terminal
            .draw(|frame| draw::draw(frame, &mut self.app, thumbs))
            .context("draw the screen")?;
        thumbs
            .flush(terminal.backend_mut())
            .context("send the pictures")
    }

    /// A burst of thumbnails or progress lines costs one draw, not one each.
    fn drain_messages(&mut self, first: Msg, messages: &mut mpsc::UnboundedReceiver<Msg>) -> bool {
        let mut changed = self.on_message(first);
        while let Ok(message) = messages.try_recv() {
            changed |= self.on_message(message);
        }
        changed
    }

    /// Hands the answers of the terminal to the pictures and the other events to the app, in
    /// their order. A lost picture needs a draw, so the next flush sends it again. `Break` quits.
    fn on_input(&mut self, thumbs: &mut ThumbCache, read: Filtered) -> ControlFlow<(), bool> {
        for answer in &read.answers {
            thumbs.answer(answer);
        }
        let mut changed = thumbs.has_lost();
        for event in read.events {
            match event {
                Event::Resize(columns, rows) => thumbs.resized(columns, rows),
                Event::FocusGained => thumbs.focus_gained(),
                _ => {}
            }
            if self.on_event(&event) {
                return ControlFlow::Break(());
            }
            changed |= changes_screen(&event);
        }
        ControlFlow::Continue(changed)
    }

    /// When the user quits, the result is `true`.
    fn on_event(&mut self, event: &Event) -> bool {
        let key = match event {
            Event::Key(key) => key,
            // A pointer move carries no action and keeps the error on the screen.
            Event::Mouse(mouse) if mouse_acts(mouse.kind) => {
                self.app.status.error = None;
                let command = self.app.mouse(*mouse, Instant::now());
                return self.run(command);
            }
            _ => return false,
        };
        // `Ctrl-c` quits in every mode: in the filter input, a question and the windows too.
        let quit = key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL);
        if quit && key.kind != KeyEventKind::Release {
            return self.run(Some(Command::Quit));
        }
        // The filter input takes the letters, so `q` and `j` go into the text.
        if self.app.filtering() && key.kind != KeyEventKind::Release {
            self.app.filter_key(*key);
            return false;
        }
        if self.app.commanding() {
            if key.kind == KeyEventKind::Release {
                return false;
            }
            self.app.status.error = None;
            let command = self.app.command_key(*key);
            return self.run(command);
        }
        if let Some(view) = self.app.question_view() {
            if key.kind == KeyEventKind::Release {
                return false;
            }
            let confirmed = frame::question_answer(key, &view) == Some(frame::Choice::Picked(0));
            self.app.status.error = None;
            let command = self.app.answer_question(confirmed);
            return self.run(command);
        }
        // The help says that any key closes it, so a key without an action closes it too.
        if self.app.mode() == Mode::Help {
            if key.kind != KeyEventKind::Release {
                self.app.status.error = None;
                self.app.overlay = None;
            }
            return false;
        }
        let Some(action) = self.app.keys.action(*key) else {
            return false;
        };
        self.app.status.error = None;
        let command = self.app.apply(action);
        self.run(command)
    }

    /// A failed save keeps the TUI running, because the next save writes everything again.
    fn save(&mut self) {
        let result = self.app.store.save(&self.paths);
        self.show_save_error(result);
    }

    /// Writes only the watched file, for a mark.
    fn save_watched(&mut self) {
        let result = self.app.store.save_watched(&self.paths);
        self.show_save_error(result);
    }

    /// One disk flush instead of two, for a change that leaves the watched marks alone.
    fn save_feeds(&mut self) {
        let result = self.app.store.save_feeds(&self.paths);
        self.show_save_error(result);
    }

    /// A failed save keeps the TUI running, and the message row names the error.
    fn show_save_error(&mut self, result: anyhow::Result<()>) {
        if let Err(error) = result {
            tracing::error!(error = format!("{error:#}"), "save the store");
            self.app.status.error = Some(format!("save: {error:#}"));
        }
    }

    fn download_dir(&self) -> PathBuf {
        self.paths.expand_home(&self.config.download_dir)
    }
}

/// The mouse events that `App::mouse` acts on.
const fn mouse_acts(kind: MouseEventKind) -> bool {
    matches!(
        kind,
        MouseEventKind::Down(_) | MouseEventKind::ScrollUp | MouseEventKind::ScrollDown
    )
}

/// A thread reads the terminal, because crossterm's `EventStream` needs a `futures` crate. The
/// reader drops the late answers of the start queries and hands the rest to the loop. The channel
/// ends after the first read error.
fn spawn_events(
    owed: LateAnswers,
) -> anyhow::Result<mpsc::UnboundedReceiver<io::Result<Filtered>>> {
    let (tx, rx) = mpsc::unbounded_channel();
    terminal::spawn_filtered_reader(owed, None, move |read| tx.send(read).is_ok())
        .context("start the terminal reader")?;
    Ok(rx)
}

/// `false` for the events that `on_event` ignores. Mouse capture reports every pointer move,
/// and a draw for each move costs time but changes nothing. A focus gain draws, so the pictures
/// go out again.
fn changes_screen(event: &Event) -> bool {
    match event {
        Event::Key(key) => key.kind != KeyEventKind::Release,
        Event::Mouse(mouse) => mouse_acts(mouse.kind),
        Event::Resize(..) | Event::FocusGained => true,
        _ => false,
    }
}
