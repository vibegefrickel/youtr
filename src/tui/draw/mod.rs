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
    layout::{Constraint, Layout, Rect},
};

pub(crate) use pictures::Pictures;

use crate::tui::{
    app::{App, Mode, PINNED, Pane},
    frame::{self, lines::rule},
    help,
    mouse::ScreenLayout,
};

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
    let (channels, split, videos) = frame::split(main, true);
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
    let grid_area = header::draw_header(frame, app, pictures, videos);
    grid::draw_videos(frame, app, pictures, grid_area);
    let buffer = frame.buffer_mut();
    // The line under the pinned entries. Only a channel pane with room for it has this line.
    if !channels::is_compact(channels.height) {
        let separator = Rect {
            y: channels.y + PINNED_ROWS - 1,
            height: 1,
            ..channels
        };
        rule(buffer, separator);
    }
    frame::divider(buffer, split);
    let inactive = match app.pane {
        Pane::Channels => videos,
        Pane::Videos => channels,
    };
    frame::dim_pane(buffer, Some(inactive));
    status::draw_bar(frame, app, bar);
    status::draw_message(frame, app, message);
    if app.mode() == Mode::Help {
        help::draw(frame);
    } else if app.mode() == Mode::Downloads {
        downloads::draw_downloads(frame, app);
    }
}
