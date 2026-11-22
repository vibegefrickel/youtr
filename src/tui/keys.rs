//! The key map: a key event becomes an action. The app state gives the action its meaning in
//! the current pane.

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::tui::frame;

/// What a key asks for, before the pane gives it a meaning.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    Up,
    Down,
    Left,
    Right,
    First,
    Last,
    HalfPageDown,
    HalfPageUp,
    Enter,
    Refresh,
    ToggleWatched,
    /// `W`: every unwatched video of the selected entry, after a question.
    MarkAllWatched,
    /// `y`: the answer to the question in the message row. Without a question, it copies the URL.
    Yes,
    /// `o`: opens the video or the channel in the browser.
    OpenInBrowser,
    /// `/`: starts the filter of the channel list.
    Filter,
    /// `p`: plays the video as a stream, without a download.
    Stream,
    /// `?`: opens the help screen.
    Help,
    /// `d`: downloads the video without a play afterwards.
    Download,
    /// `s`: opens the downloads window.
    Downloads,
    /// `c`: cancels the selected download in the downloads window.
    Cancel,
    /// `+`: fewer grid columns, so larger thumbnails.
    ZoomIn,
    /// `-`: more grid columns, so smaller thumbnails.
    ZoomOut,
    /// `0`: the grid columns of the config.
    ZoomReset,
    /// `B`: the other layout for this run. The config file keeps its value.
    ToggleLayout,
    /// `Ctrl-B`: hides the channel list in the minimal layout, or shows it again.
    ToggleList,
    Back,
    Quit,
}

/// Holds the first `g` of `g g`, because one key event alone cannot tell it.
#[derive(Debug, Default)]
pub(crate) struct KeyMap {
    pending_g: bool,
}

impl KeyMap {
    /// `None` for a key without a meaning and for the first `g`.
    pub(crate) fn action(&mut self, key: KeyEvent) -> Option<Action> {
        if key.kind == KeyEventKind::Release {
            return None;
        }
        let pending_g = std::mem::take(&mut self.pending_g);
        if frame::is_list_key(&key) {
            return Some(Action::ToggleList);
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            return control_action(key.code);
        }
        let action = match key.code {
            KeyCode::Char('j') | KeyCode::Down => Action::Down,
            KeyCode::Char('k') | KeyCode::Up => Action::Up,
            KeyCode::Char('h') | KeyCode::Left => Action::Left,
            KeyCode::Char('l') | KeyCode::Right => Action::Right,
            KeyCode::Char('g') if pending_g => Action::First,
            KeyCode::Char('g') => {
                self.pending_g = true;
                return None;
            }
            KeyCode::Char('G') | KeyCode::End => Action::Last,
            KeyCode::Home => Action::First,
            KeyCode::PageDown => Action::HalfPageDown,
            KeyCode::PageUp => Action::HalfPageUp,
            KeyCode::Enter => Action::Enter,
            KeyCode::Char('r') => Action::Refresh,
            KeyCode::Char('w') => Action::ToggleWatched,
            KeyCode::Char('d') => Action::Download,
            KeyCode::Char('s') => Action::Downloads,
            KeyCode::Char('c') => Action::Cancel,
            KeyCode::Char('W') => Action::MarkAllWatched,
            KeyCode::Char('y') => Action::Yes,
            KeyCode::Char('o') => Action::OpenInBrowser,
            KeyCode::Char('/') => Action::Filter,
            KeyCode::Char('p') => Action::Stream,
            KeyCode::Char('?') => Action::Help,
            KeyCode::Char('+' | '=') => Action::ZoomIn,
            KeyCode::Char('-') => Action::ZoomOut,
            KeyCode::Char('0') => Action::ZoomReset,
            KeyCode::Char('B') => Action::ToggleLayout,
            KeyCode::Esc => Action::Back,
            KeyCode::Char('q') => Action::Quit,
            _ => return None,
        };
        Some(action)
    }
}

/// `Ctrl-c` quits as well, because raw mode turns it into a plain key.
const fn control_action(code: KeyCode) -> Option<Action> {
    match code {
        KeyCode::Char('d') => Some(Action::HalfPageDown),
        KeyCode::Char('u') => Some(Action::HalfPageUp),
        KeyCode::Char('c') => Some(Action::Quit),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn control(character: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(character), KeyModifiers::CONTROL)
    }

    #[test]
    fn vim_keys_and_arrows_map_to_the_same_action() {
        let mut keys = KeyMap::default();
        for (code, action) in [
            (KeyCode::Char('j'), Action::Down),
            (KeyCode::Down, Action::Down),
            (KeyCode::Char('k'), Action::Up),
            (KeyCode::Up, Action::Up),
            (KeyCode::Char('h'), Action::Left),
            (KeyCode::Left, Action::Left),
            (KeyCode::Char('l'), Action::Right),
            (KeyCode::Right, Action::Right),
            (KeyCode::Char('G'), Action::Last),
            (KeyCode::Enter, Action::Enter),
            (KeyCode::Char('r'), Action::Refresh),
            (KeyCode::Char('w'), Action::ToggleWatched),
            (KeyCode::Char('d'), Action::Download),
            (KeyCode::Char('s'), Action::Downloads),
            (KeyCode::Char('c'), Action::Cancel),
            (KeyCode::Char('W'), Action::MarkAllWatched),
            (KeyCode::Char('y'), Action::Yes),
            (KeyCode::Char('o'), Action::OpenInBrowser),
            (KeyCode::Char('/'), Action::Filter),
            (KeyCode::Char('p'), Action::Stream),
            (KeyCode::Char('?'), Action::Help),
            (KeyCode::Char('+'), Action::ZoomIn),
            (KeyCode::Char('='), Action::ZoomIn),
            (KeyCode::Char('-'), Action::ZoomOut),
            (KeyCode::Char('0'), Action::ZoomReset),
            (KeyCode::Char('B'), Action::ToggleLayout),
            (KeyCode::Esc, Action::Back),
            (KeyCode::Char('q'), Action::Quit),
        ] {
            assert_eq!(keys.action(press(code)), Some(action), "{code:?}");
        }
    }

    #[test]
    fn g_g_goes_to_the_first_entry() {
        let mut keys = KeyMap::default();
        assert_eq!(keys.action(press(KeyCode::Char('g'))), None);
        assert_eq!(keys.action(press(KeyCode::Char('g'))), Some(Action::First));
        assert_eq!(keys.action(press(KeyCode::Char('g'))), None);
        assert_eq!(keys.action(press(KeyCode::Char('j'))), Some(Action::Down));
        assert_eq!(keys.action(press(KeyCode::Char('g'))), None);
    }

    #[test]
    fn control_keys_page_and_quit() {
        let mut keys = KeyMap::default();
        assert_eq!(keys.action(control('d')), Some(Action::HalfPageDown));
        assert_eq!(keys.action(control('u')), Some(Action::HalfPageUp));
        assert_eq!(keys.action(control('c')), Some(Action::Quit));
        assert_eq!(keys.action(control('b')), Some(Action::ToggleList));
        assert_eq!(keys.action(control('x')), None);
    }

    #[test]
    fn a_key_release_does_nothing() {
        let mut keys = KeyMap::default();
        let mut release = press(KeyCode::Char('q'));
        release.kind = KeyEventKind::Release;
        assert_eq!(keys.action(release), None);
    }
}
