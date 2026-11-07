//! The work around yt-dlp and mpv: start the downloads, play the files and erase the files of
//! watched videos.

use std::{path::Path, time::Duration};

use chrono::Utc;

use crate::{model::VideoId, msg::Msg, player, tui::session::Session};

/// The time between the stop of yt-dlp and the erase of its partial files.
const CANCEL_GRACE: Duration = Duration::from_millis(500);

impl Session {
    /// Reads the download directory and refills the queue of the automatic downloads.
    pub(super) fn scan_downloads(&mut self) {
        self.app.downloaded = player::downloaded_ids(&self.download_dir());
        self.app
            .rebuild_queue(self.config.auto_download_days, Utc::now());
    }

    /// Starts the front of the queue while fewer than `parallel_downloads` run. `true` when a
    /// download started.
    pub(super) fn start_next_download(&mut self) -> bool {
        let mut started = false;
        while let Some(video) = self.app.next_download(self.config.parallel_downloads) {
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

    /// Frees the place of the download. `true` when `Enter` asked for this video, so it plays
    /// now.
    pub(super) fn finish_download(&mut self, video: &VideoId) -> bool {
        self.download_tasks.remove(video);
        if self.app.end_download(video) {
            self.refresh_progress();
        }
        self.app
            .play_after
            .take_if(|requested| requested == video)
            .is_some()
    }

    /// The `c` of the downloads window on a running download. The abort drops the yt-dlp
    /// child, and `kill_on_drop` stops it. The partial files go after the process ends.
    pub(super) fn cancel_download(&mut self, video: &VideoId) {
        self.refresh_progress();
        let Some(task) = self.download_tasks.remove(video) else {
            return;
        };
        task.abort();
        let dir = self.download_dir();
        let video = video.clone();
        tokio::spawn(async move {
            drop(task.await);
            // SIGKILL does not wait for the exit, so yt-dlp gets a moment to let go of its files.
            tokio::time::sleep(CANCEL_GRACE).await;
            let erased = tokio::task::spawn_blocking(move || player::erase_partial(&dir, &video))
                .await
                .unwrap_or_default();
            tracing::info!(erased, "erased the partial files of a cancelled download");
        });
    }

    /// The status line: the title and the percent of one download, or the count of several.
    pub(super) fn refresh_progress(&mut self) {
        self.app.status.progress = match self.app.downloads.as_slice() {
            [] => None,
            [running] => {
                let title = self.title(&running.video);
                Some(match running.percent {
                    Some(percent) => format!("Downloading \"{title}\" {percent:.0}%"),
                    None => format!("Downloading \"{title}\""),
                })
            }
            several => Some(format!("Downloading {} videos", several.len())),
        };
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
