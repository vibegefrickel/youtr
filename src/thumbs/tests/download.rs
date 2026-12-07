//! The cache file, the download and its failures.

use super::*;

#[tokio::test]
async fn cached_file_wins_over_the_network() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("abc.jpg"), FIXTURE).unwrap();
    let (mut cache, mut rx) = cache(dir.path(), 4);
    assert!(cache.picture("abc", NEVER).is_none());
    assert!(matches!(next(&mut rx).await, Msg::ThumbReady { key } if key == "abc"));
    assert!(cache.picture("abc", NEVER).is_some());
}

#[tokio::test]
async fn broken_cached_file_fails_and_is_deleted() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("bad.jpg"), "nope").unwrap();
    let (mut cache, mut rx) = cache(dir.path(), 4);
    assert!(cache.picture("bad", NEVER).is_none());
    assert!(matches!(next(&mut rx).await, Msg::ThumbFailed { key, .. } if key == "bad"));
    assert!(!dir.path().join("bad.jpg").exists());
    assert!(cache.picture("bad", NEVER).is_none());
    assert!(!loads(&cache, "bad"));
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
    rx.try_recv().unwrap_err();
}

#[tokio::test]
async fn failed_download_leaves_no_file() {
    let dir = tempfile::tempdir().unwrap();
    let (mut cache, mut rx) = cache(dir.path(), 4);
    assert!(cache.picture("x", "http://127.0.0.1:1/x.jpg").is_none());
    assert!(matches!(next(&mut rx).await, Msg::ThumbFailed { key, .. } if key == "x"));
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    assert!(cache.picture("x", "http://127.0.0.1:1/x.jpg").is_none());
    assert!(!loads(&cache, "x"), "a recent failure waits");
    // After the retry time, the picture loads again.
    let pictures = cache.pictures;
    cache.pictures = pictures.with_retry_after(Duration::ZERO);
    assert!(cache.picture("x", "http://127.0.0.1:1/x.jpg").is_none());
    assert!(loads(&cache, "x"));
}

#[tokio::test]
async fn a_download_is_cached_decoded_and_reported() {
    let dir = tempfile::tempdir().unwrap();
    let server = Server::start(vec![("/vi/abc.jpg", Reply::ok(FIXTURE))]).await;
    let (mut cache, mut rx) = cache(dir.path(), 4);
    assert!(
        cache
            .picture("abc", &format!("{}/vi/abc.jpg", server.base()))
            .is_none()
    );
    assert!(matches!(next(&mut rx).await, Msg::ThumbReady { key } if key == "abc"));
    assert_eq!(std::fs::read(dir.path().join("abc.jpg")).unwrap(), FIXTURE);
    assert!(!dir.path().join("abc.tmp").exists());
    assert!(cache.picture("abc", NEVER).is_some());
}

#[tokio::test]
async fn the_watched_download_writes_the_plain_file() {
    let dir = tempfile::tempdir().unwrap();
    let server = Server::start(vec![("/vi/abc.jpg", Reply::ok(FIXTURE))]).await;
    let (mut cache, mut rx) = cache(dir.path(), 4);
    cache.picture("abc:watched", &format!("{}/vi/abc.jpg", server.base()));
    assert!(matches!(next(&mut rx).await, Msg::ThumbReady { key } if key == "abc:watched"));
    assert!(dir.path().join("abc.jpg").exists());
}

#[tokio::test]
async fn a_download_with_status_404_fails_and_leaves_no_file() {
    let dir = tempfile::tempdir().unwrap();
    let server = Server::start(Vec::new()).await;
    let (mut cache, mut rx) = cache(dir.path(), 4);
    let url = format!("{}/x.jpg", server.base());
    cache.picture("x", &url);
    let Msg::ThumbFailed {
        error, dead_url, ..
    } = next(&mut rx).await
    else {
        panic!("expected a failure");
    };
    assert!(error.contains("404"), "{error}");
    assert_eq!(dead_url, Some(url));
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[tokio::test]
async fn a_download_that_is_no_picture_fails_and_the_file_goes_away() {
    let dir = tempfile::tempdir().unwrap();
    let server = Server::start(vec![("/x.jpg", Reply::ok("<html>"))]).await;
    let (mut cache, mut rx) = cache(dir.path(), 4);
    cache.picture("x", &format!("{}/x.jpg", server.base()));
    assert!(matches!(
        next(&mut rx).await,
        Msg::ThumbFailed { key, dead_url: None, .. } if key == "x"
    ));
    assert!(!dir.path().join("x.jpg").exists());
}

#[tokio::test]
async fn a_download_that_ends_early_fails() {
    let dir = tempfile::tempdir().unwrap();
    let server = Server::start(vec![("/x.jpg", Reply::ok(FIXTURE).cut_after(50))]).await;
    let (mut cache, mut rx) = cache(dir.path(), 4);
    cache.picture("x", &format!("{}/x.jpg", server.base()));
    let Msg::ThumbFailed { error, .. } = next(&mut rx).await else {
        panic!("expected a failure");
    };
    assert!(error.contains("read the picture"), "{error}");
}

#[tokio::test]
async fn a_cache_without_a_client_fails_the_download() {
    let dir = tempfile::tempdir().unwrap();
    let (mut cache, mut rx) = cache(dir.path(), 4);
    cache.client = None;
    cache.picture("x", NEVER);
    let Msg::ThumbFailed { error, .. } = next(&mut rx).await else {
        panic!("expected a failure");
    };
    assert!(error.contains("no HTTP client"), "{error}");
}

#[tokio::test]
#[ignore = "calls ytimg.com, run with `just test-online`"]
async fn downloads_a_real_thumbnail() {
    let dir = tempfile::tempdir().unwrap();
    let (mut cache, mut rx) = cache(dir.path(), 4);
    let url = "https://i.ytimg.com/vi/dQw4w9WgXcQ/mqdefault.jpg";
    assert!(cache.picture("rick", url).is_none());
    assert!(matches!(next(&mut rx).await, Msg::ThumbReady { .. }));
    assert!(cache.picture("rick", url).is_some());
    assert!(dir.path().join("rick.jpg").exists());
}

#[tokio::test]
async fn the_copies_of_one_picture_download_its_file_once() {
    let dir = tempfile::tempdir().unwrap();
    let server = Server::start(vec![("/a.jpg", Reply::ok(FIXTURE))]).await;
    let url = format!("{}/a.jpg", server.base());
    let (mut cache, mut rx) = cache(dir.path(), 8);
    let bright = boxed_key("a", (32, 32));
    let dimmed = boxed_key(&dimmed_key("a"), (32, 32));
    let header = boxed_key("a", (64, 64));
    for key in [&bright, &dimmed, &header] {
        assert!(cache.picture(key, &url).is_none());
    }
    assert_eq!(
        cache.pictures.in_flight().count(),
        1,
        "the other copies wait"
    );
    assert!(matches!(next(&mut rx).await, Msg::ThumbReady { key } if key == bright));
    assert!(
        cache.picture(&dimmed, &url).is_some(),
        "dimmed from the bright copy"
    );
    assert!(cache.picture(&header, &url).is_none());
    assert!(matches!(next(&mut rx).await, Msg::ThumbReady { key } if key == header));
    assert!(cache.picture(&header, &url).is_some());
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn the_start_deletes_the_thumbnail_files_older_than_90_days() {
    let dir = tempfile::tempdir().unwrap();
    let (old, fresh) = (dir.path().join("old.jpg"), dir.path().join("fresh.jpg"));
    std::fs::write(&old, b"old").unwrap();
    std::fs::write(&fresh, b"fresh").unwrap();
    let now = SystemTime::now();
    let days = |count: u64| Duration::from_hours(count * 24);
    let file = std::fs::File::options().write(true).open(&old).unwrap();
    file.set_modified(now - days(91)).unwrap();
    load::delete_stale(dir.path(), now);
    assert!(!old.exists());
    assert!(fresh.exists());
    load::delete_stale(&dir.path().join("missing"), now);
}
