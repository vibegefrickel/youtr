//! The key map: a key event becomes an action. The app state gives the action its meaning in
//! the current pane.

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::tui::frame::{self, PrefixKey};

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
    /// `o b`: opens the video or the channel in the browser.
    OpenInBrowser,
    /// `/`: starts the filter of the channel list.
    Filter,
    /// `:`: opens the command line.
    CommandLine,
    /// `p`: plays the video as a stream, without a download.
    Stream,
    /// `?`: opens the help screen.
    Help,
    /// `d`: downloads the video without a play afterwards.
    Download,
    /// `z d`: opens the downloads window, or closes it.
    Downloads,
    /// `x`: removes the selected download from the downloads window and cancels it.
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

/// The prefix keys and their second keys. The key map and the hint of the bar read this one
/// table. `g` goes, `o` opens outside the app, `z` switches a view.
pub(crate) const PREFIX_KEYS: [PrefixKey<'static>; 3] = [
    PrefixKey {
        prefix: "g",
        key: "g",
        label: "first",
    },
    PrefixKey {
        prefix: "o",
        key: "b",
        label: "browser",
    },
    PrefixKey {
        prefix: "z",
        key: "d",
        label: "downloads",
    },
];

/// The action of each row of `PREFIX_KEYS`, at the same index.
const PREFIX_ACTIONS: [Action; PREFIX_KEYS.len()] =
    [Action::First, Action::OpenInBrowser, Action::Downloads];

/// Holds a prefix key until its second key comes, because one key event alone cannot tell
/// `g g` from `g`.
#[derive(Debug, Default)]
pub(crate) struct KeyMap {
    pending: Option<&'static str>,
}

impl KeyMap {
    /// The prefix that waits for its second key, for the hint of the bar.
    pub(crate) const fn pending(&self) -> Option<&'static str> {
        self.pending
    }

    /// `None` for a key without a meaning and for a prefix key.
    pub(crate) fn action(&mut self, key: KeyEvent) -> Option<Action> {
        if key.kind == KeyEventKind::Release {
            return None;
        }
        let pending = self.pending.take();
        if frame::is_list_key(&key) {
            return Some(Action::ToggleList);
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            return control_action(key.code);
        }
        if let KeyCode::Char(typed) = key.code {
            let rows = || PREFIX_KEYS.iter().zip(PREFIX_ACTIONS);
            if let Some(prefix) = pending
                && let Some((_, action)) =
                    rows().find(|(row, _)| row.prefix == prefix && is_key(row.key, typed))
            {
                return Some(action);
            }
            if let Some((row, _)) = rows().find(|(row, _)| is_key(row.prefix, typed)) {
                self.pending = Some(row.prefix);
                return None;
            }
        }
        let action = match key.code {
            KeyCode::Char('j') | KeyCode::Down => Action::Down,
            KeyCode::Char('k') | KeyCode::Up => Action::Up,
            KeyCode::Char('h') | KeyCode::Left => Action::Left,
            KeyCode::Char('l') | KeyCode::Right => Action::Right,
            KeyCode::Char('G') | KeyCode::End => Action::Last,
            KeyCode::Home => Action::First,
            KeyCode::PageDown => Action::HalfPageDown,
            KeyCode::PageUp => Action::HalfPageUp,
            KeyCode::Enter => Action::Enter,
            KeyCode::Char('r') => Action::Refresh,
            KeyCode::Char('w') => Action::ToggleWatched,
            KeyCode::Char('d') => Action::Download,
            KeyCode::Char('x') => Action::Cancel,
            KeyCode::Char('W') => Action::MarkAllWatched,
            KeyCode::Char('y') => Action::Yes,
            KeyCode::Char('/') => Action::Filter,
            KeyCode::Char(':') => Action::CommandLine,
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

/// The table names a key as text, and the event carries a `char`.
fn is_key(name: &str, typed: char) -> bool {
    name.chars().eq(std::iter::once(typed))
}

/// `Session::on_event` takes `Ctrl-c` before the key map, so the map has no quit.
const fn control_action(code: KeyCode) -> Option<Action> {
    match code {
        KeyCode::Char('d') => Some(Action::HalfPageDown),
        KeyCode::Char('u') => Some(Action::HalfPageUp),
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
            (KeyCode::Char('x'), Action::Cancel),
            (KeyCode::Char('W'), Action::MarkAllWatched),
            (KeyCode::Char('y'), Action::Yes),
            (KeyCode::Char('/'), Action::Filter),
            (KeyCode::Char(':'), Action::CommandLine),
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
    fn o_b_opens_the_browser_and_z_d_the_downloads() {
        let mut keys = KeyMap::default();
        assert_eq!(keys.action(press(KeyCode::Char('o'))), None);
        assert_eq!(
            keys.action(press(KeyCode::Char('b'))),
            Some(Action::OpenInBrowser)
        );
        assert_eq!(keys.action(press(KeyCode::Char('z'))), None);
        assert_eq!(
            keys.action(press(KeyCode::Char('d'))),
            Some(Action::Downloads)
        );
        assert_eq!(
            keys.action(press(KeyCode::Char('d'))),
            Some(Action::Download)
        );
    }

    #[test]
    fn the_pending_prefix_shows_until_the_next_key() {
        let mut keys = KeyMap::default();
        keys.action(press(KeyCode::Char('z')));
        assert_eq!(keys.pending(), Some("z"));
        keys.action(press(KeyCode::Char('q')));
        assert_eq!(keys.pending(), None);
    }

    #[test]
    fn a_prefix_without_its_second_key_lets_the_next_key_act() {
        let mut keys = KeyMap::default();
        assert_eq!(keys.action(press(KeyCode::Char('o'))), None);
        assert_eq!(keys.action(press(KeyCode::Char('j'))), Some(Action::Down));
        assert_eq!(keys.action(press(KeyCode::Char('z'))), None);
        assert_eq!(keys.action(press(KeyCode::Char('g'))), None);
        assert_eq!(keys.action(press(KeyCode::Char('g'))), Some(Action::First));
    }

    #[test]
    fn control_keys_page_and_toggle_the_list() {
        let mut keys = KeyMap::default();
        assert_eq!(keys.action(control('d')), Some(Action::HalfPageDown));
        assert_eq!(keys.action(control('u')), Some(Action::HalfPageUp));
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
