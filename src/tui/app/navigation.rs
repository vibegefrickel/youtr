//! The cursor moves of the channel pane and the grid, the scroll and the grid size.

use crate::tui::{
    app::{App, ChannelList, Command, MAX_COLUMNS, PINNED, Pane},
    frame,
    keys::Action,
};

impl App {
    pub(super) fn apply_channels(&mut self, action: Action) -> Option<Command> {
        let last = self.order.len() + PINNED - 1;
        let half = (self.channel_rows / 2).max(1);
        let target = match action {
            Action::Down => (self.channel_cursor + 1).min(last),
            Action::Up => self.channel_cursor.saturating_sub(1),
            Action::First => 0,
            Action::Last => last,
            Action::HalfPageDown => (self.channel_cursor + half).min(last),
            Action::HalfPageUp => self.channel_cursor.saturating_sub(half),
            Action::Right | Action::Enter => {
                self.pane = Pane::Videos;
                return None;
            }
            Action::Back if !self.filter.is_empty() => {
                self.clear_filter();
                return None;
            }
            Action::Back => return Some(Command::Quit),
            Action::Left
            | Action::ToggleWatched
            | Action::MarkAllWatched
            | Action::Yes
            | Action::OpenInBrowser
            | Action::Filter
            | Action::CommandLine
            | Action::Stream
            | Action::Help
            | Action::ZoomIn
            | Action::ZoomOut
            | Action::ZoomReset
            | Action::ToggleLayout
            | Action::ToggleList
            | Action::Refresh
            | Action::Download
            | Action::Downloads
            | Action::Cancel
            | Action::Quit => {
                return None;
            }
        };
        self.select_channel(target);
        None
    }

    /// A new entry shows its grid from the top.
    pub(crate) fn select_channel(&mut self, target: usize) {
        if target != self.channel_cursor {
            self.channel_cursor = target;
            self.video_cursor = 0;
            self.video_scroll = 0;
        }
        self.keep_channel_visible();
    }

    pub(super) fn apply_videos(&mut self, action: Action) -> Option<Command> {
        let count = self.videos().len();
        let last = count.saturating_sub(1);
        let columns = self.columns;
        let cursor = self.video_cursor;
        let half = (self.grid_rows / 2).max(1) * columns;
        self.video_cursor = match action {
            Action::Down if cursor / columns < last / columns => (cursor + columns).min(last),
            Action::Up => cursor.checked_sub(columns).unwrap_or(cursor),
            Action::Left if cursor.is_multiple_of(columns) => {
                self.focus_channels();
                cursor
            }
            Action::Left => cursor - 1,
            Action::Right if cursor % columns + 1 < columns => (cursor + 1).min(last),
            Action::First => 0,
            Action::Last => last,
            Action::HalfPageDown => (cursor + half).min(last),
            Action::HalfPageUp => cursor.saturating_sub(half),
            Action::Enter => {
                return self
                    .selected_video()
                    .map(|video| Command::Open(video.id.clone()));
            }
            Action::Stream => {
                return self
                    .selected_video()
                    .map(|video| Command::Stream(video.id.clone()));
            }
            Action::ToggleWatched => return self.toggle_watched(),
            Action::Download => {
                self.queue_selected();
                cursor
            }
            Action::Back => {
                self.focus_channels();
                cursor
            }
            Action::Down
            | Action::Right
            | Action::MarkAllWatched
            | Action::Yes
            | Action::OpenInBrowser
            | Action::Filter
            | Action::CommandLine
            | Action::Help
            | Action::ZoomIn
            | Action::ZoomOut
            | Action::ZoomReset
            | Action::ToggleLayout
            | Action::ToggleList
            | Action::Refresh
            | Action::Downloads
            | Action::Cancel
            | Action::Quit => cursor,
        };
        self.keep_video_visible();
        None
    }

    /// `+` makes the thumbnails larger with one column fewer. `-` makes them smaller with one more.
    pub(super) fn zoom(&mut self, action: Action) -> Option<Command> {
        let columns = match action {
            Action::ZoomIn => self.columns.saturating_sub(1).max(1),
            Action::ZoomOut => (self.columns + 1).min(MAX_COLUMNS),
            _ => self.default_columns,
        };
        if columns == self.columns {
            return None;
        }
        self.columns = columns;
        let plural = if columns == 1 { "" } else { "s" };
        self.status.text = format!("{columns} column{plural}");
        Some(Command::GridColumns(columns))
    }

    /// When videos leave the grid, this keeps the cursor on the last video.
    pub(crate) fn keep_cursor_inside(&mut self) {
        self.video_cursor = self.video_cursor.min(self.videos().len().saturating_sub(1));
    }

    /// The pinned entries stay on top, so the scroll counts the channels below them only. A short
    /// pane scrolls the pinned entries with the channels. A taller pane scrolls back.
    pub(crate) fn keep_channel_visible(&mut self) {
        let (line, lines) = if self.channel_list == ChannelList::Compact {
            (self.channel_cursor, self.order.len() + PINNED)
        } else {
            (self.channel_cursor.saturating_sub(PINNED), self.order.len())
        };
        self.channel_scroll = frame::scroll_to_show(self.channel_scroll, line, self.channel_rows)
            .min(lines.saturating_sub(self.channel_rows));
    }

    pub(crate) const fn keep_video_visible(&mut self) {
        self.video_scroll = self.video_scroll_for(self.grid_rows);
    }

    /// The one rule of the grid scroll: the cursor row stays inside `rows`. The draw adds the
    /// clamp for a taller grid.
    pub(crate) const fn video_scroll_for(&self, rows: usize) -> usize {
        let row = self.video_cursor / self.columns;
        frame::scroll_to_show(self.video_scroll, row, rows)
    }
}
