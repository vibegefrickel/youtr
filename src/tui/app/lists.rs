//! What the panes list: the selected channel, the videos of the grid and the counts.

use std::{cmp::Reverse, collections::HashSet};

use crate::{
    model::{ChannelFeed, ChannelId, Video, VideoId},
    tui::app::{ALL_LIMIT, App, PINNED, UNWATCHED},
};

impl App {
    /// `None` for `All` and `Unwatched`.
    pub(crate) fn selected_channel(&self) -> Option<&ChannelId> {
        self.channel_at(self.channel_cursor)
    }

    /// The channel of the list entry `index`. `None` for the pinned entries and past the end.
    pub(crate) fn channel_at(&self, index: usize) -> Option<&ChannelId> {
        index
            .checked_sub(PINNED)
            .and_then(|index| self.order.get(index))
    }

    pub(crate) fn feed(&self, channel: &ChannelId) -> Option<&ChannelFeed> {
        self.store
            .feeds
            .iter()
            .find(|feed| feed.channel.id == *channel)
    }

    /// The grid of the selected entry, newest first. The code does not trust the feed order.
    pub(crate) fn videos(&self) -> Vec<&Video> {
        let mut videos: Vec<&Video> = match self.selected_channel() {
            None => self
                .all_channels()
                .filter(|video| {
                    self.channel_cursor != UNWATCHED || !self.store.watched.contains(&video.id)
                })
                .collect(),
            Some(channel) => self
                .feed(channel)
                .map_or_default(|feed| feed.full_length().collect()),
        };
        videos.retain(|video| !self.not_out_yet.contains(&video.id));
        let limit = if self.selected_channel().is_none() {
            ALL_LIMIT
        } else {
            usize::MAX
        };
        newest(videos, limit)
    }

    /// The full-length videos of all channels. A video in two feeds counts once, so the lists,
    /// the counts and the marks agree.
    fn all_channels(&self) -> impl Iterator<Item = &Video> {
        let mut seen = HashSet::new();
        self.store
            .feeds
            .iter()
            .flat_map(ChannelFeed::full_length)
            .filter(move |video| seen.insert(&video.id))
    }

    /// The unwatched videos over all channels, each video once.
    pub(crate) fn unwatched_all(&self) -> impl Iterator<Item = &Video> {
        self.all_channels()
            .filter(|video| self.shown_and_unwatched(video))
    }

    /// The one rule for the counts, the marks and the downloads: the grid shows the video, and
    /// the user did not watch it.
    fn shown_and_unwatched(&self, video: &Video) -> bool {
        !self.store.watched.contains(&video.id) && !self.not_out_yet.contains(&video.id)
    }

    pub(crate) fn selected_video(&self) -> Option<&Video> {
        self.videos().get(self.video_cursor).copied()
    }

    /// The title for the message row and the downloads window. When the store does not know
    /// the video, the id takes the place of the title.
    pub(crate) fn title_or_id<'a>(&'a self, id: &'a VideoId) -> &'a str {
        self.store
            .feeds
            .iter()
            .flat_map(|feed| &feed.videos)
            .find(|video| video.id == *id)
            .map_or(id.as_str(), |video| video.title.as_str())
    }

    /// The newest video of the channel that the grid shows.
    pub(crate) fn latest<'a>(&self, feed: &'a ChannelFeed) -> Option<&'a Video> {
        feed.latest_shown(&self.not_out_yet)
    }

    /// The count of the channel pane entry.
    pub(crate) fn unwatched(&self, feed: &ChannelFeed) -> usize {
        self.shown_unwatched(feed).count()
    }

    /// The full-length videos of the feed under the rule of `shown_and_unwatched`.
    pub(crate) fn shown_unwatched<'a>(
        &'a self,
        feed: &'a ChannelFeed,
    ) -> impl Iterator<Item = &'a Video> {
        feed.full_length()
            .filter(|video| self.shown_and_unwatched(video))
    }
}

/// The newest `limit` videos, newest first. A long list sorts only the kept videos. The position
/// breaks the ties, so the result equals a stable sort of the whole list.
pub(super) fn newest(mut videos: Vec<&Video>, limit: usize) -> Vec<&Video> {
    if videos.len() <= limit {
        videos.sort_by_key(|video| Reverse(video.published));
        return videos;
    }
    let key = |(index, video): &(usize, &Video)| (Reverse(video.published), *index);
    let mut indexed: Vec<(usize, &Video)> = videos.into_iter().enumerate().collect();
    indexed.select_nth_unstable_by_key(limit, key);
    indexed.truncate(limit);
    indexed.sort_unstable_by_key(key);
    indexed.into_iter().map(|(_, video)| video).collect()
}
