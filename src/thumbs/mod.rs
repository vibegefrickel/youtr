//! Pictures in the terminal: download a thumbnail into the cache directory, decode it off the
//! render thread and place it through the Kitty graphics protocol (`kitty.rs`).

mod kitty;
mod load;
#[cfg(test)]
mod tests;

use std::{
    collections::{HashMap, HashSet},
    num::NonZeroUsize,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

use image::DynamicImage;
use lru::LruCache;
use ratatui::layout::Rect;
use ratatui_image::{
    FontSize,
    picker::{Picker, ProtocolType},
};
use tokio::sync::mpsc;

use crate::msg::Msg;

/// The pictures that stay decoded and stored in the terminal. A thumbnail is 320x180, about
/// 230 KB in the terminal, and herdr stores each picture twice. 256 pictures are about 120 MB
/// in herdr, far below the 320 MB at which Ghostty evicts. They hold the grids of many
/// channels, so a scroll back sends no picture again.
const DEFAULT_CAPACITY: NonZeroUsize = NonZeroUsize::new(256).unwrap();
/// A slow server must not block a thumbnail task for ever.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

/// The finished decodes by key. The tasks fill it, and `get` drains it.
type Results = Arc<Mutex<HashMap<String, Result<DynamicImage, String>>>>;

/// A decoded picture and the Kitty id that the terminal stores it under.
struct Ready {
    id: u32,
    image: image::RgbImage,
}

/// The pictures that the TUI can draw now, plus the downloads and decodes in flight.
pub(crate) struct ThumbCache {
    /// The answer of the terminal query: the cell size in pixels and the graphics protocol.
    picker: Picker,
    /// One file per key.
    dir: PathBuf,
    tx: mpsc::UnboundedSender<Msg>,
    /// One client for all tasks, so the connections stay open. `None` when the build failed.
    client: Option<reqwest::Client>,
    /// The runtime of the tasks, so `get` also works on a thread outside the runtime.
    runtime: tokio::runtime::Handle,
    /// The least recently drawn picture leaves first.
    ready: LruCache<String, Ready>,
    next_kitty_id: u32,
    /// The Kitty ids of the pictures that left the cache. The next flush deletes them.
    evicted: Vec<u32>,
    /// The cells of each picture in the frame that the TUI draws now.
    frame: HashMap<u32, Rect>,
    /// What the terminal holds already.
    screen: kitty::Screen,
    /// The keys with a task whose result is not drained yet.
    in_flight: HashSet<String>,
    /// The keys that failed. They stay failed until the next start.
    failed: HashSet<String>,
    results: Results,
}

impl ThumbCache {
    /// `picker` comes from the terminal query of the TUI. `dir` is `Paths::thumbs_dir()`.
    pub(crate) fn new(picker: Picker, dir: PathBuf, tx: mpsc::UnboundedSender<Msg>) -> Self {
        Self::with_capacity(picker, dir, tx, DEFAULT_CAPACITY)
    }

    /// The tests use a small LRU to see the eviction.
    fn with_capacity(
        picker: Picker,
        dir: PathBuf,
        tx: mpsc::UnboundedSender<Msg>,
        capacity: NonZeroUsize,
    ) -> Self {
        let user_agent = concat!("youtr/", env!("CARGO_PKG_VERSION"));
        let client = reqwest::Client::builder()
            .user_agent(user_agent)
            .timeout(REQUEST_TIMEOUT)
            .build()
            .inspect_err(|error| tracing::error!(%error, "build the HTTP client"))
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
            frame: HashMap::new(),
            screen: kitty::Screen::default(),
            in_flight: HashSet::new(),
            failed: HashSet::new(),
            results: Results::default(),
        }
    }

    /// The pixel size of one terminal cell, so the TUI can size a 16:9 box.
    pub(crate) fn cell_pixels(&self) -> FontSize {
        self.picker.font_size()
    }

    /// The pixel size of the decoded picture. Else the load starts in the background and
    /// `Msg::ThumbReady` follows. A terminal without the Kitty protocol gets no pictures.
    pub(crate) fn get(&mut self, key: &str, url: &str) -> Option<(u32, u32)> {
        if self.picker.protocol_type() != ProtocolType::Kitty {
            return None;
        }
        self.drain_results();
        if let Some(ready) = self.ready.get(key) {
            return Some(ready.image.dimensions());
        }
        if !self.failed.contains(key) && !self.in_flight.contains(key) {
            self.spawn_load(key, url);
        }
        None
    }

    /// Puts the picture on these cells in the frame that the TUI draws now.
    pub(crate) fn place_picture(&mut self, key: &str, cells: Rect) {
        if let Some(ready) = self.ready.peek(key) {
            self.frame.insert(ready.id, cells);
        }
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
                    (
                        ready.image.width(),
                        ready.image.height(),
                        ready.image.as_raw().as_slice(),
                    )
                })
        };
        let result = screen.update(out, frame, evicted, pixels);
        frame.clear();
        evicted.clear();
        result
    }

    /// A resize clears the screen, so the next flush places every picture again.
    pub(crate) fn forget_placements(&mut self) {
        self.screen.forget_placements();
    }

    /// The terminal keeps a picture until a delete, so youtr deletes them all when it quits.
    pub(crate) fn delete_all(&self, out: &mut impl std::io::Write) -> std::io::Result<()> {
        kitty::delete_all(out, &self.screen.sent())
    }

    /// Moves the finished decodes into the LRU or the failed set, on the render thread.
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
            match result {
                Ok(image) => {
                    let id = self.next_kitty_id;
                    self.next_kitty_id = self.next_kitty_id.wrapping_add(1).max(1);
                    let ready = Ready {
                        id,
                        image: image.to_rgb8(),
                    };
                    if let Some((_, old)) = self.ready.push(key, ready) {
                        self.evicted.push(old.id);
                    }
                }
                Err(_) => {
                    self.failed.insert(key);
                }
            }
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
