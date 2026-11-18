//! The places of the pictures in their cells.

use super::*;
use crate::thumbs::dimmed_key;

#[test]
fn a_picture_fills_its_area_in_whole_cells_and_sits_in_the_middle() {
    let cell = CellSize {
        width: 10,
        height: 20,
    };
    let thumbnail = centered_cells((320, 180), cell, Rect::new(5, 2, 30, 10));
    assert_eq!(thumbnail, Rect::new(5, 3, 30, 8));
    let avatar = centered_cells((88, 88), cell, Rect::new(0, 0, 6, 2));
    assert_eq!(avatar, Rect::new(1, 0, 4, 2));
    let empty = centered_cells((320, 180), cell, Rect::new(5, 2, 0, 0));
    assert_eq!(empty, Rect::new(5, 2, 1, 1));
}

#[test]
fn an_empty_area_gets_no_picture() {
    let mut pictures = FakePictures::with("a");
    assert!(!place_centered(
        &mut pictures,
        "a",
        "",
        Rect::new(3, 3, 0, 4)
    ));
    assert!(!place_centered(
        &mut pictures,
        "a",
        "",
        Rect::new(3, 3, 6, 0)
    ));
    assert!(pictures.placed.is_empty());
    assert!(place_centered(
        &mut pictures,
        "a",
        "",
        Rect::new(3, 3, 6, 2)
    ));
}

/// Alpha in the grid, with its second video watched.
fn grid_screen() -> (Terminal<TestBackend>, App) {
    let (terminal, mut app) = drawn_screen(120, 30);
    app.channel_cursor = PINNED;
    app.store.watched.insert(VideoId::new("UC1-1"));
    (terminal, app)
}

/// The keys of the grid thumbnails that a draw with `pictures` places, without the box copies
/// of the channel pane and the header.
fn grid_keys(
    terminal: &mut Terminal<TestBackend>,
    app: &mut App,
    mut pictures: FakePictures,
) -> Vec<String> {
    terminal
        .draw(|frame| draw(frame, app, &mut pictures))
        .unwrap();
    pictures
        .placed
        .into_iter()
        .filter(|(key, _)| !key.contains(":box-"))
        .map(|(key, _)| key)
        .collect()
}

#[test]
fn a_grid_thumbnail_dims_with_its_pane_and_goes_bright_again() {
    let (mut terminal, mut app) = grid_screen();
    let bright = ["UC1-0".to_owned(), "UC1-1:watched".to_owned()];
    let dark = bright.clone().map(|key| dimmed_key(&key));
    let all = || {
        bright
            .iter()
            .chain(&dark)
            .fold(FakePictures::with(""), |pictures, key| pictures.and(key))
    };
    for (pane, wanted) in [
        (Pane::Channels, &dark),
        (Pane::Videos, &bright),
        (Pane::Channels, &dark),
    ] {
        app.pane = pane;
        let keys = grid_keys(&mut terminal, &mut app, all());
        assert_eq!(keys, wanted.to_vec(), "{pane:?}");
    }
}

#[test]
fn a_grid_thumbnail_shows_the_other_copy_until_the_wanted_one_is_ready() {
    let (mut terminal, mut app) = grid_screen();
    app.pane = Pane::Channels;
    let keys = grid_keys(&mut terminal, &mut app, FakePictures::with("UC1-0"));
    assert_eq!(keys, ["UC1-0"], "the bright copy fills the dimmed pane");
    app.pane = Pane::Videos;
    let dark = dimmed_key("UC1-1:watched");
    let keys = grid_keys(&mut terminal, &mut app, FakePictures::with(&dark));
    assert_eq!(keys, [dark], "the dimmed copy fills the focused pane");
}
