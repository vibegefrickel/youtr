//! The mouse tests run on a drawn `TestBackend` screen, so the hit areas are real.

use std::time::Duration;

use ratatui::{Terminal, backend::TestBackend, layout::Rect};

use super::*;
use crate::tui::{
    app::{
        Mode, Overlay,
        tests::{feed, grid},
    },
    draw::{self, tests::FakePictures},
};

/// The channel `UC1` with `videos` videos and 10 more channels, on a drawn 100x40 screen.
fn drawn(videos: usize) -> App {
    let mut app = grid(videos);
    for name in ["b", "c", "d", "e", "f", "g", "h", "i", "j", "k"] {
        app.merge(feed(name, name, 2, 3));
    }
    let mut terminal = Terminal::new(TestBackend::new(100, 40)).unwrap();
    redraw(&mut terminal, &mut app);
    app
}

fn redraw(terminal: &mut Terminal<TestBackend>, app: &mut App) {
    terminal
        .draw(|frame| draw::draw(frame, app, &mut FakePictures::with("")))
        .unwrap();
}

fn event(kind: MouseEventKind, at: Rect) -> MouseEvent {
    MouseEvent {
        kind,
        column: at.x + 1,
        row: at.y,
        modifiers: KeyModifiers::NONE,
    }
}

fn click(button: MouseButton, at: Rect) -> MouseEvent {
    event(MouseEventKind::Down(button), at)
}

fn area(areas: &[(usize, Rect)], index: usize) -> Rect {
    areas.iter().find(|(at, _)| *at == index).unwrap().1
}

fn entry(app: &App, index: usize) -> Rect {
    area(&app.mouse.layout.entries, index)
}

fn cell(app: &App, index: usize) -> Rect {
    area(&app.mouse.layout.cells, index)
}

#[test]
fn the_wheel_moves_the_pane_under_it_without_a_focus_change() {
    let mut app = drawn(12);
    let now = Instant::now();
    let channels = app.mouse.layout.channels;
    let start = app.channel_cursor;
    app.mouse(event(MouseEventKind::ScrollDown, channels), now);
    assert_eq!((app.channel_cursor, app.pane), (start + 1, Pane::Videos));
    app.mouse(event(MouseEventKind::ScrollUp, channels), now);
    assert_eq!(app.channel_cursor, start);
    let videos = app.mouse.layout.videos;
    app.mouse(event(MouseEventKind::ScrollDown, videos), now);
    assert_eq!(app.video_cursor, app.columns);
    assert_eq!(app.pane, Pane::Videos);
}

#[test]
fn a_click_on_a_pinned_entry_selects_it_and_focuses_the_channels() {
    let mut app = drawn(4);
    let at = entry(&app, 1);
    assert_eq!(
        app.mouse(click(MouseButton::Left, at), Instant::now()),
        None
    );
    assert_eq!((app.channel_cursor, app.pane), (1, Pane::Channels));
}

#[test]
fn a_click_on_a_scrolled_channel_hits_the_entry_below_it() {
    let mut app = drawn(4);
    let last = app.order.len() + PINNED - 1;
    app.select_channel(last);
    let mut terminal = Terminal::new(TestBackend::new(100, 20)).unwrap();
    redraw(&mut terminal, &mut app);
    assert!(app.channel_scroll > 0);
    let target = app.channel_scroll + PINNED + 1;
    let at = entry(&app, target);
    app.mouse(click(MouseButton::Left, at), Instant::now());
    assert_eq!(app.channel_cursor, target);
}

#[test]
fn a_double_click_on_a_channel_shows_its_videos() {
    let mut app = drawn(4);
    let at = entry(&app, 1);
    let now = Instant::now();
    app.mouse(click(MouseButton::Left, at), now);
    app.mouse(
        click(MouseButton::Left, at),
        now + Duration::from_millis(100),
    );
    assert_eq!(app.pane, Pane::Videos);
}

#[test]
fn a_click_on_a_cell_after_a_scroll_selects_that_video() {
    let mut app = drawn(60);
    app.video_cursor = 40;
    let mut terminal = Terminal::new(TestBackend::new(100, 40)).unwrap();
    redraw(&mut terminal, &mut app);
    assert!(app.video_scroll > 0);
    let index = app.video_scroll * app.columns + 1;
    let at = cell(&app, index);
    app.mouse(click(MouseButton::Left, at), Instant::now());
    assert_eq!((app.video_cursor, app.pane), (index, Pane::Videos));
}

#[test]
fn a_double_click_plays_and_a_slow_second_click_does_not() {
    let mut app = drawn(6);
    let at = cell(&app, 2);
    let now = Instant::now();
    app.mouse(click(MouseButton::Left, at), now);
    let open = app.mouse(
        click(MouseButton::Left, at),
        now + Duration::from_millis(200),
    );
    let id = app.videos()[2].id.clone();
    assert_eq!(open, Some(Command::Open(id)));
    let slow = app.mouse(click(MouseButton::Left, at), now + Duration::from_secs(2));
    assert_eq!(slow, None);
}

#[test]
fn the_right_button_streams_and_the_middle_button_marks() {
    let mut app = drawn(6);
    let at = cell(&app, 3);
    let id = app.videos()[3].id.clone();
    let stream = app.mouse(click(MouseButton::Right, at), Instant::now());
    assert_eq!(stream, Some(Command::Stream(id.clone())));
    let mark = app.mouse(click(MouseButton::Middle, at), Instant::now());
    assert_eq!(
        mark,
        Some(Command::Marked {
            video: id,
            watched: true
        })
    );
}

#[test]
fn the_middle_button_asks_first_when_the_mark_erases_a_file() {
    let mut app = drawn(6);
    let at = cell(&app, 3);
    let id = app.videos()[3].id.clone();
    app.downloads.files.insert(id.clone());
    assert_eq!(
        app.mouse(click(MouseButton::Middle, at), Instant::now()),
        None
    );
    assert!(matches!(app.overlay, Some(Overlay::Confirm(_))));
    assert!(
        !app.store.watched.contains(&id),
        "the question marks nothing"
    );
    assert_eq!(
        app.answer_question(true),
        Some(Command::MarkedAll(vec![id.clone()]))
    );
    // A watched video loses no file at the unmark, so the next click asks nothing.
    let unmark = app.mouse(click(MouseButton::Middle, at), Instant::now());
    assert_eq!(
        unmark,
        Some(Command::Marked {
            video: id,
            watched: false
        })
    );
}

#[test]
fn a_click_closes_the_help_cancels_a_question_and_ends_the_filter() {
    let mut app = drawn(6);
    let at = cell(&app, 0);
    let now = Instant::now();
    app.overlay = Some(Overlay::Help);
    app.mouse(click(MouseButton::Left, at), now);
    assert_ne!(app.mode(), Mode::Help);
    assert_eq!(app.video_cursor, 0);
    app.apply(Action::MarkAllWatched);
    assert_eq!(app.mode(), Mode::Confirm);
    app.mouse(click(MouseButton::Left, at), now);
    assert_ne!(app.mode(), Mode::Confirm);
    app.apply(Action::Filter);
    app.filter_key(KeyEvent::new(KeyCode::Char('b'), KeyModifiers::NONE));
    app.mouse(click(MouseButton::Left, at), now);
    assert!(!app.filtering());
    assert_eq!(app.filter.text(), "b");
}

#[test]
fn the_panes_stack_on_a_narrow_screen_and_each_gets_its_clicks_and_wheel() {
    let mut app = grid(12);
    app.panes = frame::Panes::new(frame::Layout::Minimal, true);
    for name in ["b", "c", "d"] {
        app.merge(feed(name, name, 2, 3));
    }
    let mut terminal = Terminal::new(TestBackend::new(50, 40)).unwrap();
    redraw(&mut terminal, &mut app);
    let (channels, videos) = (app.mouse.layout.channels, app.mouse.layout.videos);
    assert!(channels.bottom() <= videos.y);
    assert_eq!((channels.width, videos.width), (50, 50));
    let now = Instant::now();
    app.mouse(event(MouseEventKind::ScrollDown, videos), now);
    assert_eq!(app.video_cursor, app.columns);
    let start = app.channel_cursor;
    app.mouse(event(MouseEventKind::ScrollDown, channels), now);
    assert_eq!(app.channel_cursor, start + 1);
    let all = entry(&app, 0);
    app.mouse(click(MouseButton::Left, all), now);
    assert_eq!((app.channel_cursor, app.pane), (0, Pane::Channels));
    let target = cell(&app, 1);
    assert!(target.y >= videos.y, "the cell sits in the lower pane");
    app.mouse(click(MouseButton::Left, target), now);
    assert_eq!((app.video_cursor, app.pane), (1, Pane::Videos));
}
