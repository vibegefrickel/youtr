//! The channel pane: `All` and `Unwatched` on top, a line under them, then the channels. Only
//! the channels scroll.

use chrono::{DateTime, Utc};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style, Stylize},
    text::{Line, Span},
    widgets::Paragraph,
};
use unicode_width::UnicodeWidthStr;

use crate::{
    model::{ChannelFeed, Video},
    tui::{
        app::{App, ChannelList, PINNED, Pane, UNWATCHED},
        draw::{
            PINNED_ROWS,
            pictures::{Pictures, place_centered},
        },
        format,
    },
};

/// The channel picture: 2 rows high and square with a terminal cell of 1:2, as in schnattr.
const CHANNEL_PICTURE_WIDTH: u16 = 4;

/// What one entry of the channel pane shows. The header shows the same for the grid.
pub(super) struct Entry<'a> {
    pub(super) name: &'a str,
    pub(super) latest: Option<&'a Video>,
    /// The cache key and the URL of the avatar, once the channel page named it.
    pub(super) avatar: Option<(String, &'a str)>,
    pub(super) unwatched: usize,
}

pub(super) fn draw_channels(
    frame: &mut Frame<'_>,
    app: &mut App,
    pictures: &mut dyn Pictures,
    area: Rect,
) {
    // No padding, as in schnattr: the divider frames the pane.
    let inner = area;
    let list = if is_compact(inner.height) {
        ChannelList::Compact
    } else {
        ChannelList::Split
    };
    if list != app.channel_list {
        app.channel_list = list;
        app.channel_scroll = 0;
    }
    app.channel_rows = if list == ChannelList::Compact {
        usize::from(inner.height / 2)
    } else {
        usize::from(inner.height.saturating_sub(PINNED_ROWS) / 2)
    }
    .max(1);
    app.keep_channel_visible();
    app.mouse.layout.entries = draw_entries(frame, app, pictures, inner);
}

/// A pane without room for the pinned entries, the line and one channel shows one scrolling list.
pub(super) fn is_compact(height: u16) -> bool {
    height < PINNED_ROWS + 2
}

/// Returns the cursor index and the rows of each drawn entry, for the mouse.
fn draw_entries(
    frame: &mut Frame<'_>,
    app: &App,
    pictures: &mut dyn Pictures,
    inner: Rect,
) -> Vec<(usize, Rect)> {
    let now = Utc::now();
    let mut entries = Vec::new();
    if app.channel_list == ChannelList::Compact {
        let last = app.order.len() + PINNED;
        for (slot, index) in (app.channel_scroll..last)
            .take(app.channel_rows)
            .enumerate()
        {
            let rect = Rect {
                y: inner.y + slot as u16 * 2,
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
            y: inner.y + index as u16 * 2,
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
            y: inner.y + PINNED_ROWS + slot as u16 * 2,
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
    }
}

/// Two rows, as a chat of the schnattr list: the name with the unwatched pill at the right
/// edge, then the age of the newest video.
fn draw_channel_entry(
    frame: &mut Frame<'_>,
    app: &App,
    pictures: &mut dyn Pictures,
    index: usize,
    area: Rect,
    now: DateTime<Utc>,
) {
    let entry = entry(app, index);
    let [picture, _, text] = Layout::horizontal([
        Constraint::Length(CHANNEL_PICTURE_WIDTH),
        Constraint::Length(1),
        Constraint::Min(0),
    ])
    .areas(area);
    draw_picture(frame, pictures, &entry, picture);
    // As the selected chat in schnattr: reverse video in the focused pane, a dark ground in the
    // other one, so the entry of the grid stays visible. The picture keeps its cells.
    let selected = index == app.channel_cursor;
    let focused = app.pane == Pane::Channels;
    let style = match (selected, focused) {
        (false, _) => Style::new(),
        (true, true) => Style::new().add_modifier(Modifier::REVERSED),
        (true, false) => Style::new().bg(Color::DarkGray),
    };
    let [name_row, age_row] =
        Layout::vertical([Constraint::Length(1), Constraint::Length(1)]).areas(text);
    frame.render_widget(Paragraph::new("").style(style), text);
    frame.render_widget(
        Paragraph::new(name_line(&entry, usize::from(name_row.width))).style(style),
        name_row,
    );
    let age = entry
        .latest
        .map(|video| format::age(video.published, now))
        .unwrap_or_default();
    let age = format::cut(&age, usize::from(age_row.width));
    frame.render_widget(
        Paragraph::new(Span::styled(age, secondary(selected, focused))).style(style),
        age_row,
    );
}

/// The name, bold while the entry has unwatched videos, and the count as a pill at the right
/// edge. The name gets cut first, so the pill always shows.
pub(super) fn name_line(entry: &Entry<'_>, width: usize) -> Line<'static> {
    let (name_style, pill) = if entry.unwatched > 0 {
        (
            Style::new().add_modifier(Modifier::BOLD),
            format!(" {} ", entry.unwatched),
        )
    } else {
        (Style::new(), String::new())
    };
    let pill_width = pill.width();
    if pill_width >= width {
        return Line::from(Span::styled(format::cut(&pill, width), pill_style()));
    }
    let room = if pill.is_empty() {
        width
    } else {
        width - pill_width - 1
    };
    let name = format::cut(entry.name, room);
    let gap = width - name.width() - pill_width;
    Line::from(vec![
        Span::styled(name, name_style),
        Span::raw(" ".repeat(gap)),
        Span::styled(pill, pill_style()),
    ])
}

/// The age row: dim, but readable on the selected entry too, as the second row in schnattr.
/// Dark grey would vanish there: faint on the reverse video of the focused pane, a lighter grey
/// on the dark ground of the other pane.
fn secondary(selected: bool, focused: bool) -> Style {
    match (selected, focused) {
        (false, _) => Style::new().fg(Color::DarkGray),
        (true, true) => Style::new().add_modifier(Modifier::DIM),
        (true, false) => Style::new().fg(Color::Gray),
    }
}

/// The unwatched count as a pill, as the unread count in schnattr.
fn pill_style() -> Style {
    Style::new()
        .fg(Color::Black)
        .bg(Color::Yellow)
        .add_modifier(Modifier::BOLD)
}

/// The avatar of the channel. Until the channel page names it, and for the pinned entries, the
/// newest thumbnail stands in.
fn draw_picture(frame: &mut Frame<'_>, pictures: &mut dyn Pictures, entry: &Entry<'_>, area: Rect) {
    draw_entry_picture(frame, pictures, entry, area, "small");
}

/// The avatar or the newest thumbnail under the key with `suffix`. Each suffix has its own Kitty
/// id and a square copy, so the channel pane and the header place the same picture apart.
pub(super) fn draw_entry_picture(
    frame: &mut Frame<'_>,
    pictures: &mut dyn Pictures,
    entry: &Entry<'_>,
    area: Rect,
    suffix: &str,
) {
    let placed = match &entry.avatar {
        Some((key, url)) => place_centered(pictures, &format!("{key}:{suffix}"), url, area),
        None => entry.latest.is_some_and(|video| {
            let key = format!("{}:{suffix}", video.id);
            place_centered(pictures, &key, &video.id.thumbnail_url(), area)
        }),
    };
    if !placed {
        let fill = Line::from("░".repeat(usize::from(area.width)));
        let lines = vec![fill; usize::from(area.height)];
        frame.render_widget(Paragraph::new(lines).dark_gray(), area);
    }
}
