//! The screen: the channel pane on the left, the thumbnail grid on the right, the status line
//! at the bottom.

mod channels;
mod grid;
mod pictures;
#[cfg(test)]
pub(crate) mod tests;

use std::cmp::Ordering;

use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Style},
    widgets::Paragraph,
};

pub(crate) use pictures::Pictures;

use crate::tui::{
    app::{App, PINNED, Pane},
    help,
    mouse::ScreenLayout,
};

const CHANNEL_PANE_MIN_WIDTH: u16 = 24;
/// The rows of the pinned entries and of the line under them.
const PINNED_ROWS: u16 = PINNED as u16 * 2 + 1;

/// One frame. The draw also stores the visible rows and the screen areas in the app, because
/// the scroll, the half-page keys and the mouse depend on the terminal size.
pub(crate) fn draw(frame: &mut Frame<'_>, app: &mut App, pictures: &mut dyn Pictures) {
    let [main, rule, status] = Layout::vertical([
        Constraint::Min(0),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(frame.area());
    let channel_width = (main.width * 3 / 10)
        .max(CHANNEL_PANE_MIN_WIDTH)
        .min(main.width / 2);
    let [channels, divider, videos] = Layout::horizontal([
        Constraint::Length(channel_width),
        Constraint::Length(1),
        Constraint::Min(0),
    ])
    .areas(main);
    // Kitty draws pictures above the text, so the help screen hides them all.
    let mut hidden = pictures::Hidden(pictures);
    let pictures: &mut dyn Pictures = if app.help { &mut hidden } else { hidden.0 };
    app.mouse.layout = ScreenLayout {
        screen: frame.area(),
        channels,
        videos,
        ..ScreenLayout::default()
    };
    channels::draw_channels(frame, app, pictures, channels);
    grid::draw_videos(frame, app, pictures, videos);
    let separator = (channels.height > PINNED_ROWS).then(|| Rect {
        y: channels.y + PINNED_ROWS - 1,
        height: 1,
        ..channels
    });
    draw_lines(frame, app.pane, divider, rule, separator);
    draw_status(frame, app, status);
    if app.help {
        help::draw(frame);
    }
}

/// The divider between the panes, the line under the pinned entries and the rule above the
/// status line. A line is yellow next to the focused pane, so the user sees where the keys go.
fn draw_lines(
    frame: &mut Frame<'_>,
    pane: Pane,
    divider: Rect,
    rule: Rect,
    separator: Option<Rect>,
) {
    let buffer = frame.buffer_mut();
    let x = divider.x;
    if let Some(separator) = separator {
        for column in separator.left()..separator.right() {
            if let Some(cell) = buffer.cell_mut((column, separator.y)) {
                cell.set_symbol("─")
                    .set_style(line_style(pane == Pane::Channels));
            }
        }
    }
    for y in divider.top()..divider.bottom() {
        if let Some(cell) = buffer.cell_mut((x, y)) {
            let joint = separator.is_some_and(|separator| separator.y == y);
            cell.set_symbol(if joint { "┤" } else { "│" })
                .set_style(line_style(true));
        }
    }
    for column in rule.left()..rule.right() {
        let (symbol, focused) = match column.cmp(&x) {
            Ordering::Less => ("─", pane == Pane::Channels),
            Ordering::Equal => ("┴", true),
            Ordering::Greater => ("─", pane == Pane::Videos),
        };
        if let Some(cell) = buffer.cell_mut((column, rule.y)) {
            cell.set_symbol(symbol).set_style(line_style(focused));
        }
    }
}

fn line_style(focused: bool) -> Style {
    if focused {
        Style::new().fg(Color::Yellow)
    } else {
        Style::new().fg(Color::DarkGray)
    }
}

/// An error turns the line red. A question shows instead of the error, so it keeps its color.
fn draw_status(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let style = if app.status.error.is_some() && app.status.question.is_none() {
        Style::new().fg(Color::Red)
    } else {
        Style::new()
    };
    frame.render_widget(
        Paragraph::new(app.status.left(app.queue.len())).style(style),
        area,
    );
}
