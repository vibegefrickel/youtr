//! The video list of a channel from yt-dlp. The `/videos` tab holds the full-length uploads
//! without shorts and without live streams. The Atom feeds of YouTube fail for most channels
//! since 2026-11-07, so youtr does not use them.

use std::{collections::HashMap, process::Stdio, time::Duration};

use anyhow::{Context, bail};
use jiff::{SignedDuration, Timestamp};
use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, BufReader};

use crate::{
    config::Config,
    feed::LIST_LENGTH,
    model::{Channel, ChannelFeed, Video, VideoId},
};

/// The list of one channel takes about 0.8 s (measured on 2026-11-07).
const LIST_TIMEOUT: Duration = Duration::from_secs(60);
/// A new video of the last 30 days gets an exact date. An older one keeps the approximate date
/// of the list, which was up to 9 days off (measured on 2026-11-08). The ages of the grid and
/// the automatic downloads look at the recent videos.
const EXACT_DAYS: i64 = 30;
/// The date of one video takes about 1.5 s (measured on 2026-11-08).
const DATE_TIMEOUT_PER_VIDEO: Duration = Duration::from_secs(20);

/// One entry of the list. The list names no date.
#[derive(Debug, PartialEq)]
struct Listed {
    id: VideoId,
    title: String,
    duration: Option<u32>,
    /// From texts such as "5 days ago". `None` when the list names no date.
    approximate: Option<Timestamp>,
}

impl Listed {
    /// A recent video, or one without an approximate date, needs an exact date.
    fn needs_exact_date(&self, since: Timestamp) -> bool {
        self.approximate
            .is_none_or(|approximate| approximate >= since)
    }
}

/// The list of one channel. A date run that gave no date at all names its reason, so the user
/// learns why the new videos stay out.
#[derive(Debug)]
pub(super) struct Fetched {
    pub(super) feed: ChannelFeed,
    pub(super) date_error: Option<String>,
}

/// The full-length videos of the channel. `known` holds the dates of the store, so only a new
/// video costs a date call. A new video without a date stays out until a later round: an
/// announced premiere, a live stream or a video for the members first.
pub(super) async fn fetch(
    config: &Config,
    base: &str,
    channel: &Channel,
    known: &HashMap<VideoId, Timestamp>,
) -> anyhow::Result<Fetched> {
    let (listed, count) = list(config, base, channel).await?;
    let since = Timestamp::now() - SignedDuration::from_hours(24 * EXACT_DAYS);
    let new: Vec<&VideoId> = listed
        .iter()
        .filter(|entry| !known.contains_key(&entry.id) && entry.needs_exact_date(since))
        .map(|entry| &entry.id)
        .collect();
    let (dates, date_error) = match details(config, &new, DATE_TIMEOUT_PER_VIDEO).await {
        Ok(details) => (out_dates(details), None),
        Err(error) => {
            let error = format!("{error:#}");
            tracing::warn!(channel = %channel.id, error, "get the dates of new videos");
            (HashMap::new(), Some(error))
        }
    };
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
    feed.listed = count;
    feed.fetched_at = Some(Timestamp::now());
    Ok(Fetched { feed, date_error })
}

/// The newest entries of the `/videos` tab and the count of all entries. A channel without that
/// tab is an error, so the channel fails in this round.
async fn list(
    config: &Config,
    base: &str,
    channel: &Channel,
) -> anyhow::Result<(Vec<Listed>, usize)> {
    let url = format!("{}/videos", channel.id.page_url(base));
    let length = LIST_LENGTH.to_string();
    let arguments = [
        "--flat-playlist",
        "--playlist-end",
        &length,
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
    read_list(&String::from_utf8_lossy(&output.stdout))
}

/// The entries of the list output. A channel without videos prints nothing. If no line has the
/// format of the `--print` template, yt-dlp or YouTube changed. The round then shows an error,
/// not an empty channel as fresh. The count holds the entries that are not out yet too, so the
/// gap check of the store knows a full list.
fn read_list(stdout: &str) -> anyhow::Result<(Vec<Listed>, usize)> {
    let lines: Vec<&str> = stdout
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    let readable = |line: &&str| {
        line.splitn(6, '\t').count() == 6 && line.split('\t').next().is_some_and(is_video_id)
    };
    let count = lines.iter().copied().filter(readable).count();
    if !lines.is_empty() && count == 0 {
        bail!(
            "yt-dlp printed no list line that youtr can read: {}",
            lines[0]
        );
    }
    Ok((lines.into_iter().filter_map(parse_listed).collect(), count))
}

/// The publish dates of the videos that are out. A premiere or a stream waits for a later round.
fn out_dates(details: HashMap<VideoId, Details>) -> HashMap<VideoId, Timestamp> {
    details
        .into_iter()
        .filter(|(_, details)| details.is_out())
        .filter_map(|(id, details)| Some((id, details.published?)))
        .collect()
}

/// What one yt-dlp run tells about a video.
#[derive(Debug, PartialEq)]
struct Details {
    published: Option<Timestamp>,
    live_status: String,
}

impl Details {
    /// An announced premiere and a running stream are not out yet.
    fn is_out(&self) -> bool {
        !matches!(self.live_status.as_str(), "is_upcoming" | "is_live")
    }
}

/// The date and the live status of `ids`, from one yt-dlp run. A video that fails gives no
/// line, and the others still do, because yt-dlp goes on after an error. The lines come one by
/// one, so a timeout keeps the dates that came before it. A run without any line is an error
/// with the last line of stderr, for example a bot check of YouTube. A test passes a short
/// `per_video`, so it needs no 20 s wait.
async fn details(
    config: &Config,
    ids: &[&VideoId],
    per_video: Duration,
) -> anyhow::Result<HashMap<VideoId, Details>> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let urls: Vec<String> = ids.iter().map(|id| id.url()).collect();
    let mut arguments = vec![
        "--skip-download",
        "--no-warnings",
        // The date and the live status need no player JS and no formats. Without them, one video
        // takes 1.9 s instead of 3 s. `configs` is not skipped: yt-dlp 2026.12.06 fails each
        // video with it ("new_player_ytcfg", measured on 2026-12-08).
        "--extractor-args",
        "youtube:player_skip=js;skip=dash,hls",
        "--print",
        "%(id)s\t%(timestamp)s\t%(live_status)s",
    ];
    arguments.extend(urls.iter().map(String::as_str));
    let mut child = command(config, &arguments)
        .spawn()
        .with_context(|| start_hint(config))?;
    let stdout = child.stdout.take().context("yt-dlp stdout is not piped")?;
    let mut stderr = child.stderr.take().context("yt-dlp stderr is not piped")?;
    // Bytes, because a byte that is not UTF-8 fails `read_to_string` and loses the reason.
    let stderr = tokio::spawn(async move {
        let mut bytes = Vec::new();
        if let Err(error) = stderr.read_to_end(&mut bytes).await {
            tracing::debug!(%error, "read the stderr of yt-dlp");
        }
        String::from_utf8_lossy(&bytes).into_owned()
    });
    let mut found = HashMap::new();
    let read = async {
        let mut lines = BufReader::new(stdout).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            found.extend(parse_details(&line));
        }
    };
    let timeout = per_video * u32::try_from(ids.len()).unwrap_or(u32::MAX);
    let finished = tokio::time::timeout(timeout, read).await.is_ok();
    let success = finished && child.wait().await.is_ok_and(|status| status.success());
    // A timeout drops the child here, and `kill_on_drop` ends it.
    drop(child);
    if !success {
        let stderr = stderr.await.unwrap_or_default();
        let reason = match stderr.lines().last() {
            _ if !finished => "yt-dlp took too long",
            Some(line) => line,
            None => "no message",
        };
        if found.is_empty() {
            bail!("yt-dlp could not get the dates: {reason}");
        }
        tracing::warn!(
            dates = found.len(),
            of = ids.len(),
            reason,
            "some dates failed"
        );
    }
    Ok(found)
}

/// Runs yt-dlp and collects its output. A run that takes too long ends, because
/// `kill_on_drop` stops the process when the timeout drops the future.
async fn run(
    config: &Config,
    arguments: &[&str],
    timeout: Duration,
) -> anyhow::Result<std::process::Output> {
    tokio::time::timeout(timeout, command(config, arguments).output())
        .await
        .context("yt-dlp took too long")?
        .with_context(|| start_hint(config))
}

/// yt-dlp without a terminal on stdin, with both outputs piped.
fn command(config: &Config, arguments: &[&str]) -> tokio::process::Command {
    let mut command = tokio::process::Command::new(&config.yt_dlp);
    command
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    command
}

/// The error of a missing yt-dlp names the fix.
fn start_hint(config: &Config) -> String {
    format!(
        "start {}: youtr needs yt-dlp to list the videos, install it with `brew install yt-dlp`",
        config.yt_dlp
    )
}

/// `<id>\t<duration>\t<availability>\t<live_status>\t<timestamp>\t<title>`. A line without a
/// valid video id is not an entry. A video for the members first, an announced premiere and a
/// running stream are not out yet. They stay out, so no round spends a date call on them. The
/// list marks a members-only video as `subscriber_only` (measured on 2026-11-08).
fn parse_listed(line: &str) -> Option<Listed> {
    let mut parts = line.splitn(6, '\t');
    let id = parts.next().filter(|id| is_video_id(id))?;
    let duration = parts.next()?;
    let availability = parts.next()?;
    let live_status = parts.next()?;
    let approximate = timestamp(parts.next()?);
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
    let published = timestamp(parts.next()?);
    let live_status = parts.next()?.trim().to_owned();
    Some((
        VideoId::new(id),
        Details {
            published,
            live_status,
        },
    ))
}

/// yt-dlp writes a date as Unix seconds, or `NA` when it knows none.
fn timestamp(text: &str) -> Option<Timestamp> {
    Timestamp::from_second(text.parse().ok()?).ok()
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
