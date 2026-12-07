//! The messages of the background tasks.

use jiff::ZonedDateTime;
use tuilibr::time;

use crate::{feed, msg::Msg, tui::session::Session};

impl Session {
    /// When the message changes nothing on the screen, the result is `false`, so the loop does
    /// not draw.
    pub(super) fn on_message(&mut self, message: Msg) -> bool {
        // A round that started before a `:delete` can still send the deleted channel.
        let channel = match &message {
            Msg::FeedFetched(feed) => Some(&feed.channel.id),
            Msg::FeedFailed { channel, .. } => Some(channel),
            _ => None,
        };
        if channel.is_some_and(|id| !self.channels.iter().any(|known| known.id == *id)) {
            return false;
        }
        match message {
            Msg::FeedFetched(feed) => {
                if self.app.store.misses_videos(&feed) {
                    let note = format!("{}: {}", feed.channel.name, feed::MISSED_VIDEOS);
                    tracing::warn!(channel = %feed.channel.id, "{note}");
                    self.app.status.error = Some(note);
                }
                self.app.merge(feed);
            }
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
            Msg::ThumbFailed {
                key,
                error,
                dead_url,
            } => {
                // A dead URL fails again at each retry, so it logs below the default level.
                if dead_url.is_some() {
                    tracing::debug!(%key, %error, "a thumbnail failed");
                } else {
                    tracing::warn!(%key, %error, "a thumbnail failed");
                }
                return dead_url.is_some_and(|url| self.forget_avatar(&url));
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
            Msg::PageFound { channel, page } => {
                let listed = self
                    .channels
                    .iter()
                    .find(|known| known.id == channel)
                    .and_then(|known| known.avatar_url.clone());
                // `RefreshDone` and the quit save the page. After a crash, the next start loads
                // the page again, so a first round of 300 pages writes no file 300 times.
                self.app.store.set_page(&channel, page, listed);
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

    /// A dead avatar URL leaves the store, so the next start or `r` fetches the channel page
    /// again. An avatar of `channels.toml` stays, because the page does not replace it.
    fn forget_avatar(&mut self, url: &str) -> bool {
        let named = self
            .channels
            .iter()
            .any(|channel| channel.avatar_url.as_deref() == Some(url));
        if named || !self.app.store.forget_avatar(url) {
            return false;
        }
        tracing::info!(%url, "the avatar is gone, the next round fetches the channel page");
        true
    }
}
