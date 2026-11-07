//! The session: the app state plus the work that it starts. Refresh rounds, downloads and the
//! player run from here, and the messages of their tasks come back here.

mod commands;
mod desktop;
mod downloads;
mod messages;
#[cfg(test)]
mod tests;

use std::{collections::HashMap, path::PathBuf, time::Instant};

use anyhow::Context;
use chrono::{Local, NaiveDateTime, Timelike as _};
use crossterm::event::{Event, KeyCode, KeyEventKind, KeyModifiers, MouseEventKind};
use ratatui::DefaultTerminal;
use tokio::{sync::mpsc, task::JoinHandle};

use crate::{
    config::Config,
    model::{Channel, VideoId, YOUTUBE_URL},
    msg::Msg,
    paths::Paths,
    store::{Store, View},
    thumbs::ThumbCache,
    tui::{
        app::{App, MAX_COLUMNS},
        draw,
        keys::KeyMap,
        terminal_events,
    },
};

const NO_CHANNELS: &str = "no channels: run youtr import <subscriptions.csv>";

/// The app state plus what the loop needs to start work.
pub(crate) struct Session {
    config: Config,
    paths: Paths,
    channels: Vec<Channel>,
    tx: mpsc::UnboundedSender<Msg>,
    app: App,
    keys: KeyMap,
    /// The running avatar pass.
    avatars: Option<JoinHandle<()>>,
    /// The yt-dlp task of each running download, so `c` can stop it.
    download_tasks: HashMap<VideoId, JoinHandle<()>>,
    /// The site of the feeds and the channel pages. A test points it at a local server.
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
            keys: KeyMap::default(),
            avatars: None,
            download_tasks: HashMap::new(),
            site: YOUTUBE_URL.into(),
            helpers: desktop::Helpers::default(),
        }
    }

    /// Runs until the user quits. The loop draws after each event that can change the screen,
    /// and at each full minute for the clock of the status bar.
    pub(crate) async fn event_loop(
        &mut self,
        terminal: &mut DefaultTerminal,
        thumbs: &mut ThumbCache,
        mut messages: mpsc::UnboundedReceiver<Msg>,
    ) -> anyhow::Result<()> {
        let mut events = terminal_events()?;
        self.scan_downloads();
        self.start_round();
        self.fetch_avatars(self.app.store.channels_without_avatar());
        let mut changed = true;
        loop {
            changed |= self.start_next_download();
            if changed {
                terminal
                    .draw(|frame| draw::draw(frame, &mut self.app, thumbs))
                    .context("draw the screen")?;
                // The pictures go out after the text, as direct placements on their cells.
                thumbs
                    .flush(terminal.backend_mut())
                    .context("send the pictures")?;
            }
            changed = tokio::select! {
                event = events.recv() => match event {
                    Some(Ok(event)) => {
                        if let Event::Resize(columns, rows) = event {
                            thumbs.resized(columns, rows);
                        }
                        if self.on_event(&event) {
                            return Ok(());
                        }
                        changes_screen(&event)
                    }
                    Some(Err(error)) => return Err(error).context("read the terminal"),
                    None => return Ok(()),
                },
                Some(message) = messages.recv() => {
                    self.on_message(message);
                    true
                }
                () = tokio::time::sleep(until_next_minute(Local::now().naive_local())) => true,
            };
        }
    }

    /// `true` when the user quits.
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
        // The filter input takes the letters, so `q` and `j` go into the text. `Ctrl-c` still quits.
        let quit = key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL);
        if self.app.filtering && !quit && key.kind != KeyEventKind::Release {
            self.app.filter_key(*key);
            return false;
        }
        let Some(action) = self.keys.action(*key) else {
            return false;
        };
        self.app.status.error = None;
        let command = self.app.apply(action);
        self.run(command)
    }

    /// A failed save keeps the TUI running, because the next save writes everything again.
    fn save(&mut self) {
        if let Err(error) = self.app.store.save(&self.paths) {
            tracing::error!(error = format!("{error:#}"), "save the store");
            self.app.status.error = Some(format!("save: {error:#}"));
        }
    }

    fn download_dir(&self) -> PathBuf {
        self.paths.expand_home(&self.config.download_dir)
    }

    /// The title for the status line, or the id when the store does not know the video.
    fn title(&self, video: &VideoId) -> String {
        self.app
            .title_of(video)
            .unwrap_or(video.as_str())
            .to_owned()
    }
}

/// The mouse events that `App::mouse` acts on.
fn mouse_acts(kind: MouseEventKind) -> bool {
    matches!(
        kind,
        MouseEventKind::Down(_) | MouseEventKind::ScrollUp | MouseEventKind::ScrollDown
    )
}

/// The wait until the next full minute. A timer that fires early gives a short wait, and the
/// next draw then shows the new minute.
fn until_next_minute(now: NaiveDateTime) -> std::time::Duration {
    let into_minute = u64::from(now.second()) * 1000 + u64::from(now.nanosecond() / 1_000_000);
    std::time::Duration::from_millis(60_000_u64.saturating_sub(into_minute).max(1))
}

/// `false` for the events that `on_event` ignores. Mouse capture reports every pointer move,
/// and a draw for each one costs time for nothing.
fn changes_screen(event: &Event) -> bool {
    match event {
        Event::Key(key) => key.kind != KeyEventKind::Release,
        Event::Mouse(mouse) => mouse_acts(mouse.kind),
        Event::Resize(..) => true,
        _ => false,
    }
}
