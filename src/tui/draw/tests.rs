//! Render tests of the whole screen on a `TestBackend`.

use ratatui::{Terminal, backend::TestBackend, buffer::Cell};
use ratatui_image::FontSize;

use super::{
    pictures::{centered_cells, place_centered},
    *,
};
use crate::{
    model::VideoId,
    store::Store,
    tui::{app::tests::feed, keys::Action},
};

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
fn a_long_name_never_cuts_the_unwatched_pill() {
    let mut store = Store::default();
    // The store keeps 100 videos per channel, so the count is 100.
    store.merge(feed("UC1", "Alpha Bravo Charlie Delta Echo", 120, 330));
    let mut app = App::new(store, 2);
    app.channel_cursor = PINNED;
    let mut pictures = FakePictures::with("");
    // A narrow screen stacks the panes, so the channel pane is 24 columns wide.
    let mut terminal = Terminal::new(TestBackend::new(24, 30)).unwrap();
    terminal
        .draw(|frame| draw(frame, &mut app, &mut pictures))
        .unwrap();
    let text = screen(&terminal);
    // The pinned entries take rows 0 to 3, the line row 4, so the channel starts at row 5.
    let name_row = row_of(&terminal, 5);
    assert!(name_row.contains('…'), "the name is not cut in\n{text}");
    assert!(name_row.ends_with(" 100 "), "the pill is cut in\n{text}");
    let buffer = terminal.backend().buffer();
    let pill = &buffer[(22, 5)];
    assert_eq!(pill.symbol(), "0");
    assert_eq!(pill.bg, Color::Yellow);
    assert_eq!(pill.fg, Color::Black);
    assert!(
        row_of(&terminal, 6).contains("months ago"),
        "the age is missing in\n{text}"
    );
}

#[test]
fn an_entry_without_unwatched_videos_has_no_pill_and_a_plain_name() {
    let mut store = Store::default();
    store.merge(feed("UC1", "Alpha", 2, 3));
    let mut app = App::new(store, 2);
    for video in app
        .videos()
        .iter()
        .map(|video| video.id.clone())
        .collect::<Vec<_>>()
    {
        app.store.watched.insert(video);
    }
    let (mut terminal, mut pictures) = (
        Terminal::new(TestBackend::new(24, 30)).unwrap(),
        FakePictures::with(""),
    );
    terminal
        .draw(|frame| draw(frame, &mut app, &mut pictures))
        .unwrap();
    let name_row = row_of(&terminal, 5);
    assert_eq!(name_row.trim_end(), "░░░░ Alpha", "{}", screen(&terminal));
    let buffer = terminal.backend().buffer();
    assert!(!buffer[(5, 5)].modifier.contains(Modifier::BOLD));
    assert_ne!(buffer[(23, 5)].bg, Color::Yellow);
}

#[test]
fn the_entry_text_starts_one_column_after_the_picture() {
    let (terminal, _) = drawn_screen(120, 30);
    // `All` on rows 0 and 1: four picture columns, one gap, then the name.
    let row = row_of(&terminal, 0);
    let start: String = row.chars().take(9).collect();
    assert_eq!(start, "░░░░ All ", "{}", screen(&terminal));
}

#[test]
fn the_header_shows_the_grid_entry_above_a_rule() {
    let (mut terminal, mut app) = drawn_screen(120, 30);
    app.channel_cursor = PINNED;
    redraw(&mut terminal, &mut app);
    let text = screen(&terminal);
    let videos = app.mouse.layout.videos;
    // The picture box sits one column in and is eight columns wide, the text follows after one
    // column of padding.
    let text_column = usize::from(videos.x + 1 + 8 + 2);
    let row = |y| {
        row_of(&terminal, y)
            .chars()
            .skip(text_column)
            .collect::<String>()
    };
    assert!(row(0).starts_with("Alpha"), "{text}");
    assert!(row(1).starts_with("1 day ago"), "{text}");
    assert!(row(2).starts_with("4 videos, 4 unwatched"), "{text}");
    let rule = row_of(&terminal, 4);
    assert!(
        rule.chars()
            .skip(usize::from(videos.x))
            .all(|symbol| symbol == '─'),
        "{text}"
    );
    // The grid starts below the rule.
    assert!(app.mouse.layout.cells.iter().all(|(_, cell)| cell.y > 4));
}

#[test]
fn a_narrow_grid_gets_a_one_row_header() {
    let (terminal, app) = drawn_screen(20, 30);
    let videos = app.mouse.layout.videos;
    let text = screen(&terminal);
    let header = row_of(&terminal, videos.y);
    assert!(header.starts_with(" All"), "{text}");
    let rule = row_of(&terminal, videos.y + 1);
    assert!(rule.chars().all(|symbol| symbol == '─'), "{text}");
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
    for joint in ["┴", "┤", "├", "┼"] {
        assert!(
            !text.contains(joint),
            "the lines have no joints, as in schnattr:\n{text}"
        );
    }
    // The header takes five rows above the grid.
    assert_eq!((app.channel_rows, app.grid_rows), (11, 2));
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
        text.contains("──│──"),
        "the line under All and the rule under the header are missing in\n{text}"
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
        assert_eq!(
            rule,
            "─".repeat(usize::from(width)),
            "the rule has no joint"
        );
        // The line under the pinned entries and the rule under the header stop at the divider.
        let line = row_of(&terminal, 4);
        assert_eq!(line.chars().nth(usize::from(channels)), Some('│'));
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
fn the_pane_without_the_focus_dims_and_the_selected_channel_stays_marked() {
    let (mut terminal, mut app) = drawn_screen(100, 30);
    let videos = app.mouse.layout.videos;
    // `All` is the selected entry. Its name starts at column 5, after the picture.
    let cell = |terminal: &Terminal<TestBackend>, x, y| terminal.backend().buffer()[(x, y)].clone();
    app.pane = Pane::Channels;
    redraw(&mut terminal, &mut app);
    let selected = cell(&terminal, 5, 0);
    assert!(
        selected.modifier.contains(Modifier::REVERSED),
        "reverse video in the focused pane"
    );
    assert!(!selected.modifier.contains(Modifier::DIM));
    assert!(
        cell(&terminal, videos.x + 12, 0)
            .modifier
            .contains(Modifier::DIM),
        "the grid dims"
    );
    let unfocused_cursor = cell(&terminal, videos.x + 1, 5);
    assert_eq!(
        unfocused_cursor.fg,
        Color::DarkGray,
        "no cursor frame in an unfocused grid"
    );
    app.pane = Pane::Videos;
    redraw(&mut terminal, &mut app);
    let selected = cell(&terminal, 5, 0);
    assert!(!selected.modifier.contains(Modifier::REVERSED));
    assert_eq!(
        selected.bg,
        Color::DarkGray,
        "the entry of the grid stays marked"
    );
    assert!(
        selected.modifier.contains(Modifier::DIM),
        "the channel pane dims"
    );
    assert!(
        !cell(&terminal, videos.x + 12, 0)
            .modifier
            .contains(Modifier::DIM)
    );
    assert_eq!(
        cell(&terminal, videos.x + 1, 5).fg,
        Color::Yellow,
        "the cursor frame"
    );
    for (x, y) in [(36, 0), (36, 4), (0, 28), (60, 28)] {
        assert_eq!(
            cell(&terminal, x, y).fg,
            Color::DarkGray,
            "the lines stay dim"
        );
    }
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
    assert_eq!(terminal.backend().buffer()[(36, 28)].symbol(), "─");
}

#[test]
fn the_downloads_window_has_the_size_of_the_help_and_shows_bars() {
    let (mut terminal, mut app) = drawn_screen(100, 30);
    app.queue
        .extend(["UC1-0", "UC1-1", "UC2-0"].map(VideoId::new));
    while app.next_download(2).is_some() {}
    app.download_progress(&VideoId::new("UC1-0"), 50.0);
    app.apply(Action::Downloads);
    let mut pictures = FakePictures::with("UC1-0:small");
    terminal
        .draw(|frame| draw(frame, &mut app, &mut pictures))
        .unwrap();
    let text = screen(&terminal);
    assert!(pictures.placed.is_empty(), "the window hides the pictures");
    for expected in [
        " downloads: 2 running, 1 queued ",
        "Alpha video 0",
        "█",
        " 50%",
        "starting…",
        "Beta video 0",
        "queued",
        "c cancels",
    ] {
        assert!(
            text.contains(expected),
            "{expected:?} is missing in\n{text}"
        );
    }
    let (rect, _) = help::window(Rect::new(0, 0, 100, 30)).unwrap();
    let corner = &terminal.backend().buffer()[(rect.x, rect.y)];
    assert_eq!(
        corner.symbol(),
        "┌",
        "the window takes the rect of the help"
    );
    app.apply(Action::Back);
    assert_eq!(app.downloads_window, None);
}
