//! Tests of the download queue and of `Downloads`.

use super::*;
use crate::{
    store::Store,
    tui::app::tests::{feed, grid},
};

#[test]
fn a_video_in_two_feeds_enters_the_queue_once() {
    let mut store = Store::default();
    store.merge(feed("UC1", "One", 1, 1));
    let mut two = feed("UC2", "Two", 1, 1);
    two.videos[0].id = VideoId::new("UC1-0");
    store.merge(two);
    let mut app = App::new(store, 2);
    app.rebuild_queue(7, Timestamp::now());
    assert_eq!(app.downloads.queue, [VideoId::new("UC1-0")]);
}

#[test]
fn the_queue_takes_only_new_unwatched_videos_without_a_file() {
    let mut store = Store::default();
    store.merge(feed("UC1", "One", 3, 1));
    store.merge(feed("UC2", "Two", 1, 20));
    store.watched.insert(VideoId::new("UC1-0"));
    let mut app = App::new(store, 2);
    app.downloads.files.insert(VideoId::new("UC1-1"));
    app.rebuild_queue(7, Timestamp::now());
    assert_eq!(app.downloads.queue, [VideoId::new("UC1-2")]);
    app.rebuild_queue(0, Timestamp::now());
    assert!(app.downloads.queue.is_empty());
    app.downloads.failed.insert(VideoId::new("UC1-2"));
    app.rebuild_queue(7, Timestamp::now());
    assert!(
        app.downloads.queue.is_empty(),
        "a failed id waits for the next start"
    );
}

#[test]
fn a_huge_day_count_takes_every_video_without_a_panic() {
    let mut store = Store::default();
    store.merge(feed("UC1", "One", 3, 1));
    store.merge(feed("UC2", "Two", 1, 20));
    store.watched.insert(VideoId::new("UC1-0"));
    let mut app = App::new(store, 2);
    app.downloads.files.insert(VideoId::new("UC1-1"));
    app.rebuild_queue(u32::MAX, Timestamp::now());
    assert_eq!(
        app.downloads.queue,
        [VideoId::new("UC1-2"), VideoId::new("UC2-0")]
    );
}

#[test]
fn the_rebuild_keeps_the_video_of_enter_in_front() {
    let mut store = Store::default();
    store.merge(feed("UC1", "One", 2, 1));
    store.merge(feed("UC2", "Two", 1, 20));
    store.watched.insert(VideoId::new("UC1-0"));
    let mut app = App::new(store, 2);
    app.downloads.running = vec![Running {
        video: VideoId::new("UC1-1"),
        percent: None,
    }];
    app.downloads.request(VideoId::new("UC2-0"));
    app.downloads.request(VideoId::new("UC1-0"));
    let before = app.downloads.queue.clone();
    app.rebuild_queue(7, Timestamp::now());
    assert_eq!(
        app.downloads.queue,
        [VideoId::new("UC1-0"), VideoId::new("UC2-0")],
        "watched, but asked for, and the earlier Enter stays as a d"
    );
    assert_eq!(app.downloads.queue, before, "the rebuild changes nothing");
    app.downloads.cancel(&VideoId::new("UC1-0"));
    app.downloads.request(VideoId::new("UC2-0"));
    app.rebuild_queue(0, Timestamp::now());
    assert_eq!(
        app.downloads.queue,
        [VideoId::new("UC2-0")],
        "too old, but asked for"
    );
    app.downloads.files.insert(VideoId::new("UC2-0"));
    app.rebuild_queue(7, Timestamp::now());
    assert!(app.downloads.queue.is_empty(), "the file exists");
}

#[test]
fn enter_puts_the_video_in_front_and_one_download_runs() {
    let mut app = grid(1);
    app.downloads
        .queue
        .extend([VideoId::new("a"), VideoId::new("b")]);
    assert_eq!(app.downloads.next(1), Some(VideoId::new("a")));
    assert_eq!(app.downloads.next(1), None);
    app.downloads.request(VideoId::new("c"));
    assert_eq!(app.downloads.queue, [VideoId::new("c"), VideoId::new("b")]);
    assert_eq!(app.downloads.marker(&VideoId::new("a")), Some("↓"));
    assert_eq!(app.downloads.marker(&VideoId::new("b")), Some("…"));
    assert_eq!(app.status.left(2), "");
    app.status.progress = Some("Downloading".to_owned());
    assert_eq!(app.status.left(2), "Downloading · 2 queued");
    "2 columns".clone_into(&mut app.status.text);
    assert_eq!(app.status.left(0), "2 columns · Downloading");
}

#[test]
fn parallel_downloads_run_up_to_the_limit_and_never_more_than_eight() {
    let mut downloads = Downloads::default();
    downloads
        .queue
        .extend((0..12).map(|index| VideoId::new(format!("v{index}"))));
    while downloads.next(3).is_some() {}
    assert_eq!(downloads.running.len(), 3);
    while downloads.next(50).is_some() {}
    assert_eq!(downloads.running.len(), MAX_PARALLEL_DOWNLOADS);
    assert!(downloads.end(&VideoId::new("v0")));
    assert!(!downloads.end(&VideoId::new("v0")));
    assert_eq!(downloads.next(50), Some(VideoId::new("v8")));
}

#[test]
fn progress_goes_to_its_own_download() {
    let mut downloads = Downloads::default();
    downloads
        .queue
        .extend([VideoId::new("a"), VideoId::new("b")]);
    while downloads.next(2).is_some() {}
    downloads.progress(&VideoId::new("b"), 42.0);
    downloads.progress(&VideoId::new("x"), 10.0);
    let percents: Vec<_> = downloads
        .running
        .iter()
        .map(|running| running.percent)
        .collect();
    assert_eq!(percents, [None, Some(42.0)]);
}

#[test]
fn a_cancelled_video_stays_out_of_the_queue_until_enter() {
    let mut store = Store::default();
    store.merge(feed("UC1", "One", 2, 1));
    let mut app = App::new(store, 2);
    app.rebuild_queue(7, Timestamp::now());
    assert_eq!(app.downloads.next(1), Some(VideoId::new("UC1-0")));
    assert_eq!(app.downloads.entries().len(), 2);
    assert!(app.downloads.cancel(&VideoId::new("UC1-0")), "it ran");
    assert!(!app.downloads.cancel(&VideoId::new("UC1-1")), "it waited");
    assert!(app.downloads.entries().is_empty());
    app.rebuild_queue(7, Timestamp::now());
    assert!(app.downloads.queue.is_empty(), "both stay out");
    app.downloads.request(VideoId::new("UC1-1"));
    assert_eq!(app.downloads.queue, [VideoId::new("UC1-1")]);
    assert!(!app.downloads.cancel(&VideoId::new("UC1-1")));
    assert_eq!(
        app.downloads.play_after, None,
        "a cancel drops the play after the download"
    );
}

#[test]
fn d_queues_behind_enter_and_earlier_d_and_survives_a_rebuild() {
    let mut store = Store::default();
    store.merge(feed("UC1", "One", 2, 1));
    store.merge(feed("UC2", "Two", 2, 30));
    let mut app = App::new(store, 2);
    app.rebuild_queue(7, Timestamp::now());
    assert_eq!(
        app.downloads.queue,
        [VideoId::new("UC1-0"), VideoId::new("UC1-1")]
    );
    app.downloads.request(VideoId::new("UC2-1"));
    assert!(app.downloads.want(VideoId::new("UC2-0")));
    assert!(app.downloads.want(VideoId::new("UC1-1")));
    let expected = ["UC2-1", "UC2-0", "UC1-1", "UC1-0"].map(VideoId::new);
    assert_eq!(app.downloads.queue, expected);
    app.rebuild_queue(7, Timestamp::now());
    assert_eq!(app.downloads.queue, expected, "the rebuild keeps the order");
    app.downloads.files.insert(VideoId::new("UC2-0"));
    assert!(
        !app.downloads.want(VideoId::new("UC2-0")),
        "the file exists"
    );
    app.rebuild_queue(7, Timestamp::now());
    assert_eq!(
        app.downloads.queue,
        ["UC2-1", "UC1-1", "UC1-0"].map(VideoId::new)
    );
}

#[test]
fn the_rebuild_puts_enter_then_d_then_the_automatic_videos() {
    let ids = |names: &[&str]| names.iter().map(|name| VideoId::new(*name)).collect();
    let mut downloads = Downloads::default();
    downloads.files.insert(VideoId::new("file"));
    downloads.failed.insert(VideoId::new("failed"));
    downloads.cancelled.insert(VideoId::new("cancelled"));
    assert!(downloads.want(VideoId::new("d1")));
    assert!(downloads.want(VideoId::new("premiere")));
    assert!(downloads.want(VideoId::new("d2")));
    downloads.request(VideoId::new("enter"));
    let not_out_yet = HashSet::from([VideoId::new("premiere")]);
    let automatic = ids(&["new", "file", "failed", "cancelled", "d1", "old"]);
    downloads.rebuild(automatic, &not_out_yet);
    let expected: Vec<VideoId> = ids(&["enter", "d1", "d2", "new", "old"]);
    assert_eq!(downloads.queue, expected);
}

#[test]
fn next_skips_a_video_whose_erase_runs_and_forget_drops_it() {
    let mut downloads = Downloads::default();
    downloads
        .queue
        .extend([VideoId::new("a"), VideoId::new("b")]);
    downloads.erasing.insert(VideoId::new("a"));
    assert_eq!(downloads.next(4), Some(VideoId::new("b")));
    assert_eq!(downloads.next(4), None, "a waits for its erase");
    downloads.erasing.clear();
    assert!(downloads.want(VideoId::new("c")));
    downloads.forget(&[VideoId::new("c")]);
    assert!(downloads.wanted.is_empty());
    assert_eq!(downloads.queue, [VideoId::new("a")]);
}

#[test]
fn an_ended_run_or_a_watched_video_leaves_the_videos_of_d() {
    let mut downloads = Downloads::default();
    let (done, marked) = (VideoId::new("a"), VideoId::new("b"));
    assert!(downloads.want(done.clone()));
    assert!(downloads.want(marked.clone()));
    downloads.play_after = Some(marked.clone());
    assert_eq!(downloads.next(4), Some(done.clone()));
    assert!(downloads.end(&done));
    downloads.forget(std::slice::from_ref(&marked));
    // A `w` erases the file of `a`, but the next round does not queue it again.
    downloads.rebuild(Vec::new(), &HashSet::new());
    assert!(downloads.queue.is_empty());
    assert!(downloads.wanted.is_empty());
    assert_eq!(downloads.play_after, None);
}
