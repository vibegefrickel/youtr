//! Cache tests with the fixture picture and a local address that never answers.

use std::path::Path;

use super::*;
use crate::http::server::{Reply, Server};

const FIXTURE: &[u8] = include_bytes!("fixtures/thumbnail.jpg");
const NEVER: &str = "http://127.0.0.1:1/never";

#[expect(deprecated, reason = "the only constructor that needs no terminal")]
fn cache(dir: &Path, capacity: usize) -> (ThumbCache, mpsc::UnboundedReceiver<Msg>) {
    crate::install_tls_provider();
    let (tx, rx) = mpsc::unbounded_channel();
    let mut picker = Picker::from_fontsize((8, 16).into());
    picker.set_protocol_type(ProtocolType::Kitty);
    let capacity = NonZeroUsize::new(capacity).unwrap();
    (
        ThumbCache::with_capacity(picker, dir.to_path_buf(), tx, capacity),
        rx,
    )
}

async fn next(rx: &mut mpsc::UnboundedReceiver<Msg>) -> Msg {
    tokio::time::timeout(Duration::from_secs(20), rx.recv())
        .await
        .unwrap()
        .unwrap()
}

#[tokio::test]
async fn cached_file_wins_over_the_network() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("abc.jpg"), FIXTURE).unwrap();
    let (mut cache, mut rx) = cache(dir.path(), 4);
    assert!(cache.get("abc", NEVER).is_none());
    assert!(matches!(next(&mut rx).await, Msg::ThumbReady { key } if key == "abc"));
    assert!(cache.get("abc", NEVER).is_some());
}

#[tokio::test]
async fn watched_key_shares_the_file_and_has_its_own_decode() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("abc.jpg"), FIXTURE).unwrap();
    let (mut cache, mut rx) = cache(dir.path(), 4);
    assert!(cache.get("abc:watched", NEVER).is_none());
    assert!(matches!(next(&mut rx).await, Msg::ThumbReady { key } if key == "abc:watched"));
    assert!(cache.get("abc:watched", NEVER).is_some());
    assert!(cache.get("abc", NEVER).is_none());
    assert!(matches!(next(&mut rx).await, Msg::ThumbReady { key } if key == "abc"));
    assert!(cache.get("abc", NEVER).is_some());
}

#[tokio::test]
async fn box_keys_share_the_file_and_take_the_size_and_the_corners_of_their_box() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("abc.jpg"), FIXTURE).unwrap();
    let (mut cache, mut rx) = cache(dir.path(), 4);
    assert!(cache.get("abc", NEVER).is_none());
    assert!(matches!(next(&mut rx).await, Msg::ThumbReady { key } if key == "abc"));
    assert!(cache.get("abc", NEVER).is_some());
    let alpha = |cache: &ThumbCache, key: &str, x: u32, y: u32| {
        let image = &cache.ready.peek(key).unwrap().image;
        image.to_rgba8().get_pixel(x, y).0[3]
    };
    assert_eq!(
        alpha(&cache, "abc", 0, 0),
        255,
        "a grid thumbnail keeps hard corners"
    );
    // A square box of 4 x 2 cells of 8 x 16 pixels, and the same box with a cell of 9 x 20.
    for cell_box in [(32, 32), (36, 40)] {
        let key = boxed_key("abc", cell_box);
        assert!(cache.get(&key, NEVER).is_none());
        assert!(matches!(next(&mut rx).await, Msg::ThumbReady { key: ready } if ready == key));
        assert_eq!(cache.get(&key, NEVER), Some(cell_box), "{key}");
        assert!(!dir.path().join(format!("{key}.jpg")).exists());
        let (right, bottom) = (cell_box.0 - 1, cell_box.1 - 1);
        assert_eq!(alpha(&cache, &key, 0, 0), 0, "a rounded corner of {key}");
        assert_eq!(
            alpha(&cache, &key, right, bottom),
            0,
            "a rounded corner of {key}"
        );
        assert_eq!(alpha(&cache, &key, 16, 16), 255, "the middle of {key}");
    }
}

#[tokio::test]
async fn a_dimmed_box_comes_from_the_bright_box_without_a_load() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("abc.jpg"), FIXTURE).unwrap();
    let (mut cache, mut rx) = cache(dir.path(), 4);
    let bright = boxed_key("abc", (32, 32));
    assert!(cache.get(&bright, NEVER).is_none());
    assert!(matches!(next(&mut rx).await, Msg::ThumbReady { key } if key == bright));
    let dark = boxed_key(&dimmed_key("abc"), (32, 32));
    assert_eq!(
        cache.get(&dark, NEVER),
        cache.get(&bright, NEVER),
        "the same size"
    );
    assert!(cache.in_flight.is_empty(), "no second decode");
    let alpha = |key: &str| {
        let image = &cache.ready.peek(key).unwrap().image;
        image.to_rgba8().get_pixel(5, 5).0[3]
    };
    assert_eq!((alpha(&bright), alpha(&dark)), (255, 128));
}

#[test]
fn a_dimmed_picture_halves_the_alpha_and_keeps_the_color() {
    let mut source = image::RgbaImage::from_pixel(3, 1, image::Rgba([200, 100, 50, 255]));
    source.put_pixel(0, 0, image::Rgba([9, 9, 9, 0]));
    source.put_pixel(1, 0, image::Rgba([9, 9, 9, 101]));
    let out = load::dimmed(&DynamicImage::ImageRgba8(source)).to_rgba8();
    assert_eq!(out.get_pixel(0, 0).0[3], 0, "transparent stays transparent");
    assert_eq!(out.get_pixel(1, 0).0[3], 51, "rounded");
    assert_eq!(out.get_pixel(2, 0).0, [200, 100, 50, 128]);
    assert_eq!(
        load::undimmed_key(&boxed_key(&dimmed_key("abc"), (8, 6))),
        Some(boxed_key("abc", (8, 6)))
    );
    assert_eq!(load::undimmed_key("abc"), None);
}

#[tokio::test]
async fn broken_cached_file_fails_and_is_deleted() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("bad.jpg"), "nope").unwrap();
    let (mut cache, mut rx) = cache(dir.path(), 4);
    assert!(cache.get("bad", NEVER).is_none());
    assert!(matches!(next(&mut rx).await, Msg::ThumbFailed { key, .. } if key == "bad"));
    assert!(!dir.path().join("bad.jpg").exists());
    assert!(cache.get("bad", NEVER).is_none());
    assert!(!cache.in_flight.contains("bad"));
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
    assert!(rx.try_recv().is_err());
}

#[tokio::test]
async fn failed_download_leaves_no_file() {
    let dir = tempfile::tempdir().unwrap();
    let (mut cache, mut rx) = cache(dir.path(), 4);
    assert!(cache.get("x", "http://127.0.0.1:1/x.jpg").is_none());
    assert!(matches!(next(&mut rx).await, Msg::ThumbFailed { key, .. } if key == "x"));
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    assert!(cache.get("x", "http://127.0.0.1:1/x.jpg").is_none());
    assert!(cache.in_flight.is_empty(), "a recent failure waits");
    // After `RETRY_AFTER`, the picture loads again.
    let long_ago = Instant::now().checked_sub(RETRY_AFTER).unwrap();
    cache.failed.insert("x".to_owned(), long_ago);
    assert!(cache.get("x", "http://127.0.0.1:1/x.jpg").is_none());
    assert!(cache.in_flight.contains("x"));
}

#[tokio::test]
async fn a_download_is_cached_decoded_and_reported() {
    let dir = tempfile::tempdir().unwrap();
    let server = Server::start(vec![("/vi/abc.jpg", Reply::ok(FIXTURE))]).await;
    let (mut cache, mut rx) = cache(dir.path(), 4);
    assert!(
        cache
            .get("abc", &format!("{}/vi/abc.jpg", server.base()))
            .is_none()
    );
    assert!(matches!(next(&mut rx).await, Msg::ThumbReady { key } if key == "abc"));
    assert_eq!(std::fs::read(dir.path().join("abc.jpg")).unwrap(), FIXTURE);
    assert!(!dir.path().join("abc.tmp").exists());
    assert!(cache.get("abc", NEVER).is_some());
}

#[tokio::test]
async fn the_watched_download_writes_the_plain_file() {
    let dir = tempfile::tempdir().unwrap();
    let server = Server::start(vec![("/vi/abc.jpg", Reply::ok(FIXTURE))]).await;
    let (mut cache, mut rx) = cache(dir.path(), 4);
    cache.get("abc:watched", &format!("{}/vi/abc.jpg", server.base()));
    assert!(matches!(next(&mut rx).await, Msg::ThumbReady { key } if key == "abc:watched"));
    assert!(dir.path().join("abc.jpg").exists());
}

#[tokio::test]
async fn a_download_with_status_404_fails_and_leaves_no_file() {
    let dir = tempfile::tempdir().unwrap();
    let server = Server::start(Vec::new()).await;
    let (mut cache, mut rx) = cache(dir.path(), 4);
    cache.get("x", &format!("{}/x.jpg", server.base()));
    let Msg::ThumbFailed { error, .. } = next(&mut rx).await else {
        panic!("expected a failure");
    };
    assert!(error.contains("404"), "{error}");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[tokio::test]
async fn a_download_that_is_no_picture_fails_and_the_file_goes_away() {
    let dir = tempfile::tempdir().unwrap();
    let server = Server::start(vec![("/x.jpg", Reply::ok("<html>"))]).await;
    let (mut cache, mut rx) = cache(dir.path(), 4);
    cache.get("x", &format!("{}/x.jpg", server.base()));
    assert!(matches!(next(&mut rx).await, Msg::ThumbFailed { key, .. } if key == "x"));
    assert!(!dir.path().join("x.jpg").exists());
}

#[tokio::test]
async fn a_download_that_ends_early_fails() {
    let dir = tempfile::tempdir().unwrap();
    let server = Server::start(vec![("/x.jpg", Reply::ok(FIXTURE).cut_after(50))]).await;
    let (mut cache, mut rx) = cache(dir.path(), 4);
    cache.get("x", &format!("{}/x.jpg", server.base()));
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
    cache.get("x", NEVER);
    let Msg::ThumbFailed { error, .. } = next(&mut rx).await else {
        panic!("expected a failure");
    };
    assert!(error.contains("no HTTP client"), "{error}");
}

#[tokio::test]
async fn the_oldest_key_leaves_a_full_lru() {
    let dir = tempfile::tempdir().unwrap();
    let (mut cache, mut rx) = cache(dir.path(), 2);
    for key in ["a", "b", "c"] {
        std::fs::write(dir.path().join(format!("{key}.jpg")), FIXTURE).unwrap();
        assert!(cache.get(key, NEVER).is_none());
        assert!(matches!(next(&mut rx).await, Msg::ThumbReady { .. }));
        // Drain the result into the LRU before the next key.
        assert!(cache.get(key, NEVER).is_some());
    }
    assert!(cache.get("a", NEVER).is_none());
    assert!(cache.in_flight.contains("a"));
    assert!(cache.get("c", NEVER).is_some());
}

#[tokio::test]
async fn placed_pictures_go_out_and_an_evicted_one_gets_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let (mut cache, mut rx) = cache(dir.path(), 2);
    let flush = |cache: &mut ThumbCache| {
        let mut out = Vec::new();
        cache.flush(&mut out).unwrap();
        String::from_utf8(out).unwrap()
    };
    for (index, key) in ["a", "b", "c"].into_iter().enumerate() {
        std::fs::write(dir.path().join(format!("{key}.jpg")), FIXTURE).unwrap();
        assert!(cache.get(key, NEVER).is_none());
        assert!(matches!(next(&mut rx).await, Msg::ThumbReady { .. }));
        assert_eq!(cache.get(key, NEVER), Some((320, 180)));
        cache.place_picture(key, Rect::new(0, 0, 8, 3));
        let out = flush(&mut cache);
        let id = index + 1;
        assert!(
            out.contains(&format!("a=t,f=24,t=d,s=320,v=180,i={id},")),
            "{key}"
        );
        assert!(out.contains(&format!("a=p,i={id},p=1,c=8,r=3")), "{key}");
        // `c` pushes `a` out of the LRU of 2, so its flush deletes `a` in the terminal.
        let deleted = out.contains("\x1b_Ga=d,d=I,i=1,q=2\x1b\\");
        assert_eq!(deleted, key == "c", "{key}: {out:?}");
    }
    let mut out = Vec::new();
    cache.delete_all(&mut out).unwrap();
    assert_eq!(String::from_utf8(out).unwrap().matches("d=I").count(), 2);
}

#[tokio::test]
async fn a_hidden_frame_places_no_picture_and_the_next_frame_does() {
    let dir = tempfile::tempdir().unwrap();
    let (mut cache, mut rx) = cache(dir.path(), 2);
    std::fs::write(dir.path().join("a.jpg"), FIXTURE).unwrap();
    assert!(cache.get("a", NEVER).is_none());
    assert!(matches!(next(&mut rx).await, Msg::ThumbReady { .. }));
    assert!(cache.get("a", NEVER).is_some());
    let flush = |cache: &mut ThumbCache, hidden: bool| {
        if hidden {
            cache.hide_pictures();
        }
        cache.place_picture("a", Rect::new(0, 0, 8, 3));
        let mut out = Vec::new();
        cache.flush(&mut out).unwrap();
        String::from_utf8(out).unwrap()
    };
    assert_eq!(flush(&mut cache, true), "", "the overlay hides the picture");
    assert!(flush(&mut cache, false).contains("a=p,i=1,p=1,c=8,r=3"));
}

#[tokio::test]
async fn after_a_focus_change_the_frame_comes_back_and_a_kept_picture_still_goes() {
    let dir = tempfile::tempdir().unwrap();
    let (mut cache, mut rx) = cache(dir.path(), 2);
    for key in ["a", "b"] {
        std::fs::write(dir.path().join(format!("{key}.jpg")), FIXTURE).unwrap();
        assert!(cache.get(key, NEVER).is_none());
        assert!(matches!(next(&mut rx).await, Msg::ThumbReady { .. }));
        assert!(cache.get(key, NEVER).is_some());
    }
    let flush = |cache: &mut ThumbCache, keys: &[&str]| {
        for key in keys {
            cache.place_picture(key, Rect::new(0, 0, 8, 3));
        }
        let mut out = Vec::new();
        cache.flush(&mut out).unwrap();
        String::from_utf8(out).unwrap()
    };
    flush(&mut cache, &["a", "b"]);
    cache.cleared();
    // The frame after the focus change sends `a` again and deletes nothing yet.
    let out = flush(&mut cache, &["a"]);
    assert!(out.contains("a=t,f=24,t=d,s=320,v=180,i=1,"), "{out:?}");
    assert!(out.contains("a=p,i=1,p=1,c=8,r=3"), "{out:?}");
    assert!(!out.contains("d=I"), "{out:?}");
    // The terminal can still keep `b`, so the quit deletes it too.
    let mut out = Vec::new();
    cache.delete_all(&mut out).unwrap();
    let out = String::from_utf8(out).unwrap();
    for id in [1, 2] {
        assert!(
            out.contains(&format!("\x1b_Ga=d,d=I,i={id},q=2\x1b\\")),
            "{out:?}"
        );
    }
}

#[tokio::test]
async fn a_terminal_without_kitty_gets_no_pictures() {
    let dir = tempfile::tempdir().unwrap();
    let (mut cache, _rx) = cache(dir.path(), 2);
    cache.picker.set_protocol_type(ProtocolType::Halfblocks);
    std::fs::write(dir.path().join("a.jpg"), FIXTURE).unwrap();
    assert_eq!(cache.get("a", NEVER), None);
    assert!(cache.in_flight.is_empty(), "no load starts");
}

#[tokio::test]
#[ignore = "calls ytimg.com, run with `just test-online`"]
async fn downloads_a_real_thumbnail() {
    let dir = tempfile::tempdir().unwrap();
    let (mut cache, mut rx) = cache(dir.path(), 4);
    let url = "https://i.ytimg.com/vi/dQw4w9WgXcQ/mqdefault.jpg";
    assert!(cache.get("rick", url).is_none());
    assert!(matches!(next(&mut rx).await, Msg::ThumbReady { .. }));
    assert!(cache.get("rick", url).is_some());
    assert!(dir.path().join("rick.jpg").exists());
}
