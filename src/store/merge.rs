//! The merge of a fetched feed into the stored one.

use std::collections::HashSet;

use crate::{
    model::{ChannelFeed, Video, VideoId},
    store::Store,
};

/// The yt-dlp list holds 15 videos. The store keeps older ones up to this limit per channel.
pub(super) const MAX_VIDEOS: usize = 100;

impl Store {
    /// The listed videos and the stored videos that the list no longer holds, newest first, at
    /// most `MAX_VIDEOS` per channel.
    pub(crate) fn merge(&mut self, mut feed: ChannelFeed) {
        let Some(known) = self
            .feeds
            .iter_mut()
            .find(|known| known.channel.id == feed.channel.id)
        else {
            sort_and_cap(&mut feed.videos);
            self.feeds.push(feed);
            return;
        };
        let mut videos = std::mem::take(&mut feed.videos);
        let listed: HashSet<VideoId> = videos.iter().map(|video| video.id.clone()).collect();
        videos.extend(
            std::mem::take(&mut known.videos)
                .into_iter()
                .filter(|video| !listed.contains(&video.id)),
        );
        sort_and_cap(&mut videos);
        let avatar = known.channel.avatar_url.take();
        let about = known.about.take();
        *known = ChannelFeed {
            videos,
            about,
            ..feed
        };
        // The list carries no avatar, so a refresh keeps the one that the store found.
        if known.channel.avatar_url.is_none() {
            known.channel.avatar_url = avatar;
        }
    }
}

fn sort_and_cap(videos: &mut Vec<Video>) {
    videos.sort_by_key(|video| std::cmp::Reverse(video.published));
    videos.truncate(MAX_VIDEOS);
}
