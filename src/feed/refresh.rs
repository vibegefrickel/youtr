//! A refresh round over all channels, for the TUI and for `youtr refresh`.

use std::{collections::HashMap, sync::Arc};

use anyhow::bail;
use chrono::{DateTime, Utc};
use tokio::{
    sync::{Semaphore, mpsc},
    task::JoinSet,
};

use crate::{
    config::{Channels, Config},
    feed::{
        fetch::{feed_client, fetch},
        listing,
    },
    model::{Channel, ChannelFeed, VideoId},
    msg::Msg,
    paths::Paths,
    store::Store,
};

/// Fetches `config.parallel_fetches` channels at a time. Each result goes out as
/// `Msg::FeedFetched` or `Msg::FeedFailed`, and `Msg::RefreshDone` ends the round. `base` is
/// the site. Outside of the tests, it is `YOUTUBE_URL`. `known` holds the publish dates of the
/// store, so a video that the store knows costs no date call.
pub(crate) async fn refresh_all(
    base: &str,
    config: &Config,
    channels: Vec<Channel>,
    known: HashMap<VideoId, DateTime<Utc>>,
    tx: mpsc::UnboundedSender<Msg>,
) {
    let client = match feed_client() {
        Ok(client) => client,
        Err(error) => {
            tracing::warn!(error = format!("{error:#}"), "start the refresh round");
            send_failures(&channels, &error, &tx);
            send_done(&tx);
            return;
        }
    };
    let permits = Arc::new(Semaphore::new(config.parallel_fetches.max(1)));
    let (config, known) = (Arc::new(config.clone()), Arc::new(known));
    let mut tasks = JoinSet::new();
    for channel in channels {
        let (client, permits, tx) = (client.clone(), Arc::clone(&permits), tx.clone());
        let (config, known) = (Arc::clone(&config), Arc::clone(&known));
        let base = base.to_owned();
        tasks.spawn(async move {
            let _permit = permits.acquire().await;
            let source = Source {
                client: &client,
                config: &config,
                known: &known,
                base: &base,
            };
            fetch_and_send(&source, channel, &tx).await
        });
    }
    while let Some(result) = tasks.join_next().await {
        match result {
            Ok(true) => {}
            // The TUI quit. Dropping the set aborts the fetches that still run.
            Ok(false) => return,
            Err(error) => tracing::warn!(%error, "a fetch task failed"),
        }
    }
    send_done(&tx);
}

fn send_done(tx: &mpsc::UnboundedSender<Msg>) {
    if tx.send(Msg::RefreshDone).is_err() {
        tracing::debug!("the TUI quit during the refresh round");
    }
}

/// Without a client no channel loads, so each one fails with the same error.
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

/// What one channel fetch needs.
struct Source<'a> {
    client: &'a reqwest::Client,
    config: &'a Config,
    known: &'a HashMap<VideoId, DateTime<Utc>>,
    base: &'a str,
}

/// The yt-dlp list first, because the feeds fail for most channels since 2026-11-07. If
/// yt-dlp fails, the feeds still work for some channels.
async fn fetch_channel(source: &Source<'_>, channel: &Channel) -> anyhow::Result<ChannelFeed> {
    match listing::fetch(source.config, source.base, channel, source.known).await {
        Ok(feed) => Ok(feed),
        Err(error) => {
            tracing::info!(
                channel = %channel.id,
                error = format!("{error:#}"),
                "yt-dlp listed nothing, use the feeds"
            );
            let mut feed = fetch(source.client, source.base, channel).await?;
            listing::keep_out_not_out_yet(source.config, &mut feed, source.known).await;
            Ok(feed)
        }
    }
}

/// If the TUI quit, the result is `false`.
async fn fetch_and_send(
    source: &Source<'_>,
    channel: Channel,
    tx: &mpsc::UnboundedSender<Msg>,
) -> bool {
    let msg = match fetch_channel(source, &channel).await {
        Ok(feed) => Msg::FeedFetched(feed),
        Err(error) => {
            tracing::warn!(channel = %channel.id, error = format!("{error:#}"), "a feed failed");
            Msg::FeedFailed {
                channel: channel.id,
                error: format!("{error:#}"),
            }
        }
    };
    tx.send(msg).is_ok()
}

/// `youtr refresh`: one round without the TUI. The function merges the feeds into the store
/// and saves the store.
#[expect(clippy::print_stdout, reason = "`youtr refresh` is a CLI command")]
pub(crate) async fn refresh_once(base: &str, config: &Config, paths: &Paths) -> anyhow::Result<()> {
    let channels = Channels::load(paths)?.channels;
    if channels.is_empty() {
        bail!("no channels: run `youtr import <subscriptions.csv>`");
    }
    let mut store = Store::load(paths)?;
    store.sync_channels(&channels);
    let (tx, mut rx) = mpsc::unbounded_channel();
    refresh_all(base, config, channels, store.dates(), tx).await;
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
    use crate::{
        http::server::{Reply, Server},
        model::{ChannelId, YOUTUBE_URL},
    };

    const FEED: &[u8] = include_bytes!("fixtures/feed.xml");

    /// A config without yt-dlp, so the round takes the feeds of the test server.
    fn feeds_only() -> Config {
        Config {
            yt_dlp: "/nonexistent/yt-dlp".into(),
            ..Config::default()
        }
    }

    fn channel(id: &str) -> Channel {
        Channel {
            id: ChannelId::new(id),
            name: format!("name {id}"),
            avatar_url: None,
        }
    }

    async fn round(server: &Server, ids: &[&str], parallel: usize) -> Vec<Msg> {
        crate::install_tls_provider();
        let config = Config {
            parallel_fetches: parallel,
            ..feeds_only()
        };
        let (tx, mut rx) = mpsc::unbounded_channel();
        let channels = ids.iter().map(|id| channel(id)).collect();
        refresh_all(server.base(), &config, channels, HashMap::new(), tx).await;
        let mut messages = Vec::new();
        while let Ok(message) = rx.try_recv() {
            messages.push(message);
        }
        messages
    }

    #[tokio::test]
    async fn a_round_sends_each_feed_and_then_done() {
        let server = Server::start(vec![("playlist_id=", Reply::ok(FEED))]).await;
        let messages = round(&server, &["UCa", "UCb", "UCc"], 2).await;
        assert_eq!(messages.len(), 4);
        assert!(matches!(messages.last(), Some(Msg::RefreshDone)));
        let mut names: Vec<&str> = messages
            .iter()
            .filter_map(|message| match message {
                Msg::FeedFetched(feed) => Some(feed.channel.name.as_str()),
                _ => None,
            })
            .collect();
        names.sort_unstable();
        assert_eq!(names, ["name UCa", "name UCb", "name UCc"]);
    }

    #[tokio::test]
    async fn a_failed_feed_does_not_stop_the_round() {
        let server = Server::start(vec![
            ("UULFgood", Reply::ok(FEED)),
            ("UULFbad", Reply::status(500)),
        ])
        .await;
        let messages = round(&server, &["UCgood", "UCbad"], 0).await;
        let failed: Vec<&str> = messages
            .iter()
            .filter_map(|message| match message {
                Msg::FeedFailed { channel, error } if error.contains("500") => {
                    Some(channel.as_str())
                }
                _ => None,
            })
            .collect();
        assert_eq!(failed, ["UCbad"]);
        assert_eq!(messages.len(), 3);
        assert!(matches!(messages.last(), Some(Msg::RefreshDone)));
    }

    #[tokio::test]
    async fn a_round_without_channels_only_ends() {
        let server = Server::start(Vec::new()).await;
        let messages = round(&server, &[], 4).await;
        assert!(matches!(messages.as_slice(), [Msg::RefreshDone]));
    }

    #[tokio::test]
    async fn a_round_ends_quietly_when_the_receiver_is_gone() {
        let server = Server::start(vec![("playlist_id=", Reply::ok(FEED))]).await;
        crate::install_tls_provider();
        let (tx, rx) = mpsc::unbounded_channel();
        drop(rx);
        let config = feeds_only();
        let run = refresh_all(
            server.base(),
            &config,
            vec![channel("UCa")],
            HashMap::new(),
            tx,
        );
        tokio::time::timeout(std::time::Duration::from_secs(20), run)
            .await
            .unwrap();
        assert_eq!(server.requests().len(), 1);
    }

    #[tokio::test]
    async fn the_once_run_merges_the_feeds_and_saves_them() {
        crate::install_tls_provider();
        let server = Server::start(vec![
            ("UULFgood", Reply::ok(FEED)),
            ("UULFbad", Reply::status(500)),
        ])
        .await;
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::below(dir.path(), dir.path().to_path_buf());
        let channels = Channels {
            channels: vec![channel("UCgood"), channel("UCbad")],
        };
        channels.save(&paths).unwrap();
        refresh_once(server.base(), &feeds_only(), &paths)
            .await
            .unwrap();
        let store = Store::load(&paths).unwrap();
        assert_eq!(store.feeds.len(), 2);
        let videos = |id: &str| {
            let feed = store
                .feeds
                .iter()
                .find(|feed| feed.channel.id.as_str() == id);
            feed.map_or(0, |feed| feed.videos.len())
        };
        assert!(videos("UCgood") > 0);
        assert_eq!(videos("UCbad"), 0);
    }

    #[tokio::test]
    async fn the_once_run_needs_channels() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::below(dir.path(), dir.path().to_path_buf());
        let error = refresh_once(YOUTUBE_URL, &feeds_only(), &paths)
            .await
            .unwrap_err();
        assert!(error.to_string().contains("no channels"));
    }
}
