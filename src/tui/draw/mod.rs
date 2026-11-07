//! The screen: the channel pane and the thumbnail grid, beside each other or stacked, and the
//! status bar and the message row at the bottom.

mod channels;
mod downloads;
mod grid;
mod header;
mod pictures;
mod status;
#[cfg(test)]
pub(crate) mod tests;

use ratatui::{
    Frame,
    buffer::Buffer,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
};

pub(crate) use pictures::Pictures;

use crate::tui::{
    app::{App, Mode, PINNED, Pane},
    help,
    mouse::ScreenLayout,
};

/// Below this width, the channel pane sits above the grid instead of beside it.
const NARROW_BELOW: u16 = 60;
/// The channel pane has at least this width, so an entry shows a name and an age. Half the
/// screen is the limit, so from 60 to 71 columns the pane is narrower.
const CHANNEL_PANE_MIN_WIDTH: u16 = 36;
/// The rows of the pinned entries and of the line under them.
const PINNED_ROWS: u16 = PINNED as u16 * 2 + 1;

/// One frame. The scroll, the half-page keys and the mouse depend on the terminal size. For
/// this reason, the draw also stores the visible rows and the screen areas in the app.
pub(crate) fn draw(frame: &mut Frame<'_>, app: &mut App, pictures: &mut dyn Pictures) {
    let [main, bar, message] = Layout::vertical([
        Constraint::Min(0),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(frame.area());
    let (channels, split, videos) = split(main);
    // Kitty draws pictures above the text, so the help screen and the downloads window hide
    // them all.
    let overlay = matches!(app.mode(), Mode::Help | Mode::Downloads);
    let mut hidden = pictures::Hidden(pictures);
    let pictures: &mut dyn Pictures = if overlay { &mut hidden } else { hidden.0 };
    app.mouse.layout = ScreenLayout {
        screen: frame.area(),
        channels,
        videos,
        ..ScreenLayout::default()
    };
    channels::draw_channels(frame, app, pictures, channels);
    let (header_rule, grid_area) = header::draw_header(frame, app, pictures, videos);
    grid::draw_videos(frame, app, pictures, grid_area);
    let separator = (!channels::is_compact(channels.height)).then(|| Rect {
        y: channels.y + PINNED_ROWS - 1,
        height: 1,
        ..channels
    });
    let lines = Lines {
        split,
        separator,
        header_rule,
    };
    draw_lines(frame, &lines);
    dim_pane(frame.buffer_mut(), app.pane, channels, videos);
    status::draw_bar(frame, app, bar);
    status::draw_message(frame, app, message);
    if app.mode() == Mode::Help {
        help::draw(frame);
    } else if app.mode() == Mode::Downloads {
        downloads::draw_downloads(frame, app);
    }
}

/// Where the line between the panes is, and how the panes sit.
#[derive(Clone, Copy)]
enum Split {
    /// The channel pane is left of the grid. The area is the vertical divider.
    Beside(Rect),
    /// The channel pane is above the grid. The area is the horizontal line.
    Above(Rect),
}

/// Three tenths of the width, at least 36 columns, but never more than half of the width.
fn channel_width(total: u16) -> u16 {
    let share = u16::try_from(u32::from(total) * 3 / 10).unwrap_or(u16::MAX);
    share.max(CHANNEL_PANE_MIN_WIDTH).min(total / 2)
}

/// The panes and their line, so a narrow screen stacks them and a wide screen puts them beside
/// each other.
fn split(main: Rect) -> (Rect, Split, Rect) {
    if main.width < NARROW_BELOW {
        let [channels, line, videos] = Layout::vertical([
            Constraint::Length(main.height / 3),
            Constraint::Length(1),
            Constraint::Min(1),
        ])
        .areas(main);
        return (channels, Split::Above(line), videos);
    }
    let [channels, divider, videos] = Layout::horizontal([
        Constraint::Length(channel_width(main.width)),
        Constraint::Length(1),
        // The channel pane takes at most half, so the grid always keeps the other half.
        Constraint::Min(1),
    ])
    .areas(main);
    (channels, Split::Beside(divider), videos)
}

/// The lines of one frame besides the text.
struct Lines {
    split: Split,
    /// The line under the pinned entries. Only a channel pane with room for it has this line.
    separator: Option<Rect>,
    /// The line under the header of the grid.
    header_rule: Option<Rect>,
}

/// The line between the panes, the line under the pinned entries and the line under the
/// header. The status bar ends the lines at the bottom. Every line is plain and dim and has no
/// joints, because the dimmed pane shows the focus, not the lines.
fn draw_lines(frame: &mut Frame<'_>, lines: &Lines) {
    let buffer = frame.buffer_mut();
    for row in [lines.separator, lines.header_rule].into_iter().flatten() {
        draw_row(buffer, row, "─");
    }
    match lines.split {
        Split::Beside(divider) => {
            for y in divider.top()..divider.bottom() {
                draw_row(buffer, Rect { y, ..divider }, "│");
            }
        }
        Split::Above(line) => draw_row(buffer, line, "─"),
    }
}

/// One row of `symbol` over the whole width of the area, in the dim style of the lines.
fn draw_row(buffer: &mut Buffer, area: Rect, symbol: &str) {
    let style = Style::new().fg(Color::DarkGray);
    for column in area.left()..area.right() {
        if let Some(cell) = buffer.cell_mut((column, area.y)) {
            cell.set_symbol(symbol).set_style(style);
        }
    }
}

/// The selected row in the focused pane. The ground is the theme accent of the active herdr tab
/// (palette slot 7, `Color::Gray`), so youtr looks like the multiplexer around it. The text
/// has the dark surface color (slot 0). The style uses the palette slots, not an RGB value, so
/// every terminal theme keeps its own colors.
pub(super) fn selection() -> Style {
    Style::new().bg(Color::Gray).fg(Color::Black)
}

/// The pane without the focus is faint, so the eye finds the focus without a frame. Pictures
/// stay bright, because the terminal draws them over the cells.
fn dim_pane(buffer: &mut Buffer, pane: Pane, channels: Rect, videos: Rect) {
    let inactive = match pane {
        Pane::Channels => videos,
        Pane::Videos => channels,
    };
    let faint = Style::new().add_modifier(Modifier::DIM);
    for y in inactive.top()..inactive.bottom() {
        for x in inactive.left()..inactive.right() {
            if let Some(cell) = buffer.cell_mut((x, y)) {
                cell.set_style(faint);
            }
        }
    }
}
