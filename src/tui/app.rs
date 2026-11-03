//! The state of the TUI and the pure navigation. Nothing here touches the terminal, the network
//! or the disk, so the tests drive it with plain values.

use std::collections::{HashSet, VecDeque};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::{
    model::{ChannelFeed, ChannelId, Video, VideoId},
    store::Store,
    tui::{keys::Action, mouse::MouseState},
};

/// The `All` grid stops here, so a long channel list keeps the grid fast.
const ALL_LIMIT: usize = 200;
/// The most grid columns that `-` allows. More make a thumbnail too small to read.
const MAX_COLUMNS: usize = 6;
/// The entries above the line of the channel pane: `All`, then `Unwatched`.
pub(crate) const PINNED: usize = 2;
/// The pinned entry with the unwatched videos of every channel.
pub(crate) const UNWATCHED: usize = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pane {
    Channels,
    Videos,
}

/// What an action needs from the event loop: the app state alone cannot do it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Command {
    Quit,
    Refresh,
    Open(VideoId),
    /// The user toggled the watched mark. A watched video loses its file.
    Marked {
        video: VideoId,
        watched: bool,
    },
    /// The user confirmed `W`. Each of these videos is watched now and loses its file.
    MarkedAll(Vec<VideoId>),
    /// `p`: mpv plays the video as a stream.
    Stream(VideoId),
    /// `+`, `-` or `0` changed the grid. The session remembers the columns.
    GridColumns(usize),
    /// `o`: the URL goes to the browser.
    Browse(String),
    /// `y`: the URL goes to the clipboard.
    Copy(String),
}

/// The left part of the status line. The download progress wins over the error, the error wins
/// over the text.
#[derive(Debug, Default)]
pub(crate) struct Status {
    /// A question that waits for `y`, or the filter while the user types it. It wins over
    /// everything else.
    pub(crate) question: Option<String>,
    pub(crate) text: String,
    pub(crate) error: Option<String>,
    pub(crate) progress: Option<String>,
}

impl Status {
    /// The download progress stays in front, so a message during a download goes next to it.
    pub(crate) fn left(&self, queued: usize) -> String {
        if let Some(question) = &self.question {
            return question.clone();
        }
        let progress = self.progress.as_ref().map(|progress| match queued {
            0 => progress.clone(),
            _ => format!("{progress} · {queued} queued"),
        });
        match (progress, &self.error) {
            (Some(progress), Some(error)) => format!("{progress} · {error}"),
            (Some(progress), None) => progress,
            (None, Some(error)) => error.clone(),
            (None, None) => self.text.clone(),
        }
    }
}

pub(crate) struct App {
    pub(crate) store: Store,
    pub(crate) pane: Pane,
    /// The channel ids in display order. Entry 0 of the channel pane is `All`, so entry `n`
    /// is `order[n - 1]`.
    pub(crate) order: Vec<ChannelId>,
    pub(crate) channel_cursor: usize,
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
    /// The running yt-dlp. One download at a time.
    pub(crate) download: Option<VideoId>,
    /// The ids of the files in the download directory.
    pub(crate) downloaded: HashSet<VideoId>,
    /// The videos of a `W` that waits for its `y`.
    pub(crate) pending_marks: Option<Vec<VideoId>>,
    /// The text of the `/` filter. The channel list shows only the names that contain it.
    pub(crate) filter: String,
    /// `true` while the user types the filter.
    pub(crate) filtering: bool,
    /// `true` while the help screen is open. The next key closes it.
    pub(crate) help: bool,
    /// The videos that wait for yt-dlp, the next one first.
    pub(crate) queue: VecDeque<VideoId>,
    /// The video that `Enter` asked for. Only this download starts mpv when it is done.
    pub(crate) play_after: Option<VideoId>,
    /// The ids whose download failed. The automatic queue skips them until the next start.
    pub(crate) failed: HashSet<VideoId>,
    /// Premieres and live streams that yt-dlp cannot download yet. The grid hides them until
    /// the next start.
    pub(crate) not_out_yet: HashSet<VideoId>,
    /// The screen areas of the last draw and the last click.
    pub(crate) mouse: MouseState,
}

impl App {
    /// Starts on `All`, because that grid shows something before the user picks a channel.
    pub(crate) fn new(store: Store, columns: u16) -> Self {
        let mut app = Self {
            store,
            pane: Pane::Channels,
            order: Vec::new(),
            channel_cursor: 0,
            channel_scroll: 0,
            video_cursor: 0,
            video_scroll: 0,
            columns: usize::from(columns.max(1)),
            default_columns: usize::from(columns.max(1)),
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

    /// `None` stands for the `All` entry.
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

    /// The full-length videos without the watched marker, for the count in the channel pane.
    pub(crate) fn unwatched(&self, feed: &ChannelFeed) -> usize {
        feed.full_length()
            .filter(|video| !self.store.watched.contains(&video.id))
            .filter(|video| !self.not_out_yet.contains(&video.id))
            .count()
    }

    /// Flips the watched mark of the cursor video. A watched video leaves the queue, and a
    /// running download of it does not start mpv.
    fn toggle_watched(&mut self) -> Option<Command> {
        let video = self.selected_video()?.id.clone();
        let watched = !self.store.watched.remove(&video);
        if watched {
            self.store.watched.insert(video.clone());
            self.queue.retain(|queued| *queued != video);
            if self.play_after.as_ref() == Some(&video) {
                self.play_after = None;
            }
        }
        // In `Unwatched` the video leaves the list.
        self.keep_cursor_inside();
        Some(Command::Marked { video, watched })
    }

    /// The channels in display order that match the filter. The match ignores case.
    fn refresh_order(&mut self) {
        let filter = self.filter.to_lowercase();
        let order = self.store.channels_by_latest();
        self.order = order
            .into_iter()
            .filter(|channel| {
                filter.is_empty()
                    || self
                        .feed(channel)
                        .is_some_and(|feed| feed.channel.name.to_lowercase().contains(&filter))
            })
            .collect();
    }

    /// `/` moves to the channel pane and shows the input in the status line.
    fn start_filter(&mut self) {
        self.pane = Pane::Channels;
        self.filtering = true;
        self.status.question = Some(format!("/{}", self.filter));
    }

    /// A new filter puts the cursor on the first channel that matches, or on `All`.
    fn set_filter(&mut self, filter: String) {
        self.filter = filter;
        self.refresh_order();
        self.channel_cursor = if self.order.is_empty() { 0 } else { PINNED };
        self.channel_scroll = 0;
        self.video_cursor = 0;
        self.video_scroll = 0;
    }

    /// A key while the user types the filter. Enter keeps the filter, Esc clears it.
    pub(crate) fn filter_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Enter => self.filtering = false,
            KeyCode::Esc => {
                self.filtering = false;
                self.set_filter(String::new());
            }
            KeyCode::Backspace => {
                let mut filter = std::mem::take(&mut self.filter);
                filter.pop();
                self.set_filter(filter);
            }
            KeyCode::Char(character) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                let mut filter = std::mem::take(&mut self.filter);
                filter.push(character);
                self.set_filter(filter);
            }
            _ => {}
        }
        self.status.question = self.filtering.then(|| format!("/{}", self.filter));
        if !self.filtering && !self.filter.is_empty() {
            self.status.text = format!("filter: {} · Esc clears", self.filter);
        }
    }

    /// The URL under the cursor: the video in the grid, the channel in the channel pane. `All`
    /// and `Unwatched` have none.
    fn cursor_url(&self) -> Option<String> {
        match self.pane {
            Pane::Videos => self.selected_video().map(|video| video.id.url()),
            Pane::Channels => self.selected_channel().map(ChannelId::url),
        }
    }

    /// The unwatched full-length videos of the selected entry, also past the 200 of `All`.
    fn entry_unwatched(&self) -> Vec<VideoId> {
        let feeds: Vec<&ChannelFeed> = match self.selected_channel() {
            Some(channel) => self.feed(channel).into_iter().collect(),
            None => self.store.feeds.iter().collect(),
        };
        feeds
            .into_iter()
            .flat_map(ChannelFeed::full_length)
            .filter(|video| !self.store.watched.contains(&video.id))
            .map(|video| video.id.clone())
            .collect()
    }

    /// `W` asks first, because the marks erase the downloaded files.
    fn ask_mark_all(&mut self) {
        let videos = self.entry_unwatched();
        if videos.is_empty() {
            "no unwatched videos".clone_into(&mut self.status.text);
            return;
        }
        let files = videos
            .iter()
            .filter(|video| self.downloaded.contains(*video))
            .count();
        let plural = |count: usize| if count == 1 { "" } else { "s" };
        let erase = match files {
            0 => String::new(),
            _ => format!(" and erase {files} file{}", plural(files)),
        };
        self.status.question = Some(format!(
            "mark {} video{} as watched{erase}? y/n",
            videos.len(),
            plural(videos.len())
        ));
        self.pending_marks = Some(videos);
    }

    /// Marks the videos. They leave the queue, and no running download of them starts mpv.
    fn mark_all(&mut self, videos: Vec<VideoId>) -> Command {
        for video in &videos {
            self.store.watched.insert(video.clone());
        }
        self.queue.retain(|queued| !videos.contains(queued));
        if self
            .play_after
            .as_ref()
            .is_some_and(|video| videos.contains(video))
        {
            self.play_after = None;
        }
        self.keep_cursor_inside();
        self.status.text = format!("marked {} as watched", videos.len());
        Command::MarkedAll(videos)
    }

    /// Merges a fetched feed. The cursors stay on the same channel and the same video, also
    /// when the channel moves up the list.
    pub(crate) fn merge(&mut self, feed: ChannelFeed) {
        let channel = self.selected_channel().cloned();
        let video = self.selected_video().map(|video| video.id.clone());
        self.store.merge(feed);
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
        // The help screen takes the next key, whatever it is, and closes.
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

    fn apply_channels(&mut self, action: Action) -> Option<Command> {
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
                self.set_filter(String::new());
                return None;
            }
            Action::Back => return Some(Command::Quit),
            Action::Left
            | Action::ToggleWatched
            | Action::MarkAllWatched
            | Action::Yes
            | Action::OpenInBrowser
            | Action::Filter
            | Action::Stream
            | Action::Help
            | Action::ZoomIn
            | Action::ZoomOut
            | Action::ZoomReset
            | Action::Refresh
            | Action::Quit => {
                return None;
            }
        };
        self.select_channel(target);
        None
    }

    /// Moves the channel cursor. A new entry shows its grid from the top.
    pub(crate) fn select_channel(&mut self, target: usize) {
        if target != self.channel_cursor {
            self.channel_cursor = target;
            self.video_cursor = 0;
            self.video_scroll = 0;
        }
        self.keep_channel_visible();
    }

    fn apply_videos(&mut self, action: Action) -> Option<Command> {
        let count = self.videos().len();
        let last = count.saturating_sub(1);
        let columns = self.columns;
        let cursor = self.video_cursor;
        let half = (self.grid_rows / 2).max(1) * columns;
        self.video_cursor = match action {
            Action::Down if cursor / columns < last / columns => (cursor + columns).min(last),
            Action::Up => cursor.checked_sub(columns).unwrap_or(cursor),
            Action::Left if cursor.is_multiple_of(columns) => {
                self.pane = Pane::Channels;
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
            Action::Back => {
                self.pane = Pane::Channels;
                cursor
            }
            Action::Down
            | Action::Right
            | Action::MarkAllWatched
            | Action::Yes
            | Action::OpenInBrowser
            | Action::Filter
            | Action::Help
            | Action::ZoomIn
            | Action::ZoomOut
            | Action::ZoomReset
            | Action::Refresh
            | Action::Quit => cursor,
        };
        self.keep_video_visible();
        None
    }

    /// Scrolls the channel pane so that the cursor entry is on the screen.
    /// `+` makes the thumbnails larger with one column fewer, `-` smaller with one more.
    fn zoom(&mut self, action: Action) -> Option<Command> {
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

    /// A video that leaves the grid must not leave the cursor behind the last video.
    pub(crate) fn keep_cursor_inside(&mut self) {
        self.video_cursor = self.video_cursor.min(self.videos().len().saturating_sub(1));
    }

    /// The pinned entries stay on top, so the scroll counts the channels below them only.
    pub(crate) fn keep_channel_visible(&mut self) {
        let line = self.channel_cursor.saturating_sub(PINNED);
        self.channel_scroll = visible_from(self.channel_scroll, line, self.channel_rows);
    }

    /// Scrolls the grid so that the cursor row is on the screen.
    pub(crate) fn keep_video_visible(&mut self) {
        let row = self.video_cursor / self.columns;
        self.video_scroll = visible_from(self.video_scroll, row, self.grid_rows);
    }
}

/// The first visible line, moved as little as possible so that `line` is on the screen.
fn visible_from(scroll: usize, line: usize, visible: usize) -> usize {
    let visible = visible.max(1);
    if line < scroll {
        line
    } else if line >= scroll + visible {
        line + 1 - visible
    } else {
        scroll
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use chrono::{Duration, Utc};

    use super::*;
    use crate::model::Channel;

    /// A feed of `count` videos with the ids `<channel>-0`, `<channel>-1`, ..., newest first.
    pub(crate) fn feed(channel: &str, name: &str, count: usize, days_ago: i64) -> ChannelFeed {
        let mut feed = ChannelFeed::new(Channel {
            id: ChannelId::new(channel),
            name: name.into(),
            avatar_url: None,
        });
        feed.videos = (0..count)
            .map(|index| Video {
                id: VideoId::new(format!("{channel}-{index}")),
                channel: ChannelId::new(channel),
                title: format!("{name} video {index}"),
                published: Utc::now() - Duration::days(days_ago + index as i64),
                is_short: false,
            })
            .collect();
        feed
    }

    /// One channel with `count` videos in a grid of 2 columns, with the video pane open.
    pub(crate) fn grid(count: usize) -> App {
        let mut store = Store::default();
        store.merge(feed("UC1", "One", count, 1));
        let mut app = App::new(store, 2);
        app.grid_rows = 2;
        app.apply(Action::Last);
        app.apply(Action::Enter);
        assert_eq!(app.pane, Pane::Videos);
        app
    }

    #[test]
    fn the_channel_list_starts_with_all_and_follows_the_latest_video() {
        let mut store = Store::default();
        store.merge(feed("old", "Old", 2, 10));
        store.merge(feed("new", "New", 2, 1));
        let mut app = App::new(store, 2);
        assert_eq!(app.selected_channel(), None);
        assert_eq!(app.videos().len(), 4);
        app.apply(Action::Down);
        assert_eq!(app.channel_cursor, UNWATCHED);
        assert_eq!(app.selected_channel(), None);
        app.apply(Action::Down);
        assert_eq!(app.selected_channel().map(ChannelId::as_str), Some("new"));
        app.apply(Action::Last);
        assert_eq!(app.selected_channel().map(ChannelId::as_str), Some("old"));
        app.apply(Action::First);
        assert_eq!(app.selected_channel(), None);
    }

    #[test]
    fn shorts_stay_out_of_the_grid() {
        let mut short = feed("UC1", "One", 3, 1);
        short.videos[0].is_short = true;
        let mut store = Store::default();
        store.merge(short);
        let app = App::new(store, 2);
        assert_eq!(app.videos().len(), 2);
    }

    #[test]
    fn rows_move_by_the_column_count() {
        let mut app = grid(5);
        app.apply(Action::Down);
        assert_eq!(app.video_cursor, 2);
        app.apply(Action::Right);
        assert_eq!(app.video_cursor, 3);
        app.apply(Action::Down);
        assert_eq!(
            app.video_cursor, 4,
            "the short last row takes the last video"
        );
        app.apply(Action::Down);
        assert_eq!(app.video_cursor, 4);
        app.apply(Action::Up);
        assert_eq!(app.video_cursor, 2);
        app.apply(Action::Up);
        app.apply(Action::Up);
        assert_eq!(app.video_cursor, 0);
    }

    #[test]
    fn left_in_column_zero_returns_to_the_channels() {
        let mut app = grid(4);
        app.apply(Action::Right);
        app.apply(Action::Right);
        assert_eq!(app.video_cursor, 1, "the row ends at the last column");
        app.apply(Action::Left);
        assert_eq!((app.pane, app.video_cursor), (Pane::Videos, 0));
        app.apply(Action::Left);
        assert_eq!(app.pane, Pane::Channels);
    }

    #[test]
    fn first_and_last_jump_to_the_ends() {
        let mut app = grid(7);
        app.apply(Action::Last);
        assert_eq!(app.video_cursor, 6);
        app.apply(Action::First);
        assert_eq!(app.video_cursor, 0);
    }

    #[test]
    fn half_a_page_moves_half_the_visible_rows() {
        let mut app = grid(20);
        app.grid_rows = 4;
        app.apply(Action::HalfPageDown);
        assert_eq!(app.video_cursor, 4);
        app.apply(Action::HalfPageUp);
        assert_eq!(app.video_cursor, 0);
    }

    #[test]
    fn the_scroll_keeps_the_cursor_row_visible() {
        let mut app = grid(20);
        for _ in 0..5 {
            app.apply(Action::Down);
        }
        assert_eq!(app.video_cursor / app.columns, 5);
        assert_eq!(app.video_scroll, 4);
        app.apply(Action::First);
        assert_eq!(app.video_scroll, 0);
    }

    #[test]
    fn enter_opens_the_video_and_esc_goes_back() {
        let mut app = grid(3);
        app.apply(Action::Right);
        assert_eq!(
            app.apply(Action::Enter),
            Some(Command::Open(VideoId::new("UC1-1")))
        );
        assert_eq!(app.apply(Action::Back), None);
        assert_eq!(app.pane, Pane::Channels);
        assert_eq!(app.apply(Action::Back), Some(Command::Quit));
    }

    #[test]
    fn w_toggles_the_watched_mark() {
        let mut app = grid(2);
        app.queue.push_back(VideoId::new("UC1-0"));
        app.play_after = Some(VideoId::new("UC1-0"));
        let marked = app.apply(Action::ToggleWatched);
        let video = VideoId::new("UC1-0");
        assert_eq!(
            marked,
            Some(Command::Marked {
                video: video.clone(),
                watched: true
            })
        );
        assert!(app.store.watched.contains(&video));
        assert!(app.queue.is_empty());
        assert_eq!(app.play_after, None);
        app.apply(Action::ToggleWatched);
        assert!(!app.store.watched.contains(&video));
        app.pane = Pane::Channels;
        assert_eq!(app.apply(Action::ToggleWatched), None);
    }

    #[test]
    fn a_merge_keeps_the_cursor_on_its_channel() {
        let mut store = Store::default();
        store.merge(feed("a", "A", 1, 5));
        store.merge(feed("b", "B", 1, 9));
        let mut app = App::new(store, 2);
        app.apply(Action::Last);
        assert_eq!(app.selected_channel().map(ChannelId::as_str), Some("b"));
        app.merge(feed("b", "B", 2, 0));
        assert_eq!(app.selected_channel().map(ChannelId::as_str), Some("b"));
        assert_eq!(app.channel_cursor, PINNED);
    }

    #[test]
    fn o_and_y_hand_out_the_url_under_the_cursor() {
        let mut app = grid(2);
        assert_eq!(
            app.apply(Action::OpenInBrowser),
            Some(Command::Browse(
                "https://www.youtube-nocookie.com/embed/UC1-0".to_owned()
            ))
        );
        assert_eq!(
            app.apply(Action::Yes),
            Some(Command::Copy(
                "https://www.youtube-nocookie.com/embed/UC1-0".to_owned()
            ))
        );
        assert_eq!(
            app.apply(Action::Stream),
            Some(Command::Stream(VideoId::new("UC1-0")))
        );
        app.pane = Pane::Channels;
        assert_eq!(
            app.apply(Action::Yes),
            Some(Command::Copy(
                "https://www.youtube.com/channel/UC1".to_owned()
            ))
        );
        app.apply(Action::First);
        assert_eq!(app.apply(Action::OpenInBrowser), None);
    }

    #[test]
    fn the_filter_narrows_the_channel_list_and_esc_clears_it() {
        let mut store = Store::default();
        store.merge(feed("a", "Rick Beato", 1, 1));
        store.merge(feed("b", "Steve Wallis", 1, 2));
        store.merge(feed("c", "Venus Theory", 1, 3));
        let mut app = App::new(store, 2);
        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
        app.apply(Action::Filter);
        assert!(app.filtering);
        for character in "ST".chars() {
            app.filter_key(key(KeyCode::Char(character)));
        }
        assert_eq!(app.status.left(0), "/ST");
        let names = |app: &App| -> Vec<String> {
            app.order
                .iter()
                .filter_map(|channel| app.feed(channel))
                .map(|feed| feed.channel.name.clone())
                .collect()
        };
        assert_eq!(names(&app), ["Steve Wallis"]);
        assert_eq!(app.selected_channel().map(ChannelId::as_str), Some("b"));
        app.filter_key(key(KeyCode::Backspace));
        assert_eq!(names(&app), ["Steve Wallis", "Venus Theory"]);
        app.filter_key(key(KeyCode::Char('q')));
        assert!(names(&app).is_empty());
        assert_eq!(app.channel_cursor, 0);
        app.filter_key(key(KeyCode::Backspace));
        app.filter_key(key(KeyCode::Enter));
        assert!(!app.filtering);
        assert_eq!(app.status.question, None);
        assert_eq!(app.status.text, "filter: S · Esc clears");
        assert_eq!(app.apply(Action::Back), None);
        assert_eq!(names(&app).len(), 3);
        assert_eq!(app.apply(Action::Back), Some(Command::Quit));
    }

    #[test]
    fn the_help_opens_with_a_question_mark_and_any_key_closes_it() {
        let mut app = grid(2);
        assert_eq!(app.apply(Action::Help), None);
        assert!(app.help);
        assert_eq!(
            app.apply(Action::Quit),
            None,
            "q closes the help and does not quit"
        );
        assert!(!app.help);
        assert_eq!(app.apply(Action::Quit), Some(Command::Quit));
    }

    #[test]
    fn plus_and_minus_change_the_columns_within_their_limits() {
        let mut app = grid(9);
        assert_eq!(app.apply(Action::ZoomIn), Some(Command::GridColumns(1)));
        assert_eq!(app.status.text, "1 column");
        assert_eq!(app.apply(Action::ZoomIn), None, "one column is the least");
        for _ in 0..10 {
            app.apply(Action::ZoomOut);
        }
        assert_eq!(app.columns, MAX_COLUMNS);
        assert_eq!(app.apply(Action::ZoomReset), Some(Command::GridColumns(2)));
        app.pane = Pane::Channels;
        assert_eq!(
            app.apply(Action::ZoomOut),
            Some(Command::GridColumns(3)),
            "both panes"
        );
    }

    #[test]
    fn mark_all_asks_first_and_any_other_key_cancels() {
        let mut app = grid(3);
        app.store.watched.insert(VideoId::new("UC1-2"));
        app.downloaded.insert(VideoId::new("UC1-0"));
        assert_eq!(app.apply(Action::MarkAllWatched), None);
        assert_eq!(
            app.status.left(0),
            "mark 2 videos as watched and erase 1 file? y/n"
        );
        assert_eq!(app.apply(Action::Quit), None);
        assert_eq!(app.status.question, None);
        assert_eq!(app.store.watched.len(), 1);
        app.apply(Action::MarkAllWatched);
        let Some(Command::MarkedAll(videos)) = app.apply(Action::Yes) else {
            panic!("`y` confirms the marks");
        };
        assert_eq!(videos.len(), 2);
        assert_eq!(app.store.watched.len(), 3);
        app.apply(Action::MarkAllWatched);
        assert_eq!(app.status.question, None);
        assert_eq!(app.status.text, "no unwatched videos");
    }

    #[test]
    fn unwatched_shows_only_unwatched_videos_and_keeps_the_cursor_inside() {
        let mut store = Store::default();
        store.merge(feed("a", "A", 3, 1));
        store.watched.insert(VideoId::new("a-0"));
        let mut app = App::new(store, 2);
        app.grid_rows = 2;
        app.apply(Action::Down);
        assert_eq!(app.videos().len(), 2);
        app.apply(Action::Enter);
        app.apply(Action::Last);
        app.apply(Action::ToggleWatched);
        assert_eq!(app.videos().len(), 1);
        assert_eq!(app.video_cursor, 0);
        app.merge(feed("a", "A", 3, 1));
        assert_eq!(app.channel_cursor, UNWATCHED);
    }
}
