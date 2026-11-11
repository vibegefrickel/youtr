//! The terminal UI: the channel list on the left, the thumbnail grid on the right, the status
//! bar and the message row at the bottom, and vim keys. This module sets up the terminal and
//! reads its events. The session runs the loop.

mod app;
mod draw;
mod format;
#[expect(
    unused_imports,
    reason = "the shared frame holds items that youtr does not use yet"
)]
pub(crate) mod frame;
mod help;
mod keys;
mod mouse;
mod session;

use std::{ffi::OsString, io};

use anyhow::Context;
use crossterm::event::{
    DisableFocusChange, DisableMouseCapture, EnableFocusChange, EnableMouseCapture, Event,
};
use ratatui::{DefaultTerminal, Terminal, backend::CrosstermBackend};
use ratatui_image::picker::Picker;
use tokio::sync::mpsc;

use crate::{
    config::{Channels, Config},
    paths::Paths,
    store::Store,
    thumbs::ThumbCache,
    tui::session::Session,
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
    // The query needs the terminal in its normal mode, so it runs before raw mode.
    let picker = Picker::from_query_stdio().unwrap_or_else(|error| {
        tracing::warn!(
            ?error,
            "the terminal answers no picture query, youtr shows no pictures"
        );
        Picker::halfblocks()
    });
    let (tx, messages) = mpsc::unbounded_channel();
    let self_check = self_check(std::env::var_os(SELF_CHECK_VARIABLE));
    tracing::info!(self_check, "the self check of the picture placements");
    let mut thumbs = ThumbCache::new(picker, paths.thumbs_dir(), tx.clone(), self_check);
    let mut session = Session::new(config, paths, channels, store, tx);
    let mut terminal = init_terminal().inspect_err(|_| restore_terminal())?;
    let result = session
        .event_loop(&mut terminal, &mut thumbs, messages)
        .await;
    // The terminal keeps each picture until a delete. The next program must not inherit the
    // pictures.
    if let Err(error) = thumbs.delete_all(terminal.backend_mut()) {
        tracing::warn!(%error, "delete the pictures at the end");
    }
    restore_terminal();
    result
}

/// Raw mode, the alternate screen, the mouse capture and the focus reports, as
/// `ratatui::try_init` does it, but with the panic hook of youtr. The focus report tells the loop
/// to send the pictures again when youtr gets the focus back.
fn init_terminal() -> anyhow::Result<DefaultTerminal> {
    install_panic_hook();
    crossterm::terminal::enable_raw_mode().context("enable raw mode")?;
    crossterm::execute!(
        io::stdout(),
        crossterm::terminal::EnterAlternateScreen,
        EnableMouseCapture,
        EnableFocusChange
    )
    .context("enter the alternate screen")?;
    Terminal::new(CrosstermBackend::new(io::stdout())).context("start the terminal")
}

/// Every exit path calls this. The mouse capture and the focus reports go off first, so the
/// shell never receives such reports.
fn restore_terminal() {
    if let Err(error) = crossterm::execute!(io::stdout(), DisableMouseCapture, DisableFocusChange) {
        tracing::warn!(%error, "disable the mouse capture and the focus reports");
    }
    ratatui::restore();
}

/// A panic of the UI thread restores the terminal before its message. A panic of a background
/// task goes to the log only, because tokio catches it and the TUI goes on. A message on stderr
/// breaks the screen.
fn install_panic_hook() {
    let ui_thread = std::thread::current().id();
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if std::thread::current().id() == ui_thread {
            restore_terminal();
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
    use ratatui_image::picker::ProtocolType;

    use super::*;

    #[test]
    fn only_a_zero_turns_the_self_check_off() {
        assert!(self_check(None));
        assert!(self_check(Some("1".into())));
        assert!(!self_check(Some("0".into())));
    }

    #[tokio::test]
    #[expect(deprecated, reason = "the only constructor that needs no terminal")]
    async fn the_variable_reaches_the_screen_of_the_cache() {
        crate::install_tls_provider();
        let dir = tempfile::tempdir().unwrap();
        let mut picker = Picker::from_fontsize((8, 16).into());
        picker.set_protocol_type(ProtocolType::Kitty);
        for (value, on) in [(None, true), (Some("0"), false)] {
            let (tx, _messages) = mpsc::unbounded_channel();
            let thumbs = ThumbCache::new(
                picker.clone(),
                dir.path().to_path_buf(),
                tx,
                self_check(value.map(OsString::from)),
            );
            assert_eq!(thumbs.self_checks(), on, "{value:?}");
        }
    }

    #[tokio::test]
    #[expect(deprecated, reason = "the only constructor that needs no terminal")]
    async fn a_terminal_without_the_kitty_protocol_has_no_self_check() {
        crate::install_tls_provider();
        let dir = tempfile::tempdir().unwrap();
        let (tx, _messages) = mpsc::unbounded_channel();
        let picker = Picker::from_fontsize((8, 16).into());
        let thumbs = ThumbCache::new(picker, dir.path().to_path_buf(), tx, true);
        assert!(!thumbs.self_checks());
    }
}
