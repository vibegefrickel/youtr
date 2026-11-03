//! The background load of one picture: the cache file or the download, then the decode.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use image::DynamicImage;
use tokio::sync::mpsc;

use crate::{msg::Msg, thumbs::Results};

/// A wider picture gets a downscale, so an avatar does not cost a megabyte.
const MAX_WIDTH: u32 = 640;
/// The target box of the downscale. A YouTube thumbnail is 16:9.
const MAX_HEIGHT: u32 = 360;
/// The key suffix of the grey, dimmed variant for a watched video.
const WATCHED_SUFFIX: &str = ":watched";
/// The key suffix of the channel pane copy. It shares the file of the plain key and has its
/// own Kitty id, so the grid and the channel pane place it apart.
const SMALL_SUFFIX: &str = ":small";
const WATCHED_BRIGHTNESS: i32 = -60;

/// Everything one load needs, so the task shares no state with the TUI.
pub(super) struct Task {
    pub(super) key: String,
    pub(super) url: String,
    pub(super) dir: PathBuf,
    pub(super) client: Option<reqwest::Client>,
    pub(super) tx: mpsc::UnboundedSender<Msg>,
    pub(super) results: Results,
}

impl Task {
    /// Loads the picture, stores the result and tells the TUI loop.
    pub(super) async fn run(self) {
        let outcome = self.load().await.map_err(|error| format!("{error:#}"));
        let message = match &outcome {
            Ok(_) => Msg::ThumbReady {
                key: self.key.clone(),
            },
            Err(error) => {
                tracing::debug!(key = %self.key, %error, "load a thumbnail");
                Msg::ThumbFailed {
                    key: self.key.clone(),
                    error: error.clone(),
                }
            }
        };
        if let Ok(mut results) = self.results.lock() {
            results.insert(self.key.clone(), outcome);
        }
        if self.tx.send(message).is_err() {
            tracing::debug!(key = %self.key, "the TUI quit before the thumbnail finished");
        }
    }

    /// The cache file wins over the network. A file that does not decode goes away, so the
    /// next start downloads it again.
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
            .context("join the decode task")?;
        if decoded.is_err()
            && let Err(error) = tokio::fs::remove_file(&path).await
        {
            tracing::debug!(path = %path.display(), %error, "delete a broken cache file");
        }
        decoded
    }

    /// Writes the cache file through a temporary name, so a crash leaves no half file under
    /// the real name.
    async fn download(&self, path: &Path) -> Result<Vec<u8>> {
        let client = self.client.as_ref().context("no HTTP client")?;
        let response = client
            .get(&self.url)
            .send()
            .await
            .context("fetch the picture")?;
        let status = response.status();
        if !status.is_success() {
            bail!("the picture answered with HTTP status {status}");
        }
        let bytes = response.bytes().await.context("read the picture")?.to_vec();
        tokio::fs::create_dir_all(&self.dir)
            .await
            .with_context(|| format!("create {}", self.dir.display()))?;
        // One temporary name per key: the plain and the watched key can download at once.
        let temporary = self.dir.join(format!("{}.tmp", self.key.replace(':', ".")));
        tokio::fs::write(&temporary, &bytes)
            .await
            .with_context(|| format!("write {}", temporary.display()))?;
        tokio::fs::rename(&temporary, path)
            .await
            .with_context(|| format!("rename to {}", path.display()))?;
        Ok(bytes)
    }
}

/// Decodes the bytes, shrinks a wide picture and greys the watched variant.
fn decode(bytes: &[u8], watched: bool) -> Result<DynamicImage> {
    let mut image = image::load_from_memory(bytes).context("decode the picture")?;
    if image.width() > MAX_WIDTH {
        image = image.thumbnail(MAX_WIDTH, MAX_HEIGHT);
    }
    if watched {
        image = image.grayscale().brighten(WATCHED_BRIGHTNESS);
    }
    Ok(image)
}
