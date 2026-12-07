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

/// A feed of a channel that left `channels.toml` stays in the feeds file this long after its
/// last list, so the channel comes back with its older videos.
const PARKED_DAYS: i64 = 90;

#[derive(Debug, Default)]
pub(crate) struct Store {
    /// One feed per channel of `channels.toml`, in the order of that file.
    pub(crate) feeds: Vec<ChannelFeed>,
    /// The feeds of the channels that left `channels.toml`. The feeds file keeps them after the
    /// others. A list holds only 15 videos, so a channel that comes back gets the older ones
    /// only from here.
    parked: Vec<ChannelFeed>,
    pub(crate) watched: BTreeSet<VideoId>,
}

impl Store {
    /// A missing file is an empty store, and a broken file is an error.
    pub(crate) fn load(paths: &Paths) -> anyhow::Result<Self> {
        Ok(Self {
            feeds: files::read_json(&paths.feeds_file())?.unwrap_or_default(),
            parked: Vec::new(),
            watched: files::read_json(&paths.watched_file())?.unwrap_or_default(),
        })
    }

    /// The watched marks go first, so an unwritable feeds file does not lose them.
    pub(crate) fn save(&self, paths: &Paths) -> anyhow::Result<()> {
        self.save_watched(paths)?;
        self.save_feeds(paths)
    }

    /// Writes only the watched file, so a mark does not rewrite every feed.
    pub(crate) fn save_watched(&self, paths: &Paths) -> anyhow::Result<()> {
        files::write_json(&paths.watched_file(), &self.watched, write_atomic)
    }

    /// Drops `ids` from the watched file on the disk. The read and the write sit next to each
    /// other, so a running TUI has only a short window to save a mark in between.
    pub(crate) fn forget_watched(paths: &Paths, ids: &[VideoId]) -> anyhow::Result<()> {
        let file = paths.watched_file();
        let mut watched: BTreeSet<VideoId> = files::read_json(&file)?.unwrap_or_default();
        let before = watched.len();
        watched.retain(|id| !ids.contains(id));
        if watched.len() == before {
            return Ok(());
        }
        files::write_json(&file, &watched, write_atomic)
    }

    /// Writes only the feeds file, so a long refresh round does not overwrite newer marks. An
    /// empty or missing `channels.toml` empties the feeds, and that writes nothing: the feeds
    /// stay on the disk for the channels that come back.
    pub(crate) fn save_feeds(&self, paths: &Paths) -> anyhow::Result<()> {
        if self.feeds.is_empty() {
            return Ok(());
        }
        let all: Vec<&ChannelFeed> = self.feeds.iter().chain(&self.parked).collect();
        files::write_json(&paths.feeds_file(), &all, write_atomic)
    }

    /// Lines the feeds up with `channels.toml`: a new channel gets an empty feed, and the order
    /// follows the file. The feed of a removed channel parks until `PARKED_DAYS` after its last
    /// list.
    pub(crate) fn sync_channels(&mut self, channels: &[Channel]) {
        let mut old = std::mem::take(&mut self.feeds);
        old.append(&mut self.parked);
        self.feeds = channels
            .iter()
            .map(|channel| {
                match old.iter().position(|feed| feed.channel.id == channel.id) {
                    Some(index) => {
                        let mut feed = old.swap_remove(index);
                        // A feeds file from before `page_avatar_url` keeps the page avatar in
                        // `channel.avatar_url`. It moves one time, so no avatar goes blank.
                        if feed.page_avatar_url.is_none() && channel.avatar_url.is_none() {
                            feed.page_avatar_url = feed.channel.avatar_url.take();
                        }
                        feed.channel = channel.clone();
                        // The avatar of `channels.toml` wins over the avatar of the page.
                        if feed.channel.avatar_url.is_none() {
                            feed.channel.avatar_url.clone_from(&feed.page_avatar_url);
                        }
                        feed
                    }
                    None => ChannelFeed::new(channel.clone()),
                }
            })
            .collect();
        let since = Timestamp::now() - jiff::SignedDuration::from_hours(24 * PARKED_DAYS);
        old.retain(|feed| feed.fetched_at.is_some_and(|at| at > since));
        self.parked = old;
    }

    /// Keeps what a channel page found. `listed` is the avatar of `channels.toml`, and it wins.
    pub(crate) fn set_page(
        &mut self,
        channel: &ChannelId,
        page: ChannelPage,
        listed: Option<String>,
    ) {
        let Some(feed) = self
            .feeds
            .iter_mut()
            .find(|feed| feed.channel.id == *channel)
        else {
            return;
        };
        feed.channel.avatar_url = Some(listed.unwrap_or_else(|| page.avatar_url.clone()));
        feed.page_avatar_url = Some(page.avatar_url);
        feed.about = Some(page.about);
    }

    /// The channels whose page never loaded, or loaded before youtr kept more than the avatar.
    pub(crate) fn channels_without_page(&self) -> Vec<ChannelId> {
        self.feeds
            .iter()
            .filter(|feed| feed.page_avatar_url.is_none() || feed.about.is_none())
            .map(|feed| feed.channel.id.clone())
            .collect()
    }

    /// Clears each avatar with this URL, so `channels_without_page` names its channel again.
    pub(crate) fn forget_avatar(&mut self, url: &str) -> bool {
        let mut forgot = false;
        for feed in &mut self.feeds {
            for avatar in [&mut feed.channel.avatar_url, &mut feed.page_avatar_url] {
                if avatar.as_deref() == Some(url) {
                    *avatar = None;
                    forgot = true;
                }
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
        // The key scans up to 100 videos, so each feed computes it once.
        feeds.sort_by_cached_key(|feed| {
            std::cmp::Reverse(feed.latest_shown(hidden).map(|video| video.published))
        });
        feeds
            .into_iter()
            .map(|feed| feed.channel.id.clone())
            .collect()
    }
}
