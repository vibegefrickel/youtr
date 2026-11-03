//! The merge of a fetched feed into the stored one.

use std::collections::HashSet;

use crate::{
    model::{ChannelFeed, Video, VideoId},
    store::Store,
};

/// The feed lists 15 videos. The store keeps older ones up to this limit per channel.
pub(super) const MAX_VIDEOS: usize = 100;

impl Store {
    /// The new videos first, then the old videos that the new feed no longer lists, newest
    /// first, at most `MAX_VIDEOS` per channel.
    pub(crate) fn merge(&mut self, feed: ChannelFeed) {
        let Some(known) = self
            .feeds
            .iter_mut()
            .find(|known| known.channel.id == feed.channel.id)
        else {
            let mut feed = feed;
            sort_and_cap(&mut feed.videos);
            self.feeds.push(feed);
            return;
        };
        let mut videos = feed.videos;
        let listed: HashSet<VideoId> = videos.iter().map(|video| video.id.clone()).collect();
        videos.extend(
            std::mem::take(&mut known.videos)
                .into_iter()
                .filter(|video| !listed.contains(&video.id)),
        );
        sort_and_cap(&mut videos);
        let avatar = known.channel.avatar_url.take();
        *known = ChannelFeed { videos, ..feed };
        // The feed carries no avatar, so a fetch keeps the one that the store found.
        if known.channel.avatar_url.is_none() {
            known.channel.avatar_url = avatar;
        }
    }
}

fn sort_and_cap(videos: &mut Vec<Video>) {
    videos.sort_by_key(|video| std::cmp::Reverse(video.published));
    videos.truncate(MAX_VIDEOS);
}
