//! The work around yt-dlp and mpv: start the downloads, play the files and erase the files of
//! watched videos.

use std::{path::Path, time::Duration};

use jiff::Timestamp;

use crate::{model::VideoId, msg::Msg, player, tui::session::Session};

/// The time between the stop of yt-dlp and the erase of its partial files.
const CANCEL_GRACE: Duration = Duration::from_millis(500);

impl Session {
    /// Reads the download directory and refills the queue of the automatic downloads.
    pub(super) fn scan_downloads(&mut self) {
        self.app.downloads.files = player::downloaded_ids(&self.download_dir());
        self.app
            .rebuild_queue(self.config.auto_download_days, Timestamp::now());
    }

    /// Starts the front of the queue while fewer than `parallel_downloads` run. When a download
    /// started, the result is `true`.
    pub(super) fn start_next_download(&mut self) -> bool {
        let mut started = false;
        while let Some(video) = self.app.downloads.next(self.config.parallel_downloads) {
            let config = self.config.clone();
            let dir = self.download_dir();
            let tx = self.tx.clone();
            let task_video = video.clone();
            let task = tokio::spawn(async move {
                let video = task_video;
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
            self.download_tasks.insert(video, task);
            started = true;
        }
        if started {
            self.refresh_progress();
        }
        started
    }

    /// Frees the place of the download. The end message of a run that `x` cancelled comes late.
    /// It must not touch a new `Enter` or `d` of the same video, so the result is `None`.
    /// Otherwise, when `Enter` asked for this video, the result is `Some(true)` and it plays now.
    pub(super) fn finish_download(&mut self, video: &VideoId) -> Option<bool> {
        if !self.app.downloads.end(video) {
            return None;
        }
        self.download_tasks.remove(video);
        self.refresh_progress();
        Some(
            self.app
                .downloads
                .play_after
                .take_if(|requested| requested == video)
                .is_some(),
        )
    }

    /// The `x` of the downloads window on a running download. The abort drops the download
    /// future, and its `ProcessGroup` kills yt-dlp and its children. The partial files go after
    /// the process ends, and the video does not download again before that.
    pub(super) fn cancel_download(&mut self, video: &VideoId) {
        self.refresh_progress();
        let Some(task) = self.download_tasks.remove(video) else {
            return;
        };
        task.abort();
        self.app.downloads.erasing.insert(video.clone());
        let dir = self.download_dir();
        let video = video.clone();
        let tx = self.tx.clone();
        tokio::spawn(async move {
            drop(task.await);
            // SIGKILL does not wait for the exit, so yt-dlp gets a moment to release its files.
            tokio::time::sleep(CANCEL_GRACE).await;
            let target = video.clone();
            let erased =
                tokio::task::spawn_blocking(move || player::erase_partial(&dir, &[target]))
                    .await
                    .unwrap_or_default();
            tracing::info!(erased, "erased the partial files of a cancelled download");
            if tx.send(Msg::PartialErased { video }).is_err() {
                tracing::debug!("the TUI quit during an erase");
            }
        });
    }

    /// The message row: the title and the percent of one download, or the count of several.
    pub(super) fn refresh_progress(&mut self) {
        self.app.status.progress = match self.app.downloads.running.as_slice() {
            [] => None,
            [running] => {
                let title = self.app.title_or_id(&running.video);
                Some(match running.percent {
                    Some(percent) => format!("Downloading \"{title}\" {percent:.0}%"),
                    None => format!("Downloading \"{title}\""),
                })
            }
            several => Some(format!("Downloading {} videos", several.len())),
        };
    }

    /// Plays the video of `Enter`. A video that `w` marked during its download loses the file,
    /// but a watched video of `d` keeps it. A late message after a cancel only records the file,
    /// because the file is complete.
    pub(super) fn download_done(&mut self, video: &VideoId, path: &Path) {
        // `end` clears the videos of `d`, so the request counts before it. `w` clears it too.
        let wanted = self.app.downloads.wanted.contains(video);
        let finished = self.finish_download(video);
        if finished == Some(true) {
            self.app.downloads.files.insert(video.clone());
            self.play(video, path);
        } else if !wanted && self.app.store.watched.contains(video) {
            self.delete_file(video, path);
        } else {
            self.app.downloads.files.insert(video.clone());
            if finished.is_some() {
                self.app.status.text = format!("downloaded \"{}\"", self.app.title_or_id(video));
            }
        }
    }

    /// `Enter` plays a file that exists. Without a file, the video downloads first.
    pub(super) fn open(&mut self, video: VideoId) {
        match player::find_downloaded(&self.download_dir(), &video) {
            Some(path) => {
                self.app.downloads.files.insert(video.clone());
                self.play(&video, &path);
            }
            None => self.app.downloads.request(video),
        }
    }

    fn play(&mut self, video: &VideoId, path: &Path) {
        match player::play(&self.config, path, video, self.tx.clone()) {
            Ok(()) => self.app.status.text = format!("playing \"{}\"", self.app.title_or_id(video)),
            Err(error) => {
                tracing::error!(%video, error = format!("{error:#}"), "start mpv");
                self.app.status.error = Some(format!("mpv: {error:#}"));
            }
        }
    }

    /// Saves the new mark. A watched video loses its known file, by the same rule as `W`. An
    /// unwatched video can go back into the automatic queue at once.
    pub(super) fn marked(&mut self, video: &VideoId, watched: bool) {
        if !watched {
            self.save_watched();
            self.app
                .rebuild_queue(self.config.auto_download_days, Timestamp::now());
            return;
        }
        self.marked_all(std::slice::from_ref(video));
    }

    /// Saves the marks of `W` one time and erases the files of the videos.
    pub(super) fn marked_all(&mut self, videos: &[VideoId]) {
        self.save_watched();
        let dir = self.download_dir();
        for video in videos {
            if self.app.downloads.files.contains(video)
                && let Some(path) = player::find_downloaded(&dir, video)
            {
                self.delete_file(video, &path);
            }
        }
        self.drop_downloads(videos);
    }

    /// A watched video needs no download. Its run stops, and the partial files that a quit or a
    /// failure left behind go too.
    fn drop_downloads(&mut self, videos: &[VideoId]) {
        let mut idle = Vec::new();
        for video in videos {
            if self.app.downloads.end(video) {
                self.cancel_download(video);
            } else if !self.app.downloads.erasing.contains(video) {
                idle.push(video.clone());
            }
        }
        if idle.is_empty() {
            return;
        }
        let erased = player::erase_partial(&self.download_dir(), &idle);
        if erased > 0 {
            tracing::info!(erased, "erased the partial files of watched videos");
        }
    }

    /// The only place that erases a file of the user: the video file of a watched video.
    pub(super) fn delete_file(&mut self, video: &VideoId, path: &Path) {
        match std::fs::remove_file(path) {
            Ok(()) => {
                tracing::info!(path = %path.display(), "deleted a watched video");
                self.app.downloads.files.remove(video);
            }
            Err(error) => {
                tracing::error!(path = %path.display(), %error, "delete a watched video");
                self.app.status.error = Some(format!("delete {}: {error}", path.display()));
            }
        }
    }
}
