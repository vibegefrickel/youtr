//! Tests of the app state: the fixtures of the TUI tests. Each topic has its own file.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use jiff::{SignedDuration, Timestamp};

use super::*;
use crate::model::{Channel, Video};

mod commands;
mod keys;
mod marks;
mod navigation;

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
            published: Timestamp::now()
                - SignedDuration::from_hours(24 * (days_ago + i64::try_from(index).unwrap())),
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
