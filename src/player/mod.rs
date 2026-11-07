//! Download and playback: yt-dlp for one video with its progress, and the video files of the
//! download directory. mpv plays a file or a stream.

mod download;
mod files;
mod mpv;
mod outcome;

pub(crate) use download::download;
pub(crate) use files::{downloaded_ids, erase_partial, find_downloaded};
pub(crate) use mpv::{play, stream};
pub(crate) use outcome::is_not_out_yet;
