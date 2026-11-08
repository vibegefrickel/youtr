//! The video list of a channel from yt-dlp. The `/videos` tab holds the full-length uploads
//! without shorts and without live streams. The Atom feeds of YouTube fail for most channels
//! since 2026-11-07, so youtr does not use them.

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
/// The date of one video takes about 1.5 s (measured on 2026-11-08).
/// A new video of the last 30 days gets an exact date. An older one keeps the approximate date
/// of the list, which was up to 9 days off (measured on 2026-11-08). The ages of the grid and
/// the automatic downloads look at the recent videos.
const EXACT_DAYS: i64 = 30;
const DATE_TIMEOUT_PER_VIDEO: Duration = Duration::from_secs(20);

/// One entry of the list. The list names no date.
#[derive(Debug, PartialEq)]
struct Listed {
    id: VideoId,
    title: String,
    duration: Option<u32>,
    /// From texts such as "5 days ago". `None` when the list names no date.
    approximate: Option<DateTime<Utc>>,
}

impl Listed {
    /// A recent video, or one without an approximate date, needs an exact date.
    fn needs_exact_date(&self, since: DateTime<Utc>) -> bool {
        self.approximate
            .is_none_or(|approximate| approximate >= since)
    }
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
    let since = Utc::now() - chrono::Duration::days(EXACT_DAYS);
    let new: Vec<&VideoId> = listed
        .iter()
        .filter(|entry| !known.contains_key(&entry.id) && entry.needs_exact_date(since))
        .map(|entry| &entry.id)
        .collect();
    let dates = dates(config, &new).await;
    let mut videos: Vec<Video> = listed
        .into_iter()
        .filter_map(|entry| {
            let exact = known
                .get(&entry.id)
                .or_else(|| dates.get(&entry.id))
                .copied();
            let old = entry.approximate.filter(|_| !entry.needs_exact_date(since));
            let published = exact.or(old)?;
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
    let url = format!("{}/videos", channel.id.page_url(base));
    let arguments = [
        "--flat-playlist",
        "--playlist-end",
        LIST_LENGTH,
        "--no-warnings",
        "--extractor-args",
        "youtubetab:approximate_date",
        "--print",
        "%(id)s\t%(duration)s\t%(availability)s\t%(live_status)s\t%(timestamp)s\t%(title)s",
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
    match details(config, ids).await {
        Ok(details) => details
            .into_iter()
            .filter(|(_, details)| details.is_out())
            .filter_map(|(id, details)| Some((id, details.published?)))
            .collect(),
        Err(error) => {
            tracing::warn!(error = format!("{error:#}"), "get the dates of new videos");
            HashMap::new()
        }
    }
}

/// What one yt-dlp run tells about a video.
#[derive(Debug, PartialEq)]
struct Details {
    published: Option<DateTime<Utc>>,
    live_status: String,
}

impl Details {
    /// An announced premiere and a running stream are not out yet.
    fn is_out(&self) -> bool {
        !matches!(self.live_status.as_str(), "is_upcoming" | "is_live")
    }
}

/// The date and the live status of `ids`, from one yt-dlp run. A video that fails gives no
/// line, and the others still do, because yt-dlp goes on after an error.
async fn details(config: &Config, ids: &[&VideoId]) -> anyhow::Result<HashMap<VideoId, Details>> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let urls: Vec<String> = ids.iter().map(|id| id.url()).collect();
    let mut arguments = vec![
        "--skip-download",
        "--no-warnings",
        // The date and the live status need no player and no formats. Without them, one video
        // takes 1.5 s instead of 3 s (measured on 2026-11-08).
        "--extractor-args",
        "youtube:player_skip=js,configs;skip=dash,hls",
        "--print",
        "%(id)s\t%(timestamp)s\t%(live_status)s",
    ];
    arguments.extend(urls.iter().map(String::as_str));
    let timeout = DATE_TIMEOUT_PER_VIDEO * u32::try_from(ids.len()).unwrap_or(u32::MAX);
    let output = run(config, &arguments, timeout).await?;
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(parse_details)
        .collect())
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
        .with_context(|| {
            format!(
                "start {}: youtr needs yt-dlp to list the videos, install it with `brew install yt-dlp`",
                config.yt_dlp
            )
        })
}

/// `<id>\t<duration>\t<availability>\t<live_status>\t<timestamp>\t<title>`. A line without a
/// valid video id is not an entry. A video for the members first, an announced premiere and a
/// running stream are not out yet, so they need no date call in every round. The list marks a
/// members-only video as `subscriber_only` (measured on 2026-11-08).
fn parse_listed(line: &str) -> Option<Listed> {
    let mut parts = line.splitn(6, '\t');
    let id = parts.next().filter(|id| is_video_id(id))?;
    let duration = parts.next()?;
    let availability = parts.next()?;
    let live_status = parts.next()?;
    let approximate = parts
        .next()?
        .parse()
        .ok()
        .and_then(|timestamp| DateTime::from_timestamp(timestamp, 0));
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
        approximate,
    })
}

/// `<id>\t<timestamp>\t<live_status>`. A line without a valid video id is not a video.
fn parse_details(line: &str) -> Option<(VideoId, Details)> {
    let mut parts = line.splitn(3, '\t');
    let id = parts.next().filter(|id| is_video_id(id))?;
    let published = parts
        .next()?
        .parse()
        .ok()
        .and_then(|timestamp| DateTime::from_timestamp(timestamp, 0));
    let live_status = parts.next()?.trim().to_owned();
    Some((
        VideoId::new(id),
        Details {
            published,
            live_status,
        },
    ))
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
mod tests;
