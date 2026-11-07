//! Navigation, filter and mark tests of the app state, and the fixtures of the TUI tests.

use chrono::{Duration, Utc};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::*;
use crate::model::{Channel, Video};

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
            duration: None,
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
    app.downloads.queue.push_back(VideoId::new("UC1-0"));
    app.downloads.play_after = Some(VideoId::new("UC1-0"));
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
    assert!(app.downloads.queue.is_empty());
    assert_eq!(app.downloads.play_after, None);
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
    assert!(app.filtering());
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
    assert!(!app.filtering());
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
    assert_eq!(app.mode(), Mode::Help);
    assert_eq!(
        app.apply(Action::Quit),
        None,
        "q closes the help and does not quit"
    );
    assert_ne!(app.mode(), Mode::Help);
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
    app.downloads.files.insert(VideoId::new("UC1-0"));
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

#[test]
fn mark_all_skips_the_videos_that_are_not_out_yet() {
    let mut app = grid(3);
    app.not_out_yet.insert(VideoId::new("UC1-0"));
    app.apply(Action::MarkAllWatched);
    assert_eq!(app.status.left(0), "mark 2 videos as watched? y/n");
    let Some(Command::MarkedAll(videos)) = app.apply(Action::Yes) else {
        panic!("`y` confirms the marks");
    };
    assert!(!videos.contains(&VideoId::new("UC1-0")));
}

#[test]
fn the_config_columns_stay_within_the_limits() {
    let app = App::new(Store::default(), 10);
    assert_eq!(
        (app.columns, app.default_columns),
        (MAX_COLUMNS, MAX_COLUMNS)
    );
    assert_eq!(App::new(Store::default(), 0).columns, 1);
}

#[test]
fn a_hidden_newest_video_moves_its_channel_down_and_keeps_the_cursor() {
    let mut store = Store::default();
    let mut older = feed("a", "A", 2, 1);
    older.videos[1].published -= Duration::hours(1);
    store.merge(older);
    store.merge(feed("b", "B", 1, 2));
    let mut app = App::new(store, 2);
    app.apply(Action::Down);
    app.apply(Action::Down);
    assert_eq!(app.selected_channel().map(ChannelId::as_str), Some("a"));
    app.hide_not_out_yet(VideoId::new("a-0"));
    let order: Vec<&str> = app.order.iter().map(ChannelId::as_str).collect();
    assert_eq!(order, ["b", "a"]);
    assert_eq!(app.selected_channel().map(ChannelId::as_str), Some("a"));
    let a = app.feed(&ChannelId::new("a")).unwrap();
    assert_eq!(app.latest(a).map(|video| video.id.as_str()), Some("a-1"));
}

#[test]
fn the_help_and_the_zoom_keys_cancel_a_question_too() {
    let mut app = grid(3);
    for action in [Action::Help, Action::ZoomOut] {
        app.apply(Action::MarkAllWatched);
        assert_eq!(app.apply(action), None);
        assert_eq!(app.overlay, None);
        assert_eq!(app.columns, 2);
    }
}
