//! Render tests of the status bar and the message row.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use jiff::civil::date;
use ratatui::{
    Terminal,
    backend::TestBackend,
    buffer::{Buffer, Cell},
    style::Modifier,
};

use super::*;
use crate::{
    model::VideoId,
    store::Store,
    tui::{
        app::{CommandLine, PINNED, Question, WindowCursor, tests::feed},
        frame::split::NARROW_BELOW,
        keys::Action,
    },
};

/// Wednesday, 5 November 2025, 17:42.
fn now() -> ZonedDateTime {
    date(2025, 11, 5).at(17, 42, 0, 0).in_tz("UTC").unwrap()
}

/// Sets the unwatched total as the draw does, then draws the bar.
fn bar(app: &mut App, width: u16) -> Buffer {
    app.unwatched_total = app.unwatched_all().count();
    let app = &*app;
    let mut terminal = Terminal::new(TestBackend::new(width, 1)).unwrap();
    terminal
        .draw(|frame| render_bar(frame, app, frame.area(), &now()))
        .unwrap();
    terminal.backend().buffer().clone()
}

fn text(buffer: &Buffer) -> String {
    buffer.content().iter().map(Cell::symbol).collect()
}

/// One channel `Alpha` with three unwatched videos, and the grid on it.
fn alpha() -> App {
    let mut store = Store::default();
    store.merge(feed("UC1", "Alpha", 3, 1));
    let mut app = App::new(store, 2);
    app.channel_cursor = PINNED;
    app
}

fn in_mode(mode: Mode) -> App {
    let mut app = App::new(Store::default(), 2);
    match mode {
        Mode::Normal => {}
        Mode::Filter => app.overlay = Some(Overlay::Filter),
        Mode::Command => app.overlay = Some(Overlay::Command(CommandLine::default())),
        Mode::Confirm => {
            app.overlay = Some(Overlay::Confirm(Question::MarkAll(vec![VideoId::new("v")])));
        }
        Mode::Help => app.overlay = Some(Overlay::Help),
        Mode::Downloads => app.overlay = Some(Overlay::Downloads(WindowCursor::default())),
    }
    assert_eq!(app.mode(), mode);
    app
}

const MODES: [(Mode, &str, char, Color); 6] = [
    (Mode::Normal, "NORMAL", 'N', Color::Red),
    (Mode::Filter, "FILTER", 'F', Color::Blue),
    (Mode::Command, "COMMAND", 'C', Color::Blue),
    (Mode::Confirm, "CONFIRM", '?', Color::LightRed),
    (Mode::Help, "HELP", 'H', Color::LightCyan),
    (Mode::Downloads, "DOWNLOADS", 'D', Color::LightCyan),
];

#[test]
fn each_mode_has_its_block_in_its_color() {
    for (mode, name, _, color) in MODES {
        let buffer = bar(&mut in_mode(mode), 100);
        assert!(text(&buffer).starts_with(&format!(" {name} ")), "{name}");
        let cell = &buffer[(1, 0)];
        assert_eq!((cell.fg, cell.bg), (color, Color::Reset), "{name}");
        assert!(
            cell.modifier.contains(Modifier::REVERSED | Modifier::BOLD),
            "{name}"
        );
    }
}

#[test]
fn a_narrow_bar_shows_one_letter() {
    for (mode, name, letter, color) in MODES {
        let buffer = bar(&mut in_mode(mode), NARROW_BELOW - 1);
        assert!(text(&buffer).starts_with(&format!(" {letter}  ")), "{name}");
        assert_eq!(buffer[(1, 0)].fg, color, "{name}");
    }
    let buffer = bar(&mut in_mode(Mode::Normal), NARROW_BELOW);
    assert!(text(&buffer).starts_with(" NORMAL "));
}

#[test]
fn the_hint_sits_in_the_center_of_the_free_room() {
    let buffer = bar(&mut in_mode(Mode::Filter), 100);
    let line = text(&buffer);
    let hint = " enter keeps  esc clears ";
    let start = line.find(hint).unwrap();
    let right = line.find(" All  ").unwrap();
    let before = start - " FILTER ".len();
    let after = right - (start + hint.len());
    assert!(before.abs_diff(after) <= 1, "{line:?}");
    assert!(line.ends_with(" All  Wed 5 Nov 17:42 "), "{line:?}");
}

#[test]
fn each_mode_shows_its_hint() {
    for (mode, hint) in [
        (Mode::Normal, None),
        (Mode::Filter, Some("enter keeps  esc clears")),
        (Mode::Command, Some("tab completes  enter runs  esc closes")),
        (Mode::Confirm, Some("y marks all  other key cancels")),
        (Mode::Help, Some("any key closes")),
        (Mode::Downloads, Some("j k select  x cancels  esc closes")),
    ] {
        let line = text(&bar(&mut in_mode(mode), 100));
        match hint {
            Some(hint) => assert!(line.contains(hint), "{line:?}"),
            None => assert!(
                line.trim_start_matches(" NORMAL")
                    .trim_start()
                    .starts_with("All"),
                "{line:?}"
            ),
        }
    }
}

#[test]
fn the_right_edge_gives_way_from_the_left_and_keeps_the_time() {
    let mut app = alpha();
    let line = text(&bar(&mut app, 100));
    assert!(
        line.ends_with(" Alpha  3 unwatched  Wed 5 Nov 17:42 "),
        "{line:?}"
    );
    app.overlay = Some(Overlay::Filter);
    let line = text(&bar(&mut app, 66));
    assert!(line.ends_with(" 3 unwatched  Wed 5 Nov 17:42 "), "{line:?}");
    assert!(!line.contains("Alpha"), "{line:?}");
    assert!(line.contains("enter keeps  esc clears"), "{line:?}");
    let line = text(&bar(&mut app, 60));
    assert!(line.ends_with(" Wed 5 Nov 17:42 "), "{line:?}");
    assert!(!line.contains("unwatched"), "{line:?}");
    assert!(line.contains("enter keeps  esc clears"), "{line:?}");
    // The hint goes first, and the time stays.
    let line = text(&bar(&mut app, 30));
    assert!(line.ends_with(" Wed 5 Nov 17:42 "), "{line:?}");
}

#[test]
fn the_right_edge_names_the_entry_and_hides_a_zero_total() {
    let mut app = alpha();
    app.channel_cursor = 0;
    assert!(text(&bar(&mut app, 100)).contains(" All  3 unwatched  "));
    app.channel_cursor = 1;
    assert!(text(&bar(&mut app, 100)).contains(" Unwatched  3 unwatched  "));
    app.store
        .watched
        .extend((0..3).map(|index| VideoId::new(format!("UC1-{index}"))));
    let line = text(&bar(&mut app, 100));
    assert!(line.ends_with(" Unwatched  Wed 5 Nov 17:42 "), "{line:?}");
}

#[test]
fn the_bar_has_its_own_ground() {
    let buffer = bar(&mut in_mode(Mode::Normal), 100);
    for column in [8, 50, 99] {
        let cell = &buffer[(column, 0)];
        assert_eq!(cell.bg, Color::Black, "{column}");
    }
    assert_eq!(buffer[(50, 0)].fg, Color::Gray);
    assert_eq!(buffer[(95, 0)].fg, Color::White, "the right edge is white");
}

fn message(app: &App, width: u16) -> Terminal<TestBackend> {
    let mut terminal = Terminal::new(TestBackend::new(width, 1)).unwrap();
    terminal
        .draw(|frame| draw_message(frame, app, frame.area()))
        .unwrap();
    terminal
}

fn row(terminal: &Terminal<TestBackend>) -> String {
    text(terminal.backend().buffer())
}

#[test]
fn the_message_row_shows_an_error_in_red() {
    let mut app = App::new(Store::default(), 2);
    app.status.text = "refreshed".to_owned();
    let terminal = message(&app, 30);
    assert_eq!(row(&terminal).trim_end(), " refreshed");
    assert_eq!(
        terminal.backend().buffer()[(1, 0)].fg,
        frame::note().fg.unwrap_or_default()
    );
    app.status.error = Some("download failed".to_owned());
    let terminal = message(&app, 30);
    assert_eq!(row(&terminal).trim_end(), " download failed");
    assert_eq!(
        terminal.backend().buffer()[(1, 0)].fg,
        frame::alert().fg.unwrap_or_default()
    );
}

#[test]
fn the_message_row_shows_the_filter_input() {
    let mut app = App::new(Store::default(), 2);
    app.status.error = Some("download failed".to_owned());
    app.apply(Action::Filter);
    for character in ['a', 'b'] {
        app.filter_key(KeyEvent::new(KeyCode::Char(character), KeyModifiers::NONE));
    }
    let terminal = message(&app, 30);
    assert_eq!(row(&terminal).trim_end(), " /ab");
    assert_ne!(
        terminal.backend().buffer()[(1, 0)].fg,
        frame::alert().fg.unwrap_or_default()
    );
    assert!(text(&bar(&mut app, 100)).starts_with(" FILTER "));
}

#[test]
fn the_message_row_shows_the_command_line_and_the_tab_names() {
    let mut app = App::new(Store::default(), 2);
    app.apply(Action::CommandLine);
    app.command_key(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::NONE));
    assert_eq!(row(&message(&app, 30)).trim_end(), " :d");
    app.command_key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE));
    app.command_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
    let line = row(&message(&app, 30));
    assert!(line.starts_with(" :"), "{line:?}");
    assert!(line.trim_end().ends_with("delete  help"), "{line:?}");
    assert!(text(&bar(&mut app, 100)).starts_with(" COMMAND "));
}

#[test]
fn a_prefix_key_shows_its_second_keys_in_the_bar() {
    let mut app = App::new(Store::default(), 2);
    app.keys
        .action(KeyEvent::new(KeyCode::Char('o'), KeyModifiers::NONE));
    let line = text(&bar(&mut app, 100));
    assert!(line.contains("o:  b browser"), "{line:?}");
    app.keys
        .action(KeyEvent::new(KeyCode::Char('z'), KeyModifiers::NONE));
    let line = text(&bar(&mut app, 100));
    assert!(line.contains("z:  d downloads"), "{line:?}");
}

#[test]
fn the_delete_question_names_its_own_answer() {
    let mut app = in_mode(Mode::Normal);
    app.overlay = Some(Overlay::Confirm(Question::Delete(
        crate::model::ChannelId::new("UC1"),
    )));
    let line = text(&bar(&mut app, 100));
    assert!(line.contains("y deletes  other key cancels"), "{line:?}");
}

#[test]
fn a_long_message_is_cut_with_an_ellipsis() {
    let mut app = App::new(Store::default(), 2);
    app.status.text = "one two three four five six".to_owned();
    assert_eq!(row(&message(&app, 12)), " one two t… ");
}
