//! The merge of a fetched feed into the stored one.

use std::collections::{BTreeSet, HashSet};

use crate::{
    model::{ChannelFeed, Video, VideoId},
    store::Store,
};

/// The yt-dlp list holds 15 videos. The store keeps older ones up to this limit per channel.
pub(super) const MAX_VIDEOS: usize = 100;

impl Store {
    /// The listed videos and the stored videos outside the list, newest first, at most
    /// `MAX_VIDEOS` per channel. A video past the cap loses its watched mark, so the watched
    /// file does not grow without limit. The result holds the ids that the cap cut off.
    pub(crate) fn merge(&mut self, mut feed: ChannelFeed) -> Vec<VideoId> {
        let Some(known) = self
            .feeds
            .iter_mut()
            .find(|known| known.channel.id == feed.channel.id)
        else {
            let cut = cap(&mut self.watched, &mut feed.videos);
            self.feeds.push(feed);
            return cut;
        };
        let mut videos = std::mem::take(&mut feed.videos);
        let listed: HashSet<VideoId> = videos.iter().map(|video| video.id.clone()).collect();
        videos.extend(
            std::mem::take(&mut known.videos)
                .into_iter()
                .filter(|video| !listed.contains(&video.id)),
        );
        let cut = cap(&mut self.watched, &mut videos);
        *known = ChannelFeed {
            videos,
            about: known.about.take(),
            page_avatar_url: known.page_avatar_url.take(),
            ..feed
        };
        // The list carries the avatar of `channels.toml` only, so the page avatar fills the gap.
        if known.channel.avatar_url.is_none() {
            known.channel.avatar_url.clone_from(&known.page_avatar_url);
        }
        cut
    }
}

/// Sorts newest first, cuts at `MAX_VIDEOS` and drops the marks of the cut videos. Returns
/// their ids.
fn cap(watched: &mut BTreeSet<VideoId>, videos: &mut Vec<Video>) -> Vec<VideoId> {
    videos.sort_by_key(|video| std::cmp::Reverse(video.published));
    let cut: Vec<VideoId> = videos
        .split_off(MAX_VIDEOS.min(videos.len()))
        .into_iter()
        .map(|video| video.id)
        .collect();
    for id in &cut {
        watched.remove(id);
    }
    cut
}
