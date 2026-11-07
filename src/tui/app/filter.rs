//! The `/` filter of the channel list and the channel order that it narrows.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::tui::app::{App, Overlay, PINNED, Pane};

impl App {
    /// Sorts the channels again. The filter ignores case.
    pub(super) fn refresh_order(&mut self) {
        let filter = self.filter.to_lowercase();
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
        self.status.question = Some(format!("/{}", self.filter));
    }

    /// A new filter puts the cursor on the first channel that matches, or on `All`.
    pub(super) fn set_filter(&mut self, filter: String) {
        self.filter = filter;
        self.refresh_order();
        self.channel_cursor = if self.order.is_empty() { 0 } else { PINNED };
        self.channel_scroll = 0;
        self.video_cursor = 0;
        self.video_scroll = 0;
    }

    /// A key while the user types the filter. Enter keeps the filter, and Esc clears it.
    pub(crate) fn filter_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Enter => self.overlay = None,
            KeyCode::Esc => {
                self.overlay = None;
                self.set_filter(String::new());
            }
            KeyCode::Backspace => {
                let mut filter = std::mem::take(&mut self.filter);
                filter.pop();
                self.set_filter(filter);
            }
            KeyCode::Char(character) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                let mut filter = std::mem::take(&mut self.filter);
                filter.push(character);
                self.set_filter(filter);
            }
            _ => {}
        }
        self.status.question = self.filtering().then(|| format!("/{}", self.filter));
        if !self.filtering() && !self.filter.is_empty() {
            self.status.text = format!("filter: {} · Esc clears", self.filter);
        }
    }
}
