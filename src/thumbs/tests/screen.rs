//! The LRU and the pictures that go out to the terminal.

use image::DynamicImage;

use super::*;

/// The transmit with the first placement of the picture `id` on 8 x 3 cells.
fn sent(id: u32) -> String {
    format!("a=T,q=2,C=1,f=24,s=320,v=180,i={id},p=1,c=8,r=3,")
}

/// A placement of the stored picture `id` on 8 x 3 cells.
fn placed(id: u32) -> String {
    format!("a=p,q=2,C=1,i={id},p=1,c=8,r=3\x1b\\")
}

/// The delete of the picture `id` in the terminal.
fn deleted(id: u32) -> String {
    format!("\x1b_Ga=d,d=I,i={id},q=2\x1b\\")
}

/// Loads `keys` from cache files with the fixture picture.
async fn loaded(dir: &Path, capacity: usize, keys: &[&str]) -> ThumbCache {
    let (mut cache, mut rx) = cache(dir, capacity);
    for key in keys {
        std::fs::write(dir.join(format!("{key}.jpg")), FIXTURE).unwrap();
        assert!(cache.picture(key, NEVER).is_none());
        assert!(matches!(next(&mut rx).await, Msg::ThumbReady { .. }));
        assert!(cache.picture(key, NEVER).is_some());
    }
    cache
}

/// Places `keys` on the same cells and flushes the frame.
fn flush(cache: &mut ThumbCache, keys: &[&str]) -> String {
    for key in keys {
        cache.place(key, Rect::new(0, 0, 8, 3));
    }
    let mut out = Vec::new();
    cache.flush(&mut out).unwrap();
    String::from_utf8(out).unwrap()
}

#[tokio::test]
async fn the_oldest_key_leaves_a_full_lru() {
    let dir = tempfile::tempdir().unwrap();
    let mut cache = loaded(dir.path(), 2, &["a", "b", "c"]).await;
    assert!(cache.picture("a", NEVER).is_none());
    assert!(loads(&cache, "a"));
    assert!(cache.picture("c", NEVER).is_some());
}

#[tokio::test]
async fn placed_pictures_go_out_and_an_evicted_one_gets_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let (mut cache, mut rx) = cache(dir.path(), 2);
    for (id, key) in (1..).zip(["a", "b", "c"]) {
        std::fs::write(dir.path().join(format!("{key}.jpg")), FIXTURE).unwrap();
        assert!(cache.picture(key, NEVER).is_none());
        assert!(matches!(next(&mut rx).await, Msg::ThumbReady { .. }));
        assert_eq!(cache.picture(key, NEVER), Some((320, 180)));
        let out = flush(&mut cache, &[key]);
        assert!(out.contains(&sent(id)), "{key}");
        // `c` pushes `a` out of the LRU of 2, so its flush deletes `a` in the terminal.
        assert_eq!(out.contains(&deleted(1)), key == "c", "{key}: {out:?}");
    }
    let mut out = Vec::new();
    cache.delete_all(&mut out).unwrap();
    assert_eq!(String::from_utf8(out).unwrap().matches("d=I").count(), 2);
}

#[tokio::test]
async fn an_unchanged_placement_goes_out_once() {
    let dir = tempfile::tempdir().unwrap();
    let mut cache = loaded(dir.path(), 2, &["a"]).await;
    // The transmit carries the first placement.
    assert!(flush(&mut cache, &["a"]).contains(&sent(1)));
    // The terminal keeps a placement until a delete, so the same frame sends nothing.
    assert_eq!(flush(&mut cache, &["a"]), "");
    // A move places the stored picture again, without its pixels.
    cache.place("a", Rect::new(0, 4, 8, 3));
    let mut out = Vec::new();
    cache.flush(&mut out).unwrap();
    let out = String::from_utf8(out).unwrap();
    assert!(out.contains("a=p,") && out.contains("i=1,"), "{out:?}");
    assert!(!out.contains("a=T"), "{out:?}");
}

/// Without a ground of the terminal, a cover hides the pictures of the frame.
#[tokio::test]
async fn a_hidden_frame_places_no_picture_and_the_next_frame_does() {
    let dir = tempfile::tempdir().unwrap();
    let mut cache = loaded(dir.path(), 2, &["a"]).await;
    let _ground = tuilibr::frame::test_ground(None);
    cache.cover();
    assert_eq!(
        flush(&mut cache, &["a"]),
        "",
        "the overlay hides the picture"
    );
    assert!(flush(&mut cache, &["a"]).contains(&sent(1)));
    cache.cover();
    let out = flush(&mut cache, &["a"]);
    assert!(
        out.contains("a=d,d=i,i=1,p=1"),
        "the placement goes: {out:?}"
    );
    assert!(!out.contains("d=I"), "the pixels stay: {out:?}");
    assert!(flush(&mut cache, &["a"]).contains(&placed(1)));
}

/// With a ground of the terminal, the box of an overlay covers the pictures under it, and the
/// other pictures stay. The next frame without the overlay puts them over the cells again.
#[tokio::test]
async fn a_covered_frame_puts_its_pictures_under_the_cells() {
    let dir = tempfile::tempdir().unwrap();
    let mut cache = loaded(dir.path(), 2, &["a"]).await;
    let _ground = tuilibr::frame::test_ground(Some([30, 30, 46]));
    cache.cover();
    let out = flush(&mut cache, &["a"]);
    assert!(
        out.contains("i=1,") && out.contains("z=-1073741825"),
        "{out:?}"
    );
    let out = flush(&mut cache, &["a"]);
    assert!(out.contains("a=p,") && !out.contains("z="), "{out:?}");
}

#[tokio::test]
async fn after_a_focus_change_the_frame_sends_its_pictures_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut cache = loaded(dir.path(), 2, &["a", "b"]).await;
    flush(&mut cache, &["a", "b"]);
    cache.focus_gained();
    // The frame after the focus change sends `a` again and removes the placement of `b`.
    let out = flush(&mut cache, &["a"]);
    assert!(out.contains(&sent(1)), "{out:?}");
    assert!(out.contains("a=d,d=i,i=2,p=1"), "{out:?}");
    assert!(!out.contains("d=I"), "{out:?}");
    // The terminal can still keep `b`, so the quit deletes it too.
    let mut out = Vec::new();
    cache.delete_all(&mut out).unwrap();
    let out = String::from_utf8(out).unwrap();
    for id in [1, 2] {
        assert!(out.contains(&deleted(id)), "{out:?}");
    }
}

#[tokio::test]
async fn a_resize_sends_every_picture_again_and_the_same_size_does_not() {
    let dir = tempfile::tempdir().unwrap();
    let mut cache = loaded(dir.path(), 2, &["a"]).await;
    cache.resized(80, 24);
    assert!(flush(&mut cache, &["a"]).contains(&sent(1)));
    cache.resized(80, 24);
    assert!(!flush(&mut cache, &["a"]).contains("a=T"), "the same size");
    cache.resized(100, 30);
    assert!(flush(&mut cache, &["a"]).contains(&sent(1)), "a new size");
}

#[tokio::test]
async fn a_frame_above_the_byte_cap_of_a_flush_waits_for_the_next_flush() {
    let dir = tempfile::tempdir().unwrap();
    let keys: Vec<String> = (0..40).map(|index| format!("k{index}")).collect();
    let keys: Vec<&str> = keys.iter().map(String::as_str).collect();
    let mut cache = loaded(dir.path(), 64, &keys).await;
    let mut transmits = flush(&mut cache, &keys).matches("a=T").count();
    assert!(cache.has_waiting(), "40 pictures of 170 KB pass the cap");
    for _ in 0..10 {
        if !cache.has_waiting() {
            break;
        }
        transmits += flush(&mut cache, &keys).matches("a=T").count();
    }
    assert!(!cache.has_waiting());
    assert_eq!(transmits, 40, "each picture goes out once");
}

#[tokio::test]
async fn a_terminal_without_kitty_gets_no_pictures() {
    let dir = tempfile::tempdir().unwrap();
    let (mut cache, _rx) = cache(dir.path(), 2);
    cache.terminal.kitty = false;
    std::fs::write(dir.path().join("a.jpg"), FIXTURE).unwrap();
    assert_eq!(cache.picture("a", NEVER), None);
    assert!(!loads(&cache, "a"), "no load starts");
}

#[tokio::test]
async fn a_picture_off_screen_keeps_only_the_form_that_showed_last() {
    let dir = tempfile::tempdir().unwrap();
    let (mut cache, _rx) = cache(dir.path(), 8);
    for key in ["a", "b"] {
        cache
            .pictures
            .insert(key.to_owned(), Bitmap::of(DynamicImage::new_rgb8(320, 180)));
    }
    let dark = dimmed_key("a");
    assert!(
        cache.picture(&dark, NEVER).is_some(),
        "from the bright bitmap"
    );
    // The pane changes its focus twice, and the terminal holds both forms of `a`.
    assert!(flush(&mut cache, &["a", "b"]).contains(&sent(1)));
    assert!(flush(&mut cache, &[&dark, "b"]).contains("i=3,"));
    assert!(!flush(&mut cache, &["a", "b"]).contains("a=T,"));
    assert!(cache.pictures.get("a").is_some() && cache.pictures.get(&dark).is_some());

    // `a` scrolls out. It keeps the bright form that showed last, and the terminal deletes the
    // dimmed copy. `b` has one form only and stays.
    let out = flush(&mut cache, &["b"]);
    assert!(out.contains(&deleted(3)), "{out:?}");
    assert!(cache.pictures.get("a").is_some() && cache.pictures.get(&dark).is_none());
    assert!(cache.pictures.get("b").is_some());

    // Back on screen, the bright copy shows without new pixels.
    assert!(!flush(&mut cache, &["a", "b"]).contains("a=T,"));
}

#[tokio::test]
async fn a_picture_under_an_overlay_keeps_both_forms() {
    let dir = tempfile::tempdir().unwrap();
    let (mut cache, _rx) = cache(dir.path(), 8);
    cache
        .pictures
        .insert("a".to_owned(), Bitmap::of(DynamicImage::new_rgb8(320, 180)));
    let dark = dimmed_key("a");
    assert!(cache.picture(&dark, NEVER).is_some());
    flush(&mut cache, &["a"]);
    flush(&mut cache, &[&dark]);
    let _ground = tuilibr::frame::test_ground(None);
    cache.cover();
    let out = flush(&mut cache, &[&dark]);
    assert!(!out.contains("d=I"), "the overlay deletes no copy: {out:?}");
    assert!(cache.pictures.get("a").is_some() && cache.pictures.get(&dark).is_some());
}
