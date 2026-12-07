//! `config.toml` (how youtr behaves) and `channels.toml` (which channels it follows). Both
//! files are optional. A missing file means the defaults, or no channels.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use anyhow::{Context, bail};
use serde::{Deserialize, Deserializer, Serialize, de::DeserializeOwned};

use tuilibr::frame::Layout;

use crate::{
    model::{Channel, ChannelId},
    paths::Paths,
};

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

    /// Adds `added` as new tables at the end of the text, so the comments and the other tables of
    /// the user stay. A missing file starts empty. The write goes through a temporary file.
    pub(crate) fn append(paths: &Paths, added: Vec<Channel>) -> anyhow::Result<()> {
        let path = paths.channels_file();
        let mut text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(error) => return Err(error).with_context(|| format!("read {}", path.display())),
        };
        let mut expected = table_ids(&path, &text)?;
        expected.extend(added.iter().map(|channel| channel.id.clone()));
        if !text.is_empty() {
            text.push_str(if text.ends_with('\n') { "\n" } else { "\n\n" });
        }
        let tables =
            toml::to_string_pretty(&Self { channels: added }).context("serialize channels.toml")?;
        text.push_str(&tables);
        if table_ids(&path, &text)? != expected {
            bail!("{}: add the channels by hand", path.display());
        }
        tuilibr::files::write_atomic(&path, text.as_bytes(), None)
            .with_context(|| format!("write {}", path.display()))
    }

    /// Cuts the `[[channel]]` table of `channel` out of the text, so the comments of the user
    /// stay. The result must parse to the old channels without this one, else the file stays.
    pub(crate) fn remove(paths: &Paths, channel: &ChannelId) -> anyhow::Result<()> {
        let path = paths.channels_file();
        let text =
            std::fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))?;
        let mut expected = table_ids(&path, &text)?;
        expected.retain(|known| known != channel);
        let Some(cut) = without_table(&text, channel) else {
            bail!(
                "{}: no [[channel]] table with the id {channel}",
                path.display()
            );
        };
        if table_ids(&path, &cut)? != expected {
            bail!("{}: delete the channel {channel} by hand", path.display());
        }
        tuilibr::files::write_atomic(&path, cut.as_bytes(), None)
            .with_context(|| format!("write {}", path.display()))
    }
}

/// The ids of all `[[channel]]` tables in file order. With them, an edit of the text proves that
/// it changed only its own tables.
fn table_ids(path: &Path, text: &str) -> anyhow::Result<Vec<ChannelId>> {
    let channels: Channels =
        toml::from_str(text).with_context(|| format!("parse {}", path.display()))?;
    Ok(channels
        .channels
        .into_iter()
        .map(|known| known.id)
        .collect())
}

/// The text without the first `[[channel]]` table that names `channel`. A table ends at the next
/// line that starts with `[`, so another table stays. The comment lines right above the table go
/// with it. The blank and comment lines at its end belong to what follows, so they stay.
fn without_table(text: &str, channel: &ChannelId) -> Option<String> {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let is_comment = |index: usize| lines[index].trim_start().starts_with('#');
    // A commented-out table or key is a parked channel of the user, not a note on this table.
    let is_note = |index: usize| {
        lines[index]
            .trim_start()
            .strip_prefix('#')
            .is_some_and(|rest| !rest.trim_start().starts_with('[') && !rest.contains('='))
    };
    let quoted = [format!("\"{channel}\""), format!("'{channel}'")];
    let names_it = |line: &&str| {
        let line = line.trim();
        line.starts_with("id") && quoted.iter().any(|id| line.contains(id.as_str()))
    };
    (0..lines.len())
        .filter(|&index| is_channel_header(lines[index]))
        .find_map(|header| {
            let mut end = (header + 1..lines.len())
                .find(|&index| lines[index].trim_start().starts_with('['))
                .unwrap_or(lines.len());
            if !lines[header..end].iter().any(names_it) {
                return None;
            }
            while end > header + 1 && (lines[end - 1].trim().is_empty() || is_comment(end - 1)) {
                end -= 1;
            }
            let mut start = header;
            while start > 0 && is_note(start - 1) {
                start -= 1;
            }
            // A comment block at the top of the file is the heading of the file, so it stays.
            if start == 0 {
                start = header;
            }
            // A blank line on both sides of the cut stays once.
            let blank = |index: usize| lines.get(index).is_some_and(|line| line.trim().is_empty());
            if start > 0 && blank(start - 1) && blank(end) {
                end += 1;
            }
            Some([&lines[..start], &lines[end..]].concat().concat())
        })
}

/// TOML allows a comment after the header and blanks inside the brackets, as in
/// `[[ channel ]] # music`.
fn is_channel_header(line: &str) -> bool {
    let header = line.split('#').next().unwrap_or_default();
    header.replace([' ', '\t'], "").trim_end() == "[[channel]]"
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn append_then_load_returns_the_channels_and_leaves_no_temporary_file() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::below(dir.path(), dir.path().to_path_buf());
        assert!(Channels::load(&paths).unwrap().channels.is_empty());
        Channels::append(&paths, vec![channel(ID, "One")]).unwrap();
        assert_eq!(Channels::load(&paths).unwrap().channels[0].name, "One");
        assert_eq!(std::fs::read_dir(&paths.config_dir).unwrap().count(), 1);
    }

    fn channel(id: &str, name: &str) -> Channel {
        Channel {
            id: ChannelId::new(id),
            name: name.into(),
            avatar_url: None,
        }
    }

    #[test]
    fn append_keeps_the_comments_and_the_other_tables() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::below(dir.path(), dir.path().to_path_buf());
        std::fs::create_dir_all(&paths.config_dir).unwrap();
        let text = "# mine\n[[channel]]\nid = \"UCaaaaaaaaaaaaaaaaaaaaaa\"\nname = \"A\" # old\n\
                    [notes]\ntext = \"keep\"";
        std::fs::write(paths.channels_file(), text).unwrap();
        Channels::append(&paths, vec![channel(ID, "B")]).unwrap();
        let written = std::fs::read_to_string(paths.channels_file()).unwrap();
        assert!(
            written.starts_with(&format!("{text}\n\n[[channel]]\n")),
            "{written}"
        );
        let names: Vec<_> = Channels::load(&paths)
            .unwrap()
            .channels
            .into_iter()
            .map(|known| known.name)
            .collect();
        assert_eq!(names, ["A", "B"]);
    }

    #[test]
    fn remove_keeps_a_commented_channel_right_above_the_table() {
        let head = "[[channel]]\nid = \"UCwwwwwwwwwwwwwwwwwwwwww\"\nname = \"W\"\n\
                    # [[channel]]\n# id = \"UCzzzzzzzzzzzzzzzzzzzzzz\"\n# name = \"Z\"\n";
        let text = format!("{head}# about X\n[[channel]]\nid = \"{ID}\"\nname = \"X\"\n");
        assert_eq!(remove_from(&text), head);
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
    fn remove_cuts_one_table_and_keeps_the_comments() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::below(dir.path(), dir.path().to_path_buf());
        std::fs::create_dir_all(&paths.config_dir).unwrap();
        let other = "UCaaaaaaaaaaaaaaaaaaaaaa";
        let text = format!(
            "# my channels\n[[channel]]\nid = \"{other}\"\nname = \"A\"\n\n[[channel]]\nid = \"{ID}\"\n\
             name = \"B\" # old\n\n# music\n[[channel]]\nid = 'UCbbbbbbbbbbbbbbbbbbbbbb'\nname = \"C\"\n"
        );
        std::fs::write(paths.channels_file(), &text).unwrap();
        Channels::remove(&paths, &ChannelId::new(ID)).unwrap();
        let kept = std::fs::read_to_string(paths.channels_file()).unwrap();
        assert_eq!(
            kept,
            format!(
                "# my channels\n[[channel]]\nid = \"{other}\"\nname = \"A\"\n\n# music\n\
                 [[channel]]\nid = 'UCbbbbbbbbbbbbbbbbbbbbbb'\nname = \"C\"\n"
            )
        );
        let error = Channels::remove(&paths, &ChannelId::new(ID)).unwrap_err();
        assert!(
            error.to_string().contains("no [[channel]] table"),
            "{error}"
        );
        assert_eq!(
            std::fs::read_to_string(paths.channels_file()).unwrap(),
            kept
        );
    }

    /// Writes `text` as `channels.toml`, removes `ID` and returns the new text.
    fn remove_from(text: &str) -> String {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::below(dir.path(), dir.path().to_path_buf());
        std::fs::create_dir_all(&paths.config_dir).unwrap();
        std::fs::write(paths.channels_file(), text).unwrap();
        Channels::remove(&paths, &ChannelId::new(ID)).unwrap();
        std::fs::read_to_string(paths.channels_file()).unwrap()
    }

    #[test]
    fn remove_keeps_a_commented_channel_and_a_heading_after_a_blank_line() {
        let rest = "# [[channel]]\n# id = \"UCzzzzzzzzzzzzzzzzzzzzzz\"\n\n# ---- Music ----\n\n\
                    [[channel]]\nid = \"UCyyyyyyyyyyyyyyyyyyyyyy\"\nname = \"Y\"\n";
        let head = "[[channel]]\nid = \"UCwwwwwwwwwwwwwwwwwwwwww\"\nname = \"W\"\n";
        let text = format!("{head}# about X\n[[channel]]\nid = \"{ID}\"\nname = \"X\"\n{rest}");
        assert_eq!(remove_from(&text), format!("{head}{rest}"));
    }

    #[test]
    fn remove_keeps_the_heading_of_the_file_above_the_first_channel() {
        let rest = "[[channel]]\nid = \"UCyyyyyyyyyyyyyyyyyyyyyy\"\nname = \"Y\"\n";
        let text =
            format!("# My YouTube channels\n[[channel]]\nid = \"{ID}\"\nname = \"X\"\n{rest}");
        assert_eq!(remove_from(&text), format!("# My YouTube channels\n{rest}"));
    }

    #[test]
    fn remove_finds_a_header_with_a_comment_or_blanks() {
        let rest = "[[channel]]\nid = \"UCyyyyyyyyyyyyyyyyyyyyyy\"\nname = \"Y\"\n";
        let text = format!("[[ channel ]] # music\nid = \"{ID}\"\nname = \"X\"\n{rest}");
        assert_eq!(remove_from(&text), rest);
    }

    #[test]
    fn remove_keeps_another_table_after_the_channel() {
        let rest =
            "[[channel_off]]\nid = \"UCzzzzzzzzzzzzzzzzzzzzzz\"\n\n[notes]\ntext = \"keep\"\n";
        let text = format!("[[channel]]\nid = \"{ID}\"\nname = \"X\"\n\n{rest}");
        assert_eq!(remove_from(&text), format!("\n{rest}"));
    }

    #[test]
    fn remove_leaves_a_file_alone_that_the_cut_cannot_handle() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::below(dir.path(), dir.path().to_path_buf());
        std::fs::create_dir_all(&paths.config_dir).unwrap();
        // The same channel twice: the cut removes one table, so the result does not match.
        let text = format!(
            "[[channel]]\nid = \"{ID}\"\nname = \"A\"\n[[channel]]\nid = \"{ID}\"\nname = \"B\"\n"
        );
        std::fs::write(paths.channels_file(), &text).unwrap();
        let error = Channels::remove(&paths, &ChannelId::new(ID)).unwrap_err();
        assert!(error.to_string().contains("by hand"), "{error}");
        assert_eq!(
            std::fs::read_to_string(paths.channels_file()).unwrap(),
            text
        );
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
