//! The watched, box and dimmed copies of a picture, and the size of a large picture.

use image::{Rgba, RgbaImage};

use super::*;

/// Loads `key` from the cache file and drains it into the LRU.
async fn load(cache: &mut ThumbCache, rx: &mut mpsc::UnboundedReceiver<Msg>, key: &str) {
    assert!(cache.get(key, NEVER).is_none());
    assert!(matches!(next(rx).await, Msg::ThumbReady { key: ready } if ready == key));
    assert!(cache.get(key, NEVER).is_some());
}

#[tokio::test]
async fn watched_key_shares_the_file_and_has_its_own_grey_decode() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("abc.jpg"), FIXTURE).unwrap();
    let (mut cache, mut rx) = cache(dir.path(), 4);
    load(&mut cache, &mut rx, "abc:watched").await;
    load(&mut cache, &mut rx, "abc").await;
    let watched = &cache.ready.peek("abc:watched").unwrap().bitmap;
    assert!(!watched.has_alpha(), "the grid sends RGB");
    let [red, green, blue, _] = watched.to_rgba8().get_pixel(160, 90).0;
    assert!(red == green && green == blue, "grey: {red} {green} {blue}");
}

#[tokio::test]
async fn box_keys_share_the_file_and_take_the_size_and_the_corners_of_their_box() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("abc.jpg"), FIXTURE).unwrap();
    let (mut cache, mut rx) = cache(dir.path(), 4);
    load(&mut cache, &mut rx, "abc").await;
    assert!(!cache.ready.peek("abc").unwrap().bitmap.has_alpha());
    // A square box of 4 x 2 cells of 8 x 16 pixels, and the same box with a cell of 9 x 20.
    for cell_box in [(32, 32), (36, 40)] {
        let key = boxed_key("abc", cell_box);
        load(&mut cache, &mut rx, &key).await;
        assert_eq!(cache.get(&key, NEVER), Some(cell_box), "{key}");
        assert!(!dir.path().join(format!("{key}.jpg")).exists());
        let (right, bottom) = (cell_box.0 - 1, cell_box.1 - 1);
        assert_eq!(alpha(&cache, &key, (16, 0)), 0, "the inset of {key}");
        assert_eq!(alpha(&cache, &key, (1, 1)), 0, "a rounded corner of {key}");
        assert_eq!(alpha(&cache, &key, (right, bottom)), 0, "{key}");
        assert_eq!(alpha(&cache, &key, (16, 1)), 255, "the picture of {key}");
        assert_eq!(alpha(&cache, &key, (16, 16)), 255, "the middle of {key}");
    }
}

#[tokio::test]
async fn a_dimmed_box_comes_from_the_bright_box_without_a_load() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("abc.jpg"), FIXTURE).unwrap();
    let (mut cache, mut rx) = cache(dir.path(), 4);
    let bright = boxed_key("abc", (32, 32));
    load(&mut cache, &mut rx, &bright).await;
    let dark = boxed_key(&dimmed_key("abc"), (32, 32));
    assert_eq!(
        cache.get(&dark, NEVER),
        cache.get(&bright, NEVER),
        "the same size"
    );
    assert!(cache.in_flight.is_empty(), "no second decode");
    assert_eq!(alpha(&cache, &bright, (5, 5)), 255);
    assert_eq!(alpha(&cache, &dark, (5, 5)), 128);
    assert_eq!(
        alpha(&cache, &dark, (0, 0)),
        0,
        "the corner stays transparent"
    );
}

#[tokio::test]
async fn a_late_result_for_a_ready_key_keeps_its_copy_and_id() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("abc.jpg"), FIXTURE).unwrap();
    let (mut cache, mut rx) = cache(dir.path(), 4);
    let bright = boxed_key("abc", (32, 32));
    let dark = boxed_key(&dimmed_key("abc"), (32, 32));
    load(&mut cache, &mut rx, &bright).await;
    assert!(cache.get(&dark, NEVER).is_some(), "from the bright bitmap");
    let id = cache.ready.peek(&dark).unwrap().id;
    // A result for the dimmed key ends after the cache made that copy from the bright bitmap.
    let late = cache.ready.peek(&bright).unwrap().bitmap.clone();
    cache
        .results
        .lock()
        .unwrap()
        .insert(dark.clone(), Some(late));
    assert!(cache.get(&dark, NEVER).is_some());
    assert_eq!(cache.ready.peek(&dark).unwrap().id, id, "the same id");
    assert!(cache.evicted.is_empty(), "no second transfer");
}

#[tokio::test]
async fn a_dimmed_grid_picture_loads_its_bright_copy_and_halves_the_alpha() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("abc.jpg"), FIXTURE).unwrap();
    let (mut cache, mut rx) = cache(dir.path(), 4);
    let dark = dimmed_key("abc");
    assert!(cache.get(&dark, NEVER).is_none());
    // The load decodes the bright copy, so the first focus change decodes no file.
    assert!(matches!(next(&mut rx).await, Msg::ThumbReady { key } if key == "abc"));
    assert_eq!(cache.get(&dark, NEVER), Some((320, 180)));
    assert!(cache.ready.contains("abc"), "the bright copy stays");
    assert_eq!(alpha(&cache, &dark, (0, 0)), 128);
}

#[tokio::test]
async fn a_dimmed_watched_picture_comes_from_the_grey_copy() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("abc.jpg"), FIXTURE).unwrap();
    let (mut cache, mut rx) = cache(dir.path(), 4);
    load(&mut cache, &mut rx, "abc:watched").await;
    let dark = dimmed_key("abc:watched");
    assert_eq!(cache.get(&dark, NEVER), Some((320, 180)), "no second load");
    let [red, green, blue, alpha] = cache
        .ready
        .peek(&dark)
        .unwrap()
        .bitmap
        .to_rgba8()
        .get_pixel(160, 90)
        .0;
    assert!(red == green && green == blue, "grey: {red} {green} {blue}");
    assert_eq!(alpha, 128);
}

#[test]
fn a_dimmed_picture_halves_the_alpha_and_keeps_the_color() {
    let mut source = RgbaImage::from_pixel(3, 1, Rgba([200, 100, 50, 255]));
    source.put_pixel(0, 0, Rgba([9, 9, 9, 0]));
    source.put_pixel(1, 0, Rgba([9, 9, 9, 101]));
    let out = copies::dimmed(&Bitmap::Rgba(source)).to_rgba8();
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
async fn a_wide_picture_shrinks_into_the_grid_box_and_a_box_copy_takes_its_box() {
    let dir = tempfile::tempdir().unwrap();
    // A PNG under the name of the cache file: the decode reads the format from the content.
    let wide = RgbaImage::from_pixel(1280, 1280, Rgba([40, 80, 120, 255]));
    wide.save_with_format(dir.path().join("wide.jpg"), image::ImageFormat::Png)
        .unwrap();
    let (mut cache, mut rx) = cache(dir.path(), 4);
    load(&mut cache, &mut rx, "wide").await;
    assert_eq!(cache.get("wide", NEVER), Some((360, 360)), "inside 640x360");
    assert!(!cache.ready.peek("wide").unwrap().bitmap.has_alpha());
    let key = boxed_key("wide", (48, 48));
    load(&mut cache, &mut rx, &key).await;
    assert_eq!(cache.get(&key, NEVER), Some((48, 48)));
}
