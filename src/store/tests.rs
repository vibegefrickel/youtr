//! Tests of the merge, the channel order and the store files.

use std::path::Path;

use jiff::SignedDuration;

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
        published: Timestamp::now() - SignedDuration::from_hours(24 * days_ago),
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
    store.set_page(&ChannelId::new("UC1"), page.clone(), None);
    store.set_page(&ChannelId::new("UC9"), page, None);
    assert!(store.channels_without_page().is_empty());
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

/// A store from the time before jiff loads without a change.
#[test]
fn a_store_from_before_jiff_loads() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths(dir.path());
    std::fs::create_dir_all(&paths.cache_dir).unwrap();
    std::fs::write(
        paths.feeds_file(),
        include_str!("fixtures/feeds-before-jiff.json"),
    )
    .unwrap();
    let store = Store::load(&paths).unwrap();
    let second: Timestamp = "2026-11-07T12:34:56Z".parse().unwrap();
    let published: Vec<Timestamp> = store.feeds[0]
        .videos
        .iter()
        .map(|video| video.published)
        .collect();
    assert_eq!(
        published,
        [
            second,
            second + SignedDuration::from_nanos(123_456_789),
            second,
            second + SignedDuration::from_millis(123),
        ]
    );
    let fetched: Timestamp = "2026-11-08T08:00:00Z".parse().unwrap();
    assert_eq!(
        store.feeds[0].fetched_at,
        Some(fetched + SignedDuration::from_millis(500))
    );
    store.save(&paths).unwrap();
    let written = std::fs::read_to_string(paths.feeds_file()).unwrap();
    assert!(written.contains(r#""published":"2026-11-07T12:34:56Z""#));
    assert!(written.contains(r#""published":"2026-11-07T12:34:56.123456789Z""#));
    // The old store wrote `.500Z`. jiff writes the shortest fraction and reads each form.
    assert!(written.contains(r#""fetched_at":"2026-11-08T08:00:00.5Z""#));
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
fn save_writes_the_watched_marks_when_the_feeds_file_fails() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths(dir.path());
    std::fs::create_dir_all(paths.feeds_file()).unwrap();
    let mut store = Store::default();
    store.merge(feed("UC1", 1));
    store.watched.insert(VideoId::new("aaaaaaaaaaa"));
    assert!(store.save(&paths).is_err());
    let written: BTreeSet<VideoId> = files::read_json(&paths.watched_file()).unwrap().unwrap();
    assert_eq!(written, store.watched);
}

#[test]
fn no_channels_keep_the_feeds_file() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths(dir.path());
    let mut store = Store::default();
    store.merge(feed("UC1", 1));
    store.save(&paths).unwrap();
    store.sync_channels(&[]);
    store.save(&paths).unwrap();
    assert_eq!(ids(&Store::load(&paths).unwrap().feeds[0]), ["UC1-video"]);
}

#[test]
fn merge_drops_the_marks_of_the_videos_past_the_cap() {
    let mut store = Store::default();
    let old = (1..=i64::try_from(MAX_VIDEOS).unwrap())
        .map(|day| video("UC1", &format!("old{day}"), day))
        .collect();
    store.merge(feed_of("UC1", old));
    store.watched.insert(VideoId::new("old1"));
    store
        .watched
        .insert(VideoId::new(format!("old{MAX_VIDEOS}")));
    store.merge(feed("UC1", 0));
    assert_eq!(store.watched, BTreeSet::from([VideoId::new("old1")]));
}

fn page(avatar_url: &str) -> ChannelPage {
    ChannelPage {
        avatar_url: avatar_url.to_owned(),
        about: ChannelAbout::default(),
    }
}

#[test]
fn a_removed_avatar_of_the_channel_list_falls_back_to_the_page() {
    let listed = Channel {
        avatar_url: Some("https://mine".to_owned()),
        ..channel("UC1")
    };
    let mut store = Store::default();
    store.sync_channels(std::slice::from_ref(&listed));
    store.set_page(&listed.id, page("https://page"), listed.avatar_url.clone());
    assert_eq!(
        store.feeds[0].channel.avatar_url.as_deref(),
        Some("https://mine")
    );
    store.merge(ChannelFeed::new(listed));
    assert_eq!(
        store.feeds[0].channel.avatar_url.as_deref(),
        Some("https://mine")
    );
    store.sync_channels(&[channel("UC1")]);
    assert_eq!(
        store.feeds[0].channel.avatar_url.as_deref(),
        Some("https://page")
    );
    store.merge(feed_of("UC1", Vec::new()));
    assert_eq!(
        store.feeds[0].channel.avatar_url.as_deref(),
        Some("https://page")
    );
}

#[test]
fn a_dead_page_avatar_loads_the_page_again() {
    let mut store = Store::default();
    store.sync_channels(&[channel("UC1")]);
    store.set_page(&ChannelId::new("UC1"), page("https://page"), None);
    assert!(store.channels_without_page().is_empty());
    assert!(store.forget_avatar("https://page"));
    assert_eq!(store.feeds[0].channel.avatar_url, None);
    assert_eq!(store.channels_without_page(), [ChannelId::new("UC1")]);
}

#[test]
fn an_old_feeds_entry_keeps_its_avatar_and_loads_no_page() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths(dir.path());
    let old = r#"[{"channel":{"id":"UC1","name":"UC1","avatar_url":"https://old"},"videos":[],"about":{}}]"#;
    std::fs::create_dir_all(paths.feeds_file().parent().unwrap()).unwrap();
    std::fs::write(paths.feeds_file(), old).unwrap();
    let mut store = Store::load(&paths).unwrap();
    store.sync_channels(&[channel("UC1")]);
    assert_eq!(
        store.feeds[0].channel.avatar_url.as_deref(),
        Some("https://old")
    );
    assert_eq!(
        store.feeds[0].page_avatar_url.as_deref(),
        Some("https://old")
    );
    assert!(store.channels_without_page().is_empty());
}

#[test]
fn forget_watched_drops_only_the_named_ids_from_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths(dir.path());
    let store = Store {
        watched: BTreeSet::from([VideoId::new("cut"), VideoId::new("kept")]),
        ..Store::default()
    };
    store.save(&paths).unwrap();
    Store::forget_watched(&paths, &[VideoId::new("cut"), VideoId::new("other")]).unwrap();
    let watched = Store::load(&paths).unwrap().watched;
    assert_eq!(watched, BTreeSet::from([VideoId::new("kept")]));
}

#[test]
fn a_list_without_a_duration_keeps_the_known_one() {
    let mut store = Store::default();
    let mut known = video("UC1", "a", 1);
    known.duration = Some(600);
    store.merge(feed_of("UC1", vec![known]));
    store.merge(feed_of("UC1", vec![video("UC1", "a", 1)]));
    assert_eq!(store.feeds[0].videos[0].duration, Some(600));
}

#[test]
fn a_full_list_without_a_stored_video_misses_videos() {
    let mut store = Store::default();
    store.merge(feed_of("UC1", vec![video("UC1", "old", 20)]));
    let new = |count: usize| {
        let videos = (0..count)
            .map(|day| video("UC1", &format!("new{day}"), i64::try_from(day).unwrap()))
            .collect();
        feed_of("UC1", videos)
    };
    assert!(store.misses_videos(&new(crate::feed::LIST_LENGTH)));
    assert!(
        !store.misses_videos(&new(crate::feed::LIST_LENGTH - 1)),
        "the list is not full"
    );
    assert!(
        !Store::default().misses_videos(&new(crate::feed::LIST_LENGTH)),
        "a new channel misses nothing"
    );
}

#[test]
fn a_channel_that_comes_back_keeps_its_stored_videos() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths(dir.path());
    let mut store = Store::default();
    let mut kept = feed_of("UC1", vec![video("UC1", "a", 1), video("UC1", "b", 2)]);
    kept.fetched_at = Some(Timestamp::now());
    let mut stale = feed_of("UC3", vec![video("UC3", "c", 1)]);
    stale.fetched_at = Some(Timestamp::now() - SignedDuration::from_hours(24 * 91));
    store.feeds = vec![kept, stale];
    store.sync_channels(&[channel("UC2")]);
    store.save(&paths).unwrap();
    let mut again = Store::load(&paths).unwrap();
    again.sync_channels(&[channel("UC1"), channel("UC2"), channel("UC3")]);
    assert_eq!(
        ids(&again.feeds[0]),
        ["a", "b"],
        "a parked channel comes back"
    );
    assert!(again.feeds[2].videos.is_empty(), "a stale parked feed went");
}
