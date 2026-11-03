//! The state of the TUI. Nothing here touches the terminal, the network or the disk, so the
//! tests drive it with plain values.

mod downloads;
mod filter;
mod marks;
mod navigation;
mod status;
#[cfg(test)]
pub(crate) mod tests;

use std::collections::{HashSet, VecDeque};

use crate::{
    model::{ChannelFeed, ChannelId, Video, VideoId},
    store::{self, Store},
    tui::{keys::Action, mouse::MouseState},
};

pub(crate) use status::Status;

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
    /// Opens the URL in the browser.
    Browse(String),
    /// Copies the URL to the clipboard.
    Copy(String),
}

pub(crate) struct App {
    pub(crate) store: Store,
    pub(crate) pane: Pane,
    /// The channel ids in display order. Channel pane entry `n` is `order[n - PINNED]`.
    pub(crate) order: Vec<ChannelId>,
    pub(crate) channel_cursor: usize,
    /// The first channel below the pinned entries on the screen.
    pub(crate) channel_scroll: usize,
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
    /// The video that yt-dlp downloads now.
    pub(crate) download: Option<VideoId>,
    /// The ids of the files in the download directory.
    pub(crate) downloaded: HashSet<VideoId>,
    /// The videos of a `W` that waits for its `y`.
    pub(crate) pending_marks: Option<Vec<VideoId>>,
    /// The `/` filter. The channel list shows only the names that contain it.
    pub(crate) filter: String,
    /// `true` while the user types the filter.
    pub(crate) filtering: bool,
    /// `true` while the help screen is open.
    pub(crate) help: bool,
    /// The videos that wait for yt-dlp, the next one first.
    pub(crate) queue: VecDeque<VideoId>,
    /// The video of `Enter`. Only this download starts mpv when it is done.
    pub(crate) play_after: Option<VideoId>,
    /// The failed downloads. The automatic queue skips them until the next start.
    pub(crate) failed: HashSet<VideoId>,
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
            video_cursor: 0,
            video_scroll: 0,
            columns,
            default_columns: columns,
            channel_rows: 1,
            grid_rows: 1,
            status: Status::default(),
            refreshing: false,
            download: None,
            downloaded: HashSet::new(),
            pending_marks: None,
            not_out_yet: HashSet::new(),
            filter: String::new(),
            filtering: false,
            help: false,
            queue: VecDeque::new(),
            play_after: None,
            failed: HashSet::new(),
            mouse: MouseState::default(),
        };
        app.refresh_order();
        app
    }

    /// `None` for `All` and `Unwatched`.
    pub(crate) fn selected_channel(&self) -> Option<&ChannelId> {
        self.channel_cursor
            .checked_sub(PINNED)
            .and_then(|index| self.order.get(index))
    }

    pub(crate) fn feed(&self, channel: &ChannelId) -> Option<&ChannelFeed> {
        self.store
            .feeds
            .iter()
            .find(|feed| feed.channel.id == *channel)
    }

    /// The grid of the selected entry, newest first. The feed order is not trusted.
    pub(crate) fn videos(&self) -> Vec<&Video> {
        let mut videos: Vec<&Video> = match self.selected_channel() {
            None => self
                .store
                .feeds
                .iter()
                .flat_map(ChannelFeed::full_length)
                .filter(|video| {
                    self.channel_cursor != UNWATCHED || !self.store.watched.contains(&video.id)
                })
                .collect(),
            Some(channel) => self
                .feed(channel)
                .map(|feed| feed.full_length().collect())
                .unwrap_or_default(),
        };
        videos.retain(|video| !self.not_out_yet.contains(&video.id));
        videos.sort_by_key(|video| std::cmp::Reverse(video.published));
        if self.selected_channel().is_none() {
            videos.truncate(ALL_LIMIT);
        }
        videos
    }

    pub(crate) fn selected_video(&self) -> Option<&Video> {
        self.videos().get(self.video_cursor).copied()
    }

    pub(crate) fn title_of(&self, id: &VideoId) -> Option<&str> {
        self.store
            .feeds
            .iter()
            .flat_map(|feed| &feed.videos)
            .find(|video| video.id == *id)
            .map(|video| video.title.as_str())
    }

    /// The newest video of the channel that the grid shows.
    pub(crate) fn latest<'a>(&self, feed: &'a ChannelFeed) -> Option<&'a Video> {
        store::newest_shown(feed, &self.not_out_yet)
    }

    /// The count of the channel pane entry.
    pub(crate) fn unwatched(&self, feed: &ChannelFeed) -> usize {
        feed.full_length()
            .filter(|video| !self.store.watched.contains(&video.id))
            .filter(|video| !self.not_out_yet.contains(&video.id))
            .count()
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

    /// Hides a video that is not out yet until the next start.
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
        if action == Action::Help {
            self.help = true;
            return None;
        }
        if matches!(action, Action::ZoomIn | Action::ZoomOut | Action::ZoomReset) {
            return self.zoom(action);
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
            Action::MarkAllWatched => {
                self.ask_mark_all();
                return None;
            }
            Action::OpenInBrowser => return self.cursor_url().map(Command::Browse),
            Action::Filter => {
                self.start_filter();
                return None;
            }
            Action::Yes => return self.cursor_url().map(Command::Copy),
            _ => {}
        }
        match action {
            Action::Quit => return Some(Command::Quit),
            Action::Refresh => return Some(Command::Refresh),
            _ => {}
        }
        match self.pane {
            Pane::Channels => self.apply_channels(action),
            Pane::Videos => self.apply_videos(action),
        }
    }
}
