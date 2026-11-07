//! The HTTP fetch of one channel feed.

use std::time::Duration;

use anyhow::{Context, bail};

use crate::{
    feed::parse::parse,
    http::http_client,
    model::{Channel, ChannelFeed},
};

const FETCH_TIMEOUT: Duration = Duration::from_secs(20);
/// The requests for the playlist feed. YouTube answers most of them with 404 at random, so more
/// attempts cost more time than they win (measured on 2026-11-07).
const PLAYLIST_ATTEMPTS: u32 = 2;
/// The requests for the channel feed. YouTube answers about half of them with 404 or 500 at
/// random, and the next request often gets the feed (measured on 2026-11-07).
const CHANNEL_ATTEMPTS: u32 = 4;
/// The wait before the next attempt. The tests do not wait.
const RETRY_DELAY: Duration = if cfg!(test) {
    Duration::ZERO
} else {
    Duration::from_millis(500)
};

pub(super) fn feed_client() -> anyhow::Result<reqwest::Client> {
    http_client(FETCH_TIMEOUT)
}

/// The full-length playlist feed, or the channel feed for a channel without one. The name and
/// the avatar of `channels.toml` win over the feed. `base` is the site. Outside of the tests,
/// it is `YOUTUBE_URL`.
pub(super) async fn fetch(
    client: &reqwest::Client,
    base: &str,
    channel: &Channel,
) -> anyhow::Result<ChannelFeed> {
    let bytes =
        if let Some(bytes) = get(client, &channel.id.feed_url(base), PLAYLIST_ATTEMPTS).await? {
            bytes
        } else {
            tracing::debug!(channel = %channel.id, "no full-length playlist, use the channel feed");
            get(client, &channel.id.channel_feed_url(base), CHANNEL_ATTEMPTS)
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

/// `None` for a 404 on each attempt: a channel without full-length videos has no `UULF`
/// playlist. A 404 or a 5xx gets more attempts, because YouTube answers them at random too.
async fn get(
    client: &reqwest::Client,
    url: &str,
    attempts: u32,
) -> anyhow::Result<Option<Vec<u8>>> {
    let mut attempt = 1;
    loop {
        let response = client.get(url).send().await.context("fetch the feed")?;
        let status = response.status();
        let random = status == reqwest::StatusCode::NOT_FOUND || status.is_server_error();
        if random && attempt < attempts {
            tracing::debug!(url, %status, attempt, "the feed failed, try again");
            tokio::time::sleep(RETRY_DELAY * attempt).await;
            attempt += 1;
            continue;
        }
        if status == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !status.is_success() {
            bail!("the feed answered with HTTP status {status}");
        }
        let bytes = response.bytes().await.context("read the feed")?;
        return Ok(Some(bytes.to_vec()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        http::server::{Reply, Server},
        model::{ChannelId, YOUTUBE_URL},
    };

    const FEED: &[u8] = include_bytes!("fixtures/feed.xml");

    fn channel(name: &str) -> Channel {
        Channel {
            id: ChannelId::new("UCX6OQ3DkcsbYNE6H8uQQuVA"),
            name: name.into(),
            avatar_url: Some("https://yt3/avatar".into()),
        }
    }

    async fn fetch_from(server: &Server, channel: &Channel) -> anyhow::Result<ChannelFeed> {
        crate::install_tls_provider();
        fetch(&feed_client().unwrap(), server.base(), channel).await
    }

    #[tokio::test]
    async fn the_playlist_feed_gives_the_videos_with_the_config_name_and_avatar() {
        let server = Server::start(vec![("playlist_id=UULF", Reply::ok(FEED))]).await;
        let feed = fetch_from(&server, &channel("My Name")).await.unwrap();
        assert!(!feed.videos.is_empty());
        assert_eq!(feed.channel.name, "My Name");
        assert_eq!(
            feed.channel.avatar_url.as_deref(),
            Some("https://yt3/avatar")
        );
        assert_eq!(server.requests().len(), 1);
    }

    #[tokio::test]
    async fn an_empty_config_name_keeps_the_name_of_the_feed() {
        let server = Server::start(vec![("playlist_id=", Reply::ok(FEED))]).await;
        let feed = fetch_from(&server, &channel("")).await.unwrap();
        assert_eq!(feed.channel.name, "MrBeast");
    }

    #[tokio::test]
    async fn a_404_on_the_playlist_falls_back_to_the_channel_feed() {
        let server = Server::start(vec![("channel_id=", Reply::ok(FEED))]).await;
        let feed = fetch_from(&server, &channel("")).await.unwrap();
        assert!(!feed.videos.is_empty());
        let requests = server.requests();
        assert_eq!(requests.len(), 3, "{requests:?}");
        assert!(
            requests[..2]
                .iter()
                .all(|request| request.contains("playlist_id=UULFX6OQ3DkcsbYNE6H8uQQuVA")),
            "two attempts on the playlist: {requests:?}"
        );
        assert!(requests[2].contains("channel_id=UCX6OQ3DkcsbYNE6H8uQQuVA"));
    }

    #[tokio::test]
    async fn a_404_on_both_feeds_is_an_error() {
        let server = Server::start(Vec::new()).await;
        let error = fetch_from(&server, &channel("")).await.unwrap_err();
        assert!(format!("{error:#}").contains("404"), "{error:#}");
        assert_eq!(
            server.requests().len(),
            2 + 4,
            "every attempt on both feeds"
        );
    }

    #[tokio::test]
    async fn a_500_on_each_attempt_is_an_error_without_the_fallback() {
        let server = Server::start(vec![("playlist_id=", Reply::status(500))]).await;
        let error = fetch_from(&server, &channel("")).await.unwrap_err();
        assert!(format!("{error:#}").contains("500"), "{error:#}");
        assert_eq!(server.requests().len(), 2);
    }

    #[tokio::test]
    async fn a_body_that_ends_early_is_an_error() {
        let reply = Reply::ok(FEED).cut_after(100);
        let server = Server::start(vec![("playlist_id=", reply)]).await;
        let error = fetch_from(&server, &channel("")).await.unwrap_err();
        assert!(format!("{error:#}").contains("read the feed"), "{error:#}");
    }

    #[tokio::test]
    async fn a_body_that_is_no_feed_is_an_error() {
        let server = Server::start(vec![("playlist_id=", Reply::ok("<html>"))]).await;
        assert!(fetch_from(&server, &channel("")).await.is_err());
    }

    #[tokio::test]
    async fn a_server_that_is_gone_is_an_error() {
        let server = Server::start(Vec::new()).await;
        let base = server.base().to_owned();
        drop(server);
        crate::install_tls_provider();
        let result = fetch(&feed_client().unwrap(), &base, &channel("")).await;
        assert!(format!("{:#}", result.unwrap_err()).contains("fetch the feed"));
    }

    #[tokio::test]
    #[ignore = "calls youtube.com; run with `just test-online`"]
    async fn fetches_a_real_feed() {
        crate::install_tls_provider();
        // Since 2026-11-07, YouTube answers most feed requests with 404 or 500 at random. That
        // is not an error of youtr, so the test then has nothing to parse.
        let is_outage =
            |error: &str| error.contains("status 404") || error.contains("HTTP status 5");
        match fetch(&feed_client().unwrap(), YOUTUBE_URL, &channel("")).await {
            Ok(feed) => assert!(!feed.videos.is_empty()),
            Err(error) if is_outage(&format!("{error:#}")) => {
                eprintln!("skipped: YouTube answered 404 or 5xx on every attempt");
            }
            Err(error) => panic!("{error:#}"),
        }
    }
}
