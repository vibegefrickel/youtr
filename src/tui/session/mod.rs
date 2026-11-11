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
    path::PathBuf,
    time::{Instant, SystemTime},
};

use anyhow::Context;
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
        app::{App, Command, MAX_COLUMNS},
        draw, frame,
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
    /// at each full minute for the clock of the status bar, and while pictures wait for a flush.
    pub(crate) async fn event_loop(
        &mut self,
        terminal: &mut DefaultTerminal,
        thumbs: &mut ThumbCache,
        mut messages: mpsc::UnboundedReceiver<Msg>,
    ) -> anyhow::Result<()> {
        let mut events = terminal_events()?;
        self.scan_downloads();
        self.start_round();
        self.fetch_channel_pages(self.app.store.channels_without_page());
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
            // A frame with more new pixels than one flush carries sends the rest with the next
            // draws. The events still get their turn between two draws.
            let waiting = thumbs.has_waiting();
            changed = tokio::select! {
                event = events.recv() => match event {
                    Some(Ok(event)) => {
                        match event {
                            Event::Resize(columns, rows) => thumbs.resized(columns, rows),
                            Event::FocusGained => thumbs.focus_gained(),
                            _ => {}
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
                    let mut changed = self.on_message(message);
                    // A burst of thumbnails or progress lines costs one draw, not one each.
                    while let Ok(message) = messages.try_recv() {
                        changed |= self.on_message(message);
                    }
                    changed
                }
                () = tokio::time::sleep(frame::until_next_minute(SystemTime::now())) => true,
                () = std::future::ready(()), if waiting => true,
            };
        }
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
}

/// The mouse events that `App::mouse` acts on.
fn mouse_acts(kind: MouseEventKind) -> bool {
    matches!(
        kind,
        MouseEventKind::Down(_) | MouseEventKind::ScrollUp | MouseEventKind::ScrollDown
    )
}

/// `false` for the events that `on_event` ignores. Mouse capture reports every pointer move,
/// and a draw for each move costs time but changes nothing. The focus coming back draws, so the
/// pictures go out again.
fn changes_screen(event: &Event) -> bool {
    match event {
        Event::Key(key) => key.kind != KeyEventKind::Release,
        Event::Mouse(mouse) => mouse_acts(mouse.kind),
        Event::Resize(..) | Event::FocusGained => true,
        _ => false,
    }
}
