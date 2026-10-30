//! The state of the TUI and the pure navigation. Nothing here touches the terminal, the network
//! or the disk, so the tests drive it with plain values.

use std::collections::{HashSet, VecDeque};

use crate::{
    model::{ChannelFeed, ChannelId, Video, VideoId},
    store::Store,
    tui::keys::Action,
};

/// The `All` grid stops here, so a long channel list keeps the grid fast.
const ALL_LIMIT: usize = 200;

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
}

/// The left part of the status line. The download progress wins over the error, the error wins
/// over the text.
#[derive(Debug, Default)]
pub(crate) struct Status {
    pub(crate) text: String,
    pub(crate) error: Option<String>,
    pub(crate) progress: Option<String>,
}

impl Status {
    /// The download progress stays in front, so a message during a download goes next to it.
    pub(crate) fn left(&self, queued: usize) -> String {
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
    /// The channel entries and the grid rows that the last draw had room for.
    pub(crate) channel_rows: usize,
    pub(crate) grid_rows: usize,
    pub(crate) status: Status,
    pub(crate) refreshing: bool,
    /// The running yt-dlp. One download at a time.
    pub(crate) download: Option<VideoId>,
    /// The ids of the files in the download directory.
    pub(crate) downloaded: HashSet<VideoId>,
    /// The videos that wait for yt-dlp, the next one first.
    pub(crate) queue: VecDeque<VideoId>,
    /// The video that `Enter` asked for. Only this download starts mpv when it is done.
    pub(crate) play_after: Option<VideoId>,
    /// The ids whose download failed. The automatic queue skips them until the next start.
    pub(crate) failed: HashSet<VideoId>,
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
            channel_rows: 1,
            grid_rows: 1,
            status: Status::default(),
            refreshing: false,
            download: None,
            downloaded: HashSet::new(),
            queue: VecDeque::new(),
            play_after: None,
            failed: HashSet::new(),
        };
        app.order = app.store.channels_by_latest();
        app
    }

    /// `None` stands for the `All` entry.
    pub(crate) fn selected_channel(&self) -> Option<&ChannelId> {
        self.channel_cursor
            .checked_sub(1)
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
                .collect(),
            Some(channel) => self
                .feed(channel)
                .map(|feed| feed.full_length().collect())
                .unwrap_or_default(),
        };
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
        Some(Command::Marked { video, watched })
    }

    /// Merges a fetched feed. The cursors stay on the same channel and the same video, also
    /// when the channel moves up the list.
    pub(crate) fn merge(&mut self, feed: ChannelFeed) {
        let channel = self.selected_channel().cloned();
        let video = self.selected_video().map(|video| video.id.clone());
        self.store.merge(feed);
        self.order = self.store.channels_by_latest();
        self.channel_cursor = channel
            .and_then(|channel| self.order.iter().position(|known| *known == channel))
            .map_or(0, |index| index + 1);
        let videos = self.videos();
        let index = video.and_then(|video| videos.iter().position(|known| known.id == video));
        let last = videos.len().saturating_sub(1);
        self.video_cursor = index.unwrap_or(self.video_cursor).min(last);
    }

    /// Gives the action its meaning in the current pane.
    pub(crate) fn apply(&mut self, action: Action) -> Option<Command> {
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
        let last = self.order.len();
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
            Action::Back => return Some(Command::Quit),
            Action::Left | Action::ToggleWatched | Action::Refresh | Action::Quit => {
                return None;
            }
        };
        if target != self.channel_cursor {
            self.channel_cursor = target;
            self.video_cursor = 0;
            self.video_scroll = 0;
        }
        self.keep_channel_visible();
        None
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
            Action::ToggleWatched => return self.toggle_watched(),
            Action::Back => {
                self.pane = Pane::Channels;
                cursor
            }
            Action::Down | Action::Right | Action::Refresh | Action::Quit => cursor,
        };
        self.keep_video_visible();
        None
    }

    /// Scrolls the channel pane so that the cursor entry is on the screen.
    pub(crate) fn keep_channel_visible(&mut self) {
        self.channel_scroll =
            visible_from(self.channel_scroll, self.channel_cursor, self.channel_rows);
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
                description: String::new(),
                views: Some(1_100_000),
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
        app.apply(Action::Down);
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
        assert_eq!(app.channel_cursor, 1);
    }
}
