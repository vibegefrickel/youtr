//! The channel pane: `All` and `Unwatched` on top, a line under them, then the channels. Only
//! the channels scroll.

use chrono::{DateTime, Utc};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Margin, Rect},
    style::{Color, Modifier, Style, Stylize},
    text::Line,
    widgets::Paragraph,
};
use unicode_width::UnicodeWidthStr;

use crate::{
    model::{ChannelFeed, Video},
    tui::{
        app::{App, PINNED, Pane, UNWATCHED},
        draw::{
            PINNED_ROWS,
            pictures::{Pictures, place_centered},
        },
        format,
    },
};

/// The channel picture: 2 rows high, about 16:9 with a terminal cell of 1:2.
const CHANNEL_PICTURE_WIDTH: u16 = 6;

/// What one entry of the channel pane shows.
struct Entry<'a> {
    name: &'a str,
    latest: Option<&'a Video>,
    /// The cache key and the URL of the avatar, once the channel page named it.
    avatar: Option<(String, &'a str)>,
    unwatched: usize,
}

pub(super) fn draw_channels(
    frame: &mut Frame<'_>,
    app: &mut App,
    pictures: &mut dyn Pictures,
    area: Rect,
) {
    let inner = area.inner(Margin::new(1, 0));
    app.channel_rows = usize::from(inner.height.saturating_sub(PINNED_ROWS) / 2).max(1);
    app.keep_channel_visible();
    app.mouse.layout.entries = draw_entries(frame, app, pictures, inner);
}

/// Draws the pinned and the scrolled entries. Returns the cursor index and the rows of each.
fn draw_entries(
    frame: &mut Frame<'_>,
    app: &App,
    pictures: &mut dyn Pictures,
    inner: Rect,
) -> Vec<(usize, Rect)> {
    let now = Utc::now();
    let mut entries = Vec::new();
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
fn entry(app: &App, index: usize) -> Entry<'_> {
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
    let age = entry
        .latest
        .map(|video| format::age(video.published, now))
        .unwrap_or_default();
    let count = if entry.unwatched > 0 {
        entry.unwatched.to_string()
    } else {
        String::new()
    };
    let style = if index != app.channel_cursor {
        Style::new()
    } else if app.pane == Pane::Channels {
        Style::new()
            .bg(Color::DarkGray)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::new().add_modifier(Modifier::BOLD)
    };
    // The count gets its own area, so a long age gets cut and the count never does.
    let [name_row, info_row] =
        Layout::vertical([Constraint::Length(1), Constraint::Length(1)]).areas(text);
    let count_width = u16::try_from(count.width()).unwrap_or(u16::MAX);
    let [age_area, count_area] =
        Layout::horizontal([Constraint::Min(0), Constraint::Length(count_width)])
            .spacing(1)
            .areas(info_row);
    frame.render_widget(Paragraph::new("").style(style), text);
    frame.render_widget(Paragraph::new(entry.name.bold()).style(style), name_row);
    let age = format::wrap_title(&age, usize::from(age_area.width), 1)
        .into_iter()
        .next()
        .unwrap_or_default();
    frame.render_widget(Paragraph::new(age.dim()).style(style), age_area);
    frame.render_widget(Paragraph::new(count).style(style), count_area);
}

/// The avatar of the channel. Until the channel page names it, and for the pinned entries, the
/// newest thumbnail stands in.
fn draw_picture(frame: &mut Frame<'_>, pictures: &mut dyn Pictures, entry: &Entry<'_>, area: Rect) {
    // The `:small` key has its own Kitty id, so the grid places the same thumbnail apart.
    let picture = match &entry.avatar {
        Some((key, url)) => Some((key.clone(), (*url).to_owned())),
        None => entry
            .latest
            .map(|video| (format!("{}:small", video.id), video.id.thumbnail_url())),
    };
    let placed = picture.is_some_and(|(key, url)| place_centered(pictures, &key, &url, area));
    if !placed {
        let fill = "░".repeat(usize::from(area.width));
        let lines = vec![Line::from(fill.clone()), Line::from(fill)];
        frame.render_widget(Paragraph::new(lines).dark_gray(), area);
    }
}
