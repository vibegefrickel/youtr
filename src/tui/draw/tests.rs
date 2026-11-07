//! Render tests of the whole screen on a `TestBackend`.

use ratatui::{Terminal, backend::TestBackend, buffer::Cell};
use ratatui_image::FontSize;

use super::{
    pictures::{centered_cells, place_centered},
    *,
};
use crate::{model::VideoId, store::Store, tui::app::tests::feed};

/// Starts no download: one key has a picture, every other key has none.
pub(crate) struct FakePictures {
    key: String,
    placed: Vec<(String, Rect)>,
}

impl FakePictures {
    pub(crate) fn with(key: &str) -> Self {
        Self {
            key: key.to_owned(),
            placed: Vec::new(),
        }
    }
}

impl Pictures for FakePictures {
    fn picture(&mut self, key: &str, _url: &str) -> Option<(u32, u32)> {
        (key == self.key).then_some((320, 180))
    }

    fn place(&mut self, key: &str, cells: Rect) {
        self.placed.push((key.to_owned(), cells));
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
fn a_picture_fills_its_area_in_whole_cells_and_sits_in_the_middle() {
    let font = FontSize {
        width: 10,
        height: 20,
    };
    let thumbnail = centered_cells((320, 180), font, Rect::new(5, 2, 30, 10));
    assert_eq!(thumbnail, Rect::new(5, 3, 30, 8));
    let avatar = centered_cells((88, 88), font, Rect::new(0, 0, 6, 2));
    assert_eq!(avatar, Rect::new(1, 0, 4, 2));
    let empty = centered_cells((320, 180), font, Rect::new(5, 2, 0, 0));
    assert_eq!(empty, Rect::new(5, 2, 1, 1));
}

#[test]
fn the_help_screen_covers_the_panes_and_hides_the_pictures() {
    let mut store = Store::default();
    store.merge(feed("UC1", "Alpha", 2, 1));
    let mut app = App::new(store, 2);
    app.help = true;
    let mut pictures = FakePictures::with("UC1-0");
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    terminal
        .draw(|frame| draw(frame, &mut app, &mut pictures))
        .unwrap();
    let text = screen(&terminal);
    assert!(
        text.contains("youtr keys") && text.contains("any key or click closes"),
        "{text}"
    );
    assert!(text.contains("stream, no download"), "{text}");
    assert!(pictures.placed.is_empty(), "no picture over the help box");
}

#[test]
fn a_long_age_never_cuts_the_count() {
    let mut store = Store::default();
    // The store keeps 100 videos per channel, so the count is 100.
    store.merge(feed("UC1", "Alpha", 120, 330));
    let mut app = App::new(store, 2);
    let mut pictures = FakePictures::with("");
    // A narrow screen stacks the panes, so the channel pane is only 24 columns wide.
    let mut terminal = Terminal::new(TestBackend::new(24, 30)).unwrap();
    terminal
        .draw(|frame| draw(frame, &mut app, &mut pictures))
        .unwrap();
    let text = screen(&terminal);
    assert!(text.contains("months"), "the age is missing in\n{text}");
    assert!(text.contains("months…"), "the age is not cut in\n{text}");
    assert!(
        row_of(&terminal, 1).trim_end().ends_with(" 100"),
        "the count is cut in\n{text}"
    );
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
    let mut pictures = FakePictures::with("UC1-0");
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
        "● 2 days ago",
        "UC2-0",
        "✓ 3 days ago",
    ] {
        assert!(
            text.contains(expected),
            "{expected:?} is missing in\n{text}"
        );
    }
    assert!(
        !text.contains("channels"),
        "a pane title is still in\n{text}"
    );
    assert!(text.contains("┴"), "the joint is missing in\n{text}");
    assert_eq!((app.channel_rows, app.grid_rows), (11, 3));
    assert_eq!(
        pictures.placed.len(),
        1,
        "only the loaded thumbnail gets a placement"
    );
    assert_eq!(pictures.placed[0].0, "UC1-0");
    assert!(
        !text.contains("UC1-0"),
        "a placed picture draws no placeholder"
    );
    assert!(
        text.contains("─┤"),
        "the line under All is missing in\n{text}"
    );
}

#[test]
fn an_empty_area_gets_no_picture() {
    let mut pictures = FakePictures::with("a");
    assert!(!place_centered(
        &mut pictures,
        "a",
        "",
        Rect::new(3, 3, 0, 4)
    ));
    assert!(!place_centered(
        &mut pictures,
        "a",
        "",
        Rect::new(3, 3, 6, 0)
    ));
    assert!(pictures.placed.is_empty());
    assert!(place_centered(
        &mut pictures,
        "a",
        "",
        Rect::new(3, 3, 6, 2)
    ));
}

#[test]
fn a_tiny_terminal_draws_without_a_panic() {
    let mut store = Store::default();
    store.merge(feed("UC1", "Alpha", 4, 1));
    let mut app = App::new(store, 6);
    let mut pictures = FakePictures::with("UC1-0");
    for (width, height) in [(1, 1), (10, 3), (26, 8), (30, 12), (40, 6)] {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal
            .draw(|frame| draw(frame, &mut app, &mut pictures))
            .unwrap();
    }
    assert!(pictures.placed.iter().all(|(_, cells)| !cells.is_empty()));
}

#[test]
fn the_pinned_entries_skip_a_video_that_is_not_out_yet() {
    let mut store = Store::default();
    store.merge(feed("UC1", "Alpha", 2, 1));
    let mut app = App::new(store, 2);
    let mut pictures = FakePictures::with("UC1-0:small");
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    terminal
        .draw(|frame| draw(frame, &mut app, &mut pictures))
        .unwrap();
    assert!(!pictures.placed.is_empty(), "the newest video is visible");
    pictures.placed.clear();
    app.hide_not_out_yet(VideoId::new("UC1-0"));
    terminal
        .draw(|frame| draw(frame, &mut app, &mut pictures))
        .unwrap();
    assert!(pictures.placed.is_empty(), "a hidden video gets no picture");
    let text = screen(&terminal);
    assert!(!text.contains("1 day ago"), "the hidden age is in\n{text}");
    assert!(
        text.contains("2 days ago"),
        "the next age is missing in\n{text}"
    );
}

#[test]
fn a_question_keeps_its_color_next_to_an_error() {
    let mut app = App::new(Store::default(), 2);
    app.status.error = Some("download failed".to_owned());
    let mut pictures = FakePictures::with("");
    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
    let mut status_color = |terminal: &mut Terminal<TestBackend>, app: &mut App| {
        terminal
            .draw(|frame| draw(frame, app, &mut pictures))
            .unwrap();
        terminal.backend().buffer()[(0, 23)].fg
    };
    assert_eq!(status_color(&mut terminal, &mut app), Color::Red);
    app.status.question = Some("mark 2 videos as watched? y/n".to_owned());
    assert_ne!(status_color(&mut terminal, &mut app), Color::Red);
}

#[test]
fn the_channel_pane_gets_three_tenths_of_the_width_within_its_limits() {
    for (total, expected) in [
        (220, 66),
        (160, 48),
        (120, 36),
        (100, 36),
        (80, 36),
        (72, 36),
        (60, 30),
        (50, 25),
        (40, 20),
        (20, 10),
        (1, 0),
        (u16::MAX, 19_660),
    ] {
        assert_eq!(channel_width(total), expected, "width {total}");
    }
}

/// Draws a screen with two channels and returns the terminal and the app.
fn drawn_screen(width: u16, height: u16) -> (Terminal<TestBackend>, App) {
    let mut store = Store::default();
    store.merge(feed("UC1", "Alpha", 4, 1));
    store.merge(feed("UC2", "Beta", 2, 3));
    let mut app = App::new(store, 3);
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    redraw(&mut terminal, &mut app);
    (terminal, app)
}

fn redraw(terminal: &mut Terminal<TestBackend>, app: &mut App) {
    let mut pictures = FakePictures::with("");
    terminal
        .draw(|frame| draw(frame, app, &mut pictures))
        .unwrap();
}

fn row_of(terminal: &Terminal<TestBackend>, row: u16) -> String {
    let buffer = terminal.backend().buffer();
    (0..buffer.area.width)
        .map(|column| buffer[(column, row)].symbol())
        .collect()
}

#[test]
fn a_wide_screen_puts_the_panes_beside_each_other() {
    for (width, channels) in [(220, 66), (120, 36), (80, 36), (60, 30)] {
        let (terminal, app) = drawn_screen(width, 30);
        let layout = &app.mouse.layout;
        assert_eq!(layout.channels, Rect::new(0, 0, channels, 28), "{width}");
        assert_eq!(layout.videos.x, channels + 1, "{width}");
        assert_eq!(layout.videos.height, 28, "{width}");
        assert_eq!(layout.videos.right(), width, "{width}");
        let rule = row_of(&terminal, 28);
        assert_eq!(rule.chars().nth(usize::from(channels)), Some('┴'));
        let line = row_of(&terminal, 4);
        assert_eq!(line.chars().nth(usize::from(channels)), Some('┤'));
        assert_eq!(terminal.backend().buffer()[(channels, 0)].symbol(), "│");
    }
}

#[test]
fn a_narrow_screen_puts_the_channel_pane_above_the_grid() {
    let (terminal, app) = drawn_screen(59, 31);
    let layout = &app.mouse.layout;
    assert_eq!(layout.channels, Rect::new(0, 0, 59, 29 / 3));
    assert_eq!(layout.videos, Rect::new(0, 29 / 3 + 1, 59, 29 - 29 / 3 - 1));
    let line = row_of(&terminal, 29 / 3);
    assert_eq!(line, "─".repeat(59));
    let rule = row_of(&terminal, 29);
    assert_eq!(rule, "─".repeat(59), "the rule has no joint");
    let separator = row_of(&terminal, 4);
    assert_eq!(separator, "─".repeat(59), "the separator has no joint");
    let text = screen(&terminal);
    assert!(
        text.contains("Alpha video 0"),
        "the grid is empty in\n{text}"
    );
}

#[test]
fn a_short_channel_pane_scrolls_the_pinned_entries_with_the_channels() {
    for height in 5..=26 {
        let mut store = Store::default();
        for (index, name) in ["a", "b", "c", "d", "e", "f"].into_iter().enumerate() {
            store.merge(feed(&format!("UC{index}"), name, 2, 1));
        }
        let mut app = App::new(store, 3);
        let mut terminal = Terminal::new(TestBackend::new(40, height)).unwrap();
        let last = app.order.len() + PINNED - 1;
        for cursor in (0..=last).chain((0..last).rev()) {
            app.channel_cursor = cursor;
            redraw(&mut terminal, &mut app);
            let layout = &app.mouse.layout;
            let (_, rect) = layout
                .entries
                .iter()
                .find(|(index, _)| *index == cursor)
                .unwrap_or_else(|| panic!("no entry {cursor} at height {height}"));
            assert!(!rect.is_empty(), "entry {cursor} is hidden at {height}");
            assert_eq!(layout.channels.intersection(*rect), *rect, "{height}");
            assert!(layout.channels.bottom() <= layout.videos.y, "{height}");
        }
    }
}

#[test]
fn the_focus_shows_on_a_line_in_a_short_stacked_screen() {
    let (mut terminal, mut app) = drawn_screen(40, 16);
    let line = app.mouse.layout.channels.bottom();
    let yellow = |terminal: &Terminal<TestBackend>, row| terminal.backend().buffer()[(5, row)].fg;
    app.pane = Pane::Channels;
    redraw(&mut terminal, &mut app);
    assert_eq!(yellow(&terminal, line), Color::Yellow);
    assert_eq!(yellow(&terminal, 14), Color::DarkGray);
    app.pane = Pane::Videos;
    redraw(&mut terminal, &mut app);
    assert_eq!(yellow(&terminal, line), Color::DarkGray);
    assert_eq!(yellow(&terminal, 14), Color::Yellow);
}

#[test]
fn a_resize_switches_between_both_layouts() {
    let (mut terminal, mut app) = drawn_screen(100, 30);
    assert_eq!(app.mouse.layout.channels.width, 36);
    terminal.backend_mut().resize(40, 30);
    redraw(&mut terminal, &mut app);
    assert_eq!(app.mouse.layout.channels, Rect::new(0, 0, 40, 9));
    assert_eq!(app.mouse.layout.videos.width, 40);
    terminal.backend_mut().resize(100, 30);
    redraw(&mut terminal, &mut app);
    assert_eq!(app.mouse.layout.channels, Rect::new(0, 0, 36, 28));
    assert_eq!(app.mouse.layout.videos.x, 37);
    assert_eq!(terminal.backend().buffer()[(36, 28)].symbol(), "┴");
}
