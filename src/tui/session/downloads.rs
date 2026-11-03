//! The work around yt-dlp and mpv: start the downloads, play the files and erase the files of
//! watched videos.

use std::path::Path;

use chrono::Utc;

use crate::{model::VideoId, msg::Msg, player, tui::session::Session};

impl Session {
    /// Reads the download directory and refills the queue of the automatic downloads.
    pub(super) fn scan_downloads(&mut self) {
        self.app.downloaded = player::downloaded_ids(&self.download_dir());
        self.app
            .rebuild_queue(self.config.auto_download_days, Utc::now());
    }

    /// Starts the front of the queue when yt-dlp is free. `true` when a download started.
    pub(super) fn start_next_download(&mut self) -> bool {
        let Some(video) = self.app.next_download() else {
            return false;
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
        true
    }

    /// Frees yt-dlp. `true` when `Enter` asked for this video, so it plays now.
    pub(super) fn finish_download(&mut self, video: &VideoId) -> bool {
        if self.app.download.as_ref() == Some(video) {
            self.app.download = None;
            self.app.status.progress = None;
        }
        self.app
            .play_after
            .take_if(|requested| requested == video)
            .is_some()
    }

    /// Plays the video of `Enter`. A video that `w` marked during its download loses the file.
    pub(super) fn download_done(&mut self, video: &VideoId, path: &Path) {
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

    /// `Enter` plays a file that exists. Without a file, the video downloads first.
    pub(super) fn open(&mut self, video: VideoId) {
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
                tracing::error!(%video, error = format!("{error:#}"), "start mpv");
                self.app.status.error = Some(format!("mpv: {error:#}"));
            }
        }
    }

    /// Saves the new mark. A watched video loses its file. An unwatched video can go back
    /// into the automatic queue at once.
    pub(super) fn marked(&mut self, video: &VideoId, watched: bool) {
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

    /// Saves the marks of `W` one time and erases the files of the videos.
    pub(super) fn marked_all(&mut self, videos: &[VideoId]) {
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

    /// The only place that deletes a file of the user: the video file of a watched video.
    pub(super) fn delete_file(&mut self, video: &VideoId, path: &Path) {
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
}
