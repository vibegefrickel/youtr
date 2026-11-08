//! The background load of one picture: the cache file or the download, then the decode.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use image::{DynamicImage, RgbaImage, imageops::FilterType};
use tokio::sync::mpsc;

use crate::{
    msg::Msg,
    thumbs::{Results, corners},
};

/// A wider picture shrinks into this 16:9 box, so a large avatar does not cost a megabyte.
const MAX_WIDTH: u32 = 640;
const MAX_HEIGHT: u32 = 360;
/// The grey, dimmed variant for a watched video.
const WATCHED_SUFFIX: &str = ":watched";
/// The dimmed variant for the pane without the focus. The DIM text of a terminal has about half
/// its brightness, for example the `faint-opacity` of 0.5 in Ghostty.
const DIM_SUFFIX: &str = ":dim";
/// The alpha of a dimmed picture in percent. The picture then blends into the background of the
/// terminal, in a dark and in a light theme.
const DIMMED_ALPHA_PERCENT: u16 = 50;
/// A copy for a box of cells: `<key>:box-<width>x<height>` with the box size in pixels. It
/// shares the file of the plain key and has its own Kitty id, so the grid, the channel pane and
/// the header place the picture apart.
const BOX_SUFFIX: &str = ":box-";
const WATCHED_BRIGHTNESS: i32 = -60;
/// The transparent pixels around a channel picture on each side, so two pictures in the channel
/// pane do not touch.
const CHANNEL_INSET: u32 = 1;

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
    async fn load(&self) -> Result<DynamicImage> {
        let (plain, cell_box) = split_box(&self.key);
        let (plain, dimmed) = match plain.strip_suffix(DIM_SUFFIX) {
            Some(plain) => (plain, true),
            None => (plain, false),
        };
        let (file_key, watched) = match plain.strip_suffix(WATCHED_SUFFIX) {
            Some(plain) => (plain, true),
            None => (plain, false),
        };
        let path = self.dir.join(format!("{file_key}.jpg"));
        let bytes = match tokio::fs::read(&path).await {
            Ok(bytes) => bytes,
            Err(_) => self.download(&path).await?,
        };
        let look = Look {
            watched,
            dimmed,
            cell_box,
        };
        let decoded = tokio::task::spawn_blocking(move || decode(&bytes, &look))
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

/// The key of the dark copy of `key`. A box key wraps it: `<key>:dim:box-<width>x<height>`.
pub(crate) fn dimmed_key(key: &str) -> String {
    format!("{key}{DIM_SUFFIX}")
}

/// The key of the bright copy of a dimmed key, so the cache can dim a decoded picture without a
/// second decode. `None` for a key that is not dimmed.
pub(super) fn undimmed_key(key: &str) -> Option<String> {
    let (plain, cell_box) = split_box(key);
    let bright = plain.strip_suffix(DIM_SUFFIX)?;
    Some(match cell_box {
        Some(cell_box) => boxed_key(bright, cell_box),
        None => bright.to_owned(),
    })
}

/// A copy of `image` with the alpha of each pixel at `DIMMED_ALPHA_PERCENT`. A transparent pixel
/// stays transparent. The Kitty transmit sends the copy as RGBA.
pub(super) fn dimmed(image: &DynamicImage) -> DynamicImage {
    let mut pixels = image.to_rgba8();
    for pixel in pixels.pixels_mut() {
        let alpha = (u16::from(pixel.0[3]) * DIMMED_ALPHA_PERCENT + 50) / 100;
        pixel.0[3] = u8::try_from(alpha).unwrap_or(u8::MAX);
    }
    DynamicImage::ImageRgba8(pixels)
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

/// What the key of a picture asks for beside the file.
struct Look {
    watched: bool,
    dimmed: bool,
    cell_box: Option<(u32, u32)>,
}

/// Runs on a blocking thread. The Kitty transmit takes 24-bit RGB, or RGBA for a box copy with
/// rounded corners and for a dimmed copy. Only the channel pane and the header use box keys, so
/// only the channel pictures get the corners and the inset. The grid thumbnails keep hard corners.
fn decode(bytes: &[u8], look: &Look) -> Result<DynamicImage> {
    let mut image = image::load_from_memory(bytes).context("decode the picture")?;
    if look.watched {
        image = image.grayscale().brighten(WATCHED_BRIGHTNESS);
    }
    let image = match look.cell_box {
        Some(cell_box) => channel_copy(&image, cell_box),
        None if image.width() > MAX_WIDTH => image.thumbnail(MAX_WIDTH, MAX_HEIGHT),
        None => image,
    };
    let image = match image {
        DynamicImage::ImageRgba8(_) => image,
        _ => DynamicImage::ImageRgb8(image.to_rgb8()),
    };
    // The mask comes first, so the transparent corners stay transparent in the dimmed copy.
    Ok(if look.dimmed { dimmed(&image) } else { image })
}

/// A channel picture: cut to the shape of the box less `CHANNEL_INSET` on each side, sized to
/// that exact size with `FilterType::Triangle`, rounded, and put in the middle of a transparent
/// box. The terminal then shows the copy without a scale, so the soft edge of the corners stays
/// one pixel. A small source grows too, so the inset stays one pixel. A box of 4 pixels or less
/// gets no inset.
fn channel_copy(source: &DynamicImage, (box_width, box_height): (u32, u32)) -> DynamicImage {
    let inset = if box_width > 4 * CHANNEL_INSET && box_height > 4 * CHANNEL_INSET {
        CHANNEL_INSET
    } else {
        0
    };
    let inner = (box_width - 2 * inset, box_height - 2 * inset);
    let picture = corners::round_corners(exact(&cover(source, inner), inner));
    if inset == 0 {
        return picture;
    }
    let mut canvas = RgbaImage::new(box_width, box_height);
    image::imageops::replace(
        &mut canvas,
        &picture.to_rgba8(),
        i64::from(inset),
        i64::from(inset),
    );
    DynamicImage::ImageRgba8(canvas)
}

/// `image` with exactly the size of the box. `Triangle` averages the pixels, so a shrink does not
/// alias.
fn exact(image: &DynamicImage, (box_width, box_height): (u32, u32)) -> DynamicImage {
    if (image.width(), image.height()) == (box_width, box_height) {
        return image.clone();
    }
    image.resize_exact(box_width, box_height, FilterType::Triangle)
}

/// The middle part of the picture with the shape of the box. The terminal scales a picture to
/// its cells, and a cell is not exactly 1:2, so a square avatar in a square box of whole cells
/// gets squished. Cut to the shape of the box, it scales evenly.
fn cover(image: &DynamicImage, (box_width, box_height): (u32, u32)) -> DynamicImage {
    let (width, height) = (u64::from(image.width()), u64::from(image.height()));
    let (box_width, box_height) = (u64::from(box_width), u64::from(box_height));
    let (cut_width, cut_height) = if width * box_height > height * box_width {
        (height * box_width / box_height, height)
    } else {
        (width, width * box_height / box_width)
    };
    let narrow = |value: u64| u32::try_from(value).unwrap_or(u32::MAX).max(1);
    let (cut_width, cut_height) = (narrow(cut_width), narrow(cut_height));
    let x = image.width().saturating_sub(cut_width) / 2;
    let y = image.height().saturating_sub(cut_height) / 2;
    image.crop_imm(x, y, cut_width, cut_height)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alpha(image: &DynamicImage, x: u32, y: u32) -> u8 {
        image.to_rgba8().get_pixel(x, y).0[3]
    }

    #[test]
    fn a_channel_copy_keeps_one_transparent_pixel_on_each_side() {
        let photo = DynamicImage::new_rgb8(400, 400);
        let copy = channel_copy(&photo, (40, 40));
        assert_eq!((copy.width(), copy.height()), (40, 40), "the exact box");
        for (x, y) in [(20, 0), (20, 39), (0, 20), (39, 20)] {
            assert_eq!(alpha(&copy, x, y), 0, "the inset at {x},{y}");
        }
        for (x, y) in [(20, 1), (20, 38), (1, 20), (38, 20)] {
            assert_eq!(alpha(&copy, x, y), 255, "the picture at {x},{y}");
        }
        let tiny = channel_copy(&photo, (4, 4));
        assert_eq!(alpha(&tiny, 2, 0), 255, "a tiny box gets no inset");
    }

    #[test]
    fn a_small_channel_picture_grows_to_the_box_less_the_inset() {
        let small = DynamicImage::new_rgb8(24, 24);
        let copy = channel_copy(&small, (64, 64));
        assert_eq!((copy.width(), copy.height()), (64, 64), "the exact box");
        assert_eq!(alpha(&copy, 32, 0), 0, "the inset");
        assert_eq!(
            alpha(&copy, 32, 1),
            255,
            "the picture starts after one pixel"
        );
        assert_eq!(alpha(&copy, 1, 1), 0, "a rounded corner");
    }
}
