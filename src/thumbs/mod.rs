//! Pictures in the terminal. This module downloads a thumbnail into the cache directory. The
//! picture module decodes and shapes it off the render thread. The Kitty layer of the picture
//! module places it.

mod load;
mod terminal;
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
use tokio::sync::mpsc;

pub(crate) use load::{boxed_key, dimmed_key};
pub(crate) use terminal::TerminalAnswers;

use crate::{
    msg::Msg,
    pictures::{
        kitty::{
            KittyBackend, Pixels, Transfer,
            answers::Answer,
            screen::{Placements, Screen},
        },
        shape::copies::{self, Bitmap},
    },
    tui::frame::CellSize,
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
    /// The number of the last frame that placed this copy, 0 before the first place. The trim
    /// of the hidden copies reads it.
    placed: u64,
}

/// The pictures that the TUI can draw now, plus the downloads and decodes in flight.
pub(crate) struct ThumbCache {
    /// The answers of the terminal at the start: the cell size and the Kitty protocol.
    terminal: TerminalAnswers,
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
    /// The number of the frame that the TUI draws now. Each flush starts the next frame.
    frame_number: u64,
    /// What the terminal holds already. Only a new or a moved placement goes out. With the self
    /// check, the terminal reports a picture that it lost, and the next flush sends it again.
    screen: Screen,
    /// The keys with a task whose result is not drained yet.
    in_flight: HashSet<String>,
    /// The keys that failed, with the time of the failure.
    failed: HashMap<String, Instant>,
    /// The last error of the terminal for each Kitty id other than `ENOENT`. A picture that
    /// moves on each scroll brings the same error back with each draw.
    refused: HashMap<u32, String>,
    results: Results,
}

impl ThumbCache {
    /// `dir` is `Paths::thumbs_dir()`. With `self_check`, each placement asks the terminal for
    /// its errors. A terminal without the Kitty protocol gets no pictures and no self check.
    pub(crate) fn new(
        terminal: TerminalAnswers,
        dir: PathBuf,
        tx: mpsc::UnboundedSender<Msg>,
        self_check: bool,
    ) -> Self {
        Self::with_capacity(terminal, dir, tx, DEFAULT_CAPACITY, self_check)
    }

    /// A test uses a small LRU to see the eviction.
    fn with_capacity(
        terminal: TerminalAnswers,
        dir: PathBuf,
        tx: mpsc::UnboundedSender<Msg>,
        capacity: NonZeroUsize,
        self_check: bool,
    ) -> Self {
        // The cache key, the thread names and the temp files of the picture module carry the app
        // name. Every reader of the name runs behind this cache, so the call sits here and not
        // in `main`, and the tests get the name too. A second call changes nothing.
        crate::pictures::names::set_app_name(env!("CARGO_PKG_NAME"));
        let self_check = self_check && terminal.kitty;
        let client = crate::http::http_client(REQUEST_TIMEOUT)
            .inspect_err(|error| {
                tracing::error!(error = format!("{error:#}"), "no thumbnail downloads");
            })
            .ok();
        Self {
            terminal,
            dir,
            tx,
            client,
            runtime: tokio::runtime::Handle::current(),
            ready: LruCache::new(capacity),
            next_kitty_id: 1,
            evicted: Vec::new(),
            frame: Placements::default(),
            frame_number: 1,
            screen: Screen::default().with_self_check(self_check),
            in_flight: HashSet::new(),
            failed: HashMap::new(),
            refused: HashMap::new(),
            results: Results::default(),
        }
    }

    /// The pixel size of one terminal cell, so the TUI can size a 16:9 box.
    pub(crate) fn cell_pixels(&self) -> CellSize {
        self.terminal.cell
    }

    /// A terminal without the Kitty protocol gets no pictures, so the TUI draws no picture box.
    pub(crate) const fn kitty_protocol(&self) -> bool {
        self.terminal.kitty
    }

    /// The pixel size of the decoded picture. If the picture is not decoded yet, the load starts
    /// in the background and `Msg::ThumbReady` follows. A terminal without the Kitty protocol
    /// gets no pictures.
    pub(crate) fn get(&mut self, key: &str, url: &str) -> Option<(u32, u32)> {
        if !self.kitty_protocol() {
            return None;
        }
        self.drain_results();
        if let Some(ready) = self.ready.get(key) {
            return Some(ready.bitmap.dimensions());
        }
        if let Some(size) = self.dim_from_bright(key) {
            return Some(size);
        }
        // A dimmed copy comes from the bitmap of its bright copy, so a focus change decodes no
        // file.
        let load = load::undimmed_key(key).unwrap_or_else(|| key.to_owned());
        let waits = self
            .failed
            .get(&load)
            .is_some_and(|failed| failed.elapsed() < RETRY_AFTER);
        if !waits && !self.in_flight.contains(&load) && !self.loads_file_of(&load) {
            self.spawn_load(&load, url);
        }
        None
    }

    /// Another copy of the same file loads now. On a cold cache, that load downloads the file.
    /// This copy waits for its `Msg::ThumbReady` and then reads the file from the disk.
    fn loads_file_of(&self, key: &str) -> bool {
        let file = load::file_key(key);
        self.in_flight
            .iter()
            .any(|other| load::file_key(other) == file)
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
        let ready = Ready {
            id,
            bitmap,
            placed: 0,
        };
        if let Some((_, old)) = self.ready.push(key, ready) {
            self.forget(&old);
        }
    }

    /// The next flush deletes the picture in the terminal.
    fn forget(&mut self, ready: &Ready) {
        self.refused.remove(&ready.id);
        self.evicted.push(ready.id);
    }

    /// Puts the picture on these cells of the frame that the TUI draws now. Under an overlay,
    /// the picture counts as placed, so it keeps both forms.
    pub(crate) fn place_picture(&mut self, key: &str, cells: Rect) {
        if let Some(ready) = self.ready.peek_mut(key) {
            ready.placed = self.frame_number;
            self.frame.place(ready.id, cells);
        }
    }

    /// Drops the second form of each picture that this frame does not place. The form that
    /// showed last stays. So only the pictures on screen keep the bright and the dimmed copy,
    /// and a focus change on screen sends no pixels.
    fn trim_hidden_copies(&mut self) {
        let frame = self.frame_number;
        let hidden: Vec<String> = self
            .ready
            .iter()
            .filter_map(|(key, dimmed)| {
                let bright_key = load::undimmed_key(key)?;
                let bright = self.ready.peek(&bright_key)?;
                if bright.placed == frame || dimmed.placed == frame {
                    return None;
                }
                Some(if dimmed.placed > bright.placed {
                    bright_key
                } else {
                    key.clone()
                })
            })
            .collect();
        for key in hidden {
            if let Some(ready) = self.ready.pop(&key) {
                self.forget(&ready);
            }
        }
    }

    /// An overlay covers the screen, so the frame that the TUI draws now places no picture.
    /// The loads go on as usual.
    pub(crate) fn hide_pictures(&mut self) {
        self.frame.hide();
    }

    /// Sends the placements of the drawn frame, after `terminal.draw`. A picture that the frame
    /// did not place loses its placement and its second form, and an evicted picture leaves the
    /// terminal.
    pub(crate) fn flush(&mut self, out: &mut impl std::io::Write) -> std::io::Result<()> {
        self.trim_hidden_copies();
        self.frame_number += 1;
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
                .map(|(_, ready)| Pixels::from(&ready.bitmap))
        };
        // The flush empties `frame`.
        let result = screen.flush(out, BACKEND, frame, evicted, pixels);
        evicted.clear();
        result
    }

    /// A resize to a new size clears the screen and deletes every picture. The next flush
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

    /// The byte cap of one flush left pictures of the frame for a later flush. The TUI must
    /// draw again soon.
    pub(crate) fn has_waiting(&self) -> bool {
        !self.screen.waiting().is_empty()
    }

    /// When the placements ask the terminal for its errors, the result is `true`. A test reads
    /// the mode.
    #[cfg(test)]
    pub(crate) const fn self_checks(&self) -> bool {
        self.screen.self_checks()
    }

    /// The terminal answers a placement of the self check only with an error. An `ENOENT` marks
    /// the picture lost, and the next flush that places it sends its pixels again.
    pub(crate) fn answer(&mut self, answer: &Answer) {
        if answer.is_missing() {
            if self.screen.answer(answer) {
                tracing::debug!(id = answer.id, "the terminal lost a picture");
            }
        } else if self.is_new_refusal(answer) {
            tracing::warn!(
                id = answer.id,
                error = answer.error,
                "the terminal refused a picture"
            );
        } else {
            tracing::debug!(
                id = answer.id,
                error = answer.error,
                "the same refusal again"
            );
        }
    }

    /// True for the first error of a picture and for a changed one. The log gets one warning
    /// per error and not one per draw.
    fn is_new_refusal(&mut self, answer: &Answer) -> bool {
        self.refused
            .insert(answer.id, answer.error.clone())
            .as_ref()
            != Some(&answer.error)
    }

    /// The terminal lost a picture since the last flush, so the TUI must draw again soon.
    pub(crate) const fn has_lost(&self) -> bool {
        self.screen.has_lost()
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
