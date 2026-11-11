//! Cache tests with the fixture picture and a local address that never answers: the shared
//! helpers. Each topic has its own file.

use std::path::Path;

use super::*;
use crate::http::server::{Reply, Server};

mod download;
mod looks;
mod screen;

const FIXTURE: &[u8] = include_bytes!("../fixtures/thumbnail.jpg");
const NEVER: &str = "http://127.0.0.1:1/never";

#[expect(deprecated, reason = "the only constructor that needs no terminal")]
fn cache(dir: &Path, capacity: usize) -> (ThumbCache, mpsc::UnboundedReceiver<Msg>) {
    crate::install_tls_provider();
    let (tx, rx) = mpsc::unbounded_channel();
    let mut picker = Picker::from_fontsize((8, 16).into());
    picker.set_protocol_type(ProtocolType::Kitty);
    let capacity = NonZeroUsize::new(capacity).unwrap();
    (
        ThumbCache::with_capacity(picker, dir.to_path_buf(), tx, capacity),
        rx,
    )
}

/// The alpha of one pixel of the ready picture of `key`.
fn alpha(cache: &ThumbCache, key: &str, (x, y): (u32, u32)) -> u8 {
    let bitmap = &cache.ready.peek(key).unwrap().bitmap;
    bitmap.to_rgba8().get_pixel(x, y).0[3]
}

async fn next(rx: &mut mpsc::UnboundedReceiver<Msg>) -> Msg {
    tokio::time::timeout(Duration::from_secs(20), rx.recv())
        .await
        .unwrap()
        .unwrap()
}
