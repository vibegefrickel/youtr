//! The layout and the widgets: the channel pane on the left, the thumbnail grid on the right,
//! the status line at the bottom.

use std::cmp::Ordering;

use chrono::{DateTime, Utc};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Margin, Rect},
    style::{Color, Modifier, Style, Stylize},
    text::Line,
    widgets::Paragraph,
};
use ratatui_image::{FilterType, FontSize, Resize, StatefulImage, protocol::StatefulProtocol};
use unicode_width::UnicodeWidthStr;

use crate::{
    model::{ChannelFeed, Video},
    thumbs::ThumbCache,
    tui::{
        app::{App, PINNED, Pane, UNWATCHED},
        format, grid,
    },
};

/// The keys that the status line names, so a new user finds the basics.
const HINT: &str = "r refresh · Enter play · w watched · q quit";
/// The channel picture: 2 rows high, about 16:9 with a terminal cell of 1:2.
const CHANNEL_PICTURE_WIDTH: u16 = 6;
const CHANNEL_PANE_MIN_WIDTH: u16 = 24;
/// The rows of the pinned entries and of the line under them.
const PINNED_ROWS: u16 = PINNED as u16 * 2 + 1;

/// The source of the pictures. The TUI passes the thumbnail cache, a test passes a fake that
/// starts no download.
pub(crate) trait Pictures {
    fn picture(&mut self, key: &str, url: &str) -> Option<&mut StatefulProtocol>;
    /// The pixel size of one terminal cell.
    fn font_size(&self) -> FontSize;
}

impl Pictures for ThumbCache {
    fn picture(&mut self, key: &str, url: &str) -> Option<&mut StatefulProtocol> {
        self.get(key, url)
    }

    fn font_size(&self) -> FontSize {
        self.cell_pixels()
    }
}

/// One frame. The draw also stores the visible rows in the app, because the scroll and the
/// half-page keys depend on the terminal size.
pub(crate) fn draw(frame: &mut Frame<'_>, app: &mut App, pictures: &mut dyn Pictures) {
    let [main, rule, status] = Layout::vertical([
        Constraint::Min(0),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(frame.area());
    let channel_width = (main.width * 3 / 10)
        .max(CHANNEL_PANE_MIN_WIDTH)
        .min(main.width);
    let [channels, divider, videos] = Layout::horizontal([
        Constraint::Length(channel_width),
        Constraint::Length(1),
        Constraint::Min(0),
    ])
    .areas(main);
    draw_channels(frame, app, pictures, channels);
    grid::draw_videos(frame, app, pictures, videos);
    let separator = (channels.height > PINNED_ROWS).then(|| Rect {
        y: channels.y + PINNED_ROWS - 1,
        height: 1,
        ..channels
    });
    draw_lines(frame, app.pane, divider, rule, separator);
    draw_status(frame, app, status);
}

/// The divider between the panes, the line under the pinned entries and the rule above the
/// status line, as in schnattr. The rule
/// takes the focus color under the focused pane, so the user sees where the keys go.
fn draw_lines(
    frame: &mut Frame<'_>,
    pane: Pane,
    divider: Rect,
    rule: Rect,
    separator: Option<Rect>,
) {
    let buffer = frame.buffer_mut();
    let x = divider.x;
    if let Some(separator) = separator {
        for column in separator.left()..separator.right() {
            if let Some(cell) = buffer.cell_mut((column, separator.y)) {
                cell.set_symbol("─")
                    .set_style(line_style(pane == Pane::Channels));
            }
        }
    }
    for y in divider.top()..divider.bottom() {
        if let Some(cell) = buffer.cell_mut((x, y)) {
            let joint = separator.is_some_and(|separator| separator.y == y);
            cell.set_symbol(if joint { "┤" } else { "│" })
                .set_style(line_style(true));
        }
    }
    for column in rule.left()..rule.right() {
        let (symbol, focused) = match column.cmp(&x) {
            Ordering::Less => ("─", pane == Pane::Channels),
            Ordering::Equal => ("┴", true),
            Ordering::Greater => ("─", pane == Pane::Videos),
        };
        if let Some(cell) = buffer.cell_mut((column, rule.y)) {
            cell.set_symbol(symbol).set_style(line_style(focused));
        }
    }
}

/// Yellow next to the focused pane, dim elsewhere.
fn line_style(focused: bool) -> Style {
    if focused {
        Style::new().fg(Color::Yellow)
    } else {
        Style::new().fg(Color::DarkGray)
    }
}

/// `All` and `Unwatched` on top, a line under them, then the channels. Only the channels scroll.
fn draw_channels(frame: &mut Frame<'_>, app: &mut App, pictures: &mut dyn Pictures, area: Rect) {
    let inner = area.inner(Margin::new(1, 0));
    app.channel_rows = usize::from(inner.height.saturating_sub(PINNED_ROWS) / 2).max(1);
    app.keep_channel_visible();
    let app = &*app;
    let now = Utc::now();
    for index in 0..PINNED {
        let rect = Rect {
            y: inner.y + index as u16 * 2,
            height: 2,
            ..inner
        }
        .intersection(inner);
        draw_channel_entry(frame, app, pictures, index, rect, now);
    }
    let entries = (app.channel_scroll..app.order.len()).take(app.channel_rows);
    for (slot, index) in entries.enumerate() {
        let rect = Rect {
            y: inner.y + PINNED_ROWS + slot as u16 * 2,
            height: 2,
            ..inner
        }
        .intersection(inner);
        draw_channel_entry(frame, app, pictures, index + PINNED, rect, now);
    }
}

/// The name, the newest thumbnail and the unwatched count of one channel pane entry.
struct Entry<'a> {
    name: &'a str,
    latest: Option<&'a Video>,
    /// The cache key and the URL of the channel avatar, once the channel page named it.
    avatar: Option<(String, &'a str)>,
    unwatched: usize,
}

/// Entry 0 is `All` and entry 1 is `Unwatched`: the newest video and the unwatched videos of
/// every channel. `Unwatched` shows its newest unwatched video.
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
                .filter(|video| !unwatched_only || !app.store.watched.contains(&video.id))
                .max_by_key(|video| video.published),
            avatar: None,
            unwatched: app.store.feeds.iter().map(|feed| app.unwatched(feed)).sum(),
        };
    };
    Entry {
        name: &feed.channel.name,
        latest: feed.latest(),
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

/// The channel avatar. Until the channel page names it, and for the pinned entries, the
/// thumbnail of the newest video stands in.
fn draw_picture(frame: &mut Frame<'_>, pictures: &mut dyn Pictures, entry: &Entry<'_>, area: Rect) {
    let protocol = match &entry.avatar {
        Some((key, url)) => pictures.picture(key, url),
        // An own key, because one protocol in two sizes encodes again on every draw.
        None => entry.latest.and_then(|video| {
            pictures.picture(&format!("{}:small", video.id), &video.id.thumbnail_url())
        }),
    };
    if let Some(protocol) = protocol {
        render_centered(frame, protocol, area);
    } else {
        let fill = "░".repeat(usize::from(area.width));
        let lines = vec![Line::from(fill.clone()), Line::from(fill)];
        frame.render_widget(Paragraph::new(lines).dark_gray(), area);
    }
}

/// Scales the picture up or down to fit the area, keeps its aspect and centers it.
pub(crate) fn render_centered(frame: &mut Frame<'_>, protocol: &mut StatefulProtocol, area: Rect) {
    let resize = Resize::Scale(Some(FilterType::Triangle));
    let size = protocol.size_for(resize.clone(), area.as_size());
    let centered = Rect {
        x: area.x + area.width.saturating_sub(size.width) / 2,
        y: area.y + area.height.saturating_sub(size.height) / 2,
        width: size.width.min(area.width),
        height: size.height.min(area.height),
    };
    frame.render_stateful_widget(StatefulImage::new().resize(resize), centered, protocol);
}

fn draw_status(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let hint_width = u16::try_from(HINT.width() + 1).unwrap_or(u16::MAX);
    let [left, right] =
        Layout::horizontal([Constraint::Min(0), Constraint::Length(hint_width)]).areas(area);
    let style = if app.status.error.is_some() {
        Style::new().fg(Color::Red)
    } else {
        Style::new()
    };
    frame.render_widget(
        Paragraph::new(app.status.left(app.queue.len())).style(style),
        left,
    );
    frame.render_widget(Paragraph::new(HINT).dim().right_aligned(), right);
}

#[cfg(test)]
mod tests {
    use image::DynamicImage;
    use ratatui::{Terminal, backend::TestBackend, buffer::Cell};
    use ratatui_image::picker::Picker;

    use super::*;
    use crate::{model::VideoId, store::Store, tui::app::tests::feed};

    /// Starts no download: one key has a picture, every other key has none.
    struct FakePictures {
        key: String,
        protocol: StatefulProtocol,
    }

    impl Pictures for FakePictures {
        fn picture(&mut self, key: &str, _url: &str) -> Option<&mut StatefulProtocol> {
            (key == self.key).then_some(&mut self.protocol)
        }

        fn font_size(&self) -> FontSize {
            FontSize {
                width: 8,
                height: 16,
            }
        }
    }

    fn screen(terminal: &Terminal<TestBackend>) -> String {
        let buffer = terminal.backend().buffer();
        let width = usize::from(buffer.area.width);
        let symbols: Vec<&str> = buffer.content().iter().map(Cell::symbol).collect();
        symbols
            .chunks(width)
            .map(<[&str]>::concat)
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn a_long_age_never_cuts_the_count() {
        let mut store = Store::default();
        // The store keeps 100 videos per channel, so the count is 100.
        store.merge(feed("UC1", "Alpha", 120, 330));
        let mut app = App::new(store, 2);
        let picker = Picker::halfblocks();
        let mut pictures = FakePictures {
            key: String::new(),
            protocol: picker.new_resize_protocol(DynamicImage::new_rgb8(32, 18)),
        };
        let mut terminal = Terminal::new(TestBackend::new(60, 20)).unwrap();
        terminal
            .draw(|frame| draw(frame, &mut app, &mut pictures))
            .unwrap();
        let text = screen(&terminal);
        assert!(text.contains("months"), "the age is missing in\n{text}");
        assert!(text.contains("months…"), "the age is not cut in\n{text}");
        assert!(text.contains(" 100 │"), "the count is cut in\n{text}");
    }

    #[test]
    fn the_screen_shows_channels_titles_and_status() {
        let mut store = Store::default();
        store.merge(feed("UC1", "Alpha", 2, 1));
        store.merge(feed("UC2", "Beta", 1, 3));
        store.watched.insert(VideoId::new("UC1-1"));
        let mut app = App::new(store, 3);
        app.downloaded.insert(VideoId::new("UC2-0"));
        app.status.text = "refreshed 12:00".to_owned();
        let picker = Picker::halfblocks();
        let mut pictures = FakePictures {
            key: "UC1-0".to_owned(),
            protocol: picker.new_resize_protocol(DynamicImage::new_rgb8(32, 18)),
        };
        let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
        terminal
            .draw(|frame| draw(frame, &mut app, &mut pictures))
            .unwrap();
        let text = screen(&terminal);
        for expected in [
            "Alpha",
            "Beta",
            "All",
            "Unwatched",
            "Alpha video 0",
            "refreshed 12:00",
            HINT,
            "● 2 days ago",
            "UC2-0",
            "✓ 3 days ago",
        ] {
            assert!(
                text.contains(expected),
                "{expected:?} is missing in\n{text}"
            );
        }
        for gone in ["channels", "1.1M"] {
            assert!(!text.contains(gone), "{gone:?} is still in\n{text}");
        }
        assert!(text.contains("┴"), "the joint is missing in\n{text}");
        assert_eq!((app.channel_rows, app.grid_rows), (11, 3));
        assert!(
            text.contains("─┤"),
            "the line under All is missing in\n{text}"
        );
    }
}
