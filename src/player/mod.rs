//! Download and playback: run yt-dlp for one video, report its progress, find a file that is
//! downloaded already, and start mpv on the file.
//!
//! The skeleton has the signatures only. Milestone 1 of `docs/PLAN.md` fills them in.

use std::path::{Path, PathBuf};

use anyhow::bail;
use tokio::sync::mpsc;

use crate::{config::Config, model::VideoId, msg::Msg};

/// A file in the download directory whose name ends in `[<id>].<ext>`, as the yt-dlp output
/// template of youtr writes it. `None` when the video is not downloaded yet.
pub(crate) fn find_downloaded(_download_dir: &Path, _video: &VideoId) -> Option<PathBuf> {
    None
}

/// Runs yt-dlp for the video and sends `Msg::DownloadProgress` while it runs. Returns the path
/// of the written file.
#[expect(
    clippy::unused_async,
    reason = "stub until the player worker implements it"
)]
pub(crate) async fn download(
    _config: &Config,
    _download_dir: &Path,
    _video: &VideoId,
    _tx: mpsc::UnboundedSender<Msg>,
) -> anyhow::Result<PathBuf> {
    bail!("download is not implemented yet (docs/PLAN.md, milestone 1)")
}

/// Starts mpv on the file in its own window and returns at once. `Msg::PlayerExited` follows
/// when mpv ends.
pub(crate) fn play(
    _config: &Config,
    _path: &Path,
    _video: &VideoId,
    _tx: mpsc::UnboundedSender<Msg>,
) -> anyhow::Result<()> {
    bail!("playback is not implemented yet (docs/PLAN.md, milestone 1)")
}
