//! The mouse: the wheel scrolls the pane under it, a click selects, a double-click acts. The
//! draw stores the screen areas of the last frame, and the handler maps a position to a target.

use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::{Position, Rect};

use crate::{
    model::{ChannelId, VideoId},
    tui::{
        app::{App, Command, PINNED, Pane},
        keys::Action,
    },
};

/// Two clicks on the same target within this time are a double-click.
const DOUBLE_CLICK: Duration = Duration::from_millis(400);

/// The areas of the last draw. They are empty until the first draw.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct ScreenLayout {
    pub(crate) screen: Rect,
    /// The whole channel pane and the whole video pane, for the wheel.
    pub(crate) channels: Rect,
    pub(crate) videos: Rect,
    /// The channel cursor index and the rows of each visible entry, pinned and scrolled.
    pub(crate) entries: Vec<(usize, Rect)>,
    /// The video index and the rect of each visible grid cell.
    pub(crate) cells: Vec<(usize, Rect)>,
}

/// What a click hit, by id and not by list index: a refresh can reorder the lists between the
/// two clicks of a double-click.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Identity {
    Pinned(usize),
    Channel(ChannelId),
    Video(VideoId),
}

/// What a position of the screen points at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    Channel(usize),
    Video(usize),
}

impl ScreenLayout {
    fn target(&self, position: Position) -> Option<Target> {
        let channel = self
            .entries
            .iter()
            .find(|(_, rect)| rect.contains(position))
            .map(|(index, _)| Target::Channel(*index));
        let video = self
            .cells
            .iter()
            .find(|(_, rect)| rect.contains(position))
            .map(|(index, _)| Target::Video(*index));
        channel.or(video)
    }
}

/// The layout of the last draw and the click before the current one.
#[derive(Debug, Default, Clone)]
pub(crate) struct MouseState {
    pub(crate) layout: ScreenLayout,
    last_click: Option<(Instant, Identity)>,
}

impl MouseState {
    /// `true` when `target` got a click within `DOUBLE_CLICK` before `now`. The click is
    /// remembered either way, so a third click starts a new pair.
    fn double_click(&mut self, target: Identity, now: Instant) -> bool {
        let double = self.last_click.take().is_some_and(|(at, last)| {
            last == target && now.saturating_duration_since(at) <= DOUBLE_CLICK
        });
        if !double {
            self.last_click = Some((now, target));
        }
        double
    }
}

impl App {
    /// Maps a mouse event to the same actions as the keys.
    pub(crate) fn mouse(&mut self, event: MouseEvent, now: Instant) -> Option<Command> {
        let position = Position::new(event.column, event.row);
        // After a resize the old areas are stale until the next draw.
        if !self.mouse.layout.screen.contains(position) {
            return None;
        }
        match event.kind {
            MouseEventKind::ScrollDown => self.wheel(position, Action::Down),
            MouseEventKind::ScrollUp => self.wheel(position, Action::Up),
            MouseEventKind::Down(button) => self.press(button, position, now),
            _ => None,
        }
    }

    /// The wheel works on the pane under it, without a focus change.
    fn wheel(&mut self, position: Position, action: Action) -> Option<Command> {
        if self.help || self.pending_marks.is_some() {
            return None;
        }
        let pane = if self.mouse.layout.channels.contains(position) {
            Pane::Channels
        } else if self.mouse.layout.videos.contains(position) {
            Pane::Videos
        } else {
            return None;
        };
        self.with_pane(pane, |app| app.apply(action))
    }

    /// Runs `step` as if `pane` had the focus, then gives the focus back.
    fn with_pane(
        &mut self,
        pane: Pane,
        step: impl FnOnce(&mut Self) -> Option<Command>,
    ) -> Option<Command> {
        let focus = std::mem::replace(&mut self.pane, pane);
        let command = step(self);
        self.pane = focus;
        command
    }

    fn press(&mut self, button: MouseButton, position: Position, now: Instant) -> Option<Command> {
        // A click does what any key does while the help, a question or the filter waits.
        if self.help || self.pending_marks.is_some() {
            return self.apply(Action::Back);
        }
        if self.filtering {
            self.filter_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
            return None;
        }
        let target = self.mouse.layout.target(position)?;
        match (button, target) {
            (MouseButton::Left, _) => self.click(target, now),
            (MouseButton::Right, Target::Video(index)) => self.on_video(index, Action::Stream),
            (MouseButton::Middle, Target::Video(index)) => {
                self.on_video(index, Action::ToggleWatched)
            }
            _ => None,
        }
    }

    /// A click selects and focuses. A double-click does what `Enter` does.
    fn click(&mut self, target: Target, now: Instant) -> Option<Command> {
        match target {
            Target::Channel(index) => {
                self.pane = Pane::Channels;
                self.select_channel(index);
            }
            Target::Video(index) => {
                self.pane = Pane::Videos;
                self.video_cursor = index;
                self.keep_video_visible();
            }
        }
        let identity = match target {
            Target::Channel(index) => match index.checked_sub(PINNED) {
                Some(slot) => self.order.get(slot).cloned().map(Identity::Channel),
                None => Some(Identity::Pinned(index)),
            },
            Target::Video(index) => self
                .videos()
                .get(index)
                .map(|video| Identity::Video(video.id.clone())),
        };
        if identity.is_some_and(|identity| self.mouse.double_click(identity, now)) {
            return self.apply(Action::Enter);
        }
        None
    }

    fn on_video(&mut self, index: usize, action: Action) -> Option<Command> {
        self.pane = Pane::Videos;
        self.video_cursor = index;
        self.keep_video_visible();
        self.apply(action)
    }
}

#[cfg(test)]
mod tests {
    use ratatui::{Terminal, backend::TestBackend};

    use ratatui_image::FontSize;

    use super::*;
    use crate::tui::{
        app::tests::{feed, grid},
        draw::{self, Pictures},
    };

    /// No picture loads and none gets a placement.
    struct NoPictures;

    impl Pictures for NoPictures {
        fn picture(&mut self, _key: &str, _url: &str) -> Option<(u32, u32)> {
            None
        }

        fn place(&mut self, _key: &str, _cells: Rect) {}

        fn font_size(&self) -> FontSize {
            FontSize {
                width: 8,
                height: 16,
            }
        }
    }

    /// An app with 3 channels, drawn once on a 100x40 screen, so the areas are real.
    fn drawn(videos: usize) -> App {
        let mut app = grid(videos);
        for name in ["b", "c", "d", "e", "f", "g", "h", "i", "j", "k"] {
            app.merge(feed(name, name, 2, 3));
        }
        let mut terminal = Terminal::new(TestBackend::new(100, 40)).unwrap();
        redraw(&mut terminal, &mut app);
        app
    }

    fn redraw(terminal: &mut Terminal<TestBackend>, app: &mut App) {
        terminal
            .draw(|frame| draw::draw(frame, app, &mut NoPictures))
            .unwrap();
    }

    fn event(kind: MouseEventKind, at: Rect) -> MouseEvent {
        MouseEvent {
            kind,
            column: at.x + 1,
            row: at.y,
            modifiers: KeyModifiers::NONE,
        }
    }

    fn click(button: MouseButton, at: Rect) -> MouseEvent {
        event(MouseEventKind::Down(button), at)
    }

    fn entry(app: &App, index: usize) -> Rect {
        app.mouse
            .layout
            .entries
            .iter()
            .find(|e| e.0 == index)
            .unwrap()
            .1
    }

    fn cell(app: &App, index: usize) -> Rect {
        app.mouse
            .layout
            .cells
            .iter()
            .find(|c| c.0 == index)
            .unwrap()
            .1
    }

    #[test]
    fn the_wheel_moves_the_pane_under_it_without_a_focus_change() {
        let mut app = drawn(12);
        let now = Instant::now();
        let channels = app.mouse.layout.channels;
        let start = app.channel_cursor;
        app.mouse(event(MouseEventKind::ScrollDown, channels), now);
        assert_eq!((app.channel_cursor, app.pane), (start + 1, Pane::Videos));
        app.mouse(event(MouseEventKind::ScrollUp, channels), now);
        assert_eq!(app.channel_cursor, start);
        let videos = app.mouse.layout.videos;
        app.mouse(event(MouseEventKind::ScrollDown, videos), now);
        assert_eq!(app.video_cursor, app.columns);
        assert_eq!(app.pane, Pane::Videos);
    }

    #[test]
    fn a_click_on_a_pinned_entry_selects_it_and_focuses_the_channels() {
        let mut app = drawn(4);
        let at = entry(&app, 1);
        assert_eq!(
            app.mouse(click(MouseButton::Left, at), Instant::now()),
            None
        );
        assert_eq!((app.channel_cursor, app.pane), (1, Pane::Channels));
    }

    #[test]
    fn a_click_on_a_scrolled_channel_hits_the_entry_below_it() {
        let mut app = drawn(4);
        let last = app.order.len() + PINNED - 1;
        app.select_channel(last);
        let mut terminal = Terminal::new(TestBackend::new(100, 20)).unwrap();
        redraw(&mut terminal, &mut app);
        assert!(app.channel_scroll > 0, "the list must scroll");
        let target = app.channel_scroll + PINNED + 1;
        let at = entry(&app, target);
        app.mouse(click(MouseButton::Left, at), Instant::now());
        assert_eq!(app.channel_cursor, target);
    }

    #[test]
    fn a_double_click_on_a_channel_shows_its_videos() {
        let mut app = drawn(4);
        let at = entry(&app, 1);
        let now = Instant::now();
        app.mouse(click(MouseButton::Left, at), now);
        app.mouse(
            click(MouseButton::Left, at),
            now + Duration::from_millis(100),
        );
        assert_eq!(app.pane, Pane::Videos);
    }

    #[test]
    fn a_click_on_a_cell_after_a_scroll_selects_that_video() {
        let mut app = drawn(60);
        app.video_cursor = 40;
        let mut terminal = Terminal::new(TestBackend::new(100, 40)).unwrap();
        redraw(&mut terminal, &mut app);
        assert!(app.video_scroll > 0, "the grid must scroll");
        let index = app.video_scroll * app.columns + 1;
        let at = cell(&app, index);
        app.mouse(click(MouseButton::Left, at), Instant::now());
        assert_eq!((app.video_cursor, app.pane), (index, Pane::Videos));
    }

    #[test]
    fn a_double_click_plays_and_a_slow_second_click_does_not() {
        let mut app = drawn(6);
        let at = cell(&app, 2);
        let now = Instant::now();
        app.mouse(click(MouseButton::Left, at), now);
        let open = app.mouse(
            click(MouseButton::Left, at),
            now + Duration::from_millis(200),
        );
        let id = app.videos()[2].id.clone();
        assert_eq!(open, Some(Command::Open(id)));
        let slow = app.mouse(click(MouseButton::Left, at), now + Duration::from_secs(2));
        assert_eq!(slow, None);
    }

    #[test]
    fn the_right_button_streams_and_the_middle_button_marks() {
        let mut app = drawn(6);
        let at = cell(&app, 3);
        let id = app.videos()[3].id.clone();
        let stream = app.mouse(click(MouseButton::Right, at), Instant::now());
        assert_eq!(stream, Some(Command::Stream(id.clone())));
        let mark = app.mouse(click(MouseButton::Middle, at), Instant::now());
        assert_eq!(
            mark,
            Some(Command::Marked {
                video: id,
                watched: true
            })
        );
    }

    #[test]
    fn a_click_closes_the_help_cancels_a_question_and_ends_the_filter() {
        let mut app = drawn(6);
        let at = cell(&app, 0);
        let now = Instant::now();
        app.help = true;
        app.mouse(click(MouseButton::Left, at), now);
        assert!(!app.help);
        assert_eq!(app.video_cursor, 0);
        app.apply(Action::MarkAllWatched);
        assert!(app.pending_marks.is_some());
        app.mouse(click(MouseButton::Left, at), now);
        assert!(app.pending_marks.is_none());
        app.apply(Action::Filter);
        app.filter_key(KeyEvent::new(KeyCode::Char('b'), KeyModifiers::NONE));
        app.mouse(click(MouseButton::Left, at), now);
        assert!(!app.filtering);
        assert_eq!(app.filter, "b");
    }
}
