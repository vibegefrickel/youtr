//! The messages that the background tasks send to the TUI loop. Every task gets a clone of the
//! `mpsc::UnboundedSender<Msg>` and the loop applies each message to the app state.

use std::path::PathBuf;

use crate::model::{ChannelFeed, ChannelId, ChannelPage, VideoId};

#[derive(Debug)]
pub(crate) enum Msg {
    /// The video list of one channel arrived. The store merges it and the channel list re-sorts.
    FeedFetched(ChannelFeed),
    /// The video list of one channel failed. The old entries stay, and the message row shows the error.
    FeedFailed {
        channel: ChannelId,
        error: String,
    },
    /// Every feed of the current refresh round is finished.
    RefreshDone,
    /// A picture is decoded and ready to draw. `key` is the cache key of the picture.
    ThumbReady {
        key: String,
    },
    /// A picture did not load. The cell keeps its placeholder.
    ThumbFailed {
        key: String,
        error: String,
        /// The URL, if the server answered 404 or 410. An avatar with a dead URL loses it.
        dead_url: Option<String>,
    },
    /// yt-dlp reported progress. `percent` is 0 to 100.
    DownloadProgress {
        video: VideoId,
        percent: f32,
    },
    /// yt-dlp wrote the file. If `Enter` asked for this video, mpv plays the file.
    DownloadDone {
        video: VideoId,
        path: PathBuf,
    },
    DownloadFailed {
        video: VideoId,
        error: String,
    },
    /// The video is a premiere, a live stream or for members first. The TUI hides it until the
    /// next start.
    NotOutYet {
        video: VideoId,
    },
    /// The channel page named the avatar, the handle and the description of the channel.
    PageFound {
        channel: ChannelId,
        page: ChannelPage,
    },
    /// The partial files of a cancelled download are gone, so the video can download again.
    PartialErased {
        video: VideoId,
    },
    /// mpv ended. The message row names the end.
    PlayerExited {
        video: VideoId,
        success: bool,
    },
}
