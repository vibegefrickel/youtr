//! `config.toml` (how youtr behaves) and `channels.toml` (which channels it follows). Both
//! files are optional. A missing file means the defaults, or no channels.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use anyhow::{Context, bail};
use serde::{Deserialize, Deserializer, Serialize, de::DeserializeOwned};

use tuilibr::frame::Layout;

use crate::{model::Channel, paths::Paths};

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Config {
    /// Where yt-dlp writes the video files. `~` is the home directory.
    pub(crate) download_dir: PathBuf,
    /// The yt-dlp program and the extra arguments before the URL. The arguments apply to the
    /// downloads and the streams only. Cookies for the lists go into the yt-dlp config file.
    pub(crate) yt_dlp: String,
    pub(crate) yt_dlp_args: Vec<String>,
    /// The mpv program and the extra arguments before the file.
    pub(crate) mpv: String,
    pub(crate) mpv_args: Vec<String>,
    /// How many channels youtr lists at the same time, from 1 to 16. The key name stays for the
    /// existing config files.
    pub(crate) parallel_fetches: usize,
    /// How many videos yt-dlp downloads at the same time, from 1 to 8.
    pub(crate) parallel_downloads: usize,
    /// Thumbnails per row in the video pane.
    pub(crate) grid_columns: u16,
    /// How many days back youtr downloads unwatched videos on its own. 0 turns it off.
    pub(crate) auto_download_days: u32,
    /// How the TUI frames its two panes. `B` switches it for one run.
    #[serde(deserialize_with = "layout_from_text")]
    pub(crate) layout: Layout,
}

/// Reads the layout through `FromStr`, so an unknown value stays an error.
fn layout_from_text<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Layout, D::Error> {
    String::deserialize(deserializer)?
        .parse()
        .map_err(serde::de::Error::custom)
}

impl Default for Config {
    fn default() -> Self {
        Self {
            download_dir: PathBuf::from("~/Downloads/youtube"),
            yt_dlp: "yt-dlp".into(),
            yt_dlp_args: Vec::new(),
            mpv: "mpv".into(),
            mpv_args: Vec::new(),
            parallel_fetches: 8,
            parallel_downloads: 4,
            grid_columns: 2,
            auto_download_days: 7,
            layout: Layout::default(),
        }
    }
}

impl Config {
    /// If `config.toml` does not exist, youtr uses the defaults. A file with an error stops the
    /// start, because a silent fallback hides a typo.
    pub(crate) fn load(paths: &Paths) -> anyhow::Result<Self> {
        read_toml(&paths.config_file())
    }
}

/// If the file does not exist, the result is the default value.
fn read_toml<T: DeserializeOwned + Default>(path: &Path) -> anyhow::Result<T> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(T::default()),
        Err(error) => return Err(error).with_context(|| format!("read {}", path.display())),
    };
    toml::from_str(&text).with_context(|| format!("parse {}", path.display()))
}

/// The content of `channels.toml`: one `[[channel]]` table per channel.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub(crate) struct Channels {
    #[serde(default, rename = "channel")]
    pub(crate) channels: Vec<Channel>,
}

impl Channels {
    /// No file means no channels. The TUI then shows how to import them. A hand edit can name a
    /// channel twice, so the second entry goes away.
    pub(crate) fn load(paths: &Paths) -> anyhow::Result<Self> {
        let path = paths.channels_file();
        let mut channels: Self = read_toml(&path)?;
        if let Some(channel) = channels
            .channels
            .iter()
            .find(|channel| !channel.id.is_valid())
        {
            bail!(
                "{}: `{}` is no channel id, write the `UC...` id of the channel URL",
                path.display(),
                channel.id
            );
        }
        let mut seen = HashSet::new();
        channels
            .channels
            .retain(|channel| seen.insert(channel.id.clone()));
        Ok(channels)
    }

    /// Writes through a temporary file, so a crash leaves the old file intact. If the parent
    /// directory does not exist, the save creates it.
    pub(crate) fn save(&self, paths: &Paths) -> anyhow::Result<()> {
        let path = paths.channels_file();
        let text = toml::to_string_pretty(self).context("serialize channels.toml")?;
        tuilibr::files::write_atomic(&path, text.as_bytes(), None)
            .with_context(|| format!("write {}", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ChannelId;

    #[test]
    fn missing_config_is_default() {
        let dir = tempfile::tempdir().unwrap();
        let config = read_toml::<Config>(&dir.path().join("config.toml")).unwrap();
        assert_eq!(config.grid_columns, 2);
        assert_eq!(config.yt_dlp, "yt-dlp");
    }

    #[test]
    fn unknown_key_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "grid_colums = 3\n").unwrap();
        read_toml::<Config>(&path).unwrap_err();
    }

    #[test]
    fn layout_is_maximal_by_default_or_minimal_or_maximal() {
        let parse = |text: &str| toml::from_str::<Config>(text).map(|config| config.layout);
        assert_eq!(parse("").unwrap(), Layout::Maximal);
        assert_eq!(parse("layout = \"minimal\"").unwrap(), Layout::Minimal);
        assert_eq!(parse("layout = \"maximal\"").unwrap(), Layout::Maximal);
        parse("layout = \"boxed\"").unwrap_err();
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

    #[test]
    fn a_config_file_overrides_the_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::below(dir.path(), dir.path().to_path_buf());
        std::fs::create_dir_all(&paths.config_dir).unwrap();
        std::fs::write(paths.config_file(), "grid_columns = 3\n").unwrap();
        let config = Config::load(&paths).unwrap();
        assert_eq!((config.grid_columns, config.mpv.as_str()), (3, "mpv"));
    }

    #[test]
    fn a_directory_in_place_of_the_file_is_a_read_error() {
        let dir = tempfile::tempdir().unwrap();
        read_toml::<Config>(dir.path()).unwrap_err();
    }

    #[test]
    fn save_then_load_returns_the_channels_and_leaves_no_temporary_file() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::below(dir.path(), dir.path().to_path_buf());
        assert!(Channels::load(&paths).unwrap().channels.is_empty());
        let channels = Channels {
            channels: vec![Channel {
                id: ChannelId::new(ID),
                name: "One".into(),
                avatar_url: None,
            }],
        };
        channels.save(&paths).unwrap();
        assert_eq!(Channels::load(&paths).unwrap().channels[0].name, "One");
        assert_eq!(std::fs::read_dir(&paths.config_dir).unwrap().count(), 1);
    }

    const ID: &str = "UCHnyfMqiRRG1u-2MsSQLbXA";

    fn load_channels(text: &str) -> anyhow::Result<Channels> {
        let dir = tempfile::tempdir()?;
        let paths = Paths::below(dir.path(), dir.path().to_path_buf());
        std::fs::create_dir_all(&paths.config_dir)?;
        std::fs::write(paths.channels_file(), text)?;
        Channels::load(&paths)
    }

    #[test]
    fn a_handle_in_place_of_the_id_names_itself() {
        let error = load_channels("[[channel]]\nid = \"@veritasium\"\nname = \"V\"\n").unwrap_err();
        assert!(error.to_string().contains("`@veritasium`"), "{error}");
    }

    #[test]
    fn a_repeated_channel_keeps_its_first_entry() {
        let text = format!(
            "[[channel]]\nid = \"{ID}\"\nname = \"A\"\n[[channel]]\nid = \"{ID}\"\nname = \"B\"\n"
        );
        let channels = load_channels(&text).unwrap().channels;
        assert_eq!(channels.len(), 1);
        assert_eq!(channels[0].name, "A");
    }
}
