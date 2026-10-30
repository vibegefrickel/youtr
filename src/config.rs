//! `config.toml` (how youtr behaves) and `channels.toml` (which channels it follows). Both
//! files are optional. A missing file means the defaults, or no channels.

use std::path::{Path, PathBuf};

use anyhow::Context;
use serde::{Deserialize, Serialize};

use crate::{model::Channel, paths::Paths};

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Config {
    /// Where yt-dlp writes the video files. `~` is the home directory.
    pub(crate) download_dir: PathBuf,
    /// The yt-dlp program and the extra arguments before the URL.
    pub(crate) yt_dlp: String,
    pub(crate) yt_dlp_args: Vec<String>,
    /// The mpv program and the extra arguments before the file.
    pub(crate) mpv: String,
    pub(crate) mpv_args: Vec<String>,
    /// How often the feeds refresh while the TUI runs. 0 turns the timer off.
    pub(crate) refresh_minutes: u32,
    /// How many feeds youtr fetches at the same time.
    pub(crate) parallel_fetches: usize,
    /// Thumbnails per row in the video pane.
    pub(crate) grid_columns: u16,
    /// How many days back youtr downloads unwatched videos on its own. 0 turns it off.
    pub(crate) auto_download_days: u32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            download_dir: PathBuf::from("~/Downloads/youtube"),
            yt_dlp: "yt-dlp".into(),
            yt_dlp_args: Vec::new(),
            mpv: "mpv".into(),
            mpv_args: Vec::new(),
            refresh_minutes: 30,
            parallel_fetches: 8,
            grid_columns: 2,
            auto_download_days: 7,
        }
    }
}

impl Config {
    /// The defaults when `config.toml` does not exist. A file with an error stops the start,
    /// because a silent fallback would hide a typo.
    pub(crate) fn load(paths: &Paths) -> anyhow::Result<Self> {
        Self::load_file(&paths.config_file())
    }

    fn load_file(path: &Path) -> anyhow::Result<Self> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default());
            }
            Err(error) => return Err(error).with_context(|| format!("read {}", path.display())),
        };
        toml::from_str(&text).with_context(|| format!("parse {}", path.display()))
    }
}

/// The content of `channels.toml`: one `[[channel]]` table per channel.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub(crate) struct Channels {
    #[serde(default, rename = "channel")]
    pub(crate) channels: Vec<Channel>,
}

impl Channels {
    /// No file means no channels. The TUI then shows how to import them.
    pub(crate) fn load(paths: &Paths) -> anyhow::Result<Self> {
        Self::load_file(&paths.channels_file())
    }

    fn load_file(path: &Path) -> anyhow::Result<Self> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default());
            }
            Err(error) => return Err(error).with_context(|| format!("read {}", path.display())),
        };
        toml::from_str(&text).with_context(|| format!("parse {}", path.display()))
    }

    /// Writes the file. The parent directory is created when it does not exist.
    pub(crate) fn save(&self, paths: &Paths) -> anyhow::Result<()> {
        let path = paths.channels_file();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("create {}", parent.display()))?;
        }
        let text = toml::to_string_pretty(self).context("serialize channels.toml")?;
        std::fs::write(&path, text).with_context(|| format!("write {}", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ChannelId;

    #[test]
    fn missing_config_is_default() {
        let dir = tempfile::tempdir().unwrap();
        let config = Config::load_file(&dir.path().join("config.toml")).unwrap();
        assert_eq!(config.grid_columns, 2);
        assert_eq!(config.yt_dlp, "yt-dlp");
    }

    #[test]
    fn unknown_key_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "grid_colums = 3\n").unwrap();
        assert!(Config::load_file(&path).is_err());
    }

    #[test]
    fn channels_round_trip() {
        let text = "[[channel]]\nid = \"UCHnyfMqiRRG1u-2MsSQLbXA\"\nname = \"Veritasium\"\n";
        let channels: Channels = toml::from_str(text).unwrap();
        assert_eq!(channels.channels.len(), 1);
        assert_eq!(
            channels.channels[0].id,
            ChannelId::new("UCHnyfMqiRRG1u-2MsSQLbXA")
        );
        let back = toml::to_string_pretty(&channels).unwrap();
        let again: Channels = toml::from_str(&back).unwrap();
        assert_eq!(again.channels[0].name, "Veritasium");
    }
}
