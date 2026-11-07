//! Session tests: the shared helpers. Each topic has its own file.

use std::{collections::HashSet, path::Path};

use chrono::Utc;
use crossterm::event::KeyEvent;

use super::*;
use crate::{
    http::server::{Reply, Server},
    model::ChannelId,
    tui::{
        app::{Mode, Pane, Running, tests::feed},
        keys::Action,
    },
};

mod commands;
mod downloads;
mod events;
mod marks;
mod refresh;

const FEED: &[u8] = include_bytes!("../../../feed/fixtures/feed.xml");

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

/// An executable shell script in `dir`. Returns its path for a config value.
fn script(dir: &Path, name: &str, body: &str) -> String {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path.display().to_string()
}

async fn next(messages: &mut mpsc::UnboundedReceiver<Msg>) -> Msg {
    tokio::time::timeout(std::time::Duration::from_secs(20), messages.recv())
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
