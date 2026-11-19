//! The messages of the background tasks.

use jiff::ZonedDateTime;
use tuilibr::time;

use crate::{msg::Msg, tui::session::Session};

impl Session {
    /// When the message changes nothing on the screen, the result is `false`, so the loop does
    /// not draw.
    pub(super) fn on_message(&mut self, message: Msg) -> bool {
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
                self.app.status.text =
                    format!("refreshed {}", time::clock(&ZonedDateTime::now(), false));
                self.save();
                self.scan_downloads();
            }
            Msg::ThumbReady { key } => tracing::trace!(%key, "a thumbnail is ready"),
            Msg::ThumbFailed { key, error } => {
                tracing::warn!(%key, %error, "a thumbnail failed");
                return false;
            }
            Msg::DownloadProgress { video, percent } => {
                self.app.downloads.progress(&video, percent);
                self.refresh_progress();
            }
            Msg::DownloadDone { video, path } => self.download_done(&video, &path),
            Msg::DownloadFailed { video, error } => {
                tracing::error!(%video, %error, "a download failed");
                if self.finish_download(&video).is_some() {
                    self.app.downloads.failed.insert(video);
                    self.app.status.error = Some(format!("download failed: {error}"));
                }
            }
            Msg::NotOutYet { video } => {
                if self.finish_download(&video).is_none() {
                    return false;
                }
                tracing::info!(%video, "not out yet, hidden until the next start");
                self.app.status.text =
                    format!("\"{}\" is not out yet", self.app.title_or_id(&video));
                self.app.hide_not_out_yet(video);
            }
            Msg::PageFound { channel, mut page } => {
                // An avatar of `channels.toml` wins over the avatar of the channel page.
                if let Some(url) = self
                    .channels
                    .iter()
                    .find(|known| known.id == channel)
                    .and_then(|known| known.avatar_url.clone())
                {
                    page.avatar_url = url;
                }
                if self.app.store.set_page(&channel, page) {
                    self.save();
                }
            }
            Msg::PartialErased { video } => {
                self.app.downloads.erasing.remove(&video);
            }
            Msg::PlayerExited { video, success } => {
                tracing::info!(%video, success, "mpv ended");
                let text = if success { "mpv ended" } else { "mpv failed" };
                text.clone_into(&mut self.app.status.text);
            }
        }
        true
    }
}
