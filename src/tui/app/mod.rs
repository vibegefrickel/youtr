//! The state of the TUI. Nothing here touches the terminal, the network or the disk, so the
//! tests drive it with plain values.

mod download_window;
mod downloads;
mod filter;
mod lists;
mod marks;
mod navigation;
mod status;
#[cfg(test)]
pub(crate) mod tests;

use std::collections::{HashSet, VecDeque};

use crate::{
    model::{ChannelFeed, ChannelId, VideoId},
    store::Store,
    tui::{keys::Action, mouse::MouseState},
};

pub(crate) use downloads::Running;
pub(crate) use status::{Mode, Status};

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
    /// The `c` of the downloads window on a running download: yt-dlp stops.
    CancelDownload(VideoId),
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
    /// The first channel below the pinned entries on the screen. In a short pane, the first
    /// entry of the whole list, pinned entries included.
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
    pub(crate) status: Status,
    pub(crate) refreshing: bool,
    /// The yt-dlp runs, in the order of their start.
    pub(crate) downloads: Vec<Running>,
    /// The cursor of the downloads window (`s`), when it is open.
    pub(crate) downloads_window: Option<usize>,
    /// The ids of the files in the download directory.
    pub(crate) downloaded: HashSet<VideoId>,
    /// The videos of a `W` that waits for its `y`.
    pub(crate) pending_marks: Option<Vec<VideoId>>,
    /// The `/` filter. The channel list shows only the names that contain it.
    pub(crate) filter: String,
    /// The user types the filter, so the letters go into it.
    pub(crate) filtering: bool,
    pub(crate) help: bool,
    /// The videos that wait for yt-dlp, the next one first.
    pub(crate) queue: VecDeque<VideoId>,
    /// The video of `Enter`. Only this download starts mpv when it is done.
    pub(crate) play_after: Option<VideoId>,
    /// The failed downloads. The automatic queue skips them until the next start.
    pub(crate) failed: HashSet<VideoId>,
    /// The cancelled downloads. The automatic queue skips them until the next start.
    pub(crate) cancelled: HashSet<VideoId>,
    /// The videos of `d`, which download without a play afterwards.
    pub(crate) wanted: Vec<VideoId>,
    /// Premieres, live streams and videos for members first. The grid hides them until the
    /// next start.
    pub(crate) not_out_yet: HashSet<VideoId>,
    pub(crate) mouse: MouseState,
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
            status: Status::default(),
            refreshing: false,
            downloads: Vec::new(),
            downloads_window: None,
            downloaded: HashSet::new(),
            pending_marks: None,
            not_out_yet: HashSet::new(),
            filter: String::new(),
            filtering: false,
            help: false,
            queue: VecDeque::new(),
            play_after: None,
            failed: HashSet::new(),
            cancelled: HashSet::new(),
            wanted: Vec::new(),
            mouse: MouseState::default(),
        };
        app.refresh_order();
        app
    }

    /// The URL for `o` and `y`: the video in the grid, the channel in the channel pane. The
    /// pinned entries have none.
    fn cursor_url(&self) -> Option<String> {
        match self.pane {
            Pane::Videos => self.selected_video().map(|video| video.id.url()),
            Pane::Channels => self.selected_channel().map(ChannelId::url),
        }
    }

    pub(crate) fn merge(&mut self, feed: ChannelFeed) {
        self.keep_selection(|app| app.store.merge(feed));
    }

    pub(crate) fn hide_not_out_yet(&mut self, video: VideoId) {
        self.keep_selection(|app| {
            app.not_out_yet.insert(video);
        });
    }

    /// Runs `change` and sorts the channels again. The cursors stay on the same channel and the
    /// same video, also when the channel moves in the list.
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
        let index = video.and_then(|video| videos.iter().position(|known| known.id == video));
        let last = videos.len().saturating_sub(1);
        self.video_cursor = index.unwrap_or(self.video_cursor).min(last);
    }

    /// Gives the action its meaning in the current pane.
    pub(crate) fn apply(&mut self, action: Action) -> Option<Command> {
        // The help screen takes the next key, whatever it is.
        if self.help {
            self.help = false;
            return None;
        }
        if self.downloads_window.is_some() {
            return self.apply_download_window(action);
        }
        // A question takes the next key: `y` confirms it, every other key cancels it.
        if let Some(videos) = self.pending_marks.take() {
            self.status.question = None;
            if action == Action::Yes {
                return Some(self.mark_all(videos));
            }
            "nothing marked".clone_into(&mut self.status.text);
            return None;
        }
        match action {
            Action::Help => {
                self.help = true;
                None
            }
            Action::Downloads => {
                self.downloads_window = Some(0);
                None
            }
            Action::ZoomIn | Action::ZoomOut | Action::ZoomReset => self.zoom(action),
            Action::MarkAllWatched => {
                self.ask_mark_all();
                None
            }
            Action::Filter => {
                self.start_filter();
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
