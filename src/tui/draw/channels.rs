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
use ratatui_image::FontSize;
use unicode_width::UnicodeWidthStr;

use crate::{
    model::{ChannelFeed, Video},
    thumbs::{boxed_key, dimmed_key},
    tui::{
        app::{App, ChannelList, PINNED, Pane, UNWATCHED},
        draw::{
            PINNED_ROWS,
            pictures::{Pictures, place_centered},
            selection,
        },
        format,
    },
};

/// The rows of the channel picture. Its columns follow from the font, so the box is about square.
const CHANNEL_PICTURE_ROWS: u16 = 2;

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
    pub(super) fn age(&self, now: DateTime<Utc>) -> String {
        self.latest
            .map(|video| format::age(video.published, now))
            .unwrap_or_default()
    }
}

pub(super) fn draw_channels(
    frame: &mut Frame<'_>,
    app: &mut App,
    pictures: &mut dyn Pictures,
    area: Rect,
) {
    // The pane has no padding, because the divider frames the pane.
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
    now: DateTime<Utc>,
) {
    let entry = entry(app, index);
    let columns = square_columns(pictures.font_size(), CHANNEL_PICTURE_ROWS);
    let [picture, _, text] = Layout::horizontal([
        Constraint::Length(columns),
        Constraint::Length(1),
        Constraint::Min(0),
    ])
    .areas(area);
    let shade = if app.pane == Pane::Channels {
        Shade::Focused
    } else {
        Shade::Unfocused
    };
    draw_entry_picture(frame, pictures, &entry, picture, shade);
    // The entry gets the accent ground in the focused pane. In the other pane, it gets a dark
    // ground, so the entry of the grid stays visible. The picture keeps its cells.
    let selected = index == app.channel_cursor;
    let focused = app.pane == Pane::Channels;
    let style = match (selected, focused) {
        (false, _) => Style::new(),
        (true, true) => selection(),
        (true, false) => Style::new().bg(Color::DarkGray),
    };
    let [name_row, age_row] =
        Layout::vertical([Constraint::Length(1), Constraint::Length(1)]).areas(text);
    frame.render_widget(Paragraph::new("").style(style), text);
    // The selected name stays bold, also without unwatched videos, so the eye finds it.
    let name_style = if selected {
        style.add_modifier(Modifier::BOLD)
    } else {
        style
    };
    frame.render_widget(
        Paragraph::new(name_line(&entry, usize::from(name_row.width))).style(name_style),
        name_row,
    );
    let age = format::cut(&entry.age(now), usize::from(age_row.width));
    frame.render_widget(
        Paragraph::new(Span::styled(age, secondary(selected, focused))).style(style),
        age_row,
    );
}

/// The name, bold while the entry has unwatched videos, and the count as a pill at the right
/// edge. The draw cuts the name first, so the pill always shows.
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
    // A wide character can make the cut name one column wider than its room.
    let gap = width.saturating_sub(name.width() + pill_width);
    Line::from(vec![
        Span::styled(name, name_style),
        Span::raw(" ".repeat(gap)),
        Span::styled(pill, pill_style()),
    ])
}

/// The age row: dim, so the name reads first, but readable on the selected entry too.
/// Dark grey does not show there. Instead, the row is faint on the accent ground of the focused
/// pane and a lighter grey on the dark ground of the other pane.
fn secondary(selected: bool, focused: bool) -> Style {
    match (selected, focused) {
        (false, _) => Style::new().fg(Color::DarkGray),
        (true, true) => Style::new().add_modifier(Modifier::DIM),
        (true, false) => Style::new().fg(Color::Gray),
    }
}

/// The unwatched count as a pill: bold black on yellow, so a new video catches the eye.
fn pill_style() -> Style {
    Style::new()
        .fg(Color::Black)
        .bg(Color::Yellow)
        .add_modifier(Modifier::BOLD)
}

/// The columns of a box `rows` high that comes closest to a square. A terminal cell is about
/// 1:2, but rarely exactly.
pub(super) fn square_columns(font: FontSize, rows: u16) -> u16 {
    let (width, height) = (u32::from(font.width.max(1)), u32::from(font.height.max(1)));
    let columns = (u32::from(rows) * height + width / 2) / width;
    u16::try_from(columns).unwrap_or(u16::MAX).max(1)
}

/// Which copy of an entry picture the draw places.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Shade {
    /// The header belongs to the grid, so it has only the bright copy.
    Header,
    /// The channel pane with the focus: the bright copy.
    Focused,
    /// The channel pane without the focus: the dark copy, because ratatui cannot dim a picture.
    Unfocused,
}

/// The avatar, cut to the shape of `area`, so it fills the box without a squish. Until the
/// channel page names it, and for the pinned entries, the newest thumbnail shows in its place.
/// Each box size has its own copy and Kitty id.
pub(super) fn draw_entry_picture(
    frame: &mut Frame<'_>,
    pictures: &mut dyn Pictures,
    entry: &Entry<'_>,
    area: Rect,
    shade: Shade,
) {
    let font = pictures.font_size();
    let pixels = (
        u32::from(area.width) * u32::from(font.width.max(1)),
        u32::from(area.height) * u32::from(font.height.max(1)),
    );
    let source = match &entry.avatar {
        Some((key, url)) => Some((key.clone(), (*url).to_owned())),
        None => entry
            .latest
            .map(|video| (video.id.as_str().to_owned(), video.id.thumbnail_url())),
    };
    let placed = source.is_some_and(|(key, url)| {
        let bright = boxed_key(&key, pixels);
        // After a focus change, the other copy shows until the wanted one is ready, so the box
        // does not go empty. This also loads both copies, so the next change is instant.
        let keys = match shade {
            Shade::Header => vec![bright],
            Shade::Focused => vec![bright, boxed_key(&dimmed_key(&key), pixels)],
            Shade::Unfocused => vec![boxed_key(&dimmed_key(&key), pixels), bright],
        };
        keys.iter()
            .any(|key| place_centered(pictures, key, &url, area))
    });
    if !placed {
        let fill = Line::from("░".repeat(usize::from(area.width)));
        let lines = vec![fill; usize::from(area.height)];
        frame.render_widget(Paragraph::new(lines).dark_gray(), area);
    }
}
