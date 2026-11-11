//! The places of the pictures in their cells.

use super::*;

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
