//! The session: the app state plus the work that the event loop starts. Refresh rounds,
//! downloads and the player run here, and the messages of their tasks come back here.

use std::path::{Path, PathBuf};

use anyhow::Context;
use chrono::{Local, Utc};
use crossterm::event::Event;
use ratatui::DefaultTerminal;
use tokio::sync::mpsc;

use crate::{
    config::Config,
    feed,
    model::{Channel, VideoId},
    msg::Msg,
    paths::Paths,
    player,
    store::Store,
    thumbs::ThumbCache,
    tui::{
        app::{App, Command},
        downloads, draw,
        keys::KeyMap,
        refresh_timer, terminal_events, tick,
    },
};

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
    /// `player::find_downloaded`. A test puts a lookup with the same rule here, because the
    /// player stub of the worktree finds nothing.
    find_file: fn(&Path, &VideoId) -> Option<PathBuf>,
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
            find_file: player::find_downloaded,
        }
    }

    /// Draws after every event: a key, a message of a background task or a timer tick.
    pub(crate) async fn event_loop(
        &mut self,
        terminal: &mut DefaultTerminal,
        thumbs: &mut ThumbCache,
        mut messages: mpsc::UnboundedReceiver<Msg>,
    ) -> anyhow::Result<()> {
        let mut events = terminal_events()?;
        let mut timer = refresh_timer(self.config.refresh_minutes);
        self.scan_downloads();
        self.start_round();
        loop {
            self.start_next_download();
            terminal.draw(|frame| draw::draw(frame, &mut self.app, thumbs))?;
            tokio::select! {
                event = events.recv() => match event {
                    Some(Ok(event)) => {
                        if self.on_event(&event) {
                            return Ok(());
                        }
                    }
                    Some(Err(error)) => return Err(error).context("read the terminal"),
                    None => return Ok(()),
                },
                Some(message) = messages.recv() => self.on_message(message),
                () = tick(timer.as_mut()) => self.start_round(),
            }
        }
    }

    /// `true` when the user quits. A resize needs nothing: the loop redraws after every event.
    fn on_event(&mut self, event: &Event) -> bool {
        let Event::Key(key) = event else {
            return false;
        };
        let Some(action) = self.keys.action(*key) else {
            return false;
        };
        self.app.status.error = None;
        match self.app.apply(action) {
            Some(Command::Quit) => return true,
            Some(Command::Refresh) => self.start_round(),
            Some(Command::Open(video)) => self.open(video),
            Some(Command::Marked { video, watched }) => self.marked(&video, watched),
            None => {}
        }
        false
    }

    fn on_message(&mut self, message: Msg) {
        match message {
            Msg::FeedFetched(feed) => {
                self.app.merge(feed);
                self.save();
            }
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
                self.scan_downloads();
            }
            Msg::ThumbReady { .. } | Msg::ThumbFailed { .. } => {}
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
            Msg::PlayerExited { success, .. } => {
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

    /// Reads the download directory and refills the queue of the automatic downloads.
    fn scan_downloads(&mut self) {
        self.app.downloaded = downloads::downloaded_ids(&self.download_dir());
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
        match (self.find_file)(&self.download_dir(), &video) {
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
        if let Some(path) = (self.find_file)(&self.download_dir(), video) {
            self.delete_file(video, &path);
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

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    use super::*;
    use crate::tui::app::{Pane, tests::feed};

    /// The rule of `player::find_downloaded`, through the helper of the TUI.
    fn find_in(dir: &Path, video: &VideoId) -> Option<PathBuf> {
        downloads::video_files(dir)
            .find(|(id, _)| id == video)
            .map(|(_, path)| path)
    }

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
        let mut session = Session::new(config, paths, channels, Store::default(), tx);
        session.find_file = find_in;
        session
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
    fn a_fetched_feed_merges_and_saves() {
        let dir = tempfile::tempdir().unwrap();
        let mut session = session(dir.path(), true);
        session.on_message(Msg::FeedFetched(feed("UC1", "One", 2, 1)));
        assert_eq!(session.app.videos().len(), 2);
        let saved = Store::load(&session.paths).unwrap();
        assert_eq!(saved.feeds.len(), 1);
    }

    #[test]
    fn messages_set_the_status_line() {
        let dir = tempfile::tempdir().unwrap();
        let mut session = session(dir.path(), true);
        session.on_message(Msg::FeedFetched(feed("UC1", "One", 1, 1)));
        session.on_message(Msg::FeedFailed {
            channel: crate::model::ChannelId::new("UC1"),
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
