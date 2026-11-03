//! The channel feeds: fetch the Atom XML of a channel, turn it into a [`ChannelFeed`], and run
//! a refresh round over all channels.

pub(crate) mod avatar;
pub(crate) mod import;

use std::{sync::Arc, time::Duration};

use anyhow::{Context, bail};
use chrono::{DateTime, Utc};
use tokio::{sync::Semaphore, sync::mpsc, task::JoinSet};

use crate::{
    config::{Channels, Config},
    model::{Channel, ChannelFeed, ChannelId, Video, VideoId},
    msg::Msg,
    paths::Paths,
    store::Store,
};

const CHANNEL_PREFIX: &str = "yt:channel:";
/// The id of the full-length playlist feed: `yt:playlist:UULF` and the channel id without `UC`.
const LONG_FORM_PREFIX: &str = "yt:playlist:UULF";
const VIDEO_PREFIX: &str = "yt:video:";
const DESCRIPTION_LINES: usize = 3;
const FETCH_TIMEOUT: Duration = Duration::from_secs(20);

/// Parses the Atom XML of a channel feed or of a full-length playlist feed. A `/shorts/` link
/// marks a short.
pub(crate) fn parse(xml: &[u8]) -> anyhow::Result<ChannelFeed> {
    let xml = drop_empty_descriptions(xml);
    let feed = feed_rs::parser::parse(xml.as_slice()).context("the data is not a feed")?;
    let Some(raw_id) = feed
        .id
        .strip_prefix(CHANNEL_PREFIX)
        .or_else(|| feed.id.strip_prefix(LONG_FORM_PREFIX))
    else {
        bail!(
            "the feed id `{}` is no channel id and no `UULF` playlist id",
            feed.id
        );
    };
    // Both feed ids omit the `UC` that every channel id starts with.
    let id = ChannelId::new(format!("UC{raw_id}"));
    // The playlist feed has the title `Videos`. The author is the channel in both feeds.
    let name = feed
        .authors
        .first()
        .and_then(|author| author.name.clone())
        .or_else(|| feed.title.map(|title| title.content))
        .unwrap_or_default();
    let mut videos: Vec<Video> = feed
        .entries
        .iter()
        .filter_map(|entry| parse_entry(&id, entry))
        .collect();
    videos.sort_by_key(|video| std::cmp::Reverse(video.published));
    Ok(ChannelFeed {
        channel: Channel {
            id,
            name,
            avatar_url: None,
        },
        videos,
        fetched_at: Some(Utc::now()),
    })
}

/// feed-rs rejects an empty `<media:description></media:description>`, which YouTube writes for
/// a video without a description. The element carries no fact, so it goes.
fn drop_empty_descriptions(xml: &[u8]) -> Vec<u8> {
    const EMPTY: &[u8] = b"<media:description></media:description>";
    let mut out = Vec::with_capacity(xml.len());
    let mut rest = xml;
    while let Some(index) = rest.windows(EMPTY.len()).position(|window| window == EMPTY) {
        out.extend_from_slice(&rest[..index]);
        rest = &rest[index + EMPTY.len()..];
    }
    out.extend_from_slice(rest);
    out
}

/// Turns one entry into a video. An entry that is not a video or has no date is skipped.
fn parse_entry(channel: &ChannelId, entry: &feed_rs::model::Entry) -> Option<Video> {
    let Some(id) = entry.id.strip_prefix(VIDEO_PREFIX) else {
        tracing::debug!(entry = %entry.id, "skip an entry that is not a video");
        return None;
    };
    let Some(published) = entry_date(entry) else {
        tracing::debug!(entry = %entry.id, "skip an entry without a date");
        return None;
    };
    let media = entry.media.first();
    Some(Video {
        id: VideoId::new(id),
        channel: channel.clone(),
        title: entry
            .title
            .as_ref()
            .map(|title| title.content.clone())
            .unwrap_or_default(),
        published,
        is_short: entry
            .links
            .iter()
            .any(|link| link.href.contains("/shorts/")),
        description: media
            .and_then(|media| media.description.as_ref())
            .map(|text| first_lines(&text.content))
            .unwrap_or_default(),
        views: media
            .and_then(|media| media.community.as_ref())
            .and_then(|community| community.stats_views)
            .filter(|views| *views > 0),
    })
}

/// The publish date, or the update date when the entry has no publish date.
fn entry_date(entry: &feed_rs::model::Entry) -> Option<DateTime<Utc>> {
    entry.published.or(entry.updated)
}

/// The first non-empty lines of a description, trimmed, for the detail line.
fn first_lines(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(DESCRIPTION_LINES)
        .collect::<Vec<_>>()
        .join("\n")
}

/// One HTTP client for a whole refresh round, so the connections are reused.
fn build_client() -> anyhow::Result<reqwest::Client> {
    reqwest::Client::builder()
        .user_agent(concat!("youtr/", env!("CARGO_PKG_VERSION")))
        .timeout(FETCH_TIMEOUT)
        .build()
        .context("build the HTTP client")
}

/// Fetches and parses the feed of one channel. The name and avatar of `channels.toml` win.
/// The full-length playlist comes first. A channel without one gets its channel feed.
async fn fetch(client: &reqwest::Client, channel: &Channel) -> anyhow::Result<ChannelFeed> {
    let bytes = if let Some(bytes) = get(client, &channel.id.feed_url()).await? {
        bytes
    } else {
        tracing::debug!(channel = %channel.id, "no full-length playlist, use the channel feed");
        get(client, &channel.id.channel_feed_url())
            .await?
            .context("the channel feed answered with status 404")?
    };
    let mut feed = parse(&bytes)?;
    if !channel.name.is_empty() {
        feed.channel.name.clone_from(&channel.name);
    }
    feed.channel.id = channel.id.clone();
    feed.channel.avatar_url.clone_from(&channel.avatar_url);
    Ok(feed)
}

/// The body of a feed URL. `None` for a 404, because a channel without full-length videos has
/// no `UULF` playlist.
async fn get(client: &reqwest::Client, url: &str) -> anyhow::Result<Option<Vec<u8>>> {
    let response = client.get(url).send().await.context("request failed")?;
    let status = response.status();
    if status == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !status.is_success() {
        bail!("the server answered with status {status}");
    }
    let bytes = response.bytes().await.context("read the response")?;
    Ok(Some(bytes.to_vec()))
}

/// One refresh round: fetches every channel, `config.parallel_fetches` at a time. Each result
/// goes out as `Msg::FeedFetched` or `Msg::FeedFailed`, then `Msg::RefreshDone` ends the round.
/// The caller merges the feeds into the store.
pub(crate) async fn refresh_all(
    config: &Config,
    channels: Vec<Channel>,
    tx: mpsc::UnboundedSender<Msg>,
) {
    let client = match build_client() {
        Ok(client) => client,
        Err(error) => {
            tracing::warn!("{error:#}");
            send_failures(&channels, &error, &tx);
            send_done(&tx);
            return;
        }
    };
    let permits = Arc::new(Semaphore::new(config.parallel_fetches.max(1)));
    let mut tasks = JoinSet::new();
    for channel in channels {
        let (client, permits, tx) = (client.clone(), Arc::clone(&permits), tx.clone());
        tasks.spawn(async move {
            let Ok(_permit) = permits.acquire().await else {
                return true;
            };
            fetch_and_send(&client, channel, &tx).await
        });
    }
    while let Some(result) = tasks.join_next().await {
        match result {
            Ok(true) => {}
            Ok(false) => return,
            Err(error) => tracing::warn!("a fetch task failed: {error}"),
        }
    }
    send_done(&tx);
}

/// Ends the round. A send error means the TUI quit, so it only logs.
fn send_done(tx: &mpsc::UnboundedSender<Msg>) {
    if tx.send(Msg::RefreshDone).is_err() {
        tracing::debug!("the TUI quit during the refresh round");
    }
}

/// Reports a failed client build for every channel. Stops quietly when the TUI quit.
fn send_failures(channels: &[Channel], error: &anyhow::Error, tx: &mpsc::UnboundedSender<Msg>) {
    for channel in channels {
        let failed = Msg::FeedFailed {
            channel: channel.id.clone(),
            error: format!("{error:#}"),
        };
        if tx.send(failed).is_err() {
            return;
        }
    }
}

/// Fetches one channel and sends the result. Returns false when the TUI quit.
async fn fetch_and_send(
    client: &reqwest::Client,
    channel: Channel,
    tx: &mpsc::UnboundedSender<Msg>,
) -> bool {
    let msg = match fetch(client, &channel).await {
        Ok(feed) => Msg::FeedFetched(feed),
        Err(error) => {
            tracing::warn!(channel = %channel.id, "feed failed: {error:#}");
            Msg::FeedFailed {
                channel: channel.id,
                error: format!("{error:#}"),
            }
        }
    };
    tx.send(msg).is_ok()
}

/// `youtr refresh`: fetches every channel in `channels.toml`, merges the feeds into the store
/// and saves it.
#[expect(clippy::print_stdout, reason = "`youtr refresh` is a CLI command")]
pub(crate) async fn refresh_once(config: &Config, paths: &Paths) -> anyhow::Result<()> {
    let channels = Channels::load(paths)?.channels;
    if channels.is_empty() {
        bail!("no channels: run `youtr import <subscriptions.csv>`");
    }
    let mut store = Store::load(paths)?;
    store.sync_channels(&channels);
    let (tx, mut rx) = mpsc::unbounded_channel();
    refresh_all(config, channels, tx).await;
    let (mut fetched, mut failed) = (0_usize, 0_usize);
    while let Ok(msg) = rx.try_recv() {
        match msg {
            Msg::FeedFetched(feed) => {
                fetched += 1;
                store.merge(feed);
            }
            Msg::FeedFailed { .. } => failed += 1,
            _ => {}
        }
    }
    store.save(paths)?;
    let videos: usize = store.feeds.iter().map(|feed| feed.videos.len()).sum();
    println!("{fetched} feeds fetched, {failed} failed, {videos} videos");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &[u8] = include_bytes!("fixtures/feed.xml");

    #[test]
    fn parses_the_header_of_a_full_length_playlist_feed() {
        let text = String::from_utf8_lossy(FIXTURE)
            .replacen(
                "<id>yt:channel:X6OQ3DkcsbYNE6H8uQQuVA</id>",
                "<id>yt:playlist:UULFX6OQ3DkcsbYNE6H8uQQuVA</id>",
                1,
            )
            .replacen("<title>MrBeast</title>", "<title>Videos</title>", 1);
        let feed = parse(text.as_bytes()).unwrap();
        assert_eq!(feed.channel.id.as_str(), "UCX6OQ3DkcsbYNE6H8uQQuVA");
        assert_eq!(feed.channel.name, "MrBeast");
    }

    #[test]
    fn rejects_a_playlist_feed_that_is_not_full_length() {
        let text = String::from_utf8_lossy(FIXTURE).replacen(
            "<id>yt:channel:X6OQ3DkcsbYNE6H8uQQuVA</id>",
            "<id>yt:playlist:UULVX6OQ3DkcsbYNE6H8uQQuVA</id>",
            1,
        );
        assert!(parse(text.as_bytes()).is_err());
    }

    #[test]
    fn parses_the_fixture() {
        let feed = parse(FIXTURE).unwrap();
        assert_eq!(feed.channel.id.as_str(), "UCX6OQ3DkcsbYNE6H8uQQuVA");
        assert_eq!(feed.channel.name, "MrBeast");
        assert!(feed.fetched_at.is_some());
        let expected = String::from_utf8_lossy(FIXTURE).matches("<entry>").count();
        assert_eq!(feed.videos.len(), expected);
        assert!(
            feed.videos
                .iter()
                .all(|video| video.id.as_str().len() == 11)
        );
        assert!(feed.videos.iter().any(|video| video.is_short));
        assert!(feed.videos.iter().any(|video| !video.is_short));
        assert!(feed.videos.iter().any(|video| video.views.is_some()));
        assert!(
            feed.videos
                .windows(2)
                .all(|pair| pair[0].published >= pair[1].published)
        );
    }

    #[test]
    fn short_is_marked_by_its_link() {
        let feed = parse(FIXTURE).unwrap();
        let short = feed.videos.iter().find(|video| video.is_short).unwrap();
        let xml = String::from_utf8_lossy(FIXTURE);
        assert!(xml.contains(&format!("/shorts/{}", short.id)));
    }

    #[test]
    fn rejects_text_that_is_no_feed() {
        assert!(parse(b"not xml").is_err());
    }

    #[test]
    fn keeps_the_first_description_lines() {
        assert_eq!(first_lines("\n a \n\n b\nc\nd"), "a\nb\nc");
    }

    #[tokio::test]
    #[ignore = "calls youtube.com; run with `just test-online`"]
    async fn fetches_a_real_feed() {
        crate::install_tls_provider();
        let channel = Channel {
            id: ChannelId::new("UCX6OQ3DkcsbYNE6H8uQQuVA"),
            name: String::new(),
            avatar_url: None,
        };
        let feed = fetch(&build_client().unwrap(), &channel).await.unwrap();
        assert!(!feed.videos.is_empty());
    }
}
