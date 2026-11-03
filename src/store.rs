//! The copy of the feeds on disk (`feeds-long-form.json` in the cache directory), the watched
//! list (`watched.json` in the state directory) and the view settings (`view.json`). The TUI
//! starts from this copy, so the first frame shows the last known state.

use std::{
    collections::{BTreeSet, HashSet},
    path::{Path, PathBuf},
};

use anyhow::Context;
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{
    model::{Channel, ChannelFeed, ChannelId, Video, VideoId},
    paths::Paths,
};

/// The most videos that the store keeps for one channel.
const MAX_VIDEOS: usize = 100;

#[derive(Debug, Default)]
pub(crate) struct Store {
    /// One feed per channel of `channels.toml`, in the order of that file.
    pub(crate) feeds: Vec<ChannelFeed>,
    pub(crate) watched: BTreeSet<VideoId>,
}

/// The view settings that survive a restart.
#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct View {
    /// The grid columns of `+` and `-`. `None` means `grid_columns` of the config.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) grid_columns: Option<u16>,
}

impl Store {
    /// A missing file is an empty store, and a broken file is an error. The old feeds file
    /// holds the live streams of the channel feeds, so it goes.
    pub(crate) fn load(paths: &Paths) -> anyhow::Result<Self> {
        remove_legacy_feeds(&paths.legacy_feeds_file());
        Ok(Self {
            feeds: read_json(&paths.feeds_file())?.unwrap_or_default(),
            watched: read_json(&paths.watched_file())?.unwrap_or_default(),
        })
    }

    /// Writes through a temporary file, so a crash leaves the old file intact.
    pub(crate) fn save(&self, paths: &Paths) -> anyhow::Result<()> {
        write_json(&paths.feeds_file(), &self.feeds)?;
        write_json(&paths.watched_file(), &self.watched)
    }

    /// Lines the feeds up with `channels.toml`: a new channel gets an empty feed, a removed
    /// channel loses its feed, and the order follows the file.
    pub(crate) fn sync_channels(&mut self, channels: &[Channel]) {
        let mut old = std::mem::take(&mut self.feeds);
        self.feeds = channels
            .iter()
            .map(
                |channel| match old.iter().position(|feed| feed.channel.id == channel.id) {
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
                },
            )
            .collect();
    }

    /// Merges a fetched feed into the stored one: the new videos first, then the old videos
    /// that the new feed no longer lists, newest first, at most `MAX_VIDEOS` per channel.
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

    /// Stores the avatar that the channel page names. `true` when the URL is new.
    pub(crate) fn set_avatar(&mut self, channel: &ChannelId, url: String) -> bool {
        let Some(feed) = self
            .feeds
            .iter_mut()
            .find(|feed| feed.channel.id == *channel)
        else {
            return false;
        };
        let changed = feed.channel.avatar_url.as_deref() != Some(url.as_str());
        feed.channel.avatar_url = Some(url);
        changed
    }

    /// The channels without an avatar, for one fetch of the channel page each.
    pub(crate) fn channels_without_avatar(&self) -> Vec<ChannelId> {
        self.feeds
            .iter()
            .filter(|feed| feed.channel.avatar_url.is_none())
            .map(|feed| feed.channel.id.clone())
            .collect()
    }

    /// The channel ids in display order: the channel with the newest full-length video first.
    /// The videos in `hidden` do not count, because the grid does not show them.
    pub(crate) fn channels_by_latest(&self, hidden: &HashSet<VideoId>) -> Vec<ChannelId> {
        let mut feeds: Vec<&ChannelFeed> = self.feeds.iter().collect();
        feeds.sort_by_key(|feed| {
            std::cmp::Reverse(newest_shown(feed, hidden).map(|video| video.published))
        });
        feeds
            .into_iter()
            .map(|feed| feed.channel.id.clone())
            .collect()
    }
}

impl View {
    /// A missing or broken file means the config, because the view holds no data to lose.
    pub(crate) fn load(paths: &Paths) -> Self {
        read_json(&paths.view_file())
            .inspect_err(|error| tracing::warn!(error = format!("{error:#}"), "load the view"))
            .ok()
            .flatten()
            .unwrap_or_default()
    }

    pub(crate) fn save(&self, paths: &Paths) -> anyhow::Result<()> {
        write_json(&paths.view_file(), self)
    }
}

/// The newest full-length video that is not in `hidden`. Hidden videos are rare, so the plain
/// newest video answers most calls.
pub(crate) fn newest_shown<'a>(
    feed: &'a ChannelFeed,
    hidden: &HashSet<VideoId>,
) -> Option<&'a Video> {
    match feed.latest() {
        Some(newest) if hidden.contains(&newest.id) => feed
            .full_length()
            .filter(|video| !hidden.contains(&video.id))
            .max_by_key(|video| video.published),
        newest => newest,
    }
}

/// Keeps the newest `MAX_VIDEOS`, so the store does not grow without bound.
fn sort_and_cap(videos: &mut Vec<Video>) {
    videos.sort_by_key(|video| std::cmp::Reverse(video.published));
    videos.truncate(MAX_VIDEOS);
}

/// The old feeds file is a cache of public data, so an error goes to the log only.
fn remove_legacy_feeds(path: &Path) {
    match std::fs::remove_file(path) {
        Ok(()) => tracing::info!(path = %path.display(), "erased the old feeds file"),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => tracing::warn!(path = %path.display(), %error, "erase the old feeds file"),
    }
}

/// `None` when the file does not exist.
fn read_json<T: DeserializeOwned>(path: &Path) -> anyhow::Result<Option<T>> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error).with_context(|| format!("read {}", path.display())),
    };
    serde_json::from_slice(&bytes)
        .map(Some)
        .with_context(|| format!("parse {}", path.display()))
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> anyhow::Result<()> {
    let parent = path
        .parent()
        .with_context(|| format!("{} has no parent directory", path.display()))?;
    std::fs::create_dir_all(parent).with_context(|| format!("create {}", parent.display()))?;
    let text =
        serde_json::to_vec(value).with_context(|| format!("serialize {}", path.display()))?;
    let temp: PathBuf = path.with_extension("json.tmp");
    std::fs::write(&temp, text).with_context(|| format!("write {}", temp.display()))?;
    std::fs::rename(&temp, path).with_context(|| format!("rename to {}", path.display()))
}

#[cfg(test)]
mod tests {
    use chrono::Utc;

    use super::*;

    fn paths(root: &Path) -> Paths {
        Paths {
            config_dir: root.join("config"),
            cache_dir: root.join("cache"),
            state_dir: root.join("state"),
            home: root.to_path_buf(),
        }
    }

    fn feed(channel: &str, latest_days_ago: i64) -> ChannelFeed {
        let mut feed = ChannelFeed::new(Channel {
            id: ChannelId::new(channel),
            name: channel.into(),
            avatar_url: None,
        });
        feed.videos.push(Video {
            id: VideoId::new(format!("{channel}-video")),
            channel: ChannelId::new(channel),
            title: "t".into(),
            published: Utc::now() - chrono::Duration::days(latest_days_ago),
            is_short: false,
        });
        feed
    }

    #[test]
    fn merge_and_sync_keep_a_found_avatar() {
        let mut store = Store::default();
        store.merge(feed("UC1", 3));
        assert_eq!(store.channels_without_avatar(), [ChannelId::new("UC1")]);
        assert!(store.set_avatar(&ChannelId::new("UC1"), "https://a/x".to_owned()));
        assert!(!store.set_avatar(&ChannelId::new("UC1"), "https://a/x".to_owned()));
        store.merge(feed("UC1", 1));
        let channels = [Channel {
            id: ChannelId::new("UC1"),
            name: "renamed".into(),
            avatar_url: None,
        }];
        store.sync_channels(&channels);
        assert_eq!(store.feeds[0].channel.name, "renamed");
        assert_eq!(
            store.feeds[0].channel.avatar_url.as_deref(),
            Some("https://a/x")
        );
        assert!(store.channels_without_avatar().is_empty());
    }

    #[test]
    fn the_view_round_trips_and_a_broken_file_is_the_default() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(dir.path());
        assert_eq!(View::load(&paths), View::default());
        let view = View {
            grid_columns: Some(3),
        };
        view.save(&paths).unwrap();
        assert_eq!(View::load(&paths), view);
        std::fs::write(paths.view_file(), "nope").unwrap();
        assert_eq!(View::load(&paths), View::default());
    }

    #[test]
    fn load_erases_the_legacy_feeds_file() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(dir.path());
        std::fs::create_dir_all(&paths.cache_dir).unwrap();
        std::fs::write(paths.legacy_feeds_file(), "[]").unwrap();
        Store::load(&paths).unwrap();
        assert!(!paths.legacy_feeds_file().exists());
    }

    #[test]
    fn missing_files_are_an_empty_store() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::load(&paths(dir.path())).unwrap();
        assert!(store.feeds.is_empty());
        assert!(store.watched.is_empty());
    }

    #[test]
    fn save_then_load_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(dir.path());
        let mut store = Store::default();
        store.merge(feed("UC1", 3));
        store.watched.insert(VideoId::new("UC1-video"));
        store.save(&paths).unwrap();
        let again = Store::load(&paths).unwrap();
        assert_eq!(again.feeds, store.feeds);
        assert_eq!(again.watched, store.watched);
    }

    #[test]
    fn newest_channel_comes_first() {
        let mut store = Store::default();
        store.merge(feed("old", 10));
        store.merge(feed("new", 1));
        store.merge(ChannelFeed::new(Channel {
            id: ChannelId::new("empty"),
            name: "empty".into(),
            avatar_url: None,
        }));
        let order: Vec<&str> = store
            .channels_by_latest(&HashSet::new())
            .iter()
            .map(|id| id.as_str().to_owned())
            .collect::<Vec<_>>()
            .leak()
            .iter()
            .map(String::as_str)
            .collect();
        assert_eq!(order, ["new", "old", "empty"]);
    }

    #[test]
    fn sync_follows_the_channel_file() {
        let mut store = Store::default();
        store.merge(feed("b", 1));
        store.merge(feed("gone", 1));
        let channels = ["a", "b"].map(|name| Channel {
            id: ChannelId::new(name),
            name: name.into(),
            avatar_url: None,
        });
        store.sync_channels(&channels);
        let ids: Vec<&str> = store
            .feeds
            .iter()
            .map(|feed| feed.channel.id.as_str())
            .collect();
        assert_eq!(ids, ["a", "b"]);
        assert_eq!(store.feeds[1].videos.len(), 1);
    }

    fn video(channel: &str, id: &str, days_ago: i64) -> Video {
        Video {
            id: VideoId::new(id),
            channel: ChannelId::new(channel),
            title: id.into(),
            published: Utc::now() - chrono::Duration::days(days_ago),
            is_short: false,
        }
    }

    fn feed_of(channel: &str, videos: Vec<Video>) -> ChannelFeed {
        let mut feed = feed(channel, 0);
        feed.videos = videos;
        feed
    }

    #[test]
    fn merge_keeps_a_video_that_the_new_feed_drops() {
        let mut store = Store::default();
        store.merge(feed_of("UC1", vec![video("UC1", "old", 10)]));
        store.merge(feed_of("UC1", vec![video("UC1", "new", 1)]));
        assert_eq!(store.feeds.len(), 1);
        let ids: Vec<&str> = store.feeds[0]
            .videos
            .iter()
            .map(|video| video.id.as_str())
            .collect();
        assert_eq!(ids, ["new", "old"]);
    }

    #[test]
    fn merge_does_not_duplicate_an_id() {
        let mut store = Store::default();
        store.merge(feed_of("UC1", vec![video("UC1", "a", 5)]));
        store.merge(feed_of("UC1", vec![video("UC1", "a", 5)]));
        assert_eq!(store.feeds[0].videos.len(), 1);
    }

    #[test]
    fn merge_caps_the_videos() {
        let mut store = Store::default();
        let videos = (0..150)
            .map(|day| video("UC1", &format!("v{day}"), day))
            .collect();
        store.merge(feed_of("UC1", videos));
        assert_eq!(store.feeds[0].videos.len(), MAX_VIDEOS);
        assert_eq!(store.feeds[0].videos[0].id.as_str(), "v0");
    }

    #[test]
    fn merge_caps_a_known_channel() {
        let mut store = Store::default();
        let old = (30..110)
            .map(|day| video("UC1", &format!("old{day}"), day))
            .collect();
        store.merge(feed_of("UC1", old));
        let new = (0..30)
            .map(|day| video("UC1", &format!("new{day}"), day))
            .collect();
        store.merge(feed_of("UC1", new));
        assert_eq!(store.feeds[0].videos.len(), MAX_VIDEOS);
        assert_eq!(store.feeds[0].videos[0].id.as_str(), "new0");
    }
}
