//! What the panes list: the selected channel, the videos of the grid and the counts.

use crate::{
    model::{ChannelFeed, ChannelId, Video, VideoId},
    tui::app::{ALL_LIMIT, App, PINNED, UNWATCHED},
};

impl App {
    /// `None` for `All` and `Unwatched`.
    pub(crate) fn selected_channel(&self) -> Option<&ChannelId> {
        self.channel_cursor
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
                .store
                .feeds
                .iter()
                .flat_map(ChannelFeed::full_length)
                .filter(|video| {
                    self.channel_cursor != UNWATCHED || !self.store.watched.contains(&video.id)
                })
                .collect(),
            Some(channel) => self
                .feed(channel)
                .map(|feed| feed.full_length().collect())
                .unwrap_or_default(),
        };
        videos.retain(|video| !self.not_out_yet.contains(&video.id));
        videos.sort_by_key(|video| std::cmp::Reverse(video.published));
        if self.selected_channel().is_none() {
            videos.truncate(ALL_LIMIT);
        }
        videos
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
        feed.full_length()
            .filter(|video| !self.store.watched.contains(&video.id))
            .filter(|video| !self.not_out_yet.contains(&video.id))
            .count()
    }
}
