//! The two bottom rows. The status bar works as the status line of vim. It shows the
//! mode block and, in the center, the hint of the mode. At the right, it shows the entry of the
//! grid, the unwatched total and the date and time. Under it, the message row shows the filter
//! input, the question or the status text. Two spaces separate the parts, never a divider.

use chrono::{Local, NaiveDateTime};
use ratatui::{
    Frame,
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Paragraph, Widget as _},
};
use unicode_width::UnicodeWidthStr as _;

use super::{NARROW_BELOW, channels};
use crate::tui::{
    app::{App, Mode},
    format::truncate,
};

/// Separates the parts of the hint and the groups at the right edge: room, no divider.
const SEPARATOR: &str = "  ";

/// How many cells of the entry name the right edge shows.
const NAME_CELLS: usize = 40;

/// The status bar in the current local time.
pub(super) fn draw_bar(frame: &mut Frame<'_>, app: &App, area: Rect) {
    render_bar(frame.buffer_mut(), app, area, Local::now().naive_local());
}

/// The bar, left to right: the mode block, the hint centered in the free room, the right edge.
/// If the hint does not fit whole, the right edge gives up its groups from the left. The right
/// edge keeps the time whole as long as the bar has room.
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

/// The message row shows the filter input or the question. Else it shows the download progress
/// with the error or with the status text. An error is red. A notice has the default text color.
pub(super) fn draw_message(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let status = &app.status;
    let style = if status.error.is_some() && status.question.is_none() {
        Style::new().fg(Color::Red)
    } else {
        Style::new()
    };
    let text = status
        .left(app.downloads.queue.len())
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

/// The ground of the bar, as the status line of vim: the black of the palette with the secondary
/// text color on it. A theme sets this black a step above the background.
fn ground() -> Style {
    Style::new().fg(Color::Gray).bg(Color::Black)
}

/// The color of the mode block tells the mode at a glance. NORMAL gets the accent, the
/// filter gets the selection blue, a question gets the error red and the windows get the hint
/// cyan. The colors come only from the normal palette, so the theme of the terminal picks the
/// shades.
fn mode_color(mode: Mode) -> Color {
    match mode {
        Mode::Normal => Color::Red,
        Mode::Filter => Color::Blue,
        Mode::Confirm => Color::LightRed,
        Mode::Help | Mode::Downloads => Color::LightCyan,
    }
}

/// The mode block: the background color of the terminal on the mode color (bold reverse
/// video). The block has one space of padding. On a narrow screen, it shows one letter.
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

/// The parts as they fit `room`: the last parts go first, then the function cuts the rest.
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
/// one (the time) stays. If the time does not fit, the function cuts it.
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

#[cfg(test)]
mod tests;
