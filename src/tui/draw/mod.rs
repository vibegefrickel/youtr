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
};

pub(crate) use pictures::Pictures;

use crate::tui::{
    app::{App, Mode, Overlay, PINNED, Pane},
    frame::{self, lines::rule},
    help,
    mouse::ScreenLayout,
};

/// The rows of the pinned entries and of the line under them.
#[expect(
    clippy::cast_possible_truncation,
    reason = "PINNED is 2, and a const context has no try_from"
)]
const PINNED_ROWS: u16 = PINNED as u16 * 2 + 1;

/// The channel pane and the video pane, and what frames them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Panes {
    /// The areas for the content. In the maximal layout, they are inside the boxes.
    channels: Rect,
    videos: Rect,
    border: Border,
}

/// The frame of the panes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Border {
    /// The minimal layout: one line between the panes.
    Line,
    /// The maximal layout: the channel box and the video box. A hidden list has no box.
    Boxes { channels: Rect, videos: Rect },
}

/// One frame. The scroll, the half-page keys and the mouse depend on the terminal size. For
/// this reason, the draw also stores the visible rows and the screen areas in the app.
pub(crate) fn draw(frame: &mut Frame<'_>, app: &mut App, pictures: &mut dyn Pictures) {
    let [main, bar, message] = Layout::vertical([
        Constraint::Min(0),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(frame.area());
    app.unwatched_total = app.unwatched_all().count();
    // Kitty draws pictures above the text, so the help screen and the downloads window put
    // them under the cells, and the ground of the box covers the pictures under it.
    if matches!(app.mode(), Mode::Help | Mode::Downloads) {
        pictures.cover();
    }
    let panes = draw_panes(
        frame.buffer_mut(),
        app.panes.layout(),
        app.pane,
        main,
        app.panes.list_shown(),
    );
    let (channels, videos) = (panes.channels, panes.videos);
    app.mouse.layout = ScreenLayout {
        screen: frame.area(),
        channels,
        videos,
        ..ScreenLayout::default()
    };
    channels::draw_channels(frame, app, pictures, channels);
    let shown = app.videos();
    let grid_area = header::draw_header(frame, app, &shown, pictures, videos);
    let drawn = grid::draw_videos(frame, app, &shown, pictures, grid_area);
    app.grid_rows = drawn.rows;
    app.video_scroll = drawn.scroll;
    app.mouse.layout.cells = drawn.cells;
    let buffer = frame.buffer_mut();
    let pinned_rule = pinned_rule_row(channels);
    if let Some(y) = pinned_rule {
        rule(
            buffer,
            Rect {
                y,
                height: 1,
                ..channels
            },
        );
    }
    let inactive = match app.pane {
        Pane::Channels => videos,
        Pane::Videos => channels,
    };
    frame::dim_pane(buffer, Some(inactive));
    // A tiny video pane has no header and no rule to join.
    let header_rule = (grid_area.y > videos.y).then(|| grid_area.y - 1);
    join_rules(buffer, &panes, app.pane, pinned_rule, header_rule);
    status::draw_bar(frame, app, bar);
    status::draw_message(frame, app, message);
    if app.mode() == Mode::Help {
        help::draw(frame, app.overlay == Some(Overlay::Commands));
    } else if app.mode() == Mode::Downloads {
        downloads::draw_downloads(frame, app);
    }
}

/// Splits `area` into the two panes and draws their frame: the line of the minimal layout or
/// the titled boxes of the maximal layout. The box of the pane with the focus takes the accent.
pub(super) fn draw_panes(
    buffer: &mut Buffer,
    layout: frame::Layout,
    focus: Pane,
    area: Rect,
    list_shown: bool,
) -> Panes {
    if layout == frame::Layout::Minimal {
        let (channels, split, videos) = frame::split(area, list_shown);
        frame::divider(buffer, split);
        return Panes {
            channels,
            videos,
            border: Border::Line,
        };
    }
    let (channel_box, video_box) = frame::split_boxed(area, list_shown);
    let channels_active = list_shown && focus == Pane::Channels;
    let videos = frame::pane_box(buffer, video_box, "Videos", !channels_active);
    let channels = if list_shown {
        frame::pane_box(buffer, channel_box, "Channels", channels_active)
    } else {
        Rect::default()
    };
    Panes {
        channels,
        videos,
        border: Border::Boxes {
            channels: channel_box,
            videos: video_box,
        },
    }
}

/// The row of the line under the pinned entries. Only a channel pane with room for it has
/// this line.
fn pinned_rule_row(channels: Rect) -> Option<u16> {
    (!channels.is_empty() && !channels::is_compact(channels.height))
        .then(|| channels.y + PINNED_ROWS - 1)
}

/// In the maximal layout, the line under the pinned entries and the rule under the header meet
/// the sides of their box (`├────┤`). It runs after the dim, so the joined row keeps the color
/// of the border.
fn join_rules(
    buffer: &mut Buffer,
    panes: &Panes,
    focus: Pane,
    pinned_rule: Option<u16>,
    header_rule: Option<u16>,
) {
    let Border::Boxes { channels, videos } = panes.border else {
        return;
    };
    let channels_active = !channels.is_empty() && focus == Pane::Channels;
    if let Some(y) = pinned_rule {
        frame::join_rule(buffer, channels, y, channels_active);
    }
    if let Some(y) = header_rule {
        frame::join_rule(buffer, videos, y, !channels_active);
    }
}
