//! youtr: a terminal browser for the YouTube channels that you follow. It reads the public RSS
//! feed of each channel, shows the videos as a thumbnail grid, downloads a selected video with
//! yt-dlp and plays the file in mpv. It never talks to the YouTube API and it hides shorts.

// The skeleton declares the shared types and the module signatures before the modules use
// them. Milestone 2 of docs/PLAN.md wires everything and removes this attribute.
#![expect(
    dead_code,
    reason = "skeleton: the milestone 1 workers fill the modules"
)]

mod config;
mod feed;
mod model;
mod msg;
mod paths;
mod player;
mod store;
mod thumbs;
mod tui;

use std::path::PathBuf;

use anyhow::Context;
use clap::{Parser, Subcommand};
use tracing_subscriber::EnvFilter;
// rustls is a dependency for its `ring` feature only: reqwest picks the single enabled provider.
use rustls as _;

use crate::{config::Config, paths::Paths};

#[derive(Parser)]
#[command(name = "youtr", version, about)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Add the channels of a Google Takeout `subscriptions.csv` to channels.toml.
    Import { file: PathBuf },
    /// Fetch every feed once and save it, without the TUI.
    Refresh,
    /// Show the paths that youtr uses.
    Paths,
}

/// The tokio runtime wraps everything, so the feed fetches, the thumbnail downloads and the
/// yt-dlp process share one executor with the TUI loop.
fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let paths = Paths::from_env()?;
    init_logging(&paths)?;
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "youtr starts");
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .context("start the tokio runtime")?;
    runtime.block_on(run(cli, paths))
}

/// Logs go to a file in the state directory, because the TUI owns the terminal. `YOUTR_LOG`
/// sets the filter, for example `YOUTR_LOG=debug` or `YOUTR_LOG=youtr::feed=trace`.
fn init_logging(paths: &Paths) -> anyhow::Result<()> {
    std::fs::create_dir_all(&paths.state_dir)
        .with_context(|| format!("create {}", paths.state_dir.display()))?;
    let log_file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(paths.log_file())
        .with_context(|| format!("open {}", paths.log_file().display()))?;
    let filter = EnvFilter::try_from_env("YOUTR_LOG").unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(log_file)
        .with_ansi(false)
        .init();
    Ok(())
}

async fn run(cli: Cli, paths: Paths) -> anyhow::Result<()> {
    let config = Config::load(&paths)?;
    match cli.command {
        Some(Command::Import { file }) => feed::import::run(&paths, &file),
        Some(Command::Refresh) => feed::refresh_once(&config, &paths).await,
        Some(Command::Paths) => {
            paths.print(&config);
            Ok(())
        }
        None => tui::run(config, paths).await,
    }
}
