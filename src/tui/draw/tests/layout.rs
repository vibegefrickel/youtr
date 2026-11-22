//! The split of the screen and the focus.

use super::*;

#[test]
fn a_tiny_terminal_draws_without_a_panic() {
    let mut store = Store::default();
    store.merge(feed("UC1", "Alpha", 4, 1));
    let mut app = App::new(store, 6);
    app.panes = frame::Panes::new(frame::Layout::Minimal, true);
    let mut pictures = FakePictures::with("UC1-0");
    for (width, height) in [(1, 1), (10, 3), (26, 8), (30, 12), (40, 6)] {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal
            .draw(|frame| draw(frame, &mut app, &mut pictures))
            .unwrap();
    }
    assert!(pictures.placed.iter().all(|(_, cells)| !cells.is_empty()));
}

#[test]
fn a_wide_screen_puts_the_panes_beside_each_other() {
    for (width, channels) in [(220, 66), (120, 36), (80, 36), (60, 30)] {
        let (terminal, app) = drawn_screen(width, 30);
        let layout = &app.mouse.layout;
        assert_eq!(layout.channels, Rect::new(0, 0, channels, 28), "{width}");
        assert_eq!(layout.videos.x, channels + 1, "{width}");
        assert_eq!(layout.videos.height, 28, "{width}");
        assert_eq!(layout.videos.right(), width, "{width}");
        // The divider ends at the status bar and crosses the lines without a joint.
        assert_eq!(terminal.backend().buffer()[(channels, 27)].symbol(), "│");
        let line = frame::buffer::row(terminal.backend().buffer(), 4);
        assert_eq!(line.chars().nth(usize::from(channels)), Some('│'));
        assert_eq!(terminal.backend().buffer()[(channels, 0)].symbol(), "│");
    }
}

#[test]
fn a_narrow_screen_puts_the_channel_pane_above_the_grid() {
    let (terminal, app) = drawn_screen(59, 31);
    let layout = &app.mouse.layout;
    assert_eq!(layout.channels, Rect::new(0, 0, 59, 29 / 3));
    assert_eq!(layout.videos, Rect::new(0, 29 / 3 + 1, 59, 29 - 29 / 3 - 1));
    let line = frame::buffer::row(terminal.backend().buffer(), 29 / 3);
    assert_eq!(line, "─".repeat(59));
    assert!(
        frame::buffer::row(terminal.backend().buffer(), 29).starts_with(" N "),
        "the status bar is missing"
    );
    let separator = frame::buffer::row(terminal.backend().buffer(), 4);
    assert_eq!(separator, "─".repeat(59), "the separator has no joint");
    let text = frame::buffer::text(terminal.backend().buffer());
    assert!(
        text.contains("Alpha video 0"),
        "the grid is empty in\n{text}"
    );
}

#[test]
fn the_pane_without_the_focus_dims_and_the_selected_channel_stays_marked() {
    let (mut terminal, mut app) = drawn_screen(100, 30);
    let videos = app.mouse.layout.videos;
    // `All` is the selected entry. Its name starts at column 5, after the picture.
    let cell = |terminal: &Terminal<TestBackend>, x, y| terminal.backend().buffer()[(x, y)].clone();
    app.pane = Pane::Channels;
    redraw(&mut terminal, &mut app);
    let selected = cell(&terminal, 5, 0);
    assert_eq!(
        (selected.bg, selected.fg),
        (frame::accent(), Color::Black),
        "the accent ground in the focused pane, as the active tab of herdr"
    );
    assert!(!selected.modifier.contains(Modifier::REVERSED));
    assert!(!selected.modifier.contains(Modifier::DIM));
    assert!(
        cell(&terminal, videos.x + 12, 0)
            .modifier
            .contains(Modifier::DIM),
        "the grid dims"
    );
    let unfocused_cursor = cell(&terminal, videos.x + 1, 5);
    assert_eq!(
        unfocused_cursor.fg,
        Color::DarkGray,
        "no cursor frame in an unfocused grid"
    );
    app.pane = Pane::Videos;
    redraw(&mut terminal, &mut app);
    let selected = cell(&terminal, 5, 0);
    assert!(!selected.modifier.contains(Modifier::REVERSED));
    assert_eq!(
        selected.bg,
        Color::DarkGray,
        "the entry of the grid stays marked"
    );
    assert!(
        selected.modifier.contains(Modifier::DIM),
        "the channel pane dims"
    );
    assert!(
        !cell(&terminal, videos.x + 12, 0)
            .modifier
            .contains(Modifier::DIM)
    );
    assert_eq!(
        cell(&terminal, videos.x + 1, 5).fg,
        frame::accent(),
        "the cursor frame"
    );
    for (x, y) in [(36, 0), (36, 4), (36, 27)] {
        assert_eq!(
            cell(&terminal, x, y).fg,
            Color::DarkGray,
            "the lines stay dim"
        );
    }
}

#[test]
fn a_resize_switches_between_both_layouts() {
    let (mut terminal, mut app) = drawn_screen(100, 30);
    assert_eq!(app.mouse.layout.channels.width, 36);
    terminal.backend_mut().resize(40, 30);
    redraw(&mut terminal, &mut app);
    assert_eq!(app.mouse.layout.channels, Rect::new(0, 0, 40, 9));
    assert_eq!(app.mouse.layout.videos.width, 40);
    terminal.backend_mut().resize(100, 30);
    redraw(&mut terminal, &mut app);
    assert_eq!(app.mouse.layout.channels, Rect::new(0, 0, 36, 28));
    assert_eq!(app.mouse.layout.videos.x, 37);
    assert_eq!(terminal.backend().buffer()[(36, 27)].symbol(), "│");
}

#[test]
fn ctrl_b_gives_the_videos_the_whole_width() {
    let mut store = Store::default();
    store.merge(feed("UC1", "Alpha", 4, 1));
    let mut app = App::new(store, 6);
    app.apply(Action::ToggleList);
    let mut pictures = FakePictures::with("UC1-0");
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    terminal
        .draw(|frame| draw(frame, &mut app, &mut pictures))
        .unwrap();
    assert_eq!(app.mouse.layout.channels, Rect::default());
    assert_eq!(app.mouse.layout.videos.x, 0);
    assert_eq!(app.mouse.layout.videos.width, 100);
}
