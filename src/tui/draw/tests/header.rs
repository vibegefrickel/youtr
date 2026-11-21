//! The header above the grid.

use jiff::Timestamp;

use super::*;
use crate::thumbs::{boxed_key, dimmed_key};

#[test]
fn the_header_shows_the_facts_of_the_channel_above_a_rule() {
    let (mut terminal, mut app) = drawn_screen(120, 30);
    let feed = &mut app.store.feeds[0];
    feed.fetched_at = Some(Timestamp::now());
    feed.about = Some(ChannelAbout {
        handle: Some("@alpha".to_owned()),
        description: Some("\n  Science & more.  \nSecond line".to_owned()),
    });
    app.downloads.files.insert(VideoId::new("UC1-2"));
    app.channel_cursor = PINNED;
    redraw(&mut terminal, &mut app);
    let text = frame::buffer::text(terminal.backend().buffer());
    let videos = app.mouse.layout.videos;
    // The picture box sits one column in and is eight columns wide. The text follows after one
    // column of padding.
    let text_column = usize::from(videos.x + 1 + 8 + 2);
    let row = |y| {
        frame::buffer::row(terminal.backend().buffer(), y)
            .chars()
            .skip(text_column)
            .collect::<String>()
    };
    assert!(row(0).starts_with("Alpha  @alpha "), "{text}");
    assert!(
        row(1).starts_with("1 day ago, about 1 video a day "),
        "{text}"
    );
    assert!(
        row(2).starts_with("4 unwatched, 1 downloaded, checked just now "),
        "{text}"
    );
    assert!(row(3).starts_with("Science & more. "), "{text}");
    let rule = frame::buffer::row(terminal.backend().buffer(), 4);
    assert!(
        rule.chars()
            .skip(usize::from(videos.x))
            .all(|symbol| symbol == '─'),
        "{text}"
    );
    // The grid starts below the rule.
    assert!(app.mouse.layout.cells.iter().all(|(_, cell)| cell.y > 4));
}

#[test]
fn the_header_of_a_pinned_entry_shows_the_counts_of_the_grid() {
    let (mut terminal, mut app) = drawn_screen(120, 30);
    let text_column = usize::from(app.mouse.layout.videos.x + 1 + 8 + 2);
    let row = |terminal: &Terminal<TestBackend>, y| {
        frame::buffer::row(terminal.backend().buffer(), y)
            .chars()
            .skip(text_column)
            .collect::<String>()
    };
    assert!(row(&terminal, 0).starts_with("All "));
    assert!(row(&terminal, 2).starts_with("6 videos, 6 unwatched "));
    // A channel without a page, a feed check or an unwatched video shows what it has.
    app.store
        .watched
        .extend((0..2).map(|index| VideoId::new(format!("UC2-{index}"))));
    app.channel_cursor = PINNED + 1;
    redraw(&mut terminal, &mut app);
    let text = frame::buffer::text(terminal.backend().buffer());
    assert_eq!(row(&terminal, 0).trim_end(), "Beta", "{text}");
    assert_eq!(row(&terminal, 2).trim_end(), "all watched", "{text}");
    assert_eq!(row(&terminal, 3).trim_end(), "", "{text}");
}

#[test]
fn a_narrow_grid_gets_a_one_row_header() {
    let (terminal, app) = drawn_screen(20, 30);
    let videos = app.mouse.layout.videos;
    let text = frame::buffer::text(terminal.backend().buffer());
    let header = frame::buffer::row(terminal.backend().buffer(), videos.y);
    assert!(header.starts_with(" All"), "{text}");
    let rule = frame::buffer::row(terminal.backend().buffer(), videos.y + 1);
    assert!(rule.chars().all(|symbol| symbol == '─'), "{text}");
}

#[test]
fn a_short_grid_gets_the_one_row_header_and_keeps_a_whole_cell() {
    let (terminal, app) = drawn_screen(120, 10);
    let videos = app.mouse.layout.videos;
    let text = frame::buffer::text(terminal.backend().buffer());
    assert!(
        frame::buffer::row(terminal.backend().buffer(), videos.y).contains("All  1 day ago"),
        "{text}"
    );
    assert!(
        frame::buffer::row(terminal.backend().buffer(), videos.y + 1).contains("────"),
        "the rule sits under the one row\n{text}"
    );
    assert!(
        text.contains("1 day ago              │"),
        "the cell shows its age\n{text}"
    );
    let (terminal, app) = drawn_screen(120, 15);
    let videos = app.mouse.layout.videos;
    assert!(
        frame::buffer::row(terminal.backend().buffer(), videos.y + 4).contains("────"),
        "a grid with room keeps the 4-row header\n{}",
        frame::buffer::text(terminal.backend().buffer())
    );
}

#[test]
fn the_header_box_places_the_stand_in_until_the_picture_is_ready() {
    let (mut terminal, mut app) = drawn_screen(120, 30);
    app.channel_cursor = PINNED;
    let mut pictures = FakePictures::with("");
    terminal
        .draw(|frame| draw(frame, &mut app, &mut pictures))
        .unwrap();
    let videos = app.mouse.layout.videos;
    let picture_box = |terminal: &Terminal<TestBackend>, y| {
        frame::buffer::row(terminal.backend().buffer(), y)
            .chars()
            .skip(usize::from(videos.x))
            .take(11)
            .collect::<String>()
    };
    for y in 0..4 {
        assert_eq!(
            picture_box(&terminal, y),
            "           ",
            "{}",
            frame::buffer::text(terminal.backend().buffer())
        );
    }
    let icon = boxed_key(&dimmed_key("icon:user"), (64, 64));
    assert!(
        pictures
            .placed
            .contains(&(icon, Rect::new(videos.x + 1, 0, 8, 4))),
        "{:?}",
        pictures.placed
    );
    // The box of 8 x 4 cells is 64 x 64 pixels. The box copy has these pixels, so it takes the
    // whole box without a scale. No stand-in shows around it.
    let key = boxed_key("UC1-0", (64, 64));
    let mut pictures = FakePictures::with(&key);
    terminal
        .draw(|frame| draw(frame, &mut app, &mut pictures))
        .unwrap();
    assert!(
        pictures
            .placed
            .contains(&(key, Rect::new(videos.x + 1, 0, 8, 4))),
        "{:?}",
        pictures.placed
    );
    for y in 0..4 {
        assert_eq!(
            picture_box(&terminal, y).trim(),
            "",
            "{}",
            frame::buffer::text(terminal.backend().buffer())
        );
    }
}

/// The keys of the header copies (8 x 4 cells, 64 x 64 pixels) that a draw with `pictures`
/// places.
fn header_keys(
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
        .filter(|(key, _)| key.ends_with(":box-64x64"))
        .map(|(key, _)| key)
        .collect()
}

#[test]
fn the_header_picture_dims_with_the_video_pane() {
    let (mut terminal, mut app) = drawn_screen(120, 30);
    app.channel_cursor = PINNED;
    let bright = boxed_key("UC1-0", (64, 64));
    let dark = boxed_key(&dimmed_key("UC1-0"), (64, 64));
    let both = || FakePictures::with(&bright).and(&dark);
    for (pane, wanted) in [
        (Pane::Channels, &dark),
        (Pane::Videos, &bright),
        (Pane::Channels, &dark),
    ] {
        app.pane = pane;
        let keys = header_keys(&mut terminal, &mut app, both());
        assert_eq!(keys, std::slice::from_ref(wanted), "{pane:?}");
    }
}

#[test]
fn the_header_shows_the_other_copy_until_the_wanted_one_is_ready() {
    let (mut terminal, mut app) = drawn_screen(120, 30);
    app.channel_cursor = PINNED;
    let bright = boxed_key("UC1-0", (64, 64));
    let dark = boxed_key(&dimmed_key("UC1-0"), (64, 64));
    app.pane = Pane::Channels;
    let keys = header_keys(&mut terminal, &mut app, FakePictures::with(&bright));
    assert_eq!(keys, [bright], "the bright copy fills the dimmed pane");
    app.pane = Pane::Videos;
    let keys = header_keys(&mut terminal, &mut app, FakePictures::with(&dark));
    assert_eq!(keys, [dark], "the dimmed copy fills the focused pane");
}
