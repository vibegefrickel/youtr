//! The videos of the channels: the yt-dlp list of one channel and the refresh round over all
//! of them. The channel pages and the Takeout import live here too, because they fetch or write
//! the same channel data.

pub(crate) mod avatar;
pub(crate) mod import;
mod listing;
mod refresh;

pub(crate) use refresh::{refresh_all, refresh_once};

/// The entries of one list of the `/videos` tab.
pub(crate) const LIST_LENGTH: usize = 15;
/// The note when a list holds only new videos. `Store::misses_videos` finds that case.
pub(crate) const MISSED_VIDEOS: &str =
    "more new videos than one list holds since the last round, the older new ones are missing";
