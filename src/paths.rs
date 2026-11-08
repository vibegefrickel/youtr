//! Where youtr reads and writes. The layout follows the XDG base directories, also on macOS,
//! so the files sit next to the dotfiles of the user: `~/.config/youtr`, `~/.cache/youtr` and
//! `~/.local/state/youtr`.

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

use anyhow::Context;

use crate::config::Config;

#[derive(Debug, Clone)]
pub(crate) struct Paths {
    /// `config.toml` and `channels.toml`.
    pub(crate) config_dir: PathBuf,
    /// The stored videos, the avatars and the thumbnails. Everything here is a copy of public data.
    pub(crate) cache_dir: PathBuf,
    /// The log file and the watched list.
    pub(crate) state_dir: PathBuf,
    /// The home directory, for the `~` in config values.
    pub(crate) home: PathBuf,
}

impl Paths {
    /// Reads `HOME`, `YOUTR_HOME` and the `XDG_*_HOME` variables of the process.
    pub(crate) fn from_env() -> anyhow::Result<Self> {
        Self::from_vars(|name| std::env::var_os(name))
    }

    /// `YOUTR_HOME` puts all three directories below one root, for tests and for a second
    /// profile. An XDG variable that is empty counts as unset, as the specification says.
    pub(crate) fn from_vars(lookup: impl Fn(&str) -> Option<OsString>) -> anyhow::Result<Self> {
        let value = |name: &str| lookup(name).filter(|value| !value.is_empty());
        let home = PathBuf::from(value("HOME").context("HOME is not set or empty")?);
        if let Some(root) = value("YOUTR_HOME") {
            return Ok(Self::below(Path::new(&root), home));
        }
        let xdg = |variable: &str, fallback: &str| {
            value(variable)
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

    /// All three directories below one root.
    pub(crate) fn below(root: &Path, home: PathBuf) -> Self {
        Self {
            config_dir: root.join("config"),
            cache_dir: root.join("cache"),
            state_dir: root.join("state"),
            home,
        }
    }

    pub(crate) fn config_file(&self) -> PathBuf {
        self.config_dir.join("config.toml")
    }

    pub(crate) fn channels_file(&self) -> PathBuf {
        self.config_dir.join("channels.toml")
    }

    /// The merged feeds of all channels. When youtr moved to the full-length playlist feeds,
    /// the file got a new name, so no old live stream or short survives in it.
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

    /// The ids of the videos that `w` or `W` marked as watched.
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

    fn lookup(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
        let pairs: Vec<(String, String)> = pairs
            .iter()
            .map(|(name, value)| ((*name).into(), (*value).into()))
            .collect();
        move |name| {
            pairs
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| OsString::from(value))
        }
    }

    #[test]
    fn without_variables_the_directories_sit_below_home() {
        let paths = Paths::from_vars(lookup(&[("HOME", "/Users/me")])).unwrap();
        assert_eq!(paths.config_dir, PathBuf::from("/Users/me/.config/youtr"));
        assert_eq!(paths.cache_dir, PathBuf::from("/Users/me/.cache/youtr"));
        assert_eq!(
            paths.state_dir,
            PathBuf::from("/Users/me/.local/state/youtr")
        );
        assert_eq!(paths.home, PathBuf::from("/Users/me"));
    }

    #[test]
    fn the_xdg_variables_move_each_directory() {
        let paths = Paths::from_vars(lookup(&[
            ("HOME", "/Users/me"),
            ("XDG_CONFIG_HOME", "/x/c"),
            ("XDG_CACHE_HOME", "/x/k"),
            ("XDG_STATE_HOME", "/x/s"),
        ]))
        .unwrap();
        assert_eq!(paths.config_dir, PathBuf::from("/x/c/youtr"));
        assert_eq!(paths.cache_dir, PathBuf::from("/x/k/youtr"));
        assert_eq!(paths.state_dir, PathBuf::from("/x/s/youtr"));
    }

    #[test]
    fn an_empty_xdg_variable_counts_as_unset() {
        let paths =
            Paths::from_vars(lookup(&[("HOME", "/Users/me"), ("XDG_CACHE_HOME", "")])).unwrap();
        assert_eq!(paths.cache_dir, PathBuf::from("/Users/me/.cache/youtr"));
    }

    #[test]
    fn youtr_home_wins_over_the_xdg_variables() {
        let paths = Paths::from_vars(lookup(&[
            ("HOME", "/Users/me"),
            ("YOUTR_HOME", "/tmp/x"),
            ("XDG_CONFIG_HOME", "/x/c"),
        ]))
        .unwrap();
        assert_eq!(paths.config_dir, PathBuf::from("/tmp/x/config"));
        assert_eq!(paths.cache_dir, PathBuf::from("/tmp/x/cache"));
        assert_eq!(paths.state_dir, PathBuf::from("/tmp/x/state"));
        assert_eq!(paths.home, PathBuf::from("/Users/me"));
    }

    #[test]
    fn a_missing_or_empty_home_is_an_error() {
        let missing = Paths::from_vars(lookup(&[("YOUTR_HOME", "/tmp/x")])).unwrap_err();
        assert_eq!(missing.to_string(), "HOME is not set or empty");
        assert!(Paths::from_vars(lookup(&[("HOME", "")])).is_err());
    }

    #[test]
    fn below_names_the_three_directories() {
        let paths = Paths::below(Path::new("/r"), PathBuf::from("/h"));
        assert_eq!(paths.config_file(), PathBuf::from("/r/config/config.toml"));
        assert_eq!(
            paths.feeds_file(),
            PathBuf::from("/r/cache/feeds-long-form.json")
        );
        assert_eq!(paths.log_file(), PathBuf::from("/r/state/youtr.log"));
    }

    #[test]
    fn print_runs_for_the_default_config_smoke() {
        paths().print(&Config::default());
    }
}
