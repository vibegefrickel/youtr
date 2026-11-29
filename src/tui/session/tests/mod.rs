//! Session tests: the shared helpers. Each topic has its own file.

use std::{collections::HashSet, path::Path, time::Duration};

use crossterm::event::KeyEvent;
use jiff::Timestamp;

use super::*;
pub(super) use crate::player::fake_program;
use crate::{
    http::server::{Reply, Server},
    model::ChannelId,
    terminal::start::Start,
    tui::{
        app::{Mode, Pane, Running, tests::feed},
        keys::Action,
    },
};

mod answers;
mod clock;
mod commands;
mod downloads;
mod events;
mod marks;
mod refresh;
mod run_loop;

/// Writes empty files into the download directory of the session.
fn files(session: &Session, names: &[&str]) -> PathBuf {
    let dir = session.download_dir();
    std::fs::create_dir_all(&dir).unwrap();
    for name in names {
        std::fs::write(dir.join(name), b"").unwrap();
    }
    dir
}

fn press(session: &mut Session, character: char) {
    let key = KeyEvent::new(KeyCode::Char(character), KeyModifiers::NONE);
    assert!(!session.on_event(&Event::Key(key)));
}

/// A session on a tempdir. `with_channel` follows the channel `UC1`.
fn session(root: &Path, with_channel: bool) -> Session {
    wired(root, with_channel).0
}

/// The session and the receiver of the messages of its tasks.
fn wired(root: &Path, with_channel: bool) -> (Session, mpsc::UnboundedReceiver<Msg>) {
    let paths = Paths::below(root, root.to_path_buf());
    let channels = with_channel
        .then(|| feed("UC1", "One", 2, 1).channel)
        .into_iter()
        .collect();
    let (tx, messages) = mpsc::unbounded_channel();
    // The config names programs that do not exist, so no test starts yt-dlp or mpv by accident.
    let config = Config {
        mpv: root.join("no-mpv").display().to_string(),
        yt_dlp: root.join("no-yt-dlp").display().to_string(),
        ..Config::default()
    };
    let session = Session::new(config, paths, channels, Store::default(), tx);
    (session, messages)
}

async fn next(messages: &mut mpsc::UnboundedReceiver<Msg>) -> Msg {
    tokio::time::timeout(Duration::from_secs(20), messages.recv())
        .await
        .unwrap()
        .unwrap()
}

fn mouse(kind: MouseEventKind) -> Event {
    Event::Mouse(crossterm::event::MouseEvent {
        kind,
        column: 1,
        row: 1,
        modifiers: KeyModifiers::NONE,
    })
}

/// A running download without a percent yet.
fn running(video: &VideoId) -> Running {
    Running {
        video: video.clone(),
        percent: None,
    }
}

/// A cache with the self check on a Kitty terminal. Its files go into `dir`.
fn thumbs(dir: &Path) -> (ThumbCache, mpsc::UnboundedReceiver<Msg>) {
    crate::install_tls_provider();
    let (tx, messages) = mpsc::unbounded_channel();
    (
        ThumbCache::new(
            Start::for_kitty(frame::CellSize {
                width: 8,
                height: 16,
            }),
            dir.to_path_buf(),
            tx,
            true,
        ),
        messages,
    )
}
