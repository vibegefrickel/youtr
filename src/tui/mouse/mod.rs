//! The mouse: the wheel scrolls the pane under it, a click selects, a double-click acts. The
//! draw stores the screen areas of the last frame, so a position maps to a target.

mod layout;
#[cfg(test)]
mod tests;

use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Position;

pub(crate) use layout::ScreenLayout;

use crate::{
    model::{ChannelId, VideoId},
    tui::{
        app::{App, Command, PINNED, Pane},
        keys::Action,
        mouse::layout::Target,
    },
};

const DOUBLE_CLICK: Duration = Duration::from_millis(400);

/// What a click hit, by id and not by list index, because a refresh can reorder the lists
/// between the two clicks of a double-click.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Identity {
    Pinned(usize),
    Channel(ChannelId),
    Video(VideoId),
}

#[derive(Debug, Default, Clone)]
pub(crate) struct MouseState {
    pub(crate) layout: ScreenLayout,
    last_click: Option<(Instant, Identity)>,
}

impl MouseState {
    /// A third click starts a new pair.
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
    /// A mouse event does what the keys do.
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

    /// The wheel works on the pane under it and leaves the focus where it is.
    fn wheel(&mut self, position: Position, action: Action) -> Option<Command> {
        if self.help || self.pending_marks.is_some() || self.downloads_window.is_some() {
            return None;
        }
        let pane = if self.mouse.layout.channels.contains(position) {
            Pane::Channels
        } else if self.mouse.layout.videos.contains(position) {
            Pane::Videos
        } else {
            return None;
        };
        let focus = std::mem::replace(&mut self.pane, pane);
        let command = self.apply(action);
        self.pane = focus;
        command
    }

    fn press(&mut self, button: MouseButton, position: Position, now: Instant) -> Option<Command> {
        // While the help, a window, a question or the filter waits, a click counts as a key.
        if self.help || self.pending_marks.is_some() || self.downloads_window.is_some() {
            return self.apply(Action::Back);
        }
        if self.filtering {
            self.filter_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
            return None;
        }
        let target = self.mouse.layout.target(position)?;
        match (button, target) {
            (MouseButton::Left, _) => self.click(target, now),
            (MouseButton::Right, Target::Video(index)) => {
                self.select_video(index);
                self.apply(Action::Stream)
            }
            (MouseButton::Middle, Target::Video(index)) => {
                self.select_video(index);
                self.apply(Action::ToggleWatched)
            }
            _ => None,
        }
    }

    /// A click selects and focuses. A double-click does what `Enter` does.
    fn click(&mut self, target: Target, now: Instant) -> Option<Command> {
        let identity = match target {
            Target::Channel(index) => {
                self.pane = Pane::Channels;
                self.select_channel(index);
                match index.checked_sub(PINNED) {
                    Some(slot) => self.order.get(slot).cloned().map(Identity::Channel),
                    None => Some(Identity::Pinned(index)),
                }
            }
            Target::Video(index) => {
                self.select_video(index);
                self.videos()
                    .get(index)
                    .map(|video| Identity::Video(video.id.clone()))
            }
        };
        if identity.is_some_and(|identity| self.mouse.double_click(identity, now)) {
            return self.apply(Action::Enter);
        }
        None
    }

    fn select_video(&mut self, index: usize) {
        self.pane = Pane::Videos;
        self.video_cursor = index;
        self.keep_video_visible();
    }
}
