//! The background load of one picture: the cache file or the download, then the decode.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use image::DynamicImage;
use tokio::sync::mpsc;

use crate::{
    msg::Msg,
    pictures::{
        decode::{ScreenImage, screen::load_for_screen},
        shape::copies::{self, Bitmap, Kind},
    },
    thumbs::Results,
};

/// A wider picture shrinks into this 16:9 box, so a large avatar does not cost a megabyte.
const MAX_WIDTH: u32 = 640;
const MAX_HEIGHT: u32 = 360;
/// The grey, dimmed variant for a watched video.
const WATCHED_SUFFIX: &str = ":watched";
/// The dimmed variant for the pane without the focus. The DIM text of a terminal has about half
/// its brightness, for example the `faint-opacity` of 0.5 in Ghostty.
const DIM_SUFFIX: &str = ":dim";
/// A copy for a box of cells: `<key>:box-<width>x<height>` with the box size in pixels. It
/// shares the file of the plain key and has its own Kitty id. With that id, the grid, the
/// channel pane and the header place the picture apart.
const BOX_SUFFIX: &str = ":box-";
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
    async fn load(&self) -> Result<Bitmap> {
        let (file_key, look) = parse_key(&self.key);
        let path = self.dir.join(format!("{file_key}.jpg"));
        if tokio::fs::metadata(&path).await.is_err() {
            self.download(&path).await?;
        }
        // The decode reads the file by its path, so a download costs a second read of the file.
        let file = path.clone();
        let decoded = tokio::task::spawn_blocking(move || decode(&file, &look))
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
    async fn download(&self, path: &Path) -> Result<()> {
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
        let bytes = response.bytes().await.context("read the picture")?;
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
            .with_context(|| format!("rename to {}", path.display()))
    }
}

/// The key of the dark copy of `key`. A box key wraps it: `<key>:dim:box-<width>x<height>`.
pub(crate) fn dimmed_key(key: &str) -> String {
    format!("{key}{DIM_SUFFIX}")
}

/// The key of the bright copy of a dimmed key. With it, the cache dims a decoded picture
/// without a second decode. `None` for a key that is not dimmed.
pub(super) fn undimmed_key(key: &str) -> Option<String> {
    let (file_key, look) = parse_key(key);
    look.dimmed.then(|| {
        Look {
            dimmed: false,
            ..look
        }
        .key(file_key)
    })
}

/// The key of the copy of `key` that fills a box of `width` x `height` pixels exactly.
pub(crate) fn boxed_key(key: &str, (width, height): (u32, u32)) -> String {
    format!("{key}{BOX_SUFFIX}{width}x{height}")
}

/// The plain key and the box size of a boxed key.
fn split_box(key: &str) -> (&str, Option<(u32, u32)>) {
    let Some((plain, size)) = key.rsplit_once(BOX_SUFFIX) else {
        return (key, None);
    };
    let parsed = size
        .split_once('x')
        .and_then(|(width, height)| Some((width.parse().ok()?, height.parse().ok()?)))
        .filter(|&(width, height): &(u32, u32)| width > 0 && height > 0);
    match parsed {
        Some(size) => (plain, Some(size)),
        None => (key, None),
    }
}

/// The file key and the look of a key: `<file>[:watched][:dim][:box-<width>x<height>]`. One
/// parser serves the load and the bright key, so the grammar lives in one place.
fn parse_key(key: &str) -> (&str, Look) {
    let (plain, cell_box) = split_box(key);
    let (plain, dimmed) = strip(plain, DIM_SUFFIX);
    let (file_key, watched) = strip(plain, WATCHED_SUFFIX);
    (
        file_key,
        Look {
            watched,
            dimmed,
            cell_box,
        },
    )
}

/// The key without `suffix`, and whether it had the suffix.
fn strip<'a>(key: &'a str, suffix: &str) -> (&'a str, bool) {
    key.strip_suffix(suffix)
        .map_or((key, false), |plain| (plain, true))
}

/// What the key of a picture asks for beside the file.
struct Look {
    watched: bool,
    dimmed: bool,
    cell_box: Option<(u32, u32)>,
}

impl Look {
    /// The key of `file_key` with this look, the inverse of `parse_key`.
    fn key(&self, file_key: &str) -> String {
        let mut key = file_key.to_owned();
        if self.watched {
            key.push_str(WATCHED_SUFFIX);
        }
        if self.dimmed {
            key.push_str(DIM_SUFFIX);
        }
        match self.cell_box {
            Some(cell_box) => boxed_key(&key, cell_box),
            None => key,
        }
    }
}

/// Runs on a blocking thread. The Kitty transmit takes 24-bit RGB, or RGBA for a box copy with
/// rounded corners and for a dimmed copy. Only the channel pane and the header use box keys.
/// Only the channel pictures get the corners and the inset. The grid thumbnails keep hard corners.
fn decode(path: &Path, look: &Look) -> Result<Bitmap> {
    // A zero box keeps the decoded size, so a box copy shrinks from the full picture.
    let decoded = load_for_screen(path, (0, 0)).context("decode the picture")?;
    let decoded = match look.cell_box {
        None if decoded.width() > MAX_WIDTH => decoded.fit_within(MAX_WIDTH, MAX_HEIGHT),
        _ => decoded,
    };
    let mut image = dynamic(decoded);
    if look.watched {
        image = image.grayscale().brighten(WATCHED_BRIGHTNESS);
    }
    let bitmap = match look.cell_box {
        Some(cell_box) => copies::boxed(&image, cell_box, Kind::Chat),
        None => Bitmap::of(image),
    };
    // The mask comes first, so the transparent corners stay transparent in the dimmed copy.
    Ok(if look.dimmed {
        copies::dimmed(&bitmap)
    } else {
        bitmap
    })
}

/// The watched look and the box copy read a `DynamicImage`. An opaque picture stays RGB, so the
/// Kitty transmit sends 3 bytes per pixel.
fn dynamic(image: ScreenImage) -> DynamicImage {
    match image {
        ScreenImage::Rgb(pixels) => DynamicImage::ImageRgb8(pixels),
        ScreenImage::Opaque(pixels) => {
            DynamicImage::ImageRgb8(DynamicImage::ImageRgba8(pixels).into_rgb8())
        }
        ScreenImage::Rgba(pixels) => DynamicImage::ImageRgba8(pixels),
    }
}
