//! Render tests of the whole screen on a `TestBackend`: the shared helpers. Each topic has its
//! own file.

use ratatui::{
    Terminal,
    backend::TestBackend,
    buffer::Cell,
    style::{Color, Modifier},
};

use super::{
    pictures::{centered_cells, place_centered},
    *,
};
use crate::{
    model::{ChannelAbout, VideoId},
    pictures::shape::copies::Bitmap,
    store::Store,
    terminal::Palette,
    tui::{
        app::{Overlay, tests::feed},
        frame::CellSize,
        keys::Action,
    },
};

mod channels;
mod header;
mod layout;
mod maximal;
mod pictures;
mod screen;
mod windows;

/// Starts no download: the given keys have a picture, every other key has none.
/// `Placements::cover` lasts for one frame, but `cover` on the fake lasts until the test makes a
/// new fake. A test that draws again after an overlay closes needs a new fake.
pub(crate) struct FakePictures {
    keys: Vec<String>,
    placed: Vec<(String, Rect)>,
    /// An overlay hides the pictures of this frame, as `Placements::cover` does without a ground.
    hidden: bool,
    /// `false` for a terminal without the Kitty protocol.
    shows_pictures: bool,
}

impl FakePictures {
    /// One more key with a picture.
    pub(crate) fn and(mut self, key: &str) -> Self {
        self.keys.push(key.to_owned());
        self
    }

    pub(crate) fn with(key: &str) -> Self {
        Self {
            keys: vec![key.to_owned()],
            placed: Vec::new(),
            hidden: false,
            shows_pictures: true,
        }
    }

    /// A terminal without the Kitty protocol: no picture and no picture box.
    pub(crate) fn without_protocol() -> Self {
        Self {
            keys: Vec::new(),
            placed: Vec::new(),
            hidden: false,
            shows_pictures: false,
        }
    }
}

impl Pictures for FakePictures {
    fn picture(&mut self, key: &str, _url: &str) -> Option<(u32, u32)> {
        self.keys
            .iter()
            .any(|known| known == key)
            .then_some((320, 180))
    }

    fn picture_cached(&mut self, key: &str) -> bool {
        self.keys.iter().any(|known| known == key)
    }

    fn insert_picture(&mut self, key: String, _bitmap: Bitmap) {
        self.keys.push(key);
    }

    fn palette(&self) -> Palette {
        Palette::default()
    }

    fn place(&mut self, key: &str, cells: Rect) {
        if !self.hidden {
            self.placed.push((key.to_owned(), cells));
        }
    }

    fn cover(&mut self) {
        self.placed.clear();
        self.hidden = true;
    }

    fn cell_size(&self) -> CellSize {
        CellSize {
            width: 8,
            height: 16,
        }
    }

    fn shows_pictures(&self) -> bool {
        self.shows_pictures
    }
}

/// Draws a screen with two channels and returns the terminal and the app.
fn drawn_screen(width: u16, height: u16) -> (Terminal<TestBackend>, App) {
    let mut store = Store::default();
    store.merge(feed("UC1", "Alpha", 4, 1));
    store.merge(feed("UC2", "Beta", 2, 3));
    let mut app = App::new(store, 3);
    app.panes = frame::Panes::new(frame::Layout::Minimal, true);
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
