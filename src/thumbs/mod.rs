//! Pictures in the terminal: download a thumbnail into the cache directory, decode it off the
//! render thread and draw it through the Kitty graphics protocol with ratatui-image.
//!
//! The skeleton has the signatures only. Milestone 1 of `docs/PLAN.md` fills them in.

use std::path::PathBuf;

// The skeleton does not use these crates yet. The thumbs worker removes these two lines.
use image as _;
use lru as _;
use ratatui_image::{picker::Picker, protocol::StatefulProtocol};
use tokio::sync::mpsc;

use crate::msg::Msg;

/// The pictures that the TUI can draw right now, plus the downloads and decodes in flight.
pub(crate) struct ThumbCache {
    picker: Picker,
    /// One file per key in the cache directory.
    dir: PathBuf,
    tx: mpsc::UnboundedSender<Msg>,
}

impl ThumbCache {
    /// `picker` comes from the terminal query of the TUI. `dir` is `Paths::thumbs_dir()`.
    pub(crate) fn new(picker: Picker, dir: PathBuf, tx: mpsc::UnboundedSender<Msg>) -> Self {
        Self { picker, dir, tx }
    }

    /// The drawable picture for `key` (a video id or a channel id) when it is decoded. Else
    /// the cache starts the download and the decode in the background and returns `None`. A
    /// `Msg::ThumbReady { key }` follows, and the next `get` returns the picture.
    #[expect(
        clippy::unused_self,
        clippy::needless_pass_by_ref_mut,
        reason = "stub until the thumbs worker implements it"
    )]
    pub(crate) fn get(&mut self, _key: &str, _url: &str) -> Option<&mut StatefulProtocol> {
        None
    }
}
