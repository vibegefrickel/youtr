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
use ratatui_image::{picker::Picker, protocol::StatefulProtocol};
use tokio::sync::mpsc;

use crate::msg::Msg;

/// The number of pictures that stay decoded. Older ones leave the cache first.
const DEFAULT_CAPACITY: NonZeroUsize = NonZeroUsize::new(256).unwrap();
/// A picture wider than this gets a downscale, so an avatar does not cost a megabyte.
const MAX_WIDTH: u32 = 640;
/// The target box of the downscale. The ratio of a YouTube thumbnail is 16:9.
const MAX_HEIGHT: u32 = 360;
/// The key suffix for the grey variant that the TUI draws for a watched video.
const WATCHED_SUFFIX: &str = ":watched";
/// How much the grey variant gets darker.
const WATCHED_BRIGHTNESS: i32 = -60;
/// A slow server must not block a thumbnail task for ever.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

/// The finished decodes that the tasks hand to `get`, by key.
type Results = Arc<Mutex<HashMap<String, Result<DynamicImage, String>>>>;

/// The pictures that the TUI can draw right now, plus the downloads and decodes in flight.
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
    ready: LruCache<String, StatefulProtocol>,
    /// Keys with a task that has not been drained yet.
    in_flight: HashSet<String>,
    /// Keys that failed. They stay failed until the program restarts.
    failed: HashSet<String>,
    /// The tasks fill this box and `get` drains it.
    results: Results,
}

impl ThumbCache {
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
        install_tls_provider();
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
            return self.ready.get_mut(key);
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
                    let protocol = self.picker.new_resize_protocol(image);
                    self.ready.put(key, protocol);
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
        let (file_key, watched) = match self.key.strip_suffix(WATCHED_SUFFIX) {
            Some(plain) => (plain, true),
            None => (self.key.as_str(), false),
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

/// reqwest has no TLS provider of its own. The process installs ring once, and an installed one stays.
fn install_tls_provider() {
    if rustls::crypto::ring::default_provider()
        .install_default()
        .is_err()
    {
        tracing::debug!("a TLS provider is already installed");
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
