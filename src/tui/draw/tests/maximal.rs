//! The maximal layout: each pane in a rounded box with its title, the accent on the box with the
//! focus.

use std::time::Instant;

use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

use super::*;

/// On 100 columns, the channel box takes the 36 columns of `frame::list_width`.
const CHANNEL_BOX: Rect = Rect::new(0, 0, 36, 28);
const VIDEO_BOX: Rect = Rect::new(36, 0, 64, 28);
/// The line under the pinned entries and the rule under the 4-row header share this row.
const RULE_ROW: u16 = 5;

/// `drawn_screen` in the maximal layout, with the focus on `pane`.
fn maximal_screen(width: u16, height: u16, pane: Pane) -> (Terminal<TestBackend>, App) {
    let (mut terminal, mut app) = drawn_screen(width, height);
    app.panes = frame::Panes::new(frame::Layout::Maximal, true);
    app.pane = pane;
    redraw(&mut terminal, &mut app);
    (terminal, app)
}

fn cell(terminal: &Terminal<TestBackend>, x: u16, y: u16) -> Cell {
    terminal.backend().buffer()[(x, y)].clone()
}

/// The symbols of `width` cells from `x` on row `y`.
fn cells(terminal: &Terminal<TestBackend>, x: u16, y: u16, width: u16) -> String {
    (x..x + width)
        .map(|column| terminal.backend().buffer()[(column, y)].symbol().to_owned())
        .collect()
}

#[test]
fn the_maximal_layout_with_the_channels_focused_boxes_both_panes() {
    let (terminal, app) = maximal_screen(100, 30, Pane::Channels);
    // Rounded corners, the titles in the top borders, and the boxes touch.
    assert_eq!(cells(&terminal, 0, 0, 13), "╭─ Channels ─");
    assert_eq!(cells(&terminal, 34, 0, 13), "─╮╭─ Videos ─");
    assert_eq!(cells(&terminal, 99, 0, 1), "╮");
    assert_eq!(cells(&terminal, 34, 27, 4), "─╯╰─");
    assert_eq!(cells(&terminal, 0, 27, 1), "╰");
    assert_eq!(cells(&terminal, 99, 27, 1), "╯");
    // The pinned line and the header rule join their boxes.
    assert_eq!(cells(&terminal, 0, RULE_ROW, 2), "├─");
    assert_eq!(cells(&terminal, 34, RULE_ROW, 4), "─┤├─");
    assert_eq!(cells(&terminal, 98, RULE_ROW, 2), "─┤");
    // The status bar and the message row have no border.
    assert!(
        frame::buffer::row(terminal.backend().buffer(), 28).starts_with(" NORMAL "),
        "{}",
        frame::buffer::row(terminal.backend().buffer(), 28)
    );
    assert!(!frame::buffer::row(terminal.backend().buffer(), 29).contains('│'));
    // The content, the mouse and the scroll use the areas inside the boxes.
    let layout = &app.mouse.layout;
    assert_eq!(layout.channels, Rect::new(1, 1, 34, 26));
    assert_eq!(layout.videos, Rect::new(37, 1, 62, 26));
    assert_eq!(cells(&terminal, 6, 1, 3), "All");
    assert_eq!(app.channel_rows, usize::from((26 - PINNED_ROWS) / 2));
    let text = frame::buffer::text(terminal.backend().buffer());
    assert!(
        text.contains("│ ┌───"),
        "the grid touches the border in\n{text}"
    );
}

#[test]
fn the_maximal_layout_with_the_videos_focused_gives_the_video_box_the_accent() {
    let (terminal, _app) = maximal_screen(100, 30, Pane::Videos);
    assert_eq!(cell(&terminal, 0, 0).fg, Color::DarkGray);
    assert_eq!(cell(&terminal, 3, 0).fg, Color::DarkGray, "the title");
    assert_eq!(cell(&terminal, 36, 0).fg, frame::accent());
    assert_eq!(cell(&terminal, 39, 0).fg, frame::accent(), "the title");
    assert_eq!(cells(&terminal, 39, 0, 6), "Videos");
    // The channel pane is dimmed, the video pane is not.
    assert!(cell(&terminal, 5, 1).modifier.contains(Modifier::DIM));
    assert!(!cell(&terminal, 48, 1).modifier.contains(Modifier::DIM));
}

#[test]
fn the_box_with_the_focus_has_the_accent_and_the_joined_rule_keeps_the_box_color() {
    for (pane, channels, videos) in [
        (Pane::Channels, frame::accent(), Color::DarkGray),
        (Pane::Videos, Color::DarkGray, frame::accent()),
    ] {
        let (terminal, _app) = maximal_screen(100, 30, pane);
        for (area, color) in [(CHANNEL_BOX, channels), (VIDEO_BOX, videos)] {
            let (left, right) = (area.x, area.right() - 1);
            for (x, y) in [
                (left, 0),
                (left + 3, 0),
                (right, 0),
                (left, 10),
                (right, 27),
            ] {
                assert_eq!(
                    cell(&terminal, x, y).fg,
                    color,
                    "{pane:?} border at {x},{y}"
                );
            }
            // The joined row looks like the border, also in the dimmed pane.
            let border = cell(&terminal, left, RULE_ROW + 1);
            assert_eq!(cell(&terminal, left, RULE_ROW).symbol(), "├");
            assert_eq!(cell(&terminal, right, RULE_ROW).symbol(), "┤");
            for x in [left, left + 10, right] {
                let joined = cell(&terminal, x, RULE_ROW);
                assert_eq!(
                    (joined.fg, joined.modifier),
                    (border.fg, border.modifier),
                    "{pane:?} rule at {x}"
                );
                assert!(!joined.modifier.contains(Modifier::DIM));
            }
        }
        // The content of the box without the focus stays dimmed.
        let dimmed = match pane {
            Pane::Channels => (50, 10),
            Pane::Videos => (5, 7),
        };
        assert!(
            cell(&terminal, dimmed.0, dimmed.1)
                .modifier
                .contains(Modifier::DIM),
            "{pane:?}"
        );
    }
}

#[test]
fn a_narrow_maximal_screen_stacks_the_boxes() {
    let (terminal, app) = maximal_screen(50, 30, Pane::Channels);
    // The channel box takes a third of the 28 rows over the full width.
    assert_eq!(cells(&terminal, 0, 0, 13), "╭─ Channels ─");
    assert_eq!(cells(&terminal, 49, 0, 1), "╮");
    assert_eq!(
        frame::buffer::row(terminal.backend().buffer(), 8),
        format!("╰{}╯", "─".repeat(48))
    );
    assert_eq!(cells(&terminal, 0, 9, 11), "╭─ Videos ─");
    assert_eq!(
        frame::buffer::row(terminal.backend().buffer(), 27),
        format!("╰{}╯", "─".repeat(48))
    );
    // The pinned line and the header rule join their boxes.
    assert_eq!(
        frame::buffer::row(terminal.backend().buffer(), RULE_ROW),
        format!("├{}┤", "─".repeat(48))
    );
    assert_eq!(
        frame::buffer::row(terminal.backend().buffer(), 14),
        format!("├{}┤", "─".repeat(48))
    );
    assert!(frame::buffer::row(terminal.backend().buffer(), 28).starts_with(" N "));
    let layout = &app.mouse.layout;
    assert_eq!(layout.channels, Rect::new(1, 1, 48, 7));
    assert_eq!(layout.videos, Rect::new(1, 10, 48, 17));
    let text = frame::buffer::text(terminal.backend().buffer());
    assert!(text.contains("Alpha vid"), "the grid is empty in\n{text}");
}

#[test]
fn without_the_list_the_video_box_takes_the_area_and_has_the_accent() {
    let area = Rect::new(0, 0, 100, 28);
    let mut buffer = Buffer::empty(area);
    let panes = draw_panes(
        &mut buffer,
        frame::Layout::Maximal,
        Pane::Channels,
        area,
        false,
    );
    assert_eq!(panes.channels, Rect::default());
    assert_eq!(panes.videos, Rect::new(1, 1, 98, 26));
    assert_eq!(buffer[(0, 0)].symbol(), "╭");
    assert_eq!(buffer[(99, 27)].symbol(), "╯");
    assert_eq!(
        buffer[(0, 0)].fg,
        frame::accent(),
        "the only box has the focus"
    );
    // No pinned line, so only the header rule joins.
    join_rules(&mut buffer, &panes, Pane::Channels, None, Some(RULE_ROW));
    assert_eq!(buffer[(0, RULE_ROW)].symbol(), "├");
    assert_eq!(buffer[(99, RULE_ROW)].symbol(), "┤");
    assert_eq!(buffer[(0, RULE_ROW)].fg, frame::accent());
}

#[test]
fn a_tiny_maximal_screen_draws_no_join_without_a_header_rule() {
    // 2 rows inside the video box are too low for a header.
    let (terminal, _app) = maximal_screen(100, 6, Pane::Videos);
    for y in 1..3 {
        assert_eq!(cells(&terminal, 36, y, 1), "│", "row {y}");
    }
    let mut app = drawn_screen(20, 6).1;
    app.panes = frame::Panes::new(frame::Layout::Maximal, true);
    for (width, height) in [(1, 1), (10, 3), (26, 8), (40, 6)] {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        redraw(&mut terminal, &mut app);
    }
}

#[test]
fn the_pictures_stay_inside_their_boxes() {
    let (mut terminal, mut app) = maximal_screen(100, 30, Pane::Videos);
    let mut pictures = FakePictures::with("UC1-0").and("UC1-1").and("UC2-0");
    terminal
        .draw(|frame| draw(frame, &mut app, &mut pictures))
        .unwrap();
    let layout = &app.mouse.layout;
    let inside = |inner: Rect, cells: Rect| inner.intersection(cells) == cells;
    let in_videos = pictures
        .placed
        .iter()
        .filter(|(_, cells)| cells.x >= VIDEO_BOX.x)
        .count();
    assert!(
        in_videos >= 3,
        "the header and the grid: {:?}",
        pictures.placed
    );
    for (key, cells) in &pictures.placed {
        assert!(
            inside(layout.videos, *cells) || inside(layout.channels, *cells),
            "{key} at {cells:?} leaves its box"
        );
    }
}

#[test]
fn a_click_or_the_wheel_on_a_border_hits_nothing() {
    let (_terminal, mut app) = maximal_screen(100, 30, Pane::Channels);
    let now = Instant::now();
    let event = |kind, column, row| MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    };
    let first = app.mouse.layout.cells[0].1;
    assert_eq!(app.mouse.layout.videos.intersection(first), first);
    let press = MouseEventKind::Down(MouseButton::Left);
    // The left border of the video box, beside the first cell, and the top border.
    for (column, row) in [(VIDEO_BOX.x, first.y + 1), (first.x + 1, 0), (0, 2)] {
        assert_eq!(app.mouse(event(press, column, row), now), None);
        app.mouse(event(MouseEventKind::ScrollDown, column, row), now);
        assert_eq!(
            (app.pane, app.channel_cursor, app.video_cursor),
            (Pane::Channels, 0, 0),
            "{column},{row}"
        );
    }
    // Inside the box, the click selects the second cell and focuses the grid.
    let second = app.mouse.layout.cells[1].1;
    app.mouse(event(press, second.x + 1, second.y + 1), now);
    assert_eq!((app.pane, app.video_cursor), (Pane::Videos, 1));
}
