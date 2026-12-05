//! The help screen and the downloads window.

use super::*;
use crate::thumbs::boxed_key;

#[test]
fn the_help_screen_covers_the_panes_and_hides_the_pictures() {
    let mut store = Store::default();
    store.merge(feed("UC1", "Alpha", 2, 1));
    let mut app = App::new(store, 2);
    app.panes = frame::Panes::new(frame::Layout::Minimal, true);
    app.overlay = Some(Overlay::Help);
    let mut pictures = FakePictures::with("UC1-0");
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    terminal
        .draw(|frame| draw(frame, &mut app, &mut pictures))
        .unwrap();
    let text = frame::buffer::text(terminal.backend().buffer());
    assert!(
        text.contains("youtr keys") && text.contains(" HELP ") && text.contains("any key closes"),
        "{text}"
    );
    assert!(text.contains("stream, no download"), "{text}");
    assert!(pictures.placed.is_empty(), "no picture over the help box");
}

#[test]
fn the_downloads_window_has_the_size_of_the_help_and_shows_bars() {
    let (mut terminal, mut app) = drawn_screen(100, 30);
    app.downloads
        .queue
        .extend(["UC1-0", "UC1-1", "UC2-0"].map(VideoId::new));
    while app.downloads.next(2).is_some() {}
    app.downloads.progress(&VideoId::new("UC1-0"), 50.0);
    app.apply(Action::Downloads);
    let mut pictures = FakePictures::with(&boxed_key("UC1-0", (32, 32)));
    terminal
        .draw(|frame| draw(frame, &mut app, &mut pictures))
        .unwrap();
    let text = frame::buffer::text(terminal.backend().buffer());
    assert!(pictures.placed.is_empty(), "the window hides the pictures");
    for expected in [
        "─ Downloads: 2 running, 1 queued ",
        "Alpha video 0",
        "█",
        " 50%",
        "starting…",
        "Beta video 0",
        "queued",
        "x cancels",
    ] {
        assert!(
            text.contains(expected),
            "{expected:?} is missing in\n{text}"
        );
    }
    // The frame centers the box of `help::size` with a margin of 4 columns and 2 rows.
    let (width, height) = help::size(Rect::new(0, 0, 100, 30));
    let rect = Rect::new(0, 0, 100, 30).centered(
        Constraint::Length(width.min(96)),
        Constraint::Length(height.min(28)),
    );
    let buffer = terminal.backend().buffer();
    let title_row = (0..30)
        .find(|&y| frame::buffer::row(terminal.backend().buffer(), y).contains("Alpha video 0"))
        .unwrap();
    // The channel pane beside the window can show "Alpha" in the same row.
    let title_cell = (rect.x..rect.right())
        .map(|x| &buffer[(x, title_row)])
        .find(|cell| cell.symbol() == "A")
        .unwrap();
    assert_eq!(
        (title_cell.bg, title_cell.fg),
        (frame::accent(), Color::Black)
    );
    assert!(
        title_cell.modifier.contains(Modifier::BOLD),
        "the title stays bold"
    );
    let corner = &terminal.backend().buffer()[(rect.x, rect.y)];
    assert_eq!(
        corner.symbol(),
        "╭",
        "the window takes the rect of the help, with its rounded corners"
    );
    app.apply(Action::Back);
    assert_eq!(app.overlay, None);
}
