//! Tests of the merge, the channel order and the store files.

use std::path::Path;

use super::{merge::MAX_VIDEOS, *};
use crate::model::{ChannelAbout, Video};

fn paths(root: &Path) -> Paths {
    Paths::below(root, root.to_path_buf())
}

fn channel(id: &str) -> Channel {
    Channel {
        id: ChannelId::new(id),
        name: id.into(),
        avatar_url: None,
    }
}

fn video(channel: &str, id: &str, days_ago: i64) -> Video {
    Video {
        id: VideoId::new(id),
        channel: ChannelId::new(channel),
        title: id.into(),
        published: Utc::now() - chrono::Duration::days(days_ago),
        is_short: false,
        duration: None,
    }
}

fn feed_of(channel_id: &str, videos: Vec<Video>) -> ChannelFeed {
    ChannelFeed {
        videos,
        ..ChannelFeed::new(channel(channel_id))
    }
}

/// One video `<channel>-video`, published `days_ago`.
fn feed(channel: &str, days_ago: i64) -> ChannelFeed {
    feed_of(
        channel,
        vec![video(channel, &format!("{channel}-video"), days_ago)],
    )
}

fn ids(feed: &ChannelFeed) -> Vec<&str> {
    feed.videos.iter().map(|video| video.id.as_str()).collect()
}

#[test]
fn merge_and_sync_keep_what_the_channel_page_found() {
    let mut store = Store::default();
    store.merge(feed("UC1", 3));
    assert_eq!(store.channels_without_page(), [ChannelId::new("UC1")]);
    let page = ChannelPage {
        avatar_url: "https://a/x".to_owned(),
        about: ChannelAbout {
            handle: Some("@one".to_owned()),
            description: None,
        },
    };
    assert!(store.set_page(&ChannelId::new("UC1"), page.clone()));
    assert!(!store.set_page(&ChannelId::new("UC1"), page.clone()));
    assert!(!store.set_page(&ChannelId::new("UC9"), page));
    store.merge(feed("UC1", 1));
    let renamed = Channel {
        name: "renamed".into(),
        ..channel("UC1")
    };
    store.sync_channels(&[renamed]);
    assert_eq!(store.feeds[0].channel.name, "renamed");
    assert_eq!(
        store.feeds[0].channel.avatar_url.as_deref(),
        Some("https://a/x")
    );
    assert_eq!(
        store.feeds[0]
            .about
            .as_ref()
            .and_then(|about| about.handle.as_deref()),
        Some("@one")
    );
    assert!(store.channels_without_page().is_empty());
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
    store.merge(ChannelFeed::new(channel("empty")));
    let order = store.channels_by_latest(&HashSet::new());
    let order: Vec<&str> = order.iter().map(ChannelId::as_str).collect();
    assert_eq!(order, ["new", "old", "empty"]);
}

#[test]
fn sync_follows_the_channel_file() {
    let mut store = Store::default();
    store.merge(feed("b", 1));
    store.merge(feed("gone", 1));
    store.sync_channels(&[channel("a"), channel("b")]);
    let ids: Vec<&str> = store
        .feeds
        .iter()
        .map(|feed| feed.channel.id.as_str())
        .collect();
    assert_eq!(ids, ["a", "b"]);
    assert_eq!(store.feeds[1].videos.len(), 1);
}

#[test]
fn merge_keeps_a_video_that_the_new_feed_drops() {
    let mut store = Store::default();
    store.merge(feed_of("UC1", vec![video("UC1", "old", 10)]));
    store.merge(feed_of("UC1", vec![video("UC1", "new", 1)]));
    assert_eq!(store.feeds.len(), 1);
    assert_eq!(ids(&store.feeds[0]), ["new", "old"]);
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

#[test]
fn a_feed_without_a_name_keeps_the_known_name() {
    let mut store = Store::default();
    store.merge(feed("UC1", 3));
    let mut nameless = feed("UC1", 1);
    nameless.channel.name = String::new();
    store.merge(nameless);
    assert_eq!(store.feeds[0].channel.name, channel("UC1").name);
}
