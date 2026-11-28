//! The local copy of the feeds, the watched list and the view settings. The TUI starts from this
//! copy, so the first frame shows the last known state.

mod files;
mod merge;
#[cfg(test)]
mod tests;
mod view;

use std::collections::{BTreeSet, HashMap, HashSet};

use jiff::Timestamp;
use tuilibr::files::write_atomic;

pub(crate) use view::View;

use crate::{
    model::{Channel, ChannelFeed, ChannelId, ChannelPage, VideoId},
    paths::Paths,
};

#[derive(Debug, Default)]
pub(crate) struct Store {
    /// One feed per channel of `channels.toml`, in the order of that file.
    pub(crate) feeds: Vec<ChannelFeed>,
    pub(crate) watched: BTreeSet<VideoId>,
}

impl Store {
    /// A missing file is an empty store, and a broken file is an error.
    pub(crate) fn load(paths: &Paths) -> anyhow::Result<Self> {
        Ok(Self {
            feeds: files::read_json(&paths.feeds_file())?.unwrap_or_default(),
            watched: files::read_json(&paths.watched_file())?.unwrap_or_default(),
        })
    }

    /// The watched marks go first, so an unwritable feeds file does not lose them.
    pub(crate) fn save(&self, paths: &Paths) -> anyhow::Result<()> {
        files::write_json(&paths.watched_file(), &self.watched, write_atomic)?;
        self.save_feeds(paths)
    }

    /// Writes only the feeds file, so a long refresh round does not overwrite newer marks.
    pub(crate) fn save_feeds(&self, paths: &Paths) -> anyhow::Result<()> {
        files::write_json(&paths.feeds_file(), &self.feeds, write_atomic)
    }

    /// Lines the feeds up with `channels.toml`: a new channel gets an empty feed, a removed
    /// channel loses its feed, and the order follows the file.
    pub(crate) fn sync_channels(&mut self, channels: &[Channel]) {
        let mut old = std::mem::take(&mut self.feeds);
        self.feeds = channels
            .iter()
            .map(|channel| {
                match old.iter().position(|feed| feed.channel.id == channel.id) {
                    Some(index) => {
                        let mut feed = old.swap_remove(index);
                        let avatar = feed.channel.avatar_url.take();
                        feed.channel = channel.clone();
                        // A found avatar stays until `channels.toml` names one.
                        if feed.channel.avatar_url.is_none() {
                            feed.channel.avatar_url = avatar;
                        }
                        feed
                    }
                    None => ChannelFeed::new(channel.clone()),
                }
            })
            .collect();
    }

    /// Keeps what a channel page found. If something is new, the result is `true`, so the
    /// caller saves.
    pub(crate) fn set_page(&mut self, channel: &ChannelId, page: ChannelPage) -> bool {
        let Some(feed) = self
            .feeds
            .iter_mut()
            .find(|feed| feed.channel.id == *channel)
        else {
            return false;
        };
        let changed = feed.channel.avatar_url.as_deref() != Some(page.avatar_url.as_str())
            || feed.about.as_ref() != Some(&page.about);
        feed.channel.avatar_url = Some(page.avatar_url);
        feed.about = Some(page.about);
        changed
    }

    /// The channels whose page never loaded, or loaded before youtr kept more than the avatar.
    pub(crate) fn channels_without_page(&self) -> Vec<ChannelId> {
        self.feeds
            .iter()
            .filter(|feed| feed.channel.avatar_url.is_none() || feed.about.is_none())
            .map(|feed| feed.channel.id.clone())
            .collect()
    }

    /// Clears each avatar with this URL, so `channels_without_page` names its channel again.
    pub(crate) fn forget_avatar(&mut self, url: &str) -> bool {
        let mut forgot = false;
        for feed in &mut self.feeds {
            if feed.channel.avatar_url.as_deref() == Some(url) {
                feed.channel.avatar_url = None;
                forgot = true;
            }
        }
        forgot
    }

    /// The publish date of every stored video, so a refresh round asks yt-dlp only for the
    /// dates of new videos.
    pub(crate) fn dates(&self) -> HashMap<VideoId, Timestamp> {
        self.feeds
            .iter()
            .flat_map(|feed| &feed.videos)
            .map(|video| (video.id.clone(), video.published))
            .collect()
    }

    /// The channel with the newest full-length video comes first. The videos in `hidden` do
    /// not count, because the grid does not show them.
    pub(crate) fn channels_by_latest(&self, hidden: &HashSet<VideoId>) -> Vec<ChannelId> {
        let mut feeds: Vec<&ChannelFeed> = self.feeds.iter().collect();
        feeds.sort_by_key(|feed| {
            std::cmp::Reverse(feed.latest_shown(hidden).map(|video| video.published))
        });
        feeds
            .into_iter()
            .map(|feed| feed.channel.id.clone())
            .collect()
    }
}
