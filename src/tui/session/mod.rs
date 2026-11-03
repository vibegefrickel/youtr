//! The session: the app state plus the work that it starts. Refresh rounds, downloads and the
//! player run from here, and the messages of their tasks come back here.

mod desktop;
mod downloads;
mod messages;
#[cfg(test)]
mod tests;

use std::{path::PathBuf, time::Instant};

use anyhow::Context;
use crossterm::event::{Event, KeyCode, KeyEventKind, KeyModifiers, MouseEventKind};
use ratatui::DefaultTerminal;
use tokio::sync::mpsc;

use crate::{
    config::Config,
    feed,
    model::{Channel, ChannelId, VideoId},
    msg::Msg,
    paths::Paths,
    player,
    store::{Store, View},
    thumbs::ThumbCache,
    tui::{
        app::{App, Command, MAX_COLUMNS},
        draw,
        keys::KeyMap,
        terminal_events,
    },
};

/// The status text of an empty `channels.toml`.
const NO_CHANNELS: &str = "no channels: run youtr import <subscriptions.csv>";

/// The app state plus what the loop needs to start work.
pub(crate) struct Session {
    config: Config,
    paths: Paths,
    channels: Vec<Channel>,
    tx: mpsc::UnboundedSender<Msg>,
    app: App,
    keys: KeyMap,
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
        }
    }

    /// Runs until the user quits. The loop draws after each event that can change the screen.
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
                        if matches!(event, Event::Resize(..)) {
                            thumbs.forget_placements();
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

    /// `true` when the user quits.
    fn run(&mut self, command: Option<Command>) -> bool {
        match command {
            Some(Command::Quit) => {
                // The round saves at its end. A quit before that keeps the feeds that arrived.
                if self.app.refreshing {
                    self.save();
                }
                return true;
            }
            Some(Command::GridColumns(columns)) => self.remember_columns(columns),
            Some(Command::Stream(video)) => {
                match player::stream(&self.config, &video, self.tx.clone()) {
                    Ok(()) => {
                        self.app.status.text = format!("streaming \"{}\"", self.title(&video));
                    }
                    Err(error) => self.app.status.error = Some(format!("{error:#}")),
                }
            }
            Some(Command::Refresh) => {
                self.start_round();
                // A manual refresh also looks for new avatars.
                let channels = self
                    .channels
                    .iter()
                    .map(|channel| channel.id.clone())
                    .collect();
                self.fetch_avatars(channels);
            }
            Some(Command::Open(video)) => self.open(video),
            Some(Command::Marked { video, watched }) => self.marked(&video, watched),
            Some(Command::MarkedAll(videos)) => self.marked_all(&videos),
            Some(Command::Browse(url)) => {
                self.report(desktop::open_in_browser(&url), "opened", &url);
            }
            Some(Command::Copy(url)) => {
                self.report(desktop::copy_to_clipboard(&url), "copied", &url);
            }
            None => {}
        }
        false
    }

    /// One refresh round at a time.
    fn start_round(&mut self) {
        if self.channels.is_empty() || self.app.refreshing {
            return;
        }
        self.app.refreshing = true;
        "refreshing…".clone_into(&mut self.app.status.text);
        let config = self.config.clone();
        let channels = self.channels.clone();
        let tx = self.tx.clone();
        tokio::spawn(async move { feed::refresh_all(&config, channels, tx).await });
    }

    /// Each avatar arrives as `Msg::AvatarFound`.
    fn fetch_avatars(&self, channels: Vec<ChannelId>) {
        if channels.is_empty() {
            return;
        }
        let tx = self.tx.clone();
        tokio::spawn(async move { feed::avatar::fetch_all(channels, tx).await });
    }

    /// Keeps the grid size of `+` and `-`. The size of the config needs no entry.
    fn remember_columns(&mut self, columns: usize) {
        let view = View {
            grid_columns: (columns != self.app.default_columns)
                .then(|| u16::try_from(columns).unwrap_or(u16::MAX)),
        };
        if let Err(error) = view.save(&self.paths) {
            tracing::warn!(error = format!("{error:#}"), "save the grid size");
            self.app.status.error = Some(format!("save the grid size: {error:#}"));
        }
    }

    /// Shows the URL, or the error of the helper program.
    fn report(&mut self, result: anyhow::Result<()>, done: &str, url: &str) {
        match result {
            Ok(()) => self.app.status.text = format!("{done} {url}"),
            Err(error) => {
                tracing::warn!(error = format!("{error:#}"), url, "hand the URL to macOS");
                self.app.status.error = Some(format!("{error:#}"));
            }
        }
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
