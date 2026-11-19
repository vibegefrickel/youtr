//! The terminal UI with vim keys. The channel list is on the left, and the thumbnail grid on the
//! right. The status bar and the message row are at the bottom. This module sets up the
//! terminal and reads its events. The session runs the loop.

mod app;
mod draw;
mod format;
pub(crate) use tuilibr::frame;
mod help;
mod keys;
mod mouse;
mod session;

use std::{ffi::OsString, io};

use anyhow::Context;
use crossterm::event::Event;
use ratatui::{Terminal, backend::CrosstermBackend};
use tokio::sync::mpsc;

use crate::{
    config::{Channels, Config},
    paths::Paths,
    pictures::kitty::{Loops, protocol, query::LateAnswers},
    store::Store,
    terminal::{
        Modes,
        start::{Start, StartOptions},
    },
    thumbs::ThumbCache,
    tui::session::Session,
};

/// The modes of the terminal for the run: the mouse for the clicks and the wheel, the focus
/// reports so the loop sends the pictures again when youtr gets the focus back.
const MODES: Modes = Modes {
    mouse: true,
    focus_reports: true,
    bracketed_paste: false,
    keyboard_enhancement: None,
};

/// The environment variable that turns the self check of the picture placements off with `0`.
const SELF_CHECK_VARIABLE: &str = "YOUTR_KITTY_SELF_CHECK";

/// The self check is on unless the variable is `0`, so a test of the terminal can turn it off.
fn self_check(value: Option<OsString>) -> bool {
    value.is_none_or(|value| value != "0")
}

/// Loads the store, starts the first refresh and runs the event loop until `q`.
pub(crate) async fn run(config: Config, paths: Paths) -> anyhow::Result<()> {
    let channels = Channels::load(&paths)?.channels;
    let mut store = Store::load(&paths)?;
    store.sync_channels(&channels);
    install_panic_hook();
    let mut terminal_session = crate::terminal::Session::enter(MODES).context("enter raw mode")?;
    let mut terminal =
        Terminal::new(CrosstermBackend::new(io::stdout())).context("start the terminal")?;
    let start = query_terminal();
    let (tx, messages) = mpsc::unbounded_channel();
    let self_check = self_check(std::env::var_os(SELF_CHECK_VARIABLE));
    tracing::info!(self_check, "the self check of the picture placements");
    let mut thumbs = ThumbCache::new(start, paths.thumbs_dir(), tx.clone(), self_check);
    let mut session = Session::new(config, paths, channels, store, tx);
    let result = session
        .event_loop(&mut terminal, &mut thumbs, messages, start.owed)
        .await;
    // The terminal keeps each picture until a delete. The next program must not inherit the
    // pictures.
    if let Err(error) = thumbs.delete_all(terminal.backend_mut()) {
        tracing::warn!(%error, "delete the pictures at the end");
    }
    if let Err(error) = terminal_session.restore() {
        tracing::warn!(%error, "give the terminal back");
    }
    result
}

/// The start queries read the tty themselves, so they run in raw mode and before the reader of
/// the keys starts. The probe picks the transfer medium: a temp file in a local terminal, direct
/// data when the terminal reads no file. youtr runs no SSH detection and fixes no loop path.
fn query_terminal() -> Start {
    let start = crate::terminal::start::query(StartOptions {
        transfer_override: None,
        loops: Some(Loops::Ticks),
        ssh: false,
    });
    if start.owed != LateAnswers::default() {
        tracing::debug!(owed = ?start.owed, "the terminal owes answers of the start queries");
    }
    if !start.shows_pictures() {
        tracing::warn!("the terminal answers no Kitty probe, youtr shows no pictures");
    }
    tracing::info!(
        kitty = start.shows_pictures(),
        cell = ?start.cell,
        transfer = protocol::describe(start.backend.transfer()),
        "the answers of the terminal"
    );
    start
}

/// A panic of the UI thread gives the terminal back before its message. A panic of a background
/// task goes to the log only, because tokio catches it and the TUI goes on. A message on stderr
/// breaks the screen, so the hook of the crate, which prints every panic, is not used.
fn install_panic_hook() {
    let ui_thread = std::thread::current().id();
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if std::thread::current().id() == ui_thread {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "the terminal is in a panic, a failed release cannot be reported"
            )]
            let _ = crate::terminal::release_terminal_to(
                &mut io::stdout(),
                MODES,
                crossterm::terminal::disable_raw_mode,
            );
            hook(info);
        } else {
            tracing::error!(%info, "a background task panicked");
        }
    }));
}

/// A thread reads the terminal, because crossterm's `EventStream` needs a `futures` crate. The
/// channel ends after the first read error.
pub(crate) fn terminal_events() -> anyhow::Result<mpsc::UnboundedReceiver<io::Result<Event>>> {
    let (tx, rx) = mpsc::unbounded_channel();
    std::thread::Builder::new()
        .name("terminal-events".to_owned())
        .spawn(move || {
            loop {
                let event = crossterm::event::read();
                let failed = event.is_err();
                if tx.send(event).is_err() || failed {
                    break;
                }
            }
        })
        .context("start the terminal reader")?;
    Ok(rx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_zero_turns_the_self_check_off() {
        assert!(self_check(None));
        assert!(self_check(Some("1".into())));
        assert!(!self_check(Some("0".into())));
    }

    #[tokio::test]
    async fn the_variable_reaches_the_screen_of_the_cache() {
        crate::install_tls_provider();
        let dir = tempfile::tempdir().unwrap();
        for (value, on) in [(None, true), (Some("0"), false)] {
            let (tx, _messages) = mpsc::unbounded_channel();
            let thumbs = ThumbCache::new(
                Start::for_kitty(frame::CellSize {
                    width: 8,
                    height: 16,
                }),
                dir.path().to_path_buf(),
                tx,
                self_check(value.map(OsString::from)),
            );
            assert_eq!(thumbs.self_checks(), on, "{value:?}");
        }
    }

    #[tokio::test]
    async fn a_terminal_without_the_kitty_protocol_has_no_self_check() {
        crate::install_tls_provider();
        let dir = tempfile::tempdir().unwrap();
        let (tx, _messages) = mpsc::unbounded_channel();
        let thumbs = ThumbCache::new(Start::without_kitty(), dir.path().to_path_buf(), tx, true);
        assert!(!thumbs.self_checks());
    }
}
