//! Pictures in the terminal. This module downloads a thumbnail into the cache directory and
//! decodes and shapes it off the render thread with the picture module. The Kitty layer of the
//! picture module places it.

mod load;
#[cfg(test)]
mod tests;

use std::{
    collections::{HashMap, HashSet},
    num::NonZeroUsize,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use lru::LruCache;
use ratatui::layout::Rect;
use ratatui_image::{
    FontSize,
    picker::{Picker, ProtocolType},
};
use tokio::sync::mpsc;

pub(crate) use load::{boxed_key, dimmed_key};

use crate::{
    msg::Msg,
    pictures::{
        kitty::{
            KittyBackend, Pixels, Transfer,
            screen::{Placements, Placing, Screen},
        },
        shape::copies::{self, Bitmap},
    },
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
/// The pixels go out as base64 in the command, which every Kitty terminal and multiplexer reads.
const BACKEND: KittyBackend = KittyBackend::new(Transfer::Direct);

/// The finished loads by key, `None` for a failure. The tasks fill it, and `get` drains it.
type Results = Arc<Mutex<HashMap<String, Option<Bitmap>>>>;

/// A decoded picture and the Kitty id that the terminal stores it under.
struct Ready {
    id: u32,
    /// RGB, or RGBA for a box copy and a dimmed picture.
    bitmap: Bitmap,
}

/// The pictures that the TUI can draw now, plus the downloads and decodes in flight.
pub(crate) struct ThumbCache {
    /// The answer of the terminal query: the cell size in pixels and the graphics protocol.
    picker: Picker,
    /// One file per key.
    dir: PathBuf,
    tx: mpsc::UnboundedSender<Msg>,
    /// One client for all tasks, so the connections stay open. If the build failed, this is
    /// `None`.
    client: Option<reqwest::Client>,
    /// The runtime of the tasks, so `get` also works on a thread outside the runtime.
    runtime: tokio::runtime::Handle,
    /// The least recently drawn picture leaves first.
    ready: LruCache<String, Ready>,
    next_kitty_id: u32,
    /// The Kitty ids of the pictures that left the cache. The next flush deletes them.
    evicted: Vec<u32>,
    /// The cells of each picture in the frame that the TUI draws now.
    frame: Placements,
    /// What the terminal holds already. It places every picture on each frame, so a terminal or
    /// a multiplexer that dropped a placement gets it back with the next draw.
    screen: Screen,
    /// The keys with a task whose result is not drained yet.
    in_flight: HashSet<String>,
    /// The keys that failed, with the time of the failure.
    failed: HashMap<String, Instant>,
    results: Results,
}

impl ThumbCache {
    /// `dir` is `Paths::thumbs_dir()`.
    pub(crate) fn new(picker: Picker, dir: PathBuf, tx: mpsc::UnboundedSender<Msg>) -> Self {
        Self::with_capacity(picker, dir, tx, DEFAULT_CAPACITY)
    }

    /// A test uses a small LRU to see the eviction.
    fn with_capacity(
        picker: Picker,
        dir: PathBuf,
        tx: mpsc::UnboundedSender<Msg>,
        capacity: NonZeroUsize,
    ) -> Self {
        let client = crate::http::http_client(REQUEST_TIMEOUT)
            .inspect_err(|error| {
                tracing::error!(error = format!("{error:#}"), "no thumbnail downloads");
            })
            .ok();
        Self {
            picker,
            dir,
            tx,
            client,
            runtime: tokio::runtime::Handle::current(),
            ready: LruCache::new(capacity),
            next_kitty_id: 1,
            evicted: Vec::new(),
            frame: Placements::default(),
            screen: Screen::default().with_placing(Placing::EveryFrame),
            in_flight: HashSet::new(),
            failed: HashMap::new(),
            results: Results::default(),
        }
    }

    /// The pixel size of one terminal cell, so the TUI can size a 16:9 box.
    pub(crate) fn cell_pixels(&self) -> FontSize {
        self.picker.font_size()
    }

    /// The pixel size of the decoded picture. If the picture is not decoded yet, the load starts
    /// in the background and `Msg::ThumbReady` follows. A terminal without the Kitty protocol
    /// gets no pictures.
    pub(crate) fn get(&mut self, key: &str, url: &str) -> Option<(u32, u32)> {
        if self.picker.protocol_type() != ProtocolType::Kitty {
            return None;
        }
        self.drain_results();
        if let Some(ready) = self.ready.get(key) {
            return Some(ready.bitmap.dimensions());
        }
        if let Some(size) = self.dim_from_bright(key) {
            return Some(size);
        }
        let waits = self
            .failed
            .get(key)
            .is_some_and(|failed| failed.elapsed() < RETRY_AFTER);
        if !waits && !self.in_flight.contains(key) {
            self.spawn_load(key, url);
        }
        None
    }

    /// A dimmed key whose bright copy is ready gets its picture at once, from the decoded bitmap.
    /// So a focus change shows the dimmed copy without a second decode of the file.
    fn dim_from_bright(&mut self, key: &str) -> Option<(u32, u32)> {
        let bright = load::undimmed_key(key)?;
        let bitmap = copies::dimmed(&self.ready.peek(&bright)?.bitmap);
        let size = bitmap.dimensions();
        self.insert(key.to_owned(), bitmap);
        Some(size)
    }

    /// Stores a decoded picture under a new Kitty id. The least recently drawn picture leaves.
    fn insert(&mut self, key: String, bitmap: Bitmap) {
        let id = self.next_kitty_id;
        self.next_kitty_id = self.next_kitty_id.wrapping_add(1).max(1);
        if let Some((_, old)) = self.ready.push(key, Ready { id, bitmap }) {
            self.evicted.push(old.id);
        }
    }

    pub(crate) fn place_picture(&mut self, key: &str, cells: Rect) {
        if let Some(ready) = self.ready.peek(key) {
            self.frame.place(ready.id, cells);
        }
    }

    /// An overlay covers the screen, so the frame that the TUI draws now places no picture.
    /// The loads go on as usual.
    pub(crate) fn hide_pictures(&mut self) {
        self.frame.hide();
    }

    /// Sends the placements of the drawn frame, after `terminal.draw`. A picture that the frame
    /// did not place loses its placement, and an evicted picture leaves the terminal.
    pub(crate) fn flush(&mut self, out: &mut impl std::io::Write) -> std::io::Result<()> {
        let Self {
            ready,
            frame,
            evicted,
            screen,
            ..
        } = self;
        let pixels = |id: u32| {
            ready
                .iter()
                .find(|(_, ready)| ready.id == id)
                .map(|(_, ready)| {
                    let (width, height) = ready.bitmap.dimensions();
                    Pixels {
                        width,
                        height,
                        alpha: ready.bitmap.has_alpha(),
                        data: ready.bitmap.bytes(),
                        keep_alpha: false,
                    }
                })
        };
        // The flush empties `frame`.
        let result = screen.flush(out, BACKEND, frame, evicted, pixels);
        evicted.clear();
        result
    }

    /// A resize to a new size clears the screen and deletes every picture, so the next flush
    /// sends every picture again.
    pub(crate) fn resized(&mut self, columns: u16, rows: u16) {
        self.screen.resized(columns, rows);
    }

    /// The terminal or a multiplexer can drop stored pictures while another app has the focus.
    /// Each picture sends its pixels again at its next placement. The pictures still count for
    /// the budget, and a picture that leaves the cache still gets its delete.
    pub(crate) fn focus_gained(&mut self) {
        self.screen.focus_gained();
    }

    /// The byte cap of one flush left pictures of the frame for a later flush, so the TUI must
    /// draw again soon.
    pub(crate) fn has_waiting(&self) -> bool {
        !self.screen.waiting().is_empty()
    }

    /// The terminal keeps a picture until a delete. When youtr quits, it deletes all pictures.
    pub(crate) fn delete_all(&mut self, out: &mut impl std::io::Write) -> std::io::Result<()> {
        self.screen.delete_all(out)
    }

    /// Runs on the render thread, so the tasks never touch the LRU.
    fn drain_results(&mut self) {
        let finished = {
            let Ok(mut results) = self.results.lock() else {
                return;
            };
            std::mem::take(&mut *results)
        };
        #[expect(
            clippy::iter_over_hash_type,
            reason = "the order of finished loads is irrelevant"
        )]
        for (key, result) in finished {
            self.in_flight.remove(&key);
            let Some(bitmap) = result else {
                self.failed.insert(key, Instant::now());
                continue;
            };
            self.failed.remove(&key);
            self.insert(key, bitmap);
        }
    }

    fn spawn_load(&mut self, key: &str, url: &str) {
        self.in_flight.insert(key.to_owned());
        let task = load::Task {
            key: key.to_owned(),
            url: url.to_owned(),
            dir: self.dir.clone(),
            client: self.client.clone(),
            tx: self.tx.clone(),
            results: Arc::clone(&self.results),
        };
        self.runtime.spawn(task.run());
    }
}
