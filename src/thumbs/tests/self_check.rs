//! The self check: the placements ask for the errors of the terminal, and a lost picture goes
//! out again.

use super::*;

/// Loads `key` from a cache file with the fixture picture.
async fn checked(dir: &Path, self_check: bool, key: &str) -> ThumbCache {
    let (mut cache, mut rx) = checked_cache(dir, 2, self_check);
    std::fs::write(dir.join(format!("{key}.jpg")), FIXTURE).unwrap();
    assert!(cache.get(key, NEVER).is_none());
    assert!(matches!(next(&mut rx).await, Msg::ThumbReady { .. }));
    assert!(cache.get(key, NEVER).is_some());
    cache
}

/// Places `key` and flushes the frame.
fn flush(cache: &mut ThumbCache, key: &str) -> String {
    flush_at(cache, key, 0)
}

/// Places `key` on the row `row` and flushes the frame. A new row moves the placement, so the
/// placement goes out again. Only a placement asks for the errors, a transfer stays silent.
fn flush_at(cache: &mut ThumbCache, key: &str, row: u16) -> String {
    cache.place_picture(key, Rect::new(0, row, 8, 3));
    let mut out = Vec::new();
    cache.flush(&mut out).unwrap();
    String::from_utf8(out).unwrap()
}

fn missing(id: u32) -> Answer {
    Answer {
        id,
        placement: Some(1),
        error: "ENOENT: image not found".into(),
    }
}

#[tokio::test]
async fn a_placement_asks_for_the_errors_with_the_self_check() {
    let dir = tempfile::tempdir().unwrap();
    let mut cache = checked(dir.path(), true, "a").await;
    assert!(cache.self_checks());
    // The transfer stays silent, else the terminal answers each one with an `OK`.
    let out = flush(&mut cache, "a");
    assert!(out.contains("a=T,q=2,"), "{out:?}");
    let out = flush_at(&mut cache, "a", 4);
    assert!(out.contains("a=p,q=1,"), "{out:?}");
}

#[tokio::test]
async fn a_placement_stays_silent_without_the_self_check() {
    let dir = tempfile::tempdir().unwrap();
    let mut cache = checked(dir.path(), false, "a").await;
    assert!(!cache.self_checks());
    flush(&mut cache, "a");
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
async fn other_answers_lose_no_picture() {
    let dir = tempfile::tempdir().unwrap();
    let mut cache = checked(dir.path(), true, "a").await;
    flush(&mut cache, "a");
    // The terminal holds no picture 9, and an error other than `ENOENT` says nothing of a loss.
    cache.answer(&missing(9));
    cache.answer(&Answer {
        error: "EINVAL: bad placement".into(),
        ..missing(1)
    });
    assert!(!cache.has_lost());
    let out = flush(&mut cache, "a");
    assert!(!out.contains("a=T"), "{out:?}");
}

#[tokio::test]
async fn the_same_refusal_warns_once_per_picture() {
    let dir = tempfile::tempdir().unwrap();
    let (mut cache, _rx) = checked_cache(dir.path(), 2, true);
    let refusal = |id, error: &str| Answer {
        error: error.into(),
        ..missing(id)
    };
    assert!(cache.is_new_refusal(&refusal(1, "EINVAL: bad placement")));
    assert!(!cache.is_new_refusal(&refusal(1, "EINVAL: bad placement")));
    assert!(cache.is_new_refusal(&refusal(2, "EINVAL: bad placement")));
    assert!(cache.is_new_refusal(&refusal(1, "EBADF: other")));
}
