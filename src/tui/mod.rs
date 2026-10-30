//! The terminal UI: the channel list on the left, the thumbnail grid on the right, a status
//! line at the bottom, and vim keys. This file holds the terminal setup and the event
//! sources. The session in `session.rs` runs the loop.

mod app;
mod downloads;
mod draw;
mod format;
mod grid;
mod keys;
mod session;

use std::time::Duration;

use anyhow::Context;
use crossterm::event::Event;
use ratatui::{DefaultTerminal, Terminal, backend::CrosstermBackend};
use ratatui_image::picker::Picker;
use tokio::{
    sync::mpsc,
    time::{Instant, Interval, MissedTickBehavior},
};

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
    let mut terminal = init_terminal().inspect_err(|_| ratatui::restore())?;
    let result = session
        .event_loop(&mut terminal, &mut thumbs, messages)
        .await;
    ratatui::restore();
    result
}

/// Raw mode and the alternate screen, as `ratatui::try_init` does it, but with the panic hook
/// of youtr.
fn init_terminal() -> anyhow::Result<DefaultTerminal> {
    install_panic_hook();
    crossterm::terminal::enable_raw_mode().context("enable raw mode")?;
    crossterm::execute!(std::io::stdout(), crossterm::terminal::EnterAlternateScreen)
        .context("enter the alternate screen")?;
    Terminal::new(CrosstermBackend::new(std::io::stdout())).context("start the terminal")
}

/// A panic of the UI thread restores the terminal before its message. A panic of a background
/// task goes to the log only: tokio catches it, the TUI goes on, and a message on stderr would
/// break the screen.
fn install_panic_hook() {
    let ui_thread = std::thread::current().id();
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if std::thread::current().id() == ui_thread {
            ratatui::restore();
            hook(info);
        } else {
            tracing::error!("a background task panicked: {info}");
        }
    }));
}

/// A thread reads the terminal, because crossterm's `EventStream` needs a `futures` crate to
/// poll it. The channel ends when the reader fails.
pub(crate) fn terminal_events() -> anyhow::Result<mpsc::UnboundedReceiver<std::io::Result<Event>>> {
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

/// The first tick waits one full period, because the start runs its own round.
pub(crate) fn refresh_timer(minutes: u32) -> Option<Interval> {
    if minutes == 0 {
        return None;
    }
    let period = Duration::from_secs(u64::from(minutes) * 60);
    let mut timer = tokio::time::interval_at(Instant::now() + period, period);
    timer.set_missed_tick_behavior(MissedTickBehavior::Delay);
    Some(timer)
}

/// Never ends without a timer, so `select!` waits for the other branches only.
pub(crate) async fn tick(timer: Option<&mut Interval>) {
    match timer {
        Some(timer) => {
            timer.tick().await;
        }
        None => std::future::pending().await,
    }
}
