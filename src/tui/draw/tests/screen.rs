//! The whole screen and the message row.

use super::*;

#[test]
fn the_age_line_shows_the_length_when_the_cell_has_room() {
    let mut store = Store::default();
    let mut alpha = feed("UC1", "Alpha", 1, 3);
    alpha.videos[0].duration = Some(1365);
    store.merge(alpha);
    let mut app = App::new(store, 1);
    app.panes = frame::Panes::new(frame::Layout::Minimal, true);
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    redraw(&mut terminal, &mut app);
    let text = frame::buffer::text(terminal.backend().buffer());
    assert!(text.contains("3 days ago · 22:45"), "{text}");
}

#[test]
fn the_screen_shows_channels_titles_and_status() {
    let mut store = Store::default();
    store.merge(feed("UC1", "Alpha", 2, 1));
    let mut beta = feed("UC2", "Beta", 1, 3);
    beta.videos[0].duration = Some(1365);
    store.merge(beta);
    store.watched.insert(VideoId::new("UC1-1"));
    let mut app = App::new(store, 3);
    app.panes = frame::Panes::new(frame::Layout::Minimal, true);
    app.downloads.files.insert(VideoId::new("UC2-0"));
    app.status.text = "refreshed 12:00".to_owned();
    let mut pictures = FakePictures::with("UC1-0");
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    terminal
        .draw(|frame| draw(frame, &mut app, &mut pictures))
        .unwrap();
    let text = frame::buffer::text(terminal.backend().buffer());
    for expected in [
        "Alpha",
        "Beta",
        "All",
        "Unwatched",
        "Alpha video 0",
        "refreshed 12:00",
        "● 2 days ago",
        "UC2-0",
        "✓ 3 days ago",
    ] {
        assert!(
            text.contains(expected),
            "{expected:?} is missing in\n{text}"
        );
    }
    assert!(
        !text.contains("22:45"),
        "a narrow cell drops the length\n{text}"
    );
    assert!(
        !text.contains("channels"),
        "a pane title is still in\n{text}"
    );
    for joint in ["┴", "┤", "├", "┼"] {
        assert!(!text.contains(joint), "the lines have no joints:\n{text}");
    }
    // The header takes five rows above the grid.
    assert_eq!((app.channel_rows, app.grid_rows), (11, 2));
    let thumbnails: Vec<_> = pictures
        .placed
        .iter()
        .filter(|(key, _)| !key.starts_with("icon:"))
        .collect();
    assert_eq!(
        thumbnails.len(),
        1,
        "only the loaded thumbnail gets a placement"
    );
    assert_eq!(thumbnails[0].0, "UC1-0");
    assert!(
        !text.contains("UC1-0"),
        "a placed picture draws no placeholder"
    );
    assert!(
        text.contains("──│──"),
        "the line under All and the rule under the header are missing in\n{text}"
    );
}

#[test]
fn a_question_keeps_its_color_next_to_an_error() {
    let mut app = App::new(Store::default(), 2);
    app.panes = frame::Panes::new(frame::Layout::Minimal, true);
    app.status.error = Some("download failed".to_owned());
    let mut pictures = FakePictures::with("");
    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
    let mut status_color = |terminal: &mut Terminal<TestBackend>, app: &mut App| {
        terminal
            .draw(|frame| draw(frame, app, &mut pictures))
            .unwrap();
        terminal.backend().buffer()[(1, 23)].fg
    };
    assert_eq!(
        status_color(&mut terminal, &mut app),
        frame::alert().fg.unwrap_or_default()
    );
    app.status.question = Some("mark 2 videos as watched?".to_owned());
    app.overlay = Some(Overlay::Confirm(crate::tui::app::Question::MarkAll(
        Vec::new(),
    )));
    assert_ne!(
        status_color(&mut terminal, &mut app),
        frame::alert().fg.unwrap_or_default()
    );
}

#[test]
fn the_question_row_shows_the_text_and_the_bar_the_keys() {
    let (mut terminal, mut app) = drawn_screen(80, 24);
    app.apply(Action::MarkAllWatched);
    redraw(&mut terminal, &mut app);
    let row = frame::buffer::row(terminal.backend().buffer(), 23);
    assert!(
        row.starts_with(" mark "),
        "the text starts at x = 1 in {row:?}"
    );
    assert!(row.contains("videos as watched?"), "{row:?}");
    assert!(
        !row.contains("y mark") && !row.contains("esc keep"),
        "the keys show once, in the bar: {row:?}"
    );
    assert!(
        frame::buffer::row(terminal.backend().buffer(), 22).contains("y marks all"),
        "the hint of the bar"
    );
}

#[test]
fn the_typed_filter_row_shows_the_slash_the_text_and_the_cursor() {
    let (mut terminal, mut app) = drawn_screen(80, 24);
    app.apply(Action::Filter);
    for character in "ab".chars() {
        let key = crossterm::event::KeyEvent::from(crossterm::event::KeyCode::Char(character));
        app.filter_key(key);
    }
    redraw(&mut terminal, &mut app);
    let row = frame::buffer::row(terminal.backend().buffer(), 23);
    assert!(row.starts_with(" /ab"), "{row:?}");
    let position = terminal.get_cursor_position().unwrap();
    assert_eq!((position.x, position.y), (4, 23));
}

#[test]
fn a_taller_grid_scrolls_back_and_fills_its_rows() {
    let mut store = Store::default();
    store.merge(feed("UC1", "Alpha", 20, 1));
    let mut app = App::new(store, 2);
    app.panes = frame::Panes::new(frame::Layout::Minimal, true);
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    redraw(&mut terminal, &mut app);
    app.apply(Action::Right);
    app.apply(Action::Last);
    redraw(&mut terminal, &mut app);
    terminal.backend_mut().resize(100, 80);
    redraw(&mut terminal, &mut app);
    let cells = &app.mouse.layout.cells;
    let first = (10 - app.grid_rows) * 2;
    assert!(app.grid_rows > 1 && app.grid_rows < 10, "{}", app.grid_rows);
    assert_eq!(cells.first().map(|cell| cell.0), Some(first));
    assert_eq!(cells.last().map(|cell| cell.0), Some(19));
}
