//! `youtr import <file>`: adds the channels of the `subscriptions.csv` of a Google Takeout
//! export to `channels.toml`. The known channels keep their place.

use std::{collections::HashSet, path::Path};

use anyhow::{Context, bail};

use crate::{
    config::Channels,
    model::{Channel, ChannelId},
    paths::Paths,
};

/// Appends the unknown channels of the CSV. Without a new channel the file stays untouched,
/// because the save removes the comments of the user.
#[expect(clippy::print_stdout, reason = "`youtr import` is a CLI command")]
pub(crate) fn run(paths: &Paths, file: &Path) -> anyhow::Result<()> {
    let text = std::fs::read_to_string(file).with_context(|| format!("read {}", file.display()))?;
    let rows = read_rows(&text)?;
    let mut channels = Channels::load(paths)?;
    let mut known: HashSet<ChannelId> = channels
        .channels
        .iter()
        .map(|channel| channel.id.clone())
        .collect();
    let (mut added, mut skipped) = (0_usize, 0_usize);
    for channel in rows {
        if known.insert(channel.id.clone()) {
            channels.channels.push(channel);
            added += 1;
        } else {
            skipped += 1;
        }
    }
    if added > 0 {
        channels.save(paths)?;
    }
    println!("added {added} channels, {skipped} known");
    Ok(())
}

/// The channels of the CSV text, in file order. The parse ignores the case of the column names,
/// because Takeout writes `Channel Id` or `Channel ID`.
fn read_rows(text: &str) -> anyhow::Result<Vec<Channel>> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut reader = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .from_reader(text.as_bytes());
    let headers = reader.headers().context("read the CSV header")?.clone();
    let column = |name: &str| {
        headers
            .iter()
            .position(|header| header.eq_ignore_ascii_case(name))
            .with_context(|| format!("the CSV has no `{name}` column"))
    };
    let (id_column, title_column) = (column("Channel Id")?, column("Channel Title")?);
    let mut channels = Vec::new();
    for record in reader.records() {
        let record = record.context("read a CSV row")?;
        let id = record.get(id_column).unwrap_or_default();
        if id.is_empty() {
            continue;
        }
        let id = ChannelId::new(id);
        if !id.is_valid() {
            bail!("the CSV names `{id}`, which is no channel id");
        }
        channels.push(Channel {
            id,
            name: record.get(title_column).unwrap_or_default().to_owned(),
            avatar_url: None,
        });
    }
    if channels.is_empty() {
        bail!("the CSV has no rows");
    }
    Ok(channels)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(root: &Path) -> Paths {
        Paths::below(root, root.to_path_buf())
    }

    fn fixture() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("src/feed/fixtures/subscriptions.csv")
    }

    #[test]
    fn imports_once_and_skips_known_channels() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(dir.path());
        run(&paths, &fixture()).unwrap();
        assert_eq!(Channels::load(&paths).unwrap().channels.len(), 3);
        let file = paths.channels_file();
        let text = std::fs::read_to_string(&file).unwrap();
        std::fs::write(&file, format!("# mine\n{text}")).unwrap();
        run(&paths, &fixture()).unwrap();
        assert!(
            std::fs::read_to_string(&file)
                .unwrap()
                .starts_with("# mine")
        );
        assert_eq!(Channels::load(&paths).unwrap().channels.len(), 3);
    }

    #[test]
    fn a_missing_id_column_is_an_error() {
        read_rows("Channel Url,Channel Title\nhttp://x,One\n").unwrap_err();
    }

    #[test]
    fn a_csv_without_rows_is_an_error() {
        read_rows("Channel Id,Channel Url,Channel Title\n").unwrap_err();
    }

    #[test]
    fn column_names_ignore_case_and_blank_lines_are_skipped() {
        let text =
            "Channel ID,Channel URL,Channel title\nUCHnyfMqiRRG1u-2MsSQLbXA,http://x,One\n\n\n\n";
        let rows = read_rows(text).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id.as_str(), "UCHnyfMqiRRG1u-2MsSQLbXA");
        assert_eq!(rows[0].name, "One");
    }

    #[test]
    fn a_row_with_a_handle_in_place_of_the_id_is_an_error() {
        read_rows("Channel Id,Channel Url,Channel Title\n@one,u,One\n").unwrap_err();
    }

    #[test]
    fn bom_and_padding_are_dropped() {
        let rows = read_rows(
            "\u{feff}Channel Id,Channel Url,Channel Title\n UCHnyfMqiRRG1u-2MsSQLbXA ,u, One \n",
        )
        .unwrap();
        assert_eq!(rows[0].id.as_str(), "UCHnyfMqiRRG1u-2MsSQLbXA");
        assert_eq!(rows[0].name, "One");
    }
}
