//! The two bottom rows, as in schnattr. The status bar is the status line of vim: the mode
//! block, the hint of the mode in the center, and at the right the entry of the grid, the
//! unwatched total and the date and time. Under it, the message row shows the filter input,
//! the question or the status text. Parts are set apart by two spaces, never by a divider.

use chrono::{Local, NaiveDateTime};
use ratatui::{
    Frame,
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Paragraph, Widget as _},
};
use unicode_width::{UnicodeWidthChar as _, UnicodeWidthStr as _};

use super::{NARROW_BELOW, channels};
use crate::tui::app::{App, Mode};

/// Separates the parts of the hint and the groups at the right edge: room, no divider.
const SEPARATOR: &str = "  ";

/// How many cells of the entry name the right edge shows.
const NAME_CELLS: usize = 40;

/// The status bar in the current local time.
pub(super) fn draw_bar(frame: &mut Frame<'_>, app: &App, area: Rect) {
    render_bar(frame.buffer_mut(), app, area, Local::now().naive_local());
}

/// The bar, left to right: the mode block, the hint centered in the free room, the right edge.
/// The right edge gives up its groups from the left when the hint does not fit whole, and keeps
/// the time whole as long as the bar has room.
fn render_bar(buffer: &mut Buffer, app: &App, area: Rect, now: NaiveDateTime) {
    let mode = app.mode();
    let block = mode_block(mode, area.width);
    let width = usize::from(area.width).saturating_sub(block.width());
    let hint = hint(mode);
    let middle_full = padded(&hint.join(SEPARATOR)).width();
    let groups = right_groups(app, now);
    let time = groups.last().map_or(0, |group| padded(group).width());
    let right = fit_right(
        groups,
        width.saturating_sub(middle_full).max(time).min(width),
    );
    let middle = fit_parts(hint, width.saturating_sub(right.width()));
    // The hint sits in the center of what the sides leave.
    let free = width
        .saturating_sub(right.width())
        .saturating_sub(middle.width());
    let spans = vec![
        block,
        Span::raw(" ".repeat(free / 2)),
        Span::raw(middle),
        Span::raw(" ".repeat(free - free / 2)),
        Span::styled(right, Style::new().fg(Color::White)),
    ];
    Paragraph::new(Line::from(spans))
        .style(ground())
        .render(area, buffer);
}

/// The message row, as the omnibox of schnattr while nothing is typed: the filter input, the
/// question, else the download progress, the error and the status text. An error is red, a
/// notice has the default text color.
pub(super) fn draw_message(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let status = &app.status;
    let style = if status.error.is_some() && status.question.is_none() {
        Style::new().fg(Color::Red)
    } else {
        Style::new()
    };
    let text = status
        .left(app.queue.len())
        .lines()
        .collect::<Vec<_>>()
        .join(" ");
    let width = usize::from(area.width).saturating_sub(1);
    let line = Line::from(vec![
        Span::raw(" "),
        Span::styled(truncate(&text, width), style),
    ]);
    frame.render_widget(Paragraph::new(line), area);
}

/// The ground of the bar, as the status line of vim: the black of the palette, which a theme
/// sets a step above the background, with the secondary text color on it.
fn ground() -> Style {
    Style::new().fg(Color::Gray).bg(Color::Black)
}

/// The color of the mode block, from the families of schnattr: the accent for NORMAL, the
/// selection blue for the filter, the error red for a question and the hint cyan for the
/// windows. Only the normal palette, so the theme of the terminal picks the shades.
fn mode_color(mode: Mode) -> Color {
    match mode {
        Mode::Normal => Color::Red,
        Mode::Filter => Color::Blue,
        Mode::Confirm => Color::LightRed,
        Mode::Help | Mode::Downloads => Color::LightCyan,
    }
}

/// The mode block: the background color of the terminal on the mode color (bold reverse
/// video), one space of padding, one letter on a narrow screen.
fn mode_block(mode: Mode, width: u16) -> Span<'static> {
    let text = if width < NARROW_BELOW {
        format!(" {} ", mode.letter())
    } else {
        format!(" {} ", mode.name())
    };
    // The ground of the bar must not show through the reversed block.
    Span::styled(
        text,
        Style::new()
            .fg(mode_color(mode))
            .bg(Color::Reset)
            .add_modifier(Modifier::REVERSED | Modifier::BOLD),
    )
}

/// The parts of the hint: the keys of the mode and what they do.
fn hint(mode: Mode) -> &'static [&'static str] {
    match mode {
        Mode::Normal => &[],
        Mode::Filter => &["enter keeps", "esc clears"],
        Mode::Confirm => &["y marks all", "other key cancels"],
        Mode::Help => &["any key closes"],
        Mode::Downloads => &["j k select", "c cancels", "esc closes"],
    }
}

/// A group of the bar: one space on each side.
fn padded(text: &str) -> String {
    if text.is_empty() {
        String::new()
    } else {
        format!(" {text} ")
    }
}

/// The parts as they fit `room`: the last parts go first, then the rest is cut.
fn fit_parts(parts: &[&str], room: usize) -> String {
    let inner = room.saturating_sub(2);
    let mut kept = parts.len();
    while kept > 1 && parts[..kept].join(SEPARATOR).width() > inner {
        kept -= 1;
    }
    let text = parts[..kept].join(SEPARATOR);
    if text.is_empty() || inner == 0 {
        return String::new();
    }
    padded(&truncate(&text, inner))
}

/// The groups at the right edge as they fit `room`: the first groups go first, and the last
/// one (the time) stays, cut if it must.
fn fit_right(mut groups: Vec<String>, room: usize) -> String {
    while groups.len() > 1 && padded(&groups.join(SEPARATOR)).width() > room {
        groups.remove(0);
    }
    let inner = room.saturating_sub(2);
    if inner == 0 {
        return String::new();
    }
    padded(&truncate(&groups.join(SEPARATOR), inner))
}

/// The right edge: the entry that the grid shows, the unwatched total over all channels, the
/// date and the time.
fn right_groups(app: &App, now: NaiveDateTime) -> Vec<String> {
    let mut groups = Vec::with_capacity(3);
    let entry = channels::entry(app, app.channel_cursor);
    groups.push(truncate(entry.name, NAME_CELLS));
    let unwatched: usize = app.store.feeds.iter().map(|feed| app.unwatched(feed)).sum();
    if unwatched > 0 {
        groups.push(format!("{unwatched} unwatched"));
    }
    groups.push(now.format("%a %-d %b %H:%M").to_string());
    groups
}

/// The text in at most `width` cells. A cut text ends in `…`, so the reader sees that text is
/// missing. Unlike `format::cut`, this keeps the spaces between the parts.
fn truncate(text: &str, width: usize) -> String {
    if text.width() <= width {
        return text.to_owned();
    }
    if width == 0 {
        return String::new();
    }
    let mut kept = String::new();
    let mut used = 0;
    for character in text.chars() {
        let character_width = character.width().unwrap_or(0);
        if used + character_width + 1 > width {
            break;
        }
        kept.push(character);
        used += character_width;
    }
    kept.push('…');
    kept
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use ratatui::{Terminal, backend::TestBackend, buffer::Cell};

    use super::*;
    use crate::{
        model::VideoId,
        store::Store,
        tui::{
            app::{PINNED, tests::feed},
            keys::Action,
        },
    };

    /// Wednesday, 5 November 2025, 17:42.
    fn now() -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2025, 11, 5)
            .and_then(|date| date.and_hms_opt(17, 42, 0))
            .unwrap()
    }

    fn bar(app: &App, width: u16) -> Buffer {
        let area = Rect::new(0, 0, width, 1);
        let mut buffer = Buffer::empty(area);
        render_bar(&mut buffer, app, area, now());
        buffer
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
            Mode::Filter => app.filtering = true,
            Mode::Confirm => app.pending_marks = Some(vec![VideoId::new("v")]),
            Mode::Help => app.help = true,
            Mode::Downloads => app.downloads_window = Some(0),
        }
        assert_eq!(app.mode(), mode);
        app
    }

    const MODES: [(Mode, &str, char, Color); 5] = [
        (Mode::Normal, "NORMAL", 'N', Color::Red),
        (Mode::Filter, "FILTER", 'F', Color::Blue),
        (Mode::Confirm, "CONFIRM", '?', Color::LightRed),
        (Mode::Help, "HELP", 'H', Color::LightCyan),
        (Mode::Downloads, "DOWNLOADS", 'D', Color::LightCyan),
    ];

    #[test]
    fn each_mode_has_its_block_in_its_color() {
        for (mode, name, _, color) in MODES {
            let buffer = bar(&in_mode(mode), 100);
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
            let buffer = bar(&in_mode(mode), NARROW_BELOW - 1);
            assert!(text(&buffer).starts_with(&format!(" {letter}  ")), "{name}");
            assert_eq!(buffer[(1, 0)].fg, color, "{name}");
        }
        let buffer = bar(&in_mode(Mode::Normal), NARROW_BELOW);
        assert!(text(&buffer).starts_with(" NORMAL "));
    }

    #[test]
    fn the_hint_sits_in_the_center_of_the_free_room() {
        let buffer = bar(&in_mode(Mode::Filter), 100);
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
            (Mode::Confirm, Some("y marks all  other key cancels")),
            (Mode::Help, Some("any key closes")),
            (Mode::Downloads, Some("j k select  c cancels  esc closes")),
        ] {
            let line = text(&bar(&in_mode(mode), 100));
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
        let line = text(&bar(&app, 100));
        assert!(
            line.ends_with(" Alpha  3 unwatched  Wed 5 Nov 17:42 "),
            "{line:?}"
        );
        app.filtering = true;
        let line = text(&bar(&app, 66));
        assert!(line.ends_with(" 3 unwatched  Wed 5 Nov 17:42 "), "{line:?}");
        assert!(!line.contains("Alpha"), "{line:?}");
        assert!(line.contains("enter keeps  esc clears"), "{line:?}");
        let line = text(&bar(&app, 60));
        assert!(line.ends_with(" Wed 5 Nov 17:42 "), "{line:?}");
        assert!(!line.contains("unwatched"), "{line:?}");
        assert!(line.contains("enter keeps  esc clears"), "{line:?}");
        // The hint gives way before the time.
        let line = text(&bar(&app, 30));
        assert!(line.ends_with(" Wed 5 Nov 17:42 "), "{line:?}");
    }

    #[test]
    fn the_right_edge_names_the_entry_and_hides_a_zero_total() {
        let mut app = alpha();
        app.channel_cursor = 0;
        assert!(text(&bar(&app, 100)).contains(" All  3 unwatched  "));
        app.channel_cursor = 1;
        assert!(text(&bar(&app, 100)).contains(" Unwatched  3 unwatched  "));
        app.store
            .watched
            .extend((0..3).map(|index| VideoId::new(format!("UC1-{index}"))));
        let line = text(&bar(&app, 100));
        assert!(line.ends_with(" Unwatched  Wed 5 Nov 17:42 "), "{line:?}");
    }

    #[test]
    fn the_bar_has_its_own_ground() {
        let buffer = bar(&in_mode(Mode::Normal), 100);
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
        assert_eq!(terminal.backend().buffer()[(1, 0)].fg, Color::Reset);
        app.status.error = Some("download failed".to_owned());
        let terminal = message(&app, 30);
        assert_eq!(row(&terminal).trim_end(), " download failed");
        assert_eq!(terminal.backend().buffer()[(1, 0)].fg, Color::Red);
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
        assert_ne!(terminal.backend().buffer()[(1, 0)].fg, Color::Red);
        assert!(text(&bar(&app, 100)).starts_with(" FILTER "));
    }

    #[test]
    fn a_long_message_is_cut_with_an_ellipsis() {
        let mut app = App::new(Store::default(), 2);
        app.status.text = "one two three four five six".to_owned();
        assert_eq!(row(&message(&app, 12)), " one two th…");
    }
}
