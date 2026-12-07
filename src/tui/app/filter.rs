//! The `/` filter of the channel list and the channel order that it narrows.

use crossterm::event::{KeyCode, KeyEvent};
use tuilibr::text_field::{TextField, line_edit_for_key};

use crate::tui::app::{App, Overlay, PINNED};

/// The start of the status note of a kept filter.
const FILTER_NOTE: &str = "filter: ";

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
        self.focus_channels();
        self.overlay = Some(Overlay::Filter);
    }

    /// The note of a kept filter goes with the filter, so the next Esc does not quit unseen.
    pub(super) fn clear_filter(&mut self) {
        // The prefix also finds the note of an older filter text, after `/` edits the filter.
        if self.status.text.starts_with(FILTER_NOTE) {
            self.status.text.clear();
        }
        // The cursors stay on the selected channel and video, so the full list shows them.
        self.keep_selection(|app| app.filter = TextField::default());
        self.keep_channel_visible();
        self.keep_video_visible();
    }

    /// The status note names the kept filter and the key that clears it.
    fn filter_note(&self) -> String {
        format!("{FILTER_NOTE}{} · Esc clears", self.filter.text())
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
                self.clear_filter();
            }
            _ => {
                if let Some(edit) = line_edit_for_key(&key)
                    && self.filter.edit_text(edit)
                {
                    self.filter_changed();
                }
            }
        }
        if !self.filtering() && !self.filter.is_empty() {
            self.status.text = self.filter_note();
        }
    }
}
