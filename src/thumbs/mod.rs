//! Pictures in the terminal. This module downloads a thumbnail into the cache directory. The
//! picture module decodes and shapes it off the render thread. The Kitty layer of the picture
//! module places it.

mod load;

#[cfg(test)]
mod tests;

use std::{
    num::NonZeroUsize,
    path::PathBuf,
    time::{Duration, SystemTime},
};

use ratatui::layout::Rect;
use tokio::sync::mpsc;

pub(crate) use load::{boxed_key, dimmed_key};

use crate::{
    msg::Msg,
    pictures::{
        kitty::{
            answers::Answer,
            store::{AnswerNote, Loader, PictureStore},
        },
        shape::copies::{self, Bitmap},
    },
    terminal::{Palette, start::Start},
    tui::{Pictures, frame::CellSize},
};

/// The pictures that stay decoded and stored in the terminal. A thumbnail is 320x180, about
/// 230 KB in the terminal, and herdr stores each picture twice. 256 pictures are about 120 MB
/// in herdr, far below the 320 MB at which Ghostty evicts. They hold the grids of many
/// channels, so a scroll back sends no picture again.
const DEFAULT_CAPACITY: NonZeroUsize = NonZeroUsize::new(256).unwrap();
/// A slow server must not block a thumbnail task for ever.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
/// A failed picture loads again after this time, so a start without a network recovers.
const RETRY_AFTER: Duration = Duration::from_secs(60);

/// The pictures that the TUI can draw now, plus the downloads and decodes in flight.
pub(crate) struct ThumbCache {
    /// The answers of the terminal at the start: the cell size, the Kitty protocol and the
    /// transfer medium that the probe found.
    terminal: Start,
    /// One file per key.
    dir: PathBuf,
    tx: mpsc::UnboundedSender<Msg>,
    /// One client for all tasks, so the connections stay open. If the build failed, this is
    /// `None`.
    client: Option<reqwest::Client>,
    /// The runtime of the tasks, so `get` also works on a thread outside the runtime.
    runtime: tokio::runtime::Handle,
    /// The decoded pictures under their Kitty ids, the placements of the frame and the loads.
    /// The least recently drawn picture leaves first.
    pictures: PictureStore<String>,
}

impl ThumbCache {
    /// `dir` is `Paths::thumbs_dir()`. With `self_check`, each placement asks the terminal for
    /// its errors. A terminal without the Kitty protocol gets no pictures and no self check.
    pub(crate) fn new(
        terminal: Start,
        dir: PathBuf,
        tx: mpsc::UnboundedSender<Msg>,
        self_check: bool,
    ) -> Self {
        Self::with_capacity(terminal, dir, tx, DEFAULT_CAPACITY, self_check)
    }

    /// A test uses a small LRU to see the eviction.
    fn with_capacity(
        terminal: Start,
        dir: PathBuf,
        tx: mpsc::UnboundedSender<Msg>,
        capacity: NonZeroUsize,
        self_check: bool,
    ) -> Self {
        // The cache key, the thread names and the temp files of the picture module carry the app
        // name. Every reader of the name runs behind this cache, so the call sits here and not
        // in `main`, and the tests get the name too. A second call changes nothing.
        crate::pictures::names::set_app_name(env!("CARGO_PKG_NAME"));
        let self_check = self_check && terminal.shows_pictures();
        let client = crate::http::http_client(REQUEST_TIMEOUT)
            .inspect_err(|error| {
                tracing::error!(error = format!("{error:#}"), "no thumbnail downloads");
            })
            .ok();
        let pictures = PictureStore::new(terminal.backend, self_check)
            .with_capacity(capacity)
            .with_retry_after(RETRY_AFTER);
        let runtime = tokio::runtime::Handle::current();
        // The start does not wait for the clean-up of the old files.
        let stale = dir.clone();
        runtime.spawn_blocking(move || load::delete_stale(&stale, SystemTime::now()));
        Self {
            terminal,
            dir,
            tx,
            client,
            runtime,
            pictures,
        }
    }

    /// A terminal without the Kitty protocol gets no pictures, so the TUI draws no picture box.
    pub(crate) const fn kitty_protocol(&self) -> bool {
        self.terminal.shows_pictures()
    }

    /// The pixel size of the decoded picture. If the picture is not decoded yet, the load starts
    /// in the background and `Msg::ThumbReady` follows. A terminal without the Kitty protocol
    /// gets no pictures.
    pub(crate) fn get(&mut self, key: &str, url: &str) -> Option<(u32, u32)> {
        if !self.kitty_protocol() {
            return None;
        }
        if let Some(size) = self.pictures.get(key).map(Bitmap::dimensions) {
            return Some(size);
        }
        // A dimmed copy comes from the bitmap of its bright copy, so a focus change decodes no
        // file.
        let bright = load::undimmed_key(key);
        if let Some(bright) = &bright
            && self
                .pictures
                .derive(key.to_owned(), bright.as_str(), copies::dimmed)
        {
            return self.pictures.get(key).map(Bitmap::dimensions);
        }
        let load = bright.unwrap_or_else(|| key.to_owned());
        if !self.loads_file_of(&load)
            && let Some(loader) = self.pictures.start_load(load)
        {
            self.spawn_load(loader, url);
        }
        None
    }

    /// Another copy of the same file loads now. On a cold cache, that load downloads the file.
    /// This copy waits for its `Msg::ThumbReady` and then reads the file from the disk.
    fn loads_file_of(&self, key: &str) -> bool {
        let file = load::file_key(key);
        self.pictures
            .in_flight()
            .any(|other| load::file_key(other) == file)
    }

    /// Puts the picture on these cells of the frame that the TUI draws now. Under an overlay,
    /// the picture counts as placed, so it keeps both forms.
    pub(crate) fn place_picture(&mut self, key: &str, cells: Rect) {
        self.pictures.place(key, cells);
    }

    /// An overlay covers the screen, so the frame that the TUI draws now places no picture.
    /// The loads go on as usual.
    pub(crate) fn hide_pictures(&mut self) {
        self.pictures.hide();
    }

    /// Sends the placements of the drawn frame, after `terminal.draw`. A picture that the frame
    /// did not place loses its placement and its second form, and an evicted picture leaves the
    /// terminal. So only the pictures on screen keep the bright and the dimmed copy, and a focus
    /// change on screen sends no pixels.
    pub(crate) fn flush(&mut self, out: &mut impl std::io::Write) -> std::io::Result<()> {
        self.pictures
            .trim_hidden_pairs(|key| load::undimmed_key(key));
        self.pictures.flush(out)
    }

    /// A resize to a new size clears the screen and deletes every picture. The next flush
    /// sends every picture again.
    pub(crate) fn resized(&mut self, columns: u16, rows: u16) {
        self.pictures.resized(columns, rows);
    }

    /// The terminal or a multiplexer can drop stored pictures while another app has the focus.
    /// Each picture sends its pixels again at its next placement. The pictures still count for
    /// the budget, and a picture that leaves the cache still gets its delete.
    pub(crate) fn focus_gained(&mut self) {
        self.pictures.focus_gained();
    }

    /// The byte cap of one flush left pictures of the frame for a later flush. The TUI must
    /// draw again soon.
    pub(crate) fn has_waiting(&self) -> bool {
        self.pictures.has_waiting()
    }

    /// When the placements ask the terminal for its errors, the result is `true`. A test reads
    /// the mode.
    #[cfg(test)]
    pub(crate) const fn self_checks(&self) -> bool {
        self.pictures.self_checks()
    }

    /// The terminal answers a placement of the self check only with an error. An `ENOENT` marks
    /// the picture lost, and the next flush that places it sends its pixels again. The log gets
    /// one warning per refusal and not one per draw.
    pub(crate) fn answer(&mut self, answer: &Answer) {
        let (id, error) = (answer.id, &answer.error);
        match self.pictures.answer(answer) {
            AnswerNote::Lost => tracing::debug!(id, "the terminal lost a picture"),
            AnswerNote::NewRefusal => tracing::warn!(id, error, "the terminal refused a picture"),
            AnswerNote::SameRefusal => tracing::debug!(id, error, "the same refusal again"),
            AnswerNote::Ignored => {}
        }
    }

    /// The terminal lost a picture since the last flush, so the TUI must draw again soon.
    pub(crate) const fn has_lost(&self) -> bool {
        self.pictures.has_lost()
    }

    /// The terminal keeps a picture until a delete. When youtr quits, it deletes all pictures.
    pub(crate) fn delete_all(&mut self, out: &mut impl std::io::Write) -> std::io::Result<()> {
        self.pictures.delete_all(out)
    }

    fn spawn_load(&self, loader: Loader<String>, url: &str) {
        let task = load::Task {
            loader,
            url: url.to_owned(),
            dir: self.dir.clone(),
            client: self.client.clone(),
            tx: self.tx.clone(),
        };
        self.runtime.spawn(task.run());
    }
}

impl Pictures for ThumbCache {
    fn picture(&mut self, key: &str, url: &str) -> Option<(u32, u32)> {
        self.get(key, url)
    }

    fn picture_cached(&mut self, key: &str) -> bool {
        self.pictures.get(key).is_some()
    }

    fn insert_picture(&mut self, key: String, bitmap: Bitmap) {
        self.pictures.insert(key, bitmap);
    }

    fn palette(&self) -> Palette {
        self.terminal.palette
    }

    fn place(&mut self, key: &str, cells: Rect) {
        self.place_picture(key, cells);
    }

    fn hide(&mut self) {
        self.hide_pictures();
    }

    fn cell_size(&self) -> CellSize {
        self.terminal.cell
    }

    fn shows_pictures(&self) -> bool {
        self.kitty_protocol()
    }
}
