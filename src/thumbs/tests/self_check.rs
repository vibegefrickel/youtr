//! The self check: the placements ask for the errors of the terminal, and a lost picture goes
//! out again.

use super::*;

/// Loads `key` from a cache file with the fixture picture.
async fn checked(dir: &Path, self_check: bool, key: &str) -> ThumbCache {
    let (mut cache, mut rx) = checked_cache(dir, 2, self_check);
    std::fs::write(dir.join(format!("{key}.jpg")), FIXTURE).unwrap();
    assert!(cache.picture(key, NEVER).is_none());
    assert!(matches!(next(&mut rx).await, Msg::ThumbReady { .. }));
    assert!(cache.picture(key, NEVER).is_some());
    cache
}

/// Places `key` and flushes the frame.
fn flush(cache: &mut ThumbCache, key: &str) -> String {
    flush_at(cache, key, 0)
}

/// Places `key` on the row `row` and flushes the frame. A new row moves the placement, so the
/// placement goes out again.
fn flush_at(cache: &mut ThumbCache, key: &str, row: u16) -> String {
    cache.place(key, Rect::new(0, row, 8, 3));
    let mut out = Vec::new();
    cache.flush(&mut out).unwrap();
    String::from_utf8(out).unwrap()
}

fn missing(id: u32) -> Answer {
    Answer {
        id,
        error: "ENOENT: image not found".into(),
    }
}

#[tokio::test]
async fn a_placement_asks_for_the_errors_with_the_self_check() {
    let dir = tempfile::tempdir().unwrap();
    let mut cache = checked(dir.path(), true, "a").await;
    assert!(cache.self_checks());
    // The transfer asks for the errors too, so the terminal reports a refused transfer.
    let out = flush(&mut cache, "a");
    assert!(out.contains("a=T,q=1,"), "{out:?}");
    let out = flush_at(&mut cache, "a", 4);
    assert!(out.contains("a=p,q=1,"), "{out:?}");
}

#[tokio::test]
async fn a_placement_stays_silent_without_the_self_check() {
    let dir = tempfile::tempdir().unwrap();
    let mut cache = checked(dir.path(), false, "a").await;
    assert!(!cache.self_checks());
    let out = flush(&mut cache, "a");
    assert!(out.contains("a=T,q=2,"), "{out:?}");
    let out = flush_at(&mut cache, "a", 4);
    assert!(out.contains("a=p,q=2,"), "{out:?}");
    assert!(!out.contains("q=1"), "{out:?}");
}

#[tokio::test]
async fn a_lost_picture_sends_its_pixels_with_the_next_flush() {
    let dir = tempfile::tempdir().unwrap();
    let mut cache = checked(dir.path(), true, "a").await;
    flush(&mut cache, "a");
    assert!(!cache.has_lost());
    cache.answer(&missing(1));
    assert!(cache.has_lost());
    let out = flush(&mut cache, "a");
    assert!(out.contains("a=T,") && out.contains("i=1,"), "{out:?}");
    assert!(!cache.has_lost(), "the flush ends the loss");
}

#[tokio::test]
async fn a_held_loss_gives_the_loop_a_wake_time() {
    let dir = tempfile::tempdir().unwrap();
    let mut cache = checked(dir.path(), true, "a").await;
    flush(&mut cache, "a");
    // The terminal answers `ENOENT` only to a placement without pixels, so a move comes first.
    for _ in 0..3 {
        flush_at(&mut cache, "a", 4);
        cache.answer(&missing(1));
        flush(&mut cache, "a");
    }
    assert_eq!(cache.next_held_release(), None, "three losses go out again");
    flush_at(&mut cache, "a", 4);
    cache.answer(&missing(1));
    assert!(!cache.has_lost(), "the loss limit holds the fourth loss");
    let release = cache.next_held_release().expect("a held loss");
    assert!(release > Instant::now());
}

#[tokio::test]
async fn other_answers_lose_no_picture() {
    let dir = tempfile::tempdir().unwrap();
    let mut cache = checked(dir.path(), true, "a").await;
    flush(&mut cache, "a");
    // The terminal holds no picture 9, and an error other than `ENOENT` says nothing of a loss.
    cache.answer(&missing(9));
    let refusal = Answer {
        error: "EINVAL: bad placement".into(),
        ..missing(1)
    };
    // The same refusal twice logs one warning.
    cache.answer(&refusal);
    cache.answer(&refusal);
    assert!(!cache.has_lost());
    let out = flush(&mut cache, "a");
    assert!(!out.contains("a=T"), "{out:?}");
}
