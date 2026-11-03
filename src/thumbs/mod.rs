//! Pictures in the terminal: download a thumbnail into the cache directory, decode it off the
//! render thread and draw it through the Kitty graphics protocol with ratatui-image.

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
use ratatui_image::{
    FontSize,
    picker::{Capability, Picker, ProtocolType},
    protocol::{StatefulProtocol, StatefulProtocolType, kitty::StatefulKitty},
};
use tokio::sync::mpsc;

use crate::msg::Msg;

/// The number of pictures that stay decoded. Older ones leave the cache first. Each one is
/// about 1 MB in the terminal, and herdr stores each picture twice. 96 stay far below the
/// 320 MB at which Ghostty evicts pictures, also visible ones, and also more than one screen.
const DEFAULT_CAPACITY: NonZeroUsize = NonZeroUsize::new(96).unwrap();
/// A picture wider than this gets a downscale, so an avatar does not cost a megabyte.
const MAX_WIDTH: u32 = 640;
/// The target box of the downscale. The ratio of a YouTube thumbnail is 16:9.
const MAX_HEIGHT: u32 = 360;
/// The key suffix for the grey variant that the TUI draws for a watched video.
const WATCHED_SUFFIX: &str = ":watched";
/// The key suffix of the channel pane picture. It shares the file of the plain key and has its
/// own protocol, because one protocol in two sizes encodes again on every draw.
const SMALL_SUFFIX: &str = ":small";
/// How much the grey variant gets darker.
const WATCHED_BRIGHTNESS: i32 = -60;
/// A slow server must not block a thumbnail task for ever.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

/// The finished decodes that the tasks hand to `get`, by key.
type Results = Arc<Mutex<HashMap<String, Result<DynamicImage, String>>>>;

/// The pictures that the TUI can draw right now, plus the downloads and decodes in flight.
/// A drawable picture and the Kitty id that the terminal stores it under.
struct Ready {
    protocol: StatefulProtocol,
    /// `None` for a protocol that is not Kitty.
    kitty_id: Option<u32>,
}

pub(crate) struct ThumbCache {
    /// Makes a protocol from an image. It knows the font size and the graphics protocol.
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
    /// The Kitty id of the next picture. youtr picks the ids itself, so it can delete a
    /// picture in the terminal. ratatui-image sends a picture only once and never again.
    next_kitty_id: u32,
    /// The Kitty ids of the pictures that left the cache. The TUI deletes them in the terminal.
    evicted: Vec<u32>,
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
            in_flight: HashSet::new(),
            failed: HashSet::new(),
            results: Results::default(),
        }
    }

    /// The drawable picture for `key` (a video id or a channel id) when it is decoded. Else
    /// the cache starts the download and the decode in the background and returns `None`. A
    /// `Msg::ThumbReady { key }` follows, and the next `get` returns the picture. The tasks run
    /// on the runtime that was current in `new`, so `get` can run on any thread.
    pub(crate) fn get(&mut self, key: &str, url: &str) -> Option<&mut StatefulProtocol> {
        self.drain_results();
        if self.ready.contains(key) {
            return self.ready.get_mut(key).map(|ready| &mut ready.protocol);
        }
        if !self.failed.contains(key) && !self.in_flight.contains(key) {
            self.spawn_load(key, url);
        }
        None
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
                    let ready = self.ready_picture(image);
                    if let Some((_, old)) = self.ready.push(key, ready) {
                        self.evicted.extend(old.kitty_id);
                    }
                }
                Err(_) => {
                    self.failed.insert(key);
                }
            }
        }
    }

    /// The protocol of a decoded picture. A Kitty picture gets the next id of the cache.
    fn ready_picture(&mut self, image: DynamicImage) -> Ready {
        if self.picker.protocol_type() != ProtocolType::Kitty {
            return Ready {
                protocol: self.picker.new_resize_protocol(image),
                kitty_id: None,
            };
        }
        let id = self.next_kitty_id;
        self.next_kitty_id = self.next_kitty_id.wrapping_add(1).max(1);
        let compress = self
            .picker
            .capabilities()
            .contains(&Capability::KittyCompression);
        let kitty = StatefulKitty::new(id, std::env::var_os("TMUX").is_some(), compress);
        let protocol = StatefulProtocol::new(
            image,
            self.picker.font_size(),
            None,
            StatefulProtocolType::Kitty(kitty),
        );
        Ready {
            protocol,
            kitty_id: Some(id),
        }
    }

    /// The Kitty ids of the pictures that left the cache since the last call. The TUI deletes
    /// them in the terminal, so the store of the terminal stays small.
    pub(crate) fn take_evicted(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.evicted)
    }

    /// Every Kitty id that the cache holds, so the TUI can delete all pictures when it quits.
    pub(crate) fn kitty_ids(&self) -> Vec<u32> {
        self.ready
            .iter()
            .filter_map(|(_, ready)| ready.kitty_id)
            .collect()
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
        let picker = Picker::from_fontsize((8, 16).into());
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
    async fn an_evicted_kitty_picture_goes_out_for_a_delete() {
        let dir = tempfile::tempdir().unwrap();
        let (mut cache, mut rx) = cache(dir.path(), 2);
        cache.picker.set_protocol_type(ProtocolType::Kitty);
        for key in ["a", "b", "c"] {
            std::fs::write(dir.path().join(format!("{key}.jpg")), FIXTURE).unwrap();
            assert!(cache.get(key, NEVER).is_none());
            assert!(matches!(next(&mut rx).await, Msg::ThumbReady { .. }));
            assert!(cache.get(key, NEVER).is_some());
        }
        assert_eq!(cache.take_evicted(), [1]);
        assert!(cache.take_evicted().is_empty());
        let mut ids = cache.kitty_ids();
        ids.sort_unstable();
        assert_eq!(ids, [2, 3]);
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
