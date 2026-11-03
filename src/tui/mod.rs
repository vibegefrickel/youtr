//! The terminal UI: the channel list on the left, the thumbnail grid on the right, a status
//! line at the bottom, and vim keys. This file holds the terminal setup and the event
//! sources. The session in `session.rs` runs the loop.

mod app;
mod downloads;
mod draw;
mod format;
mod grid;
mod help;
mod keys;
mod mouse;
mod session;

use std::io;

use anyhow::Context;
use crossterm::event::{DisableMouseCapture, EnableMouseCapture, Event};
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

/// Loads the store, starts the first refresh and runs the event loop until `q`.
pub(crate) async fn run(config: Config, paths: Paths) -> anyhow::Result<()> {
    let channels = Channels::load(&paths)?.channels;
    let mut store = Store::load(&paths)?;
    store.sync_channels(&channels);
    // The query needs the terminal in its normal mode, so it runs before raw mode.
    let picker = Picker::from_query_stdio().unwrap_or_else(|error| {
        tracing::warn!(
            ?error,
            "the terminal answers no picture query, youtr uses halfblocks"
        );
        Picker::halfblocks()
    });
    let (tx, messages) = mpsc::unbounded_channel();
    let mut thumbs = ThumbCache::new(picker, paths.thumbs_dir(), tx.clone());
    let mut session = Session::new(config, paths, channels, store, tx);
    let mut terminal = init_terminal().inspect_err(|_| restore_terminal())?;
    let result = session
        .event_loop(&mut terminal, &mut thumbs, messages)
        .await;
    // The terminal keeps a picture until a delete. The next program must not inherit them.
    if let Err(error) = thumbs.delete_all(terminal.backend_mut()) {
        tracing::warn!(%error, "delete the pictures at the end");
    }
    restore_terminal();
    result
}

/// Raw mode, the alternate screen and the mouse capture, as `ratatui::try_init` does it, but with the
/// panic hook of youtr.
fn init_terminal() -> anyhow::Result<DefaultTerminal> {
    install_panic_hook();
    crossterm::terminal::enable_raw_mode().context("enable raw mode")?;
    crossterm::execute!(
        io::stdout(),
        crossterm::terminal::EnterAlternateScreen,
        EnableMouseCapture
    )
    .context("enter the alternate screen")?;
    Terminal::new(CrosstermBackend::new(io::stdout())).context("start the terminal")
}

/// Mouse capture off, then the normal screen and mode. Every exit path calls it. The mouse
/// capture goes first, so the shell never receives mouse reports.
fn restore_terminal() {
    if let Err(error) = crossterm::execute!(io::stdout(), DisableMouseCapture) {
        tracing::warn!(%error, "disable the mouse capture");
    }
    ratatui::restore();
}

/// A panic of the UI thread restores the terminal before its message. A panic of a background
/// task goes to the log only: tokio catches it, the TUI goes on, and a message on stderr would
/// break the screen.
fn install_panic_hook() {
    let ui_thread = std::thread::current().id();
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if std::thread::current().id() == ui_thread {
            restore_terminal();
            hook(info);
        } else {
            tracing::error!("a background task panicked: {info}");
        }
    }));
}

/// A thread reads the terminal, because crossterm's `EventStream` needs a `futures` crate to
/// poll it. The channel ends when the reader fails.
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
