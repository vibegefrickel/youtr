//! Cache tests with the fixture picture and a local address that never answers: the shared
//! helpers. Each topic has its own file.

use std::path::Path;

use super::*;
use crate::http::server::{Reply, Server};

mod download;
mod looks;
mod screen;
mod self_check;

const FIXTURE: &[u8] = include_bytes!("../fixtures/thumbnail.jpg");
const NEVER: &str = "http://127.0.0.1:1/never";

/// A cache without the self check, so the placements stay silent (`q=2`).
fn cache(dir: &Path, capacity: usize) -> (ThumbCache, mpsc::UnboundedReceiver<Msg>) {
    checked_cache(dir, capacity, false)
}

/// A cache on a Kitty terminal with the self check on or off.
fn checked_cache(
    dir: &Path,
    capacity: usize,
    self_check: bool,
) -> (ThumbCache, mpsc::UnboundedReceiver<Msg>) {
    crate::install_tls_provider();
    let (tx, rx) = mpsc::unbounded_channel();
    let terminal = Start::for_kitty(CellSize {
        width: 8,
        height: 16,
    });
    let capacity = NonZeroUsize::new(capacity).unwrap();
    (
        ThumbCache::with_capacity(terminal, dir.to_path_buf(), tx, capacity, self_check),
        rx,
    )
}

/// The alpha of one pixel of the ready picture of `key`.
fn alpha(cache: &mut ThumbCache, key: &str, (x, y): (u32, u32)) -> u8 {
    let bitmap = cache.pictures.get(key).unwrap();
    bitmap.to_rgba8().get_pixel(x, y).0[3]
}

/// A load of `key` runs now.
fn loads(cache: &ThumbCache, key: &str) -> bool {
    cache.pictures.in_flight().any(|other| other == key)
}

async fn next(rx: &mut mpsc::UnboundedReceiver<Msg>) -> Msg {
    tokio::time::timeout(Duration::from_secs(20), rx.recv())
        .await
        .unwrap()
        .unwrap()
}
