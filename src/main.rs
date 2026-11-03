//! youtr: a terminal browser for the YouTube channels that you follow. It reads the public RSS
//! feed of each channel, shows the videos as a thumbnail grid, downloads a selected video with
//! yt-dlp and plays the file in mpv. It never talks to the YouTube API and it hides shorts.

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

/// reqwest with `rustls-no-provider` needs a process-level TLS provider. ring is the one that
/// `Cargo.toml` enables. A second install returns an error, and the first provider stays.
pub(crate) fn install_tls_provider() {
    if rustls::crypto::ring::default_provider()
        .install_default()
        .is_err()
    {
        tracing::debug!("a TLS provider is installed already");
    }
}

/// The tokio runtime wraps everything, so the feed fetches, the thumbnail downloads and the
/// yt-dlp process share one executor with the TUI loop.
fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let paths = Paths::from_env()?;
    init_logging(&paths)?;
    install_tls_provider();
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
