//! The channel pane: the entries, the pill, the picture and the scroll.

use super::*;
use crate::thumbs::{boxed_key, dimmed_key};
use tuilibr::icons::Icon;

#[test]
fn a_long_name_never_cuts_the_unwatched_pill() {
    let mut store = Store::default();
    // The store keeps 100 videos per channel, so the count is 100.
    store.merge(feed("UC1", "Alpha Bravo Charlie Delta Echo", 120, 330));
    let mut app = App::new(store, 2);
    app.panes = frame::Panes::new(frame::Layout::Minimal, true);
    app.channel_cursor = PINNED;
    let mut pictures = FakePictures::with("");
    // A narrow screen stacks the panes, so the channel pane is 24 columns wide.
    let mut terminal = Terminal::new(TestBackend::new(24, 30)).unwrap();
    terminal
        .draw(|frame| draw(frame, &mut app, &mut pictures))
        .unwrap();
    let text = frame::buffer::text(terminal.backend().buffer());
    // The pinned entries take rows 0 to 3 and the line takes row 4, so the channel starts at
    // row 5.
    let name_row = frame::buffer::row(terminal.backend().buffer(), 5);
    assert!(name_row.contains('…'), "the name is not cut in\n{text}");
    assert!(name_row.ends_with(" 100 "), "the pill is cut in\n{text}");
    let buffer = terminal.backend().buffer();
    let pill = &buffer[(22, 5)];
    assert_eq!(pill.symbol(), "0");
    // The unwatched pill is black on the normal green, also on the selected row.
    assert_eq!(pill.bg, Color::Green);
    assert_eq!(pill.fg, Color::Black);
    assert!(
        frame::buffer::row(terminal.backend().buffer(), 6).contains("months ago"),
        "the age is missing in\n{text}"
    );
}

#[test]
fn an_entry_without_unwatched_videos_has_no_pill_and_a_plain_name() {
    let mut store = Store::default();
    store.merge(feed("UC1", "Alpha", 2, 3));
    let mut app = App::new(store, 2);
    app.panes = frame::Panes::new(frame::Layout::Minimal, true);
    for video in app
        .videos()
        .iter()
        .map(|video| video.id.clone())
        .collect::<Vec<_>>()
    {
        app.store.watched.insert(video);
    }
    let (mut terminal, mut pictures) = (
        Terminal::new(TestBackend::new(24, 30)).unwrap(),
        FakePictures::with(""),
    );
    terminal
        .draw(|frame| draw(frame, &mut app, &mut pictures))
        .unwrap();
    let name_row = frame::buffer::row(terminal.backend().buffer(), 5);
    assert_eq!(
        name_row.trim_end(),
        "     Alpha",
        "{}",
        frame::buffer::text(terminal.backend().buffer())
    );
    let buffer = terminal.backend().buffer();
    assert!(!buffer[(5, 5)].modifier.contains(Modifier::BOLD));
    assert_ne!(buffer[(23, 5)].bg, Color::Green, "no pill");
}

#[test]
fn the_entry_text_starts_one_column_after_the_picture() {
    let (terminal, _) = drawn_screen(120, 30);
    // `All` takes rows 0 and 1: four picture columns, one gap, then the name.
    let row = frame::buffer::row(terminal.backend().buffer(), 0);
    let start: String = row.chars().take(9).collect();
    assert_eq!(
        start,
        "     All ",
        "{}",
        frame::buffer::text(terminal.backend().buffer())
    );
}

#[test]
fn entries_place_the_stand_in_icon_of_their_kind() {
    let (mut terminal, mut app) = drawn_screen(120, 30);
    let mut pictures = FakePictures::with("");
    terminal
        .draw(|frame| draw(frame, &mut app, &mut pictures))
        .unwrap();
    for (key, cells) in [
        (boxed_key("icon:video", (32, 32)), Rect::new(0, 0, 4, 2)),
        (boxed_key("icon:user", (32, 32)), Rect::new(0, 5, 4, 2)),
    ] {
        assert!(
            pictures.placed.contains(&(key, cells)),
            "{:?}",
            pictures.placed
        );
    }
}

#[test]
fn the_pinned_entries_skip_a_video_that_is_not_out_yet() {
    let mut store = Store::default();
    store.merge(feed("UC1", "Alpha", 2, 1));
    let mut app = App::new(store, 2);
    app.panes = frame::Panes::new(frame::Layout::Minimal, true);
    let mut pictures = FakePictures::with(&boxed_key("UC1-0", (32, 32)));
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    terminal
        .draw(|frame| draw(frame, &mut app, &mut pictures))
        .unwrap();
    assert!(!pictures.placed.is_empty(), "the newest video is visible");
    pictures.placed.clear();
    app.hide_not_out_yet(VideoId::new("UC1-0"));
    terminal
        .draw(|frame| draw(frame, &mut app, &mut pictures))
        .unwrap();
    assert!(
        pictures
            .placed
            .iter()
            .all(|(key, _)| key.starts_with("icon:")),
        "a hidden video gets only stand-in icons"
    );
    let text = frame::buffer::text(terminal.backend().buffer());
    assert!(!text.contains("1 day ago"), "the hidden age is in\n{text}");
    assert!(
        text.contains("2 days ago"),
        "the next age is missing in\n{text}"
    );
}

#[test]
fn a_short_channel_pane_scrolls_the_pinned_entries_with_the_channels() {
    for height in 5..=26 {
        let mut store = Store::default();
        for (index, name) in ["a", "b", "c", "d", "e", "f"].into_iter().enumerate() {
            store.merge(feed(&format!("UC{index}"), name, 2, 1));
        }
        let mut app = App::new(store, 3);
        app.panes = frame::Panes::new(frame::Layout::Minimal, true);
        let mut terminal = Terminal::new(TestBackend::new(40, height)).unwrap();
        let last = app.order.len() + PINNED - 1;
        for cursor in (0..=last).chain((0..last).rev()) {
            app.channel_cursor = cursor;
            redraw(&mut terminal, &mut app);
            let layout = &app.mouse.layout;
            let (_, rect) = layout
                .entries
                .iter()
                .find(|(index, _)| *index == cursor)
                .unwrap_or_else(|| panic!("no entry {cursor} at height {height}"));
            assert!(!rect.is_empty(), "entry {cursor} is hidden at {height}");
            assert_eq!(layout.channels.intersection(*rect), *rect, "{height}");
            assert!(layout.channels.bottom() <= layout.videos.y, "{height}");
        }
    }
}

#[test]
fn the_selected_name_stays_bold_without_unwatched_videos() {
    let (mut terminal, mut app) = drawn_screen(120, 30);
    app.store
        .watched
        .extend((0..2).map(|index| VideoId::new(format!("UC2-{index}"))));
    app.channel_cursor = PINNED + 1;
    app.pane = Pane::Channels;
    redraw(&mut terminal, &mut app);
    let text = frame::buffer::text(terminal.backend().buffer());
    let buffer = terminal.backend().buffer();
    let pane = app.mouse.layout.channels;
    let cell = (pane.top()..pane.bottom())
        .flat_map(|y| (pane.left()..pane.right() - 1).map(move |x| (x, y)))
        .find(|&(x, y)| buffer[(x, y)].symbol() == "B" && buffer[(x + 1, y)].symbol() == "e")
        .map(|position| &buffer[position])
        .unwrap();
    assert!(cell.modifier.contains(Modifier::BOLD), "{text}");
}

#[test]
fn the_channel_pane_without_the_focus_places_the_dimmed_pictures() {
    let mut store = Store::default();
    store.merge(feed("UC1", "Alpha", 2, 1));
    let mut app = App::new(store, 2);
    app.panes = frame::Panes::new(frame::Layout::Minimal, true);
    let bright = boxed_key("UC1-0", (32, 32));
    let dark = boxed_key(&dimmed_key("UC1-0"), (32, 32));
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    let mut placed = |app: &mut App, pictures: &mut FakePictures| {
        pictures.placed.clear();
        terminal.draw(|frame| draw(frame, app, pictures)).unwrap();
        let keys: Vec<String> = pictures.placed.iter().map(|(key, _)| key.clone()).collect();
        keys
    };
    let mut both = FakePictures::with(&bright).and(&dark);
    app.pane = Pane::Channels;
    let keys = placed(&mut app, &mut both);
    assert!(keys.contains(&bright) && !keys.contains(&dark), "{keys:?}");
    app.pane = Pane::Videos;
    let keys = placed(&mut app, &mut both);
    assert!(keys.contains(&dark) && !keys.contains(&bright), "{keys:?}");
    // Until the dimmed copy is ready, the bright copy keeps the box filled.
    let keys = placed(&mut app, &mut FakePictures::with(&bright));
    assert!(keys.contains(&bright), "{keys:?}");
}

#[test]
fn a_terminal_without_the_kitty_protocol_gets_glyphs_instead_of_pictures() {
    let mut store = Store::default();
    store.merge(feed("UC1", "Alpha", 4, 1));
    let mut app = App::new(store, 3);
    app.panes = frame::Panes::new(frame::Layout::Minimal, true);
    let (mut terminal, mut pictures) = (
        Terminal::new(TestBackend::new(120, 30)).unwrap(),
        FakePictures::without_protocol(),
    );
    terminal
        .draw(|frame| draw(frame, &mut app, &mut pictures))
        .unwrap();
    let text = frame::buffer::text(terminal.backend().buffer());
    assert!(!text.contains('░'), "no stand-in\n{text}");
    let video = Icon::Video.glyph();
    assert!(
        frame::buffer::row(terminal.backend().buffer(), 0).starts_with(&format!("{video}  All ")),
        "{text}"
    );
    assert!(text.contains(Icon::User.glyph()), "channel glyph\n{text}");
    let videos = app.mouse.layout.videos;
    assert!(
        frame::buffer::row(terminal.backend().buffer(), videos.y + 4).contains("────"),
        "the header glyph keeps the 4-row header\n{text}"
    );
}
