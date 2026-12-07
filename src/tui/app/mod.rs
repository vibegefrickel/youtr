//! The state of the TUI. Nothing here touches the terminal, the network or the disk, so the
//! tests drive it with plain values.

mod command;
mod download_window;
mod downloads;
mod filter;
mod lists;
mod marks;
mod navigation;
mod status;
#[cfg(test)]
pub(crate) mod tests;

use std::collections::HashSet;

use tuilibr::text_field::TextField;

use crate::{
    model::{ChannelFeed, ChannelId, VideoId},
    store::Store,
    tui::{
        frame::{Layout, Panes},
        keys::{Action, KeyMap},
        mouse::MouseState,
    },
};

pub(crate) use command::{COMMANDS, CommandLine};
pub(crate) use download_window::WindowCursor;
pub(crate) use downloads::{Downloads, Running};
pub(crate) use status::{Mode, Overlay, Question, Status};

/// The `All` grid stops here, so a long channel list keeps the grid fast.
const ALL_LIMIT: usize = 200;
/// More columns make a thumbnail too small to read.
pub(crate) const MAX_COLUMNS: usize = 6;
/// The entries above the line of the channel pane: `All`, then `Unwatched`.
pub(crate) const PINNED: usize = 2;
/// The channel pane index of `Unwatched`.
pub(crate) const UNWATCHED: usize = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pane {
    Channels,
    Videos,
}

/// Work that the app state cannot do itself. The session runs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Command {
    Quit,
    Refresh,
    Open(VideoId),
    /// A watched video loses its file.
    Marked {
        video: VideoId,
        watched: bool,
    },
    /// The confirmed `W`. Each video loses its file.
    MarkedAll(Vec<VideoId>),
    Stream(VideoId),
    /// The new grid columns, to keep for the next start.
    GridColumns(usize),
    Browse(String),
    Copy(String),
    /// The `x` of the downloads window on a running download: yt-dlp stops.
    CancelDownload(VideoId),
    /// The confirmed `:delete`: the channel leaves `channels.toml`.
    DeleteChannel(ChannelId),
}

/// How the channel pane lists its entries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChannelList {
    /// The pinned entries stay on top, and only the channels below them scroll.
    Split,
    /// The pane is short, so the pinned entries scroll with the channels.
    Compact,
}

pub(crate) struct App {
    pub(crate) store: Store,
    pub(crate) pane: Pane,
    /// The channel ids in display order. Channel pane entry `n` is `order[n - PINNED]`.
    pub(crate) order: Vec<ChannelId>,
    pub(crate) channel_cursor: usize,
    /// The first channel below the pinned entries on the screen. In a short pane, it is the
    /// first entry of the whole list, and the pinned entries count too.
    pub(crate) channel_scroll: usize,
    /// The pane is too short for the pinned entries and one channel, so the whole list scrolls.
    pub(crate) channel_list: ChannelList,
    pub(crate) video_cursor: usize,
    /// The first grid row on the screen.
    pub(crate) video_scroll: usize,
    pub(crate) columns: usize,
    /// The columns of the config, for `0`.
    pub(crate) default_columns: usize,
    /// The channel entries and the grid rows that the last draw had room for.
    pub(crate) channel_rows: usize,
    pub(crate) grid_rows: usize,
    /// The count of `unwatched_all` for one frame. The draw sets it first, so the pinned
    /// entries, the header and the bar share one pass over all videos.
    pub(crate) unwatched_total: usize,
    pub(crate) status: Status,
    pub(crate) refreshing: bool,
    pub(crate) downloads: Downloads,
    /// What takes the keys before the panes. `None` while the panes take them.
    pub(crate) overlay: Option<Overlay>,
    /// The `/` filter. The channel list shows only the names that contain it.
    pub(crate) filter: TextField,
    /// Premieres, live streams and videos for members first. The grid hides them until the
    /// next start.
    pub(crate) not_out_yet: HashSet<VideoId>,
    pub(crate) mouse: MouseState,
    /// The layout of this run and the channel list: the config value at the start, then `B` and
    /// `Ctrl-B`.
    pub(crate) panes: Panes,
    /// The key map with its pending prefix, so the bar can name the second keys.
    pub(crate) keys: KeyMap,
}

impl App {
    /// Starts on `All`, because that grid shows something before the user picks a channel.
    pub(crate) fn new(store: Store, columns: u16) -> Self {
        let columns = usize::from(columns).clamp(1, MAX_COLUMNS);
        let mut app = Self {
            store,
            pane: Pane::Channels,
            order: Vec::new(),
            channel_cursor: 0,
            channel_scroll: 0,
            channel_list: ChannelList::Split,
            video_cursor: 0,
            video_scroll: 0,
            columns,
            default_columns: columns,
            channel_rows: 1,
            grid_rows: 1,
            unwatched_total: 0,
            status: Status::default(),
            refreshing: false,
            downloads: Downloads::default(),
            overlay: None,
            not_out_yet: HashSet::new(),
            filter: TextField::default(),
            mouse: MouseState::default(),
            panes: Panes::new(Layout::Maximal, true),
            keys: KeyMap::default(),
        };
        app.refresh_order();
        app
    }

    /// The URL for `o b` and `y`: the video in the grid, the channel in the channel pane. The
    /// pinned entries have none.
    fn cursor_url(&self) -> Option<String> {
        match self.pane {
            Pane::Videos => self.selected_video().map(|video| video.id.url()),
            Pane::Channels => self.selected_channel().map(ChannelId::url),
        }
    }

    pub(crate) fn merge(&mut self, feed: ChannelFeed) {
        self.keep_selection(|app| {
            app.store.merge(feed);
        });
    }

    /// A premiere, a live stream or a video for the members first leaves the grid, the counts
    /// and the queue until the next start.
    pub(crate) fn hide_not_out_yet(&mut self, video: VideoId) {
        self.keep_selection(|app| {
            app.downloads.forget(std::slice::from_ref(&video));
            app.not_out_yet.insert(video);
        });
    }

    /// Runs `change` and sorts the channels again. The cursors stay on the same channel and the
    /// same video. When the channel moves in the list, they stay too.
    fn keep_selection(&mut self, change: impl FnOnce(&mut Self)) {
        let channel = self.selected_channel().cloned();
        let video = self.selected_video().map(|video| video.id.clone());
        change(self);
        self.refresh_order();
        self.channel_cursor = match channel {
            Some(channel) => self
                .order
                .iter()
                .position(|known| *known == channel)
                .map_or(0, |index| index + PINNED),
            None => self.channel_cursor.min(PINNED - 1),
        };
        let videos = self.videos();
        let last = videos.len().saturating_sub(1);
        self.video_cursor = match video {
            Some(video) => match videos.iter().position(|known| known.id == video) {
                Some(index) => index,
                // A hidden video: the next one takes its place. A pushed-out video: the end.
                None if self.not_out_yet.contains(&video) => self.video_cursor,
                None => last,
            },
            None => self.video_cursor,
        }
        .min(last);
    }

    /// `Ctrl-B` hides the channel list and gives the focus to the videos, or shows the list.
    const fn toggle_list(&mut self) {
        self.panes.toggle_list();
        if !self.panes.list_shown() {
            self.pane = Pane::Videos;
        }
    }

    /// The focus goes to the channel list, and a hidden list shows again.
    pub(crate) const fn focus_channels(&mut self) {
        self.pane = Pane::Channels;
        self.panes.show_list();
    }

    /// Gives the action its meaning in the current pane.
    pub(crate) fn apply(&mut self, action: Action) -> Option<Command> {
        match &self.overlay {
            // The help screen takes the next key, whatever it is.
            Some(Overlay::Help | Overlay::Commands) => {
                self.overlay = None;
                return None;
            }
            Some(Overlay::Downloads(_)) => return self.apply_download_window(action),
            _ => {}
        }
        // The session answers the keys of a question. A mouse click reaches this branch as
        // `Action::Back` and cancels.
        if matches!(self.overlay, Some(Overlay::Confirm(_))) {
            return self.answer_question(false);
        }
        match action {
            Action::Help => {
                self.overlay = Some(Overlay::Help);
                None
            }
            Action::Downloads => {
                self.overlay = Some(Overlay::Downloads(WindowCursor::default()));
                None
            }
            Action::ZoomIn | Action::ZoomOut | Action::ZoomReset => self.zoom(action),
            Action::ToggleLayout => {
                // The config file keeps its own value.
                self.panes.toggle_layout();
                None
            }
            Action::ToggleList => {
                self.toggle_list();
                None
            }
            Action::MarkAllWatched => {
                self.ask_mark_all();
                None
            }
            Action::Filter => {
                self.start_filter();
                None
            }
            Action::CommandLine => {
                self.start_command();
                None
            }
            Action::OpenInBrowser => self.cursor_url().map(Command::Browse),
            Action::Yes => self.cursor_url().map(Command::Copy),
            Action::Quit => Some(Command::Quit),
            Action::Refresh => Some(Command::Refresh),
            _ => match self.pane {
                Pane::Channels => self.apply_channels(action),
                Pane::Videos => self.apply_videos(action),
            },
        }
    }
}
