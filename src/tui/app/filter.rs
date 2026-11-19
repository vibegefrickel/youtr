//! The `/` filter of the channel list and the channel order that it narrows.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use tuilibr::text_field::{Edit, TextField, edit_for_key};

use crate::tui::app::{App, Overlay, PINNED, Pane};

/// The edit of a key in the filter. A letter with Alt that has no edit still types, so an Option
/// letter of the terminal reaches the text.
fn filter_edit(key: &KeyEvent) -> Option<Edit> {
    match (edit_for_key(key), key.code) {
        (None, KeyCode::Char(character))
            if key.modifiers.contains(KeyModifiers::ALT)
                && !key.modifiers.contains(KeyModifiers::CONTROL) =>
        {
            Some(Edit::Insert(character))
        }
        (edit, _) => edit,
    }
}

impl App {
    /// Sorts the channels again. The filter ignores case.
    pub(super) fn refresh_order(&mut self) {
        let filter = self.filter.text().to_lowercase();
        let order = self.store.channels_by_latest(&self.not_out_yet);
        self.order = order
            .into_iter()
            .filter(|channel| {
                filter.is_empty()
                    || self
                        .feed(channel)
                        .is_some_and(|feed| feed.channel.name.to_lowercase().contains(&filter))
            })
            .collect();
    }

    pub(super) fn start_filter(&mut self) {
        self.pane = Pane::Channels;
        self.overlay = Some(Overlay::Filter);
    }

    /// A new filter puts the cursor on the first channel that matches, or on `All`.
    pub(super) fn set_filter(&mut self, filter: &str) {
        self.filter = TextField::from(filter);
        self.filter_changed();
    }

    /// The text of the filter changed, so the order, the cursors and the scroll start again.
    fn filter_changed(&mut self) {
        self.refresh_order();
        self.channel_cursor = if self.order.is_empty() { 0 } else { PINNED };
        self.channel_scroll = 0;
        self.video_cursor = 0;
        self.video_scroll = 0;
    }

    /// A key while the user types the filter. Enter keeps the filter, and Esc clears it. The
    /// other keys edit the text. The filter has one line, so the keys of a draft do nothing.
    pub(crate) fn filter_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Enter => self.overlay = None,
            KeyCode::Esc => {
                self.overlay = None;
                self.set_filter("");
            }
            _ => {
                if let Some(edit) = filter_edit(&key)
                    && !matches!(
                        edit,
                        Edit::OpenEditor | Edit::Newline | Edit::Up | Edit::Down
                    )
                {
                    let before = self.filter.text().to_owned();
                    self.filter.apply(edit);
                    if self.filter.text() != before {
                        self.filter_changed();
                    }
                }
            }
        }
        if !self.filtering() && !self.filter.is_empty() {
            self.status.text = format!("filter: {} · Esc clears", self.filter.text());
        }
    }
}
