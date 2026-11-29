//! The channel list, the grid moves, the scroll and the cursor after a merge.

use super::*;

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
fn a_hidden_newest_video_moves_its_channel_down_and_keeps_the_cursor() {
    let mut store = Store::default();
    let mut older = feed("a", "A", 2, 1);
    older.videos[1].published -= SignedDuration::from_hours(1);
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
fn a_hidden_video_hands_the_cursor_to_the_next_video() {
    let mut store = Store::default();
    store.merge(feed("a", "A", 3, 1));
    let mut app = App::new(store, 2);
    app.apply(Action::Down);
    app.hide_not_out_yet(VideoId::new("a-0"));
    assert_eq!(app.video_cursor, 0);
    assert_eq!(
        app.selected_video().map(|video| video.id.as_str()),
        Some("a-1")
    );
}

#[test]
fn the_newest_videos_of_a_long_list_keep_the_order_of_a_full_sort() {
    let mut channel = feed("UC1", "One", 9, 1);
    for (index, video) in channel.videos.iter_mut().enumerate() {
        // Pairs of equal dates, so the ties decide the order and the cut.
        video.published = Timestamp::from_second(i64::try_from(index / 2).unwrap()).unwrap();
    }
    let videos: Vec<&Video> = channel.videos.iter().collect();
    let mut sorted = videos.clone();
    sorted.sort_by_key(|video| std::cmp::Reverse(video.published));
    sorted.truncate(5);
    let ids = |list: &[&Video]| {
        list.iter()
            .map(|video| video.id.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(&lists::newest(videos, 5)), ids(&sorted));
}

#[test]
fn a_merge_keeps_the_cursor_on_its_video() {
    let mut store = Store::default();
    store.merge(feed("a", "A", 6, 5));
    let mut app = App::new(store, 2);
    app.video_cursor = 3;
    let before = app.selected_video().map(|video| video.id.clone());
    app.merge(feed("n", "N", 2, 0));
    assert_eq!(app.video_cursor, 5);
    assert_eq!(app.selected_video().map(|video| video.id.clone()), before);
}

#[test]
fn a_video_pushed_past_the_limit_moves_the_cursor_to_the_last_video() {
    let mut store = Store::default();
    // The store keeps 100 videos per feed, so three feeds pass the limit of `All`.
    store.merge(feed("a", "A", 100, 1));
    store.merge(feed("b", "B", 100, 101));
    store.merge(feed("c", "C", 100, 201));
    let mut app = App::new(store, 2);
    app.video_cursor = ALL_LIMIT - 2;
    let before = app.selected_video().map(|video| video.id.clone());
    app.merge(feed("n", "N", 3, 0));
    assert_eq!(app.video_cursor, ALL_LIMIT - 1);
    assert_ne!(app.selected_video().map(|video| video.id.clone()), before);
}
