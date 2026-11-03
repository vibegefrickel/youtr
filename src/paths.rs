//! Where youtr reads and writes. The layout follows the XDG base directories, also on macOS,
//! so the files sit next to the dotfiles of the user: `~/.config/youtr`, `~/.cache/youtr` and
//! `~/.local/state/youtr`.

use std::path::{Path, PathBuf};

use anyhow::Context;

use crate::config::Config;

#[derive(Debug, Clone)]
pub(crate) struct Paths {
    /// `config.toml` and `channels.toml`.
    pub(crate) config_dir: PathBuf,
    /// Fetched feeds and thumbnails. Everything here is a copy of public data.
    pub(crate) cache_dir: PathBuf,
    /// The log file and the watched list.
    pub(crate) state_dir: PathBuf,
    /// The home directory, for the `~` in config values.
    pub(crate) home: PathBuf,
}

impl Paths {
    /// Reads `HOME` and the `XDG_*_HOME` variables. `YOUTR_HOME` puts all three directories
    /// below one root, for tests and for a second profile.
    pub(crate) fn from_env() -> anyhow::Result<Self> {
        let home = PathBuf::from(std::env::var_os("HOME").context("HOME is not set")?);
        if let Some(root) = std::env::var_os("YOUTR_HOME") {
            let root = PathBuf::from(root);
            return Ok(Self {
                config_dir: root.join("config"),
                cache_dir: root.join("cache"),
                state_dir: root.join("state"),
                home,
            });
        }
        let xdg = |variable: &str, fallback: &str| {
            std::env::var_os(variable)
                .map_or_else(|| home.join(fallback), PathBuf::from)
                .join("youtr")
        };
        Ok(Self {
            config_dir: xdg("XDG_CONFIG_HOME", ".config"),
            cache_dir: xdg("XDG_CACHE_HOME", ".cache"),
            state_dir: xdg("XDG_STATE_HOME", ".local/state"),
            home,
        })
    }

    pub(crate) fn config_file(&self) -> PathBuf {
        self.config_dir.join("config.toml")
    }

    pub(crate) fn channels_file(&self) -> PathBuf {
        self.config_dir.join("channels.toml")
    }

    /// The merged feeds of all channels. The name changed when youtr moved to the full-length
    /// playlist feeds, so no old live stream or short survives in it.
    pub(crate) fn feeds_file(&self) -> PathBuf {
        self.cache_dir.join("feeds-long-form.json")
    }

    /// The feeds file before the full-length playlist feeds. youtr erases it at the start.
    pub(crate) fn legacy_feeds_file(&self) -> PathBuf {
        self.cache_dir.join("feeds.json")
    }

    /// One picture file per video or channel, named by the id.
    pub(crate) fn thumbs_dir(&self) -> PathBuf {
        self.cache_dir.join("thumbs")
    }

    /// The ids of the videos that youtr played.
    pub(crate) fn watched_file(&self) -> PathBuf {
        self.state_dir.join("watched.json")
    }

    /// The view settings that survive a restart: the grid size of `+` and `-`.
    pub(crate) fn view_file(&self) -> PathBuf {
        self.state_dir.join("view.json")
    }

    pub(crate) fn log_file(&self) -> PathBuf {
        self.state_dir.join("youtr.log")
    }

    /// `~/x` becomes `$HOME/x`. Other paths stay as they are.
    pub(crate) fn expand_home(&self, path: &Path) -> PathBuf {
        match path.strip_prefix("~") {
            Ok(rest) => self.home.join(rest),
            Err(_) => path.to_path_buf(),
        }
    }

    /// The output of `youtr paths`.
    #[expect(
        clippy::print_stdout,
        reason = "the command exists to print these lines"
    )]
    pub(crate) fn print(&self, config: &Config) {
        println!("config    {}", self.config_file().display());
        println!("channels  {}", self.channels_file().display());
        println!("feeds     {}", self.feeds_file().display());
        println!("thumbs    {}", self.thumbs_dir().display());
        println!("watched   {}", self.watched_file().display());
        println!("view      {}", self.view_file().display());
        println!("log       {}", self.log_file().display());
        println!(
            "downloads {}",
            self.expand_home(&config.download_dir).display()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths() -> Paths {
        Paths {
            config_dir: PathBuf::from("/c"),
            cache_dir: PathBuf::from("/k"),
            state_dir: PathBuf::from("/s"),
            home: PathBuf::from("/Users/me"),
        }
    }

    #[test]
    fn tilde_expands_to_home() {
        assert_eq!(
            paths().expand_home(Path::new("~/Downloads/youtube")),
            PathBuf::from("/Users/me/Downloads/youtube")
        );
        assert_eq!(
            paths().expand_home(Path::new("/tmp/x")),
            PathBuf::from("/tmp/x")
        );
    }
}
