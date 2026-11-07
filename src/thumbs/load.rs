//! The background load of one picture: the cache file or the download, then the decode.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use image::{DynamicImage, RgbImage};
use tokio::sync::mpsc;

use crate::{msg::Msg, thumbs::Results};

/// A wider picture shrinks into this 16:9 box, so a large avatar does not cost a megabyte.
const MAX_WIDTH: u32 = 640;
const MAX_HEIGHT: u32 = 360;
/// The grey, dimmed variant for a watched video.
const WATCHED_SUFFIX: &str = ":watched";
/// The square copies of the channel pane and of the header. Each shares the file of the plain
/// key. Each has its own Kitty id, so the grid, the channel pane and the header place it apart.
const SQUARE_SUFFIXES: [&str; 2] = [":small", ":header"];
const WATCHED_BRIGHTNESS: i32 = -60;

/// The task shares no state with the TUI except `results`.
pub(super) struct Task {
    pub(super) key: String,
    pub(super) url: String,
    pub(super) dir: PathBuf,
    pub(super) client: Option<reqwest::Client>,
    pub(super) tx: mpsc::UnboundedSender<Msg>,
    pub(super) results: Results,
}

impl Task {
    /// Stores the result first, so the draw after the message finds it.
    pub(super) async fn run(self) {
        let (image, message) = match self.load().await {
            Ok(image) => (
                Some(image),
                Msg::ThumbReady {
                    key: self.key.clone(),
                },
            ),
            Err(error) => {
                let error = format!("{error:#}");
                tracing::debug!(key = %self.key, %error, "load a thumbnail");
                let key = self.key.clone();
                (None, Msg::ThumbFailed { key, error })
            }
        };
        if let Ok(mut results) = self.results.lock() {
            results.insert(self.key.clone(), image);
        }
        if self.tx.send(message).is_err() {
            tracing::debug!(key = %self.key, "the TUI quit before the thumbnail finished");
        }
    }

    /// The cache file wins over the network. youtr erases a file that does not decode, so the
    /// next start downloads it again.
    async fn load(&self) -> Result<RgbImage> {
        let square_plain = SQUARE_SUFFIXES
            .iter()
            .find_map(|suffix| self.key.strip_suffix(suffix));
        let square = square_plain.is_some();
        let plain = square_plain.unwrap_or(&self.key);
        let (file_key, watched) = match plain.strip_suffix(WATCHED_SUFFIX) {
            Some(plain) => (plain, true),
            None => (plain, false),
        };
        let path = self.dir.join(format!("{file_key}.jpg"));
        let bytes = match tokio::fs::read(&path).await {
            Ok(bytes) => bytes,
            Err(_) => self.download(&path).await?,
        };
        let decoded = tokio::task::spawn_blocking(move || decode(&bytes, watched, square))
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

/// Runs on a blocking thread. The Kitty transmit takes 24-bit RGB.
fn decode(bytes: &[u8], watched: bool, square: bool) -> Result<RgbImage> {
    let mut image = image::load_from_memory(bytes).context("decode the picture")?;
    if square {
        image = square_middle(&image);
    }
    if image.width() > MAX_WIDTH {
        image = image.thumbnail(MAX_WIDTH, MAX_HEIGHT);
    }
    if watched {
        image = image.grayscale().brighten(WATCHED_BRIGHTNESS);
    }
    Ok(image.to_rgb8())
}

/// The square in the middle of the picture, so a 16:9 thumbnail fills a square box as an
/// avatar does.
fn square_middle(image: &DynamicImage) -> DynamicImage {
    let side = image.width().min(image.height());
    let x = (image.width() - side) / 2;
    let y = (image.height() - side) / 2;
    image.crop_imm(x, y, side, side)
}
