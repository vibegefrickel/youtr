//! youtr: a terminal browser for the YouTube channels that you follow. It lists the `/videos` tab
//! of each channel with yt-dlp and shows the videos as a thumbnail grid. It downloads a selected
//! video with yt-dlp and plays the file in mpv. It never talks to the YouTube API and it shows no
//! shorts.

mod config;
mod feed;
mod http;
mod model;
mod msg;
mod paths;
// The copy of the picture module. youtr calls a part of it, and the sync of the master copy
// keeps the files equal, so the module holds no lint level of its own.
#[expect(
    dead_code,
    unused_imports,
    reason = "youtr uses a part of the picture module"
)]
mod pictures;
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
    /// List the videos of every channel once and save them, without the TUI.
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

/// The tokio runtime wraps everything, so the channel lists, the thumbnail downloads and the
/// yt-dlp processes share one executor with the TUI loop.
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
        Some(Command::Refresh) => feed::refresh_once(model::YOUTUBE_URL, &config, &paths).await,
        Some(Command::Paths) => {
            paths.print(&config);
            Ok(())
        }
        None => tui::run(config, paths).await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Channels;

    fn cli(arguments: &[&str]) -> Cli {
        Cli::try_parse_from(std::iter::once("youtr").chain(arguments.iter().copied())).unwrap()
    }

    fn paths(root: &std::path::Path) -> Paths {
        Paths::below(root, root.to_path_buf())
    }

    #[test]
    fn the_arguments_pick_the_command() {
        assert!(cli(&[]).command.is_none());
        assert!(matches!(cli(&["refresh"]).command, Some(Command::Refresh)));
        assert!(matches!(cli(&["paths"]).command, Some(Command::Paths)));
        assert!(matches!(
            cli(&["import", "x.csv"]).command,
            Some(Command::Import { file }) if file.as_os_str() == "x.csv"
        ));
    }

    #[test]
    fn an_unknown_command_or_a_missing_file_is_a_usage_error() {
        assert!(Cli::try_parse_from(["youtr", "delete"]).is_err());
        assert!(Cli::try_parse_from(["youtr", "import"]).is_err());
    }

    #[tokio::test]
    async fn import_writes_the_channel_list() {
        let dir = tempfile::tempdir().unwrap();
        let csv = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/feed/fixtures/subscriptions.csv"
        );
        run(cli(&["import", csv]), paths(dir.path())).await.unwrap();
        let channels = Channels::load(&paths(dir.path())).unwrap();
        assert_eq!(channels.channels.len(), 3);
    }

    #[tokio::test]
    async fn paths_and_refresh_run_on_an_empty_profile() {
        let dir = tempfile::tempdir().unwrap();
        run(cli(&["paths"]), paths(dir.path())).await.unwrap();
        // `refresh` must bail on the empty channel list before it fetches: `run` uses the
        // real site, and a test must not call it.
        let error = run(cli(&["refresh"]), paths(dir.path())).await.unwrap_err();
        assert!(error.to_string().contains("no channels"));
        assert!(!paths(dir.path()).channels_file().exists());
    }

    #[tokio::test]
    async fn a_broken_config_stops_every_command() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(dir.path());
        std::fs::create_dir_all(&paths.config_dir).unwrap();
        std::fs::write(paths.config_file(), "grid_colums = 3\n").unwrap();
        assert!(run(cli(&["paths"]), paths).await.is_err());
    }

    #[test]
    fn a_second_tls_provider_install_is_harmless() {
        install_tls_provider();
        install_tls_provider();
        assert!(http::http_client(std::time::Duration::from_secs(1)).is_ok());
    }
}
