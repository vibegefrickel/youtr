//! The channel pane: `All` and `Unwatched` on top, a line under them, then the channels. Only
//! the channels scroll.

use jiff::Timestamp;
use ratatui::{Frame, layout::Rect, text::Span};
use tuilibr::{
    cells::to_u16,
    time::{self, AgeStyle},
};

use crate::{
    model::{ChannelFeed, Video},
    tui::{
        app::{App, ChannelList, PINNED, Pane, UNWATCHED},
        draw::{
            PINNED_ROWS,
            pictures::{EntryPicture, Pictures, draw_stand_in},
        },
        frame::{self, EntryView},
    },
};

/// What one entry of the channel pane shows. The header shows the same for the grid.
pub(super) struct Entry<'a> {
    pub(super) name: &'a str,
    pub(super) latest: Option<&'a Video>,
    /// The cache key and the URL of the avatar, once the channel page named it.
    pub(super) avatar: Option<(String, &'a str)>,
    pub(super) unwatched: usize,
    /// The feed of a channel entry, `None` for `All` and `Unwatched`.
    pub(super) feed: Option<&'a ChannelFeed>,
}

impl Entry<'_> {
    /// The age of the newest video, empty before the first video.
    pub(super) fn age(&self, now: Timestamp) -> String {
        self.latest
            .map_or_default(|video| time::age(video.published, now, AgeStyle::Plain))
    }

    /// The cache key and the URL of the picture. When the channel page names the avatar, the
    /// entry shows it. Before that, and for the pinned entries, the entry shows the newest
    /// thumbnail.
    pub(super) fn picture_source(&self) -> Option<(String, String)> {
        match &self.avatar {
            Some((key, url)) => Some((key.clone(), (*url).to_owned())),
            None => self
                .latest
                .map(|video| (video.id.as_str().to_owned(), video.id.thumbnail_url())),
        }
    }
}

pub(super) fn draw_channels(
    frame: &mut Frame<'_>,
    app: &mut App,
    pictures: &mut dyn Pictures,
    area: Rect,
) {
    // The pane has no padding, because the divider or the box frames the pane.
    let list = if is_compact(area.height) {
        ChannelList::Compact
    } else {
        ChannelList::Split
    };
    if list != app.channel_list {
        app.channel_list = list;
        app.channel_scroll = 0;
    }
    app.channel_rows = if list == ChannelList::Compact {
        usize::from(area.height / 2)
    } else {
        usize::from(area.height.saturating_sub(PINNED_ROWS) / 2)
    }
    .max(1);
    app.keep_channel_visible();
    app.mouse.layout.entries = draw_entries(frame, app, pictures, area);
}

/// A pane without room for the pinned entries, the line and one channel shows one scrolling list.
pub(super) const fn is_compact(height: u16) -> bool {
    height < PINNED_ROWS + 2
}

/// Returns the cursor index and the rows of each drawn entry, for the mouse.
fn draw_entries(
    frame: &mut Frame<'_>,
    app: &App,
    pictures: &mut dyn Pictures,
    inner: Rect,
) -> Vec<(usize, Rect)> {
    let now = Timestamp::now();
    let mut entries = Vec::new();
    if app.channel_list == ChannelList::Compact {
        let last = app.order.len() + PINNED;
        for (slot, index) in (app.channel_scroll..last)
            .take(app.channel_rows)
            .enumerate()
        {
            let rect = Rect {
                y: inner.y + to_u16(slot) * 2,
                height: 2,
                ..inner
            }
            .intersection(inner);
            draw_channel_entry(frame, app, pictures, index, rect, now);
            entries.push((index, rect));
        }
        return entries;
    }
    for index in 0..PINNED {
        let rect = Rect {
            y: inner.y + to_u16(index) * 2,
            height: 2,
            ..inner
        }
        .intersection(inner);
        draw_channel_entry(frame, app, pictures, index, rect, now);
        entries.push((index, rect));
    }
    let visible = (app.channel_scroll..app.order.len()).take(app.channel_rows);
    for (slot, index) in visible.enumerate() {
        let rect = Rect {
            y: inner.y + PINNED_ROWS + to_u16(slot) * 2,
            height: 2,
            ..inner
        }
        .intersection(inner);
        draw_channel_entry(frame, app, pictures, index + PINNED, rect, now);
        entries.push((index + PINNED, rect));
    }
    entries
}

/// The pinned entries show the newest video of their grid and the unwatched videos of every
/// channel.
pub(super) fn entry(app: &App, index: usize) -> Entry<'_> {
    let Some(feed) = index
        .checked_sub(PINNED)
        .and_then(|index| app.order.get(index))
        .and_then(|channel| app.feed(channel))
    else {
        let unwatched_only = index == UNWATCHED;
        return Entry {
            name: if unwatched_only { "Unwatched" } else { "All" },
            latest: app
                .store
                .feeds
                .iter()
                .flat_map(ChannelFeed::full_length)
                .filter(|video| !app.not_out_yet.contains(&video.id))
                .filter(|video| !unwatched_only || !app.store.watched.contains(&video.id))
                .max_by_key(|video| video.published),
            avatar: None,
            unwatched: app.store.feeds.iter().map(|feed| app.unwatched(feed)).sum(),
            feed: None,
        };
    };
    Entry {
        name: &feed.channel.name,
        latest: app.latest(feed),
        avatar: feed
            .channel
            .avatar_url
            .as_deref()
            .map(|url| (feed.channel.id.avatar_key(url), url)),
        unwatched: app.unwatched(feed),
        feed: Some(feed),
    }
}

/// Two rows: the first row shows the name with the unwatched pill at the right edge. The
/// second row shows the age of the newest video.
fn draw_channel_entry(
    frame: &mut Frame<'_>,
    app: &App,
    pictures: &mut dyn Pictures,
    index: usize,
    area: Rect,
    now: Timestamp,
) {
    let entry = entry(app, index);
    let selected = index == app.channel_cursor;
    let focused = app.pane == Pane::Channels;
    let view = EntryView {
        name: entry.name.to_owned(),
        faint: false,
        count: u32::try_from(entry.unwatched).unwrap_or(u32::MAX),
        second_row: (
            vec![Span::styled(
                entry.age(now),
                frame::secondary(selected, focused),
            )],
            Vec::new(),
        ),
        selected,
        focused,
    };
    let columns = frame::square_columns(pictures.cell_size(), frame::ENTRY_ROWS).min(area.width);
    let shows_pictures = pictures.shows_pictures();
    let mut picture = EntryPicture::new(pictures, entry.picture_source());
    frame::draw_entry(frame, &mut picture, view, area);
    if shows_pictures && !picture.placed() {
        draw_stand_in(
            frame,
            Rect {
                width: columns,
                ..area
            },
        );
    }
}
