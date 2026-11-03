//! The session: the app state plus the work that the event loop starts. Refresh rounds,
//! downloads and the player run here, and the messages of their tasks come back here.

use std::{
    io::Write as _,
    path::{Path, PathBuf},
    process::Stdio,
    time::Instant,
};

use anyhow::Context;
use chrono::{Local, Utc};
use crossterm::event::{Event, KeyEventKind, MouseEventKind};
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
        app::{App, Command},
        draw,
        keys::KeyMap,
        terminal_events,
    },
};

/// The mouse events that `App::mouse` acts on. The terminal sends many more.
fn mouse_acts(kind: MouseEventKind) -> bool {
    matches!(
        kind,
        MouseEventKind::Down(_) | MouseEventKind::ScrollUp | MouseEventKind::ScrollDown
    )
}

/// The status text of an empty `channels.toml`: it names the next step.
const NO_CHANNELS: &str = "no channels: run youtr import <subscriptions.csv>";

/// The app state plus what the loop needs to start work: the config, the paths and the sender.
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
            app.columns = usize::from(columns.clamp(1, 6));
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

    /// Draws after every event: a key or a message of a background task.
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
        loop {
            self.start_next_download();
            terminal.draw(|frame| draw::draw(frame, &mut self.app, thumbs))?;
            // The pictures go out after the text, as direct placements on their cells.
            thumbs.flush(terminal.backend_mut())?;
            tokio::select! {
                event = events.recv() => match event {
                    Some(Ok(event)) => {
                        if matches!(event, Event::Resize(..)) {
                            thumbs.forget_placements();
                        }
                        if self.on_event(&event) {
                            return Ok(());
                        }
                    }
                    Some(Err(error)) => return Err(error).context("read the terminal"),
                    None => return Ok(()),
                },
                Some(message) = messages.recv() => self.on_message(message),
            }
        }
    }

    /// `true` when the user quits. A resize needs nothing: the loop redraws after every event.
    fn on_event(&mut self, event: &Event) -> bool {
        let key = match event {
            Event::Key(key) => key,
            // Motion, drag and release events carry no action: they must not clear the error.
            Event::Mouse(mouse) if mouse_acts(mouse.kind) => {
                self.app.status.error = None;
                let command = self.app.mouse(*mouse, Instant::now());
                return self.run(command);
            }
            _ => return false,
        };
        // The filter input takes the letters, so `q` and `j` go into the text.
        if self.app.filtering && key.kind != KeyEventKind::Release {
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

    /// Does what a key or a mouse event asked for. `true` when the user quits.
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
                // A manual refresh also looks for new avatars, in the background.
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
            Some(Command::Browse(url)) => self.report(open_in_browser(&url), "opened", &url),
            Some(Command::Copy(url)) => self.report(copy_to_clipboard(&url), "copied", &url),
            None => {}
        }
        false
    }

    fn on_message(&mut self, message: Msg) {
        match message {
            Msg::FeedFetched(feed) => self.app.merge(feed),
            Msg::FeedFailed { channel, error } => {
                let name = self
                    .app
                    .feed(&channel)
                    .map_or(channel.as_str(), |feed| feed.channel.name.as_str());
                tracing::warn!(%channel, %error, "a feed failed");
                self.app.status.error = Some(format!("{name}: {error}"));
            }
            Msg::RefreshDone => {
                self.app.refreshing = false;
                self.app.status.text = format!("refreshed {}", Local::now().format("%H:%M"));
                self.save();
                self.scan_downloads();
            }
            Msg::ThumbReady { key } => tracing::trace!(%key, "a thumbnail is ready"),
            Msg::ThumbFailed { key, error } => tracing::warn!(%key, %error, "a thumbnail failed"),
            Msg::DownloadProgress {
                video,
                percent,
                eta,
            } => {
                if self.app.download.as_ref() == Some(&video) {
                    let title = self.title(&video);
                    self.app.status.progress = Some(progress(&title, percent, eta.as_deref()));
                }
            }
            Msg::DownloadDone { video, path } => self.download_done(&video, &path),
            Msg::DownloadFailed { video, error } => {
                self.finish_download(&video);
                tracing::error!(%video, %error, "a download failed");
                self.app.failed.insert(video);
                self.app.status.error = Some(format!("download failed: {error}"));
            }
            Msg::NotOutYet { video } => {
                self.finish_download(&video);
                tracing::info!(%video, "not out yet, hidden until the next start");
                self.app.status.text = format!("\"{}\" is not out yet", self.title(&video));
                self.app.not_out_yet.insert(video);
                self.app.keep_cursor_inside();
            }
            Msg::AvatarFound { channel, url } => {
                if self.app.store.set_avatar(&channel, url) {
                    self.save();
                }
            }
            Msg::PlayerExited { video, success } => {
                tracing::info!(%video, success, "mpv ended");
                let text = if success { "mpv ended" } else { "mpv failed" };
                text.clone_into(&mut self.app.status.text);
            }
        }
    }

    /// One refresh round at a time. Without channels there is nothing to fetch.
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

    /// Loads the avatars from the channel pages. Each one arrives as `Msg::AvatarFound`.
    fn fetch_avatars(&self, channels: Vec<ChannelId>) {
        if channels.is_empty() {
            return;
        }
        let tx = self.tx.clone();
        tokio::spawn(async move { feed::avatar::fetch_all(channels, tx).await });
    }

    /// Reads the download directory and refills the queue of the automatic downloads.
    fn scan_downloads(&mut self) {
        self.app.downloaded = player::downloaded_ids(&self.download_dir());
        self.app
            .rebuild_queue(self.config.auto_download_days, Utc::now());
    }

    /// Starts the front of the queue when yt-dlp is free. The task reports the end itself.
    fn start_next_download(&mut self) {
        let Some(video) = self.app.next_download() else {
            return;
        };
        self.app.status.progress = Some(format!("Downloading \"{}\"", self.title(&video)));
        let config = self.config.clone();
        let dir = self.download_dir();
        let tx = self.tx.clone();
        tokio::spawn(async move {
            let message = match player::download(&config, &dir, &video, tx.clone()).await {
                Ok(path) => Msg::DownloadDone { video, path },
                Err(error) if player::is_not_out_yet(&error) => Msg::NotOutYet { video },
                Err(error) => Msg::DownloadFailed {
                    video,
                    error: format!("{error:#}"),
                },
            };
            if tx.send(message).is_err() {
                tracing::debug!("the TUI quit during a download");
            }
        });
    }

    /// `true` when `Enter` asked for this video, so it plays now.
    fn finish_download(&mut self, video: &VideoId) -> bool {
        if self.app.download.as_ref() == Some(video) {
            self.app.download = None;
            self.app.status.progress = None;
        }
        self.app
            .play_after
            .take_if(|requested| requested == video)
            .is_some()
    }

    /// The video of `Enter` plays. A video that `w` marked during its download loses the file,
    /// as `w` deletes the file of a downloaded video.
    fn download_done(&mut self, video: &VideoId, path: &Path) {
        let play = self.finish_download(video);
        if play {
            self.app.downloaded.insert(video.clone());
            self.play(video, path);
        } else if self.app.store.watched.contains(video) {
            self.delete_file(video, path);
        } else {
            self.app.downloaded.insert(video.clone());
            self.app.status.text = format!("downloaded \"{}\"", self.title(video));
        }
    }

    /// `Enter` plays a file that exists, else the video downloads first.
    fn open(&mut self, video: VideoId) {
        match player::find_downloaded(&self.download_dir(), &video) {
            Some(path) => {
                self.app.downloaded.insert(video.clone());
                self.play(&video, &path);
            }
            None => self.app.request_download(video),
        }
    }

    fn play(&mut self, video: &VideoId, path: &Path) {
        match player::play(&self.config, path, video, self.tx.clone()) {
            Ok(()) => self.app.status.text = format!("playing \"{}\"", self.title(video)),
            Err(error) => {
                tracing::error!(%video, error = format!("{error:#}"), "mpv did not start");
                self.app.status.error = Some(format!("mpv: {error:#}"));
            }
        }
    }

    /// Saves the new mark. A watched video does not need its file any more. An unwatched
    /// video can go back into the automatic queue at once.
    fn marked(&mut self, video: &VideoId, watched: bool) {
        self.save();
        if !watched {
            self.app
                .rebuild_queue(self.config.auto_download_days, Utc::now());
            return;
        }
        if let Some(path) = player::find_downloaded(&self.download_dir(), video) {
            self.delete_file(video, &path);
        }
    }

    /// Erases the files of the videos that `W` marked, then saves one time.
    fn marked_all(&mut self, videos: &[VideoId]) {
        self.save();
        let dir = self.download_dir();
        for video in videos {
            if self.app.downloaded.contains(video)
                && let Some(path) = player::find_downloaded(&dir, video)
            {
                self.delete_file(video, &path);
            }
        }
    }

    /// Saves the grid size of `+` and `-`. The size of the config needs no entry.
    fn remember_columns(&mut self, columns: usize) {
        let view = View {
            grid_columns: (columns != self.app.default_columns)
                .then(|| u16::try_from(columns).unwrap_or(u16::MAX)),
        };
        if let Err(error) = view.save(&self.paths) {
            tracing::warn!("{error:#}");
            self.app.status.error = Some(format!("save the grid size: {error:#}"));
        }
    }

    /// The status line names the URL, or the error of the helper program.
    fn report(&mut self, result: anyhow::Result<()>, done: &str, url: &str) {
        match result {
            Ok(()) => self.app.status.text = format!("{done} {url}"),
            Err(error) => {
                tracing::warn!("{error:#}");
                self.app.status.error = Some(format!("{error:#}"));
            }
        }
    }

    /// The only place that deletes a file of the user: the video file of a watched video.
    fn delete_file(&mut self, video: &VideoId, path: &Path) {
        match std::fs::remove_file(path) {
            Ok(()) => {
                tracing::info!(path = %path.display(), "deleted a watched video");
                self.app.downloaded.remove(video);
            }
            Err(error) => {
                tracing::error!(path = %path.display(), %error, "delete a watched video");
                self.app.status.error = Some(format!("delete {}: {error}", path.display()));
            }
        }
    }

    /// A failed save keeps the TUI running: the next save writes everything again.
    fn save(&mut self) {
        if let Err(error) = self.app.store.save(&self.paths) {
            tracing::error!(error = format!("{error:#}"), "save the store");
            self.app.status.error = Some(format!("save: {error:#}"));
        }
    }

    fn download_dir(&self) -> PathBuf {
        self.paths.expand_home(&self.config.download_dir)
    }

    /// The title for the status line, the id when the store does not know the video.
    fn title(&self, video: &VideoId) -> String {
        self.app
            .title_of(video)
            .unwrap_or(video.as_str())
            .to_owned()
    }
}

/// `Downloading "<title>" 42% (0:51 left)`.
fn progress(title: &str, percent: f32, eta: Option<&str>) -> String {
    let mut text = format!("Downloading \"{title}\" {percent:.0}%");
    if let Some(eta) = eta {
        text = format!("{text} ({eta} left)");
    }
    text
}

/// `open` hands the URL to the default browser of macOS and returns after a moment.
fn open_in_browser(url: &str) -> anyhow::Result<()> {
    let status = std::process::Command::new("open")
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .context("run open")?;
    anyhow::ensure!(status.success(), "open failed: {status}");
    Ok(())
}

/// `pbcopy` puts the URL into the clipboard of macOS.
fn copy_to_clipboard(url: &str) -> anyhow::Result<()> {
    let mut child = std::process::Command::new("pbcopy")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .context("run pbcopy")?;
    child
        .stdin
        .take()
        .context("pbcopy has no stdin")?
        .write_all(url.as_bytes())
        .context("write to pbcopy")?;
    let status = child.wait().context("wait for pbcopy")?;
    anyhow::ensure!(status.success(), "pbcopy failed: {status}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    use super::*;
    use crate::tui::app::{Pane, tests::feed};

    /// Writes empty files into the download directory of the session.
    fn files(session: &Session, names: &[&str]) -> PathBuf {
        let dir = session.download_dir();
        std::fs::create_dir_all(&dir).unwrap();
        for name in names {
            std::fs::write(dir.join(name), b"").unwrap();
        }
        dir
    }

    fn press(session: &mut Session, character: char) {
        let key = KeyEvent::new(KeyCode::Char(character), KeyModifiers::NONE);
        assert!(!session.on_event(&Event::Key(key)));
    }

    /// A session on a tempdir. `with_channel` follows the channel `UC1`.
    fn session(root: &Path, with_channel: bool) -> Session {
        let paths = Paths {
            config_dir: root.join("config"),
            cache_dir: root.join("cache"),
            state_dir: root.join("state"),
            home: root.to_path_buf(),
        };
        let channels = with_channel
            .then(|| feed("UC1", "One", 2, 1).channel)
            .into_iter()
            .collect();
        let (tx, _messages) = mpsc::unbounded_channel();
        // A program that does not exist, so no test starts mpv.
        let config = Config {
            mpv: root.join("no-mpv").display().to_string(),
            ..Config::default()
        };
        Session::new(config, paths, channels, Store::default(), tx)
    }

    #[tokio::test]
    async fn enter_plays_a_file_or_queues_the_download() {
        let dir = tempfile::tempdir().unwrap();
        let mut session = session(dir.path(), true);
        session.on_message(Msg::FeedFetched(feed("UC1", "One", 2, 1)));
        files(&session, &["One video 0 [UC1-0].mp4"]);
        session.open(VideoId::new("UC1-0"));
        assert!(session.app.downloaded.contains(&VideoId::new("UC1-0")));
        assert!(session.app.queue.is_empty());
        let error = session.app.status.error.take().unwrap_or_default();
        assert!(error.starts_with("mpv: "), "the play runs: {error}");
        session.open(VideoId::new("UC1-1"));
        assert_eq!(session.app.queue, [VideoId::new("UC1-1")]);
        assert_eq!(session.app.play_after, Some(VideoId::new("UC1-1")));
    }

    #[tokio::test]
    async fn a_finished_download_plays_only_the_video_of_enter() {
        let dir = tempfile::tempdir().unwrap();
        let mut session = session(dir.path(), true);
        session.on_message(Msg::FeedFetched(feed("UC1", "One", 3, 1)));
        let names = ["a [UC1-0].mp4", "b [UC1-1].mp4", "c [UC1-2].mp4"];
        let folder = files(&session, &names);
        let done = |session: &mut Session, index: usize| {
            let video = VideoId::new(format!("UC1-{index}"));
            session.app.download = Some(video.clone());
            session.on_message(Msg::DownloadDone {
                video,
                path: folder.join(names[index]),
            });
        };
        session.app.request_download(VideoId::new("UC1-0"));
        done(&mut session, 0);
        assert_eq!(session.app.play_after, None);
        assert!(session.app.status.error.take().is_some(), "the play runs");
        session.app.store.watched.insert(VideoId::new("UC1-1"));
        done(&mut session, 1);
        assert!(
            !folder.join(names[1]).exists(),
            "a watched video loses its file"
        );
        done(&mut session, 2);
        assert_eq!(session.app.status.left(0), "downloaded \"One video 2\"");
        assert!(folder.join(names[0]).exists() && folder.join(names[2]).exists());
        let downloaded = HashSet::from([VideoId::new("UC1-0"), VideoId::new("UC1-2")]);
        assert_eq!(session.app.downloaded, downloaded);
    }

    #[test]
    fn shift_w_then_y_marks_the_entry_and_erases_only_its_files() {
        let dir = tempfile::tempdir().unwrap();
        let mut session = session(dir.path(), true);
        session.on_message(Msg::FeedFetched(feed("UC1", "One", 3, 1)));
        session.app.store.watched.insert(VideoId::new("UC1-2"));
        let names = ["a [UC1-0].mp4", "c [UC1-2].mp4", "notes.txt"];
        let folder = files(&session, &names);
        session.scan_downloads();
        press(&mut session, 'W');
        assert_eq!(
            session.app.status.question.as_deref(),
            Some("mark 2 videos as watched and erase 1 file? y/n")
        );
        press(&mut session, 'y');
        assert_eq!(session.app.status.question, None);
        assert!(!folder.join(names[0]).exists());
        assert!(folder.join(names[1]).exists() && folder.join(names[2]).exists());
        let watched = Store::load(&session.paths).unwrap().watched;
        assert!(
            ["UC1-0", "UC1-1", "UC1-2"]
                .iter()
                .all(|id| watched.contains(&VideoId::new(*id)))
        );
    }

    #[test]
    fn w_deletes_only_the_file_of_the_watched_video() {
        let dir = tempfile::tempdir().unwrap();
        let mut session = session(dir.path(), true);
        session.on_message(Msg::FeedFetched(feed("UC1", "One", 2, 1)));
        let names = [
            "One video 0 [UC1-0].mp4",
            "One video 0 [UC1-0].webp",
            "One video 1 [UC1-1].mp4",
            "notes.txt",
        ];
        let folder = files(&session, &names);
        session.scan_downloads();
        session.app.pane = Pane::Videos;
        press(&mut session, 'w');
        let video = VideoId::new("UC1-0");
        assert!(!folder.join(names[0]).exists());
        assert!(names[1..].iter().all(|name| folder.join(name).exists()));
        assert_eq!(
            session.app.downloaded,
            HashSet::from([VideoId::new("UC1-1")])
        );
        assert!(
            Store::load(&session.paths)
                .unwrap()
                .watched
                .contains(&video)
        );
        assert!(session.app.queue.is_empty());
        press(&mut session, 'w');
        assert_eq!(session.app.queue, [video], "the unmark queues it again");
    }

    #[test]
    fn a_refresh_round_merges_and_saves_at_its_end() {
        let dir = tempfile::tempdir().unwrap();
        let mut session = session(dir.path(), true);
        session.on_message(Msg::FeedFetched(feed("UC1", "One", 2, 1)));
        assert_eq!(session.app.videos().len(), 2);
        assert!(Store::load(&session.paths).unwrap().feeds.is_empty());
        session.on_message(Msg::RefreshDone);
        let saved = Store::load(&session.paths).unwrap();
        assert_eq!(saved.feeds.len(), 1);
    }

    #[test]
    fn a_quit_during_a_round_saves_the_feeds() {
        let dir = tempfile::tempdir().unwrap();
        let mut session = session(dir.path(), true);
        session.app.refreshing = true;
        session.on_message(Msg::FeedFetched(feed("UC1", "One", 2, 1)));
        let key = KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE);
        assert!(session.on_event(&Event::Key(key)));
        assert_eq!(Store::load(&session.paths).unwrap().feeds.len(), 1);
    }

    #[test]
    fn a_video_that_is_not_out_yet_leaves_the_grid_and_the_queue() {
        let dir = tempfile::tempdir().unwrap();
        let mut session = session(dir.path(), true);
        session.on_message(Msg::FeedFetched(feed("UC1", "One", 2, 1)));
        session.app.download = Some(VideoId::new("UC1-0"));
        session.on_message(Msg::NotOutYet {
            video: VideoId::new("UC1-0"),
        });
        assert_eq!(session.app.download, None);
        assert_eq!(session.app.videos().len(), 1);
        assert_eq!(session.app.status.text, "\"One video 0\" is not out yet");
        session.app.rebuild_queue(7, Utc::now());
        assert!(!session.app.queue.contains(&VideoId::new("UC1-0")));
    }

    #[test]
    fn the_grid_size_survives_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let mut first = session(dir.path(), true);
        press(&mut first, '-');
        assert_eq!(View::load(&first.paths).grid_columns, Some(3));
        let again = session(dir.path(), true);
        assert_eq!(again.app.columns, 3);
        press(&mut first, '0');
        assert_eq!(
            View::load(&first.paths),
            View::default(),
            "the config size needs no entry"
        );
    }

    #[test]
    fn messages_set_the_status_line() {
        let dir = tempfile::tempdir().unwrap();
        let mut session = session(dir.path(), true);
        session.on_message(Msg::FeedFetched(feed("UC1", "One", 1, 1)));
        session.on_message(Msg::FeedFailed {
            channel: ChannelId::new("UC1"),
            error: "timeout".to_owned(),
        });
        assert_eq!(session.app.status.left(0), "One: timeout");
        session.app.status.error = None;
        session.app.refreshing = true;
        session.on_message(Msg::RefreshDone);
        assert!(!session.app.refreshing);
        assert!(session.app.status.left(0).starts_with("refreshed "));
        session.on_message(Msg::PlayerExited {
            video: VideoId::new("UC1-0"),
            success: false,
        });
        assert_eq!(session.app.status.left(0), "mpv failed");
    }

    #[test]
    fn a_download_shows_its_progress_and_ends() {
        let dir = tempfile::tempdir().unwrap();
        let mut session = session(dir.path(), true);
        session.on_message(Msg::FeedFetched(feed("UC1", "One", 1, 1)));
        let video = VideoId::new("UC1-0");
        session.app.download = Some(video.clone());
        session.on_message(Msg::DownloadProgress {
            video: video.clone(),
            percent: 42.3,
            eta: Some("0:51".to_owned()),
        });
        let expected = "Downloading \"One video 0\" 42% (0:51 left)";
        assert_eq!(session.app.status.left(0), expected);
        session.on_message(Msg::DownloadDone {
            video: video.clone(),
            path: dir.path().join("One video 0 [UC1-0].mp4"),
        });
        assert_eq!(session.app.download, None);
        assert!(session.app.downloaded.contains(&video));
        assert!(!session.app.store.watched.contains(&video));
        assert_eq!(session.app.status.left(0), "downloaded \"One video 0\"");
    }

    #[test]
    fn an_empty_channel_list_names_the_import() {
        let dir = tempfile::tempdir().unwrap();
        let mut session = session(dir.path(), false);
        session.start_round();
        assert!(!session.app.refreshing);
        assert_eq!(session.app.status.left(0), NO_CHANNELS);
    }
}
