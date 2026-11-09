//! The LRU and the pictures that go out to the terminal.

use super::*;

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
