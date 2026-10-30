//! The layout and the widgets: the channel pane on the left, the thumbnail grid on the right,
//! the status line at the bottom.

use chrono::{DateTime, Utc};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style, Stylize},
    text::{Line, Span},
    widgets::{Block, Paragraph},
};
use ratatui_image::{Resize, StatefulImage, protocol::StatefulProtocol};
use unicode_width::UnicodeWidthStr;

use crate::{
    model::Video,
    thumbs::ThumbCache,
    tui::{
        app::{App, Pane},
        format, grid,
    },
};

/// The keys that the status line names, so a new user finds the basics.
const HINT: &str = "r refresh · Enter play · w watched · q quit";
/// The channel picture: 2 rows high, about 16:9 with a terminal cell of 1:2.
const CHANNEL_PICTURE_WIDTH: u16 = 6;
const CHANNEL_PANE_MIN_WIDTH: u16 = 24;

/// The source of the pictures. The TUI passes the thumbnail cache, a test passes a fake that
/// starts no download.
pub(crate) trait Pictures {
    fn picture(&mut self, key: &str, url: &str) -> Option<&mut StatefulProtocol>;
}

impl Pictures for ThumbCache {
    fn picture(&mut self, key: &str, url: &str) -> Option<&mut StatefulProtocol> {
        self.get(key, url)
    }
}

/// One frame. The draw also stores the visible rows in the app, because the scroll and the
/// half-page keys depend on the terminal size.
pub(crate) fn draw(frame: &mut Frame<'_>, app: &mut App, pictures: &mut dyn Pictures) {
    let [main, status] =
        Layout::vertical([Constraint::Min(0), Constraint::Length(1)]).areas(frame.area());
    let channel_width = (main.width * 3 / 10)
        .max(CHANNEL_PANE_MIN_WIDTH)
        .min(main.width);
    let [channels, videos] =
        Layout::horizontal([Constraint::Length(channel_width), Constraint::Min(0)]).areas(main);
    draw_channels(frame, app, pictures, channels);
    grid::draw_videos(frame, app, pictures, videos);
    draw_status(frame, app, status);
}

/// The focused pane gets the bright border, so the user sees where the keys go.
pub(crate) fn pane_block(title: String, focused: bool) -> Block<'static> {
    let style = if focused {
        Style::new().fg(Color::Yellow)
    } else {
        Style::new().fg(Color::DarkGray)
    };
    Block::bordered().title(title).border_style(style)
}

fn draw_channels(frame: &mut Frame<'_>, app: &mut App, pictures: &mut dyn Pictures, area: Rect) {
    let block = pane_block(" channels ".to_owned(), app.pane == Pane::Channels);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    app.channel_rows = usize::from(inner.height / 2).max(1);
    app.keep_channel_visible();
    let app = &*app;
    let now = Utc::now();
    let entries = (app.channel_scroll..=app.order.len()).take(app.channel_rows);
    for (slot, index) in entries.enumerate() {
        let rect = Rect {
            y: inner.y + slot as u16 * 2,
            height: 2,
            ..inner
        }
        .intersection(inner);
        draw_channel_entry(frame, app, pictures, index, rect, now);
    }
}

/// The name, the newest thumbnail and the unwatched count of one channel pane entry.
struct Entry<'a> {
    name: &'a str,
    latest: Option<&'a Video>,
    unwatched: usize,
}

/// Entry 0 is `All`: the newest video and the unwatched videos of every channel.
fn entry(app: &App, index: usize) -> Entry<'_> {
    let Some(feed) = index
        .checked_sub(1)
        .and_then(|index| app.order.get(index))
        .and_then(|channel| app.feed(channel))
    else {
        return Entry {
            name: "All",
            latest: app
                .store
                .feeds
                .iter()
                .filter_map(|feed| feed.latest())
                .max_by_key(|video| video.published),
            unwatched: app.store.feeds.iter().map(|feed| app.unwatched(feed)).sum(),
        };
    };
    Entry {
        name: &feed.channel.name,
        latest: feed.latest(),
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
    draw_picture(frame, pictures, entry.latest, picture);
    let age = entry
        .latest
        .map(|video| format::age(video.published, now))
        .unwrap_or_default();
    let count = if entry.unwatched > 0 {
        entry.unwatched.to_string()
    } else {
        String::new()
    };
    let gap = usize::from(text.width).saturating_sub(age.width() + count.width());
    let style = if index != app.channel_cursor {
        Style::new()
    } else if app.pane == Pane::Channels {
        Style::new()
            .bg(Color::DarkGray)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::new().add_modifier(Modifier::BOLD)
    };
    let lines = vec![
        Line::from(entry.name.bold()),
        Line::from(vec![
            Span::from(age).dim(),
            Span::from(" ".repeat(gap.max(1))),
            Span::from(count),
        ]),
    ];
    frame.render_widget(Paragraph::new(lines).style(style), text);
}

/// The thumbnail of the newest video stands in for the channel avatar until milestone 3.
fn draw_picture(
    frame: &mut Frame<'_>,
    pictures: &mut dyn Pictures,
    video: Option<&Video>,
    area: Rect,
) {
    // An own key, because one protocol in two sizes encodes again on every draw.
    let protocol = video.and_then(|video| {
        pictures.picture(&format!("{}:small", video.id), &video.id.thumbnail_url())
    });
    if let Some(protocol) = protocol {
        frame.render_stateful_widget(
            StatefulImage::new().resize(Resize::Fit(None)),
            area,
            protocol,
        );
    } else {
        let fill = "░".repeat(usize::from(area.width));
        let lines = vec![Line::from(fill.clone()), Line::from(fill)];
        frame.render_widget(Paragraph::new(lines).dark_gray(), area);
    }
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
            "Alpha video 0",
            "refreshed 12:00",
            HINT,
            "● 2 days ago · 1.1M",
            "UC2-0",
            "✓ 3 days ago · 1.1M",
        ] {
            assert!(
                text.contains(expected),
                "{expected:?} is missing in\n{text}"
            );
        }
        assert_eq!((app.channel_rows, app.grid_rows), (13, 2));
    }
}
