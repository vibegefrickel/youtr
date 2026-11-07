//! The video list of a channel from yt-dlp. The `/videos` tab holds the full-length uploads
//! without shorts and without live streams. Since 2026-11-07 the feeds fail for most channels,
//! so the refresh round asks yt-dlp first.

use std::{collections::HashMap, process::Stdio, time::Duration};

use anyhow::{Context, bail};
use chrono::{DateTime, Utc};

use crate::{
    config::Config,
    model::{Channel, ChannelFeed, Video, VideoId},
};

/// The entries of one list. A feed holds as many.
const LIST_LENGTH: &str = "15";
/// The list of one channel takes about 0.8 s (measured on 2026-11-07).
const LIST_TIMEOUT: Duration = Duration::from_secs(60);
/// The date of one video takes 2 to 3 s (measured on 2026-11-07).
const DATE_TIMEOUT_PER_VIDEO: Duration = Duration::from_secs(20);

/// One entry of the list. The list names no date.
#[derive(Debug, PartialEq)]
struct Listed {
    id: VideoId,
    title: String,
    duration: Option<u32>,
}

/// The full-length videos of the channel. `known` holds the dates of the store, so only a new
/// video costs a date call. A new video without a date stays out until a later round: an
/// announced premiere, a live stream or a video for the members first.
pub(super) async fn fetch(
    config: &Config,
    base: &str,
    channel: &Channel,
    known: &HashMap<VideoId, DateTime<Utc>>,
) -> anyhow::Result<ChannelFeed> {
    let listed = list(config, base, channel).await?;
    let new: Vec<&VideoId> = listed
        .iter()
        .map(|entry| &entry.id)
        .filter(|id| !known.contains_key(*id))
        .collect();
    let dates = dates(config, &new).await;
    let mut videos: Vec<Video> = listed
        .into_iter()
        .filter_map(|entry| {
            let published = *known.get(&entry.id).or_else(|| dates.get(&entry.id))?;
            Some(Video {
                channel: channel.id.clone(),
                title: entry.title,
                published,
                is_short: false,
                duration: entry.duration,
                id: entry.id,
            })
        })
        .collect();
    videos.sort_by_key(|video| std::cmp::Reverse(video.published));
    let mut feed = ChannelFeed::new(channel.clone());
    feed.videos = videos;
    feed.fetched_at = Some(Utc::now());
    Ok(feed)
}

/// The newest entries of the `/videos` tab. A channel without that tab is an error, so the
/// round falls back to the feeds.
async fn list(config: &Config, base: &str, channel: &Channel) -> anyhow::Result<Vec<Listed>> {
    let url = format!("{base}/channel/{}/videos", channel.id);
    let arguments = [
        "--flat-playlist",
        "--playlist-end",
        LIST_LENGTH,
        "--no-warnings",
        "--print",
        "%(id)s\t%(duration)s\t%(availability)s\t%(live_status)s\t%(title)s",
        &url,
    ];
    let output = run(config, &arguments, LIST_TIMEOUT).await?;
    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr);
        let reason = error.lines().last().unwrap_or("no message");
        bail!("yt-dlp could not list the channel: {reason}");
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(parse_listed)
        .collect())
}

/// The publish dates of `ids`, from one yt-dlp run. A video that fails gives no date, and the
/// others still do, because yt-dlp goes on after an error.
async fn dates(config: &Config, ids: &[&VideoId]) -> HashMap<VideoId, DateTime<Utc>> {
    if ids.is_empty() {
        return HashMap::new();
    }
    let urls: Vec<String> = ids.iter().map(|id| id.url()).collect();
    let mut arguments = vec![
        "--skip-download",
        "--no-warnings",
        "--print",
        "%(id)s\t%(timestamp)s\t%(live_status)s",
    ];
    arguments.extend(urls.iter().map(String::as_str));
    let timeout = DATE_TIMEOUT_PER_VIDEO * u32::try_from(ids.len()).unwrap_or(u32::MAX);
    match run(config, &arguments, timeout).await {
        Ok(output) => String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter_map(parse_date)
            .collect(),
        Err(error) => {
            tracing::warn!(error = format!("{error:#}"), "get the dates of new videos");
            HashMap::new()
        }
    }
}

/// Runs yt-dlp and collects its output. A run that takes too long ends, because
/// `kill_on_drop` stops the process when the timeout drops the future.
async fn run(
    config: &Config,
    arguments: &[&str],
    timeout: Duration,
) -> anyhow::Result<std::process::Output> {
    let output = tokio::process::Command::new(&config.yt_dlp)
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .output();
    tokio::time::timeout(timeout, output)
        .await
        .context("yt-dlp took too long")?
        .context("start yt-dlp")
}

/// `<id>\t<duration>\t<availability>\t<live_status>\t<title>`. A line without a valid video id
/// is not an entry. A video for the members first, an announced premiere and a running stream
/// are not out yet, so they need no date call in every round (measured on 2026-11-08: the list
/// marks a members-only video as `subscriber_only`).
fn parse_listed(line: &str) -> Option<Listed> {
    let mut parts = line.splitn(5, '\t');
    let id = parts.next().filter(|id| is_video_id(id))?;
    let duration = parts.next()?;
    let availability = parts.next()?;
    let live_status = parts.next()?;
    let title = parts.next()?.trim();
    let not_out_yet = matches!(
        availability,
        "subscriber_only" | "premium_only" | "needs_auth"
    ) || matches!(live_status, "is_upcoming" | "is_live");
    if not_out_yet {
        return None;
    }
    Some(Listed {
        id: VideoId::new(id),
        title: title.to_owned(),
        duration: seconds(duration),
    })
}

/// `<id>\t<timestamp>\t<live_status>`. A video that is not out yet gives no date.
fn parse_date(line: &str) -> Option<(VideoId, DateTime<Utc>)> {
    let mut parts = line.splitn(3, '\t');
    let id = parts.next().filter(|id| is_video_id(id))?;
    let timestamp: i64 = parts.next()?.parse().ok()?;
    let live_status = parts.next()?.trim();
    if matches!(live_status, "is_upcoming" | "is_live") {
        return None;
    }
    Some((VideoId::new(id), DateTime::from_timestamp(timestamp, 0)?))
}

/// yt-dlp writes the duration as whole or fractional seconds, or `NA`.
fn seconds(text: &str) -> Option<u32> {
    let whole = text.split('.').next()?;
    whole.parse().ok()
}

/// The 11 characters of a YouTube video id.
fn is_video_id(text: &str) -> bool {
    text.len() == 11
        && text
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_'))
}

#[cfg(test)]
mod tests {
    use std::{os::unix::fs::PermissionsExt, path::Path};

    use super::*;
    use crate::model::ChannelId;

    /// An executable fake yt-dlp in `dir`: it prints `list` for a list run and `dates` for a
    /// date run, and it writes its arguments to `calls`.
    fn fake_yt_dlp(dir: &Path, list: &str, dates: &str) -> Config {
        let path = dir.join("yt-dlp");
        let calls = dir.join("calls");
        let body = format!(
            "#!/bin/sh\necho \"$@\" >> '{}'\ncase \"$*\" in\n  *--flat-playlist*) printf '{list}' ;;\n  *) printf '{dates}' ;;\nesac\n",
            calls.display()
        );
        std::fs::write(&path, body).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        Config {
            yt_dlp: path.display().to_string(),
            ..Config::default()
        }
    }

    fn channel() -> Channel {
        Channel {
            id: ChannelId::new("UC1"),
            name: "One".into(),
            avatar_url: None,
        }
    }

    #[tokio::test]
    async fn the_list_and_the_dates_give_the_full_length_videos() {
        let dir = tempfile::tempdir().unwrap();
        let list = "aaaaaaaaaaa\\t1365.0\\tNA\\tNA\\tNew video\\n\
                    bbbbbbbbbbb\\tNA\\tpublic\\tnot_live\\tKnown video\\n\
                    ccccccccccc\\t600\\tNA\\tNA\\tPremiere\\n\
                    ddddddddddd\\t900\\tsubscriber_only\\tNA\\tMembers\\nnot an entry\\n";
        let dates = "aaaaaaaaaaa\\t1793640048\\tnot_live\\nccccccccccc\\tNA\\tis_upcoming\\n";
        let config = fake_yt_dlp(dir.path(), list, dates);
        let known_date = DateTime::from_timestamp(1_700_000_000, 0).unwrap();
        let known = HashMap::from([(VideoId::new("bbbbbbbbbbb"), known_date)]);
        let feed = fetch(&config, "https://site", &channel(), &known)
            .await
            .unwrap();
        let videos: Vec<_> = feed
            .videos
            .iter()
            .map(|video| (video.id.as_str(), video.title.as_str(), video.duration))
            .collect();
        assert_eq!(
            videos,
            [
                ("aaaaaaaaaaa", "New video", Some(1365)),
                ("bbbbbbbbbbb", "Known video", None),
            ],
            "the premiere has no date yet"
        );
        assert_eq!(feed.videos[1].published, known_date);
        assert!(feed.fetched_at.is_some());
        let calls = std::fs::read_to_string(dir.path().join("calls")).unwrap();
        let calls: Vec<&str> = calls.lines().collect();
        assert!(
            calls[0].contains("https://site/channel/UC1/videos"),
            "{calls:?}"
        );
        assert!(
            calls[1].contains("embed/aaaaaaaaaaa") && calls[1].contains("embed/ccccccccccc"),
            "one date run for the new videos: {calls:?}"
        );
        assert!(
            !calls[1].contains("bbbbbbbbbbb"),
            "a known video costs no call"
        );
        assert!(
            !calls[1].contains("ddddddddddd"),
            "a members-only video costs no call"
        );
    }

    #[tokio::test]
    async fn known_videos_need_no_date_run() {
        let dir = tempfile::tempdir().unwrap();
        let config = fake_yt_dlp(dir.path(), "aaaaaaaaaaa\\t60\\tNA\\tNA\\tOld\\n", "");
        let known = HashMap::from([(VideoId::new("aaaaaaaaaaa"), Utc::now())]);
        let feed = fetch(&config, "https://site", &channel(), &known)
            .await
            .unwrap();
        assert_eq!(feed.videos.len(), 1);
        let calls = std::fs::read_to_string(dir.path().join("calls")).unwrap();
        assert_eq!(calls.lines().count(), 1);
    }

    #[tokio::test]
    async fn a_failing_or_missing_yt_dlp_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let config = Config {
            yt_dlp: dir.path().join("missing").display().to_string(),
            ..Config::default()
        };
        let error = fetch(&config, "https://site", &channel(), &HashMap::new())
            .await
            .unwrap_err();
        assert!(format!("{error:#}").contains("start yt-dlp"), "{error:#}");
        let path = dir.path().join("yt-dlp");
        std::fs::write(
            &path,
            "#!/bin/sh\necho 'ERROR: This channel does not have a videos tab' >&2\nexit 1\n",
        )
        .unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        let config = Config {
            yt_dlp: path.display().to_string(),
            ..Config::default()
        };
        let error = fetch(&config, "https://site", &channel(), &HashMap::new())
            .await
            .unwrap_err();
        assert!(
            format!("{error:#}").contains("does not have a videos tab"),
            "{error:#}"
        );
    }

    #[test]
    fn the_lines_parse_only_with_a_valid_id() {
        assert_eq!(parse_listed("short\t1\tNA\tNA\tx"), None);
        assert_eq!(parse_listed("aaaaaaaaaaa\t12\tNA\tNA"), None);
        assert_eq!(parse_listed("aaaaaaaaaaa\t12\tNA\tis_upcoming\tSoon"), None);
        assert_eq!(
            parse_listed("aaaaaaaaaaa\tNA\tpublic\tNA\tA title\twith a tab"),
            Some(Listed {
                id: VideoId::new("aaaaaaaaaaa"),
                title: "A title\twith a tab".to_owned(),
                duration: None,
            })
        );
        assert_eq!(parse_date("aaaaaaaaaaa\tNA\tnot_live"), None);
        assert_eq!(parse_date("aaaaaaaaaaa\t100\tis_live"), None);
        assert!(parse_date("aaaaaaaaaaa\t100\twas_live").is_some());
        assert!(!is_video_id("aaaaaaaaaa!"));
    }

    #[tokio::test]
    #[ignore = "calls youtube.com; run with `just test-online`"]
    async fn lists_a_real_channel() {
        let channel = Channel {
            id: ChannelId::new("UCHnyfMqiRRG1u-2MsSQLbXA"),
            name: "Veritasium".into(),
            avatar_url: None,
        };
        let feed = fetch(
            &Config::default(),
            crate::model::YOUTUBE_URL,
            &channel,
            &HashMap::new(),
        )
        .await
        .unwrap();
        assert!(!feed.videos.is_empty());
        assert!(feed.videos.iter().all(|video| video.duration.is_some()));
    }
}
