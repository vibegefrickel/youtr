//! The watched, box and dimmed copies of a picture.

use super::*;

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
