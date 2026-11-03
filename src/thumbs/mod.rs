//! Pictures in the terminal: download a thumbnail into the cache directory, decode it off the
//! render thread and place it through the Kitty graphics protocol (`kitty.rs`).

mod kitty;

use std::{
    collections::{HashMap, HashSet},
    num::NonZeroUsize,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use anyhow::{Context as _, Result, bail};
use image::DynamicImage;
use lru::LruCache;
use ratatui::layout::Rect;
use ratatui_image::{
    FontSize,
    picker::{Picker, ProtocolType},
};
use tokio::sync::mpsc;

use crate::msg::Msg;

/// The number of pictures that stay decoded and stored in the terminal. Older ones leave first.
/// A thumbnail is 320x180, about 230 KB in the terminal, and herdr stores each picture twice.
/// 256 pictures are about 120 MB in herdr, far below the 320 MB at which Ghostty evicts, and
/// hold the grids of many channels, so a scroll back sends no picture again.
const DEFAULT_CAPACITY: NonZeroUsize = NonZeroUsize::new(256).unwrap();
/// A picture wider than this gets a downscale, so an avatar does not cost a megabyte.
const MAX_WIDTH: u32 = 640;
/// The target box of the downscale. The ratio of a YouTube thumbnail is 16:9.
const MAX_HEIGHT: u32 = 360;
/// The key suffix for the grey variant that the TUI draws for a watched video.
const WATCHED_SUFFIX: &str = ":watched";
/// The key suffix of the channel pane picture. It shares the file of the plain key and has its
/// own Kitty id, so the grid and the channel pane place it independently.
const SMALL_SUFFIX: &str = ":small";
/// How much the grey variant gets darker.
const WATCHED_BRIGHTNESS: i32 = -60;
/// A slow server must not block a thumbnail task for ever.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

/// The finished decodes that the tasks hand to `get`, by key.
type Results = Arc<Mutex<HashMap<String, Result<DynamicImage, String>>>>;

/// A decoded picture and the Kitty id that the terminal stores it under.
struct Ready {
    id: u32,
    image: image::RgbImage,
}

/// The pictures that the TUI can draw right now, plus the downloads and decodes in flight.
pub(crate) struct ThumbCache {
    /// The answer of the terminal query: the cell size in pixels and the graphics protocol.
    picker: Picker,
    /// One file per key in the cache directory.
    dir: PathBuf,
    /// The tasks tell the TUI loop here that a picture is ready or failed.
    tx: mpsc::UnboundedSender<Msg>,
    /// One client for all tasks, so the connections stay open. `None` when the build failed.
    client: Option<reqwest::Client>,
    /// The runtime of the tasks, so `get` also works on a thread outside the runtime.
    runtime: tokio::runtime::Handle,
    /// The drawable pictures. The least recently drawn one leaves first.
    ready: LruCache<String, Ready>,
    /// The Kitty id of the next picture.
    next_kitty_id: u32,
    /// The Kitty ids of the pictures that left the cache. The next flush deletes them.
    evicted: Vec<u32>,
    /// The cells of each picture in the frame that the TUI draws now.
    frame: HashMap<u32, Rect>,
    /// What the terminal holds already.
    screen: kitty::Screen,
    /// Keys with a task that has not been drained yet.
    in_flight: HashSet<String>,
    /// Keys that failed. They stay failed until the program restarts.
    failed: HashSet<String>,
    /// The tasks fill this box and `get` drains it.
    results: Results,
}

impl ThumbCache {
    /// The pixel size of one terminal cell, so the TUI can size a 16:9 box.
    pub(crate) fn cell_pixels(&self) -> FontSize {
        self.picker.font_size()
    }

    /// `picker` comes from the terminal query of the TUI. `dir` is `Paths::thumbs_dir()`.
    pub(crate) fn new(picker: Picker, dir: PathBuf, tx: mpsc::UnboundedSender<Msg>) -> Self {
        Self::with_capacity(picker, dir, tx, DEFAULT_CAPACITY)
    }

    /// The tests need a small LRU to see the eviction.
    pub(crate) fn with_capacity(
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
            .inspect_err(|error| tracing::error!(%error, "could not build the HTTP client"))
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

    /// The pixel size of the picture for `key` (a video id or a channel id) when it is
    /// decoded. Else the cache starts the download and the decode in the background and returns
    /// `None`. A `Msg::ThumbReady { key }` follows, and the next `get` returns the size. The
    /// tasks run on the runtime that was current in `new`, so `get` can run on any thread. A
    /// terminal without the Kitty protocol gets no pictures.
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

    /// Puts the picture of `key` on these cells in the frame that the TUI draws now.
    pub(crate) fn place_picture(&mut self, key: &str, cells: Rect) {
        if let Some(ready) = self.ready.peek(key) {
            self.frame.insert(ready.id, cells);
        }
    }

    /// Sends the placements of the drawn frame, after `terminal.draw`. The pictures that the
    /// frame did not place lose their placement, the dropped pictures go from the terminal.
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

    /// After a resize the screen is empty, so the next flush places every picture again.
    pub(crate) fn forget_placements(&mut self) {
        self.screen.forget_placements();
    }

    /// Deletes every picture in the terminal. youtr calls it when it quits.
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

    /// Starts the task for one key and marks the key as in flight.
    fn spawn_load(&mut self, key: &str, url: &str) {
        self.in_flight.insert(key.to_owned());
        let task = Task {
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

/// Everything one background load needs, so the task owns it and shares no state with the TUI.
struct Task {
    key: String,
    url: String,
    dir: PathBuf,
    client: Option<reqwest::Client>,
    tx: mpsc::UnboundedSender<Msg>,
    results: Results,
}

impl Task {
    /// Loads one picture, stores the result and tells the TUI loop.
    async fn run(self) {
        let outcome = self.load().await.map_err(|error| format!("{error:#}"));
        let message = match &outcome {
            Ok(_) => Msg::ThumbReady {
                key: self.key.clone(),
            },
            Err(error) => {
                tracing::debug!(key = %self.key, %error, "thumbnail failed");
                Msg::ThumbFailed {
                    key: self.key.clone(),
                    error: error.clone(),
                }
            }
        };
        if let Ok(mut results) = self.results.lock() {
            results.insert(self.key.clone(), outcome);
        }
        // A send error means the TUI quit. Nobody listens, so stop quietly.
        if self.tx.send(message).is_err() {
            tracing::debug!(key = %self.key, "TUI quit before the thumbnail finished");
        }
    }

    /// The cache file wins over the network. A file that does not decode goes away, so the next start downloads it again.
    async fn load(&self) -> Result<DynamicImage> {
        let plain = self.key.strip_suffix(SMALL_SUFFIX).unwrap_or(&self.key);
        let (file_key, watched) = match plain.strip_suffix(WATCHED_SUFFIX) {
            Some(plain) => (plain, true),
            None => (plain, false),
        };
        let path = self.dir.join(format!("{file_key}.jpg"));
        let bytes = match tokio::fs::read(&path).await {
            Ok(bytes) => bytes,
            Err(_) => self.download(&path).await?,
        };
        let decoded = tokio::task::spawn_blocking(move || decode(&bytes, watched))
            .await
            .context("decode task died")?;
        if decoded.is_err()
            && let Err(error) = tokio::fs::remove_file(&path).await
        {
            tracing::debug!(%error, "could not delete the broken cache file");
        }
        decoded
    }

    /// Fetches the url and writes the cache file through a temporary name, so a crash leaves
    /// no half file under the real name.
    async fn download(&self, path: &Path) -> Result<Vec<u8>> {
        let client = self.client.as_ref().context("no HTTP client")?;
        let response = client
            .get(&self.url)
            .send()
            .await
            .context("request failed")?;
        let status = response.status();
        if !status.is_success() {
            bail!("HTTP status {status}");
        }
        let bytes = response.bytes().await.context("body failed")?.to_vec();
        tokio::fs::create_dir_all(&self.dir)
            .await
            .context("cache directory")?;
        // One temporary name per key: the plain and the watched key can download at once.
        let temporary = self.dir.join(format!("{}.tmp", self.key.replace(':', ".")));
        tokio::fs::write(&temporary, &bytes)
            .await
            .context("cache write")?;
        tokio::fs::rename(&temporary, path)
            .await
            .context("cache rename")?;
        Ok(bytes)
    }
}

/// Decodes the bytes, shrinks a wide picture and greys the watched variant, off the render thread.
fn decode(bytes: &[u8], watched: bool) -> Result<DynamicImage> {
    let mut image = image::load_from_memory(bytes).context("decode failed")?;
    if image.width() > MAX_WIDTH {
        image = image.thumbnail(MAX_WIDTH, MAX_HEIGHT);
    }
    if watched {
        image = image.grayscale().brighten(WATCHED_BRIGHTNESS);
    }
    Ok(image)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &[u8] = include_bytes!("fixtures/thumbnail.jpg");
    const NEVER: &str = "http://127.0.0.1:1/never";

    #[expect(deprecated, reason = "the only constructor that needs no terminal")]
    fn cache(dir: &Path, capacity: usize) -> (ThumbCache, mpsc::UnboundedReceiver<Msg>) {
        crate::install_tls_provider();
        let (tx, rx) = mpsc::unbounded_channel();
        let mut picker = Picker::from_fontsize((8, 16).into());
        picker.set_protocol_type(ProtocolType::Kitty);
        let capacity = NonZeroUsize::new(capacity).unwrap();
        (
            ThumbCache::with_capacity(picker, dir.to_path_buf(), tx, capacity),
            rx,
        )
    }

    async fn next(rx: &mut mpsc::UnboundedReceiver<Msg>) -> Msg {
        tokio::time::timeout(Duration::from_secs(20), rx.recv())
            .await
            .unwrap()
            .unwrap()
    }

    #[tokio::test]
    async fn cached_file_wins_over_the_network() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("abc.jpg"), FIXTURE).unwrap();
        let (mut cache, mut rx) = cache(dir.path(), 4);
        assert!(cache.get("abc", NEVER).is_none());
        assert!(matches!(next(&mut rx).await, Msg::ThumbReady { key } if key == "abc"));
        assert!(cache.get("abc", NEVER).is_some());
    }

    #[tokio::test]
    async fn watched_key_shares_the_file_and_has_its_own_decode() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("abc.jpg"), FIXTURE).unwrap();
        let (mut cache, mut rx) = cache(dir.path(), 4);
        assert!(cache.get("abc:watched", NEVER).is_none());
        assert!(matches!(next(&mut rx).await, Msg::ThumbReady { key } if key == "abc:watched"));
        assert!(cache.get("abc:watched", NEVER).is_some());
        assert!(cache.get("abc", NEVER).is_none());
        assert!(matches!(next(&mut rx).await, Msg::ThumbReady { key } if key == "abc"));
        assert!(cache.get("abc", NEVER).is_some());
    }

    #[tokio::test]
    async fn small_key_shares_the_file() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("abc.jpg"), FIXTURE).unwrap();
        let (mut cache, mut rx) = cache(dir.path(), 4);
        assert!(cache.get("abc:small", NEVER).is_none());
        assert!(matches!(next(&mut rx).await, Msg::ThumbReady { key } if key == "abc:small"));
        assert!(cache.get("abc:small", NEVER).is_some());
        assert!(!dir.path().join("abc:small.jpg").exists());
    }

    #[tokio::test]
    async fn broken_cached_file_fails_and_is_deleted() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("bad.jpg"), "nope").unwrap();
        let (mut cache, mut rx) = cache(dir.path(), 4);
        assert!(cache.get("bad", NEVER).is_none());
        assert!(matches!(next(&mut rx).await, Msg::ThumbFailed { key, .. } if key == "bad"));
        assert!(!dir.path().join("bad.jpg").exists());
        assert!(cache.get("bad", NEVER).is_none());
        assert!(!cache.in_flight.contains("bad"));
        for _ in 0..10 {
            tokio::task::yield_now().await;
        }
        assert!(rx.try_recv().is_err());
    }

    #[tokio::test]
    async fn failed_download_leaves_no_file() {
        let dir = tempfile::tempdir().unwrap();
        let (mut cache, mut rx) = cache(dir.path(), 4);
        assert!(cache.get("x", "http://127.0.0.1:1/x.jpg").is_none());
        assert!(matches!(next(&mut rx).await, Msg::ThumbFailed { key, .. } if key == "x"));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[tokio::test]
    async fn the_oldest_key_leaves_a_full_lru() {
        let dir = tempfile::tempdir().unwrap();
        let (mut cache, mut rx) = cache(dir.path(), 2);
        for key in ["a", "b", "c"] {
            std::fs::write(dir.path().join(format!("{key}.jpg")), FIXTURE).unwrap();
            assert!(cache.get(key, NEVER).is_none());
            assert!(matches!(next(&mut rx).await, Msg::ThumbReady { .. }));
            // Drain the result into the LRU before the next key.
            assert!(cache.get(key, NEVER).is_some());
        }
        assert!(cache.get("a", NEVER).is_none());
        assert!(cache.in_flight.contains("a"));
        assert!(cache.get("c", NEVER).is_some());
    }

    #[tokio::test]
    async fn placed_pictures_go_out_and_an_evicted_one_gets_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let (mut cache, mut rx) = cache(dir.path(), 2);
        let flush = |cache: &mut ThumbCache| {
            let mut out = Vec::new();
            cache.flush(&mut out).unwrap();
            String::from_utf8(out).unwrap()
        };
        for (index, key) in ["a", "b", "c"].into_iter().enumerate() {
            std::fs::write(dir.path().join(format!("{key}.jpg")), FIXTURE).unwrap();
            assert!(cache.get(key, NEVER).is_none());
            assert!(matches!(next(&mut rx).await, Msg::ThumbReady { .. }));
            assert_eq!(cache.get(key, NEVER), Some((320, 180)));
            cache.place_picture(key, Rect::new(0, 0, 8, 3));
            let out = flush(&mut cache);
            let id = index + 1;
            assert!(
                out.contains(&format!("a=t,f=24,t=d,s=320,v=180,i={id},")),
                "{key}"
            );
            assert!(out.contains(&format!("a=p,i={id},p=1,c=8,r=3")), "{key}");
            // `c` pushes `a` out of the LRU of 2, so its flush deletes `a` in the terminal.
            let deleted = out.contains("\x1b_Ga=d,d=I,i=1,q=2\x1b\\");
            assert_eq!(deleted, key == "c", "{key}: {out:?}");
        }
        let mut out = Vec::new();
        cache.delete_all(&mut out).unwrap();
        assert_eq!(String::from_utf8(out).unwrap().matches("d=I").count(), 2);
    }

    #[tokio::test]
    async fn a_terminal_without_kitty_gets_no_pictures() {
        let dir = tempfile::tempdir().unwrap();
        let (mut cache, _rx) = cache(dir.path(), 2);
        cache.picker.set_protocol_type(ProtocolType::Halfblocks);
        std::fs::write(dir.path().join("a.jpg"), FIXTURE).unwrap();
        assert_eq!(cache.get("a", NEVER), None);
        assert!(cache.in_flight.is_empty(), "no load starts");
    }

    #[tokio::test]
    #[ignore = "calls ytimg.com, run with `just test-online`"]
    async fn downloads_a_real_thumbnail() {
        let dir = tempfile::tempdir().unwrap();
        let (mut cache, mut rx) = cache(dir.path(), 4);
        let url = "https://i.ytimg.com/vi/dQw4w9WgXcQ/mqdefault.jpg";
        assert!(cache.get("rick", url).is_none());
        assert!(matches!(next(&mut rx).await, Msg::ThumbReady { .. }));
        assert!(cache.get("rick", url).is_some());
        assert!(dir.path().join("rick.jpg").exists());
    }
}
