//! The messages of the background tasks.

use chrono::Local;

use crate::{msg::Msg, tui::session::Session};

impl Session {
    pub(super) fn on_message(&mut self, message: Msg) {
        match message {
            Msg::FeedFetched(feed) => self.app.merge(feed),
            Msg::FeedFailed { channel, error } => {
                let name = self
                    .app
                    .feed(&channel)
                    .map_or(channel.as_str(), |feed| feed.channel.name.as_str());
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
                self.app.hide_not_out_yet(video);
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
}

/// `Downloading "<title>" 42% (0:51 left)`.
fn progress(title: &str, percent: f32, eta: Option<&str>) -> String {
    let mut text = format!("Downloading \"{title}\" {percent:.0}%");
    if let Some(eta) = eta {
        text = format!("{text} ({eta} left)");
    }
    text
}
