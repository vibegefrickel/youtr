//! The HTTP fetch of one channel feed.

use std::time::Duration;

use anyhow::{Context, bail};

use crate::{
    feed::parse::parse,
    model::{Channel, ChannelFeed},
};

const FETCH_TIMEOUT: Duration = Duration::from_secs(20);

/// The client of the feeds, the avatars and the thumbnails. A clone shares its connections.
pub(crate) fn http_client(timeout: Duration) -> anyhow::Result<reqwest::Client> {
    reqwest::Client::builder()
        .user_agent(concat!("youtr/", env!("CARGO_PKG_VERSION")))
        .timeout(timeout)
        .build()
        .context("build the HTTP client")
}

pub(super) fn feed_client() -> anyhow::Result<reqwest::Client> {
    http_client(FETCH_TIMEOUT)
}

/// The full-length playlist feed, or the channel feed for a channel without one. The name and
/// the avatar of `channels.toml` win over the feed.
pub(super) async fn fetch(
    client: &reqwest::Client,
    channel: &Channel,
) -> anyhow::Result<ChannelFeed> {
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

/// `None` for a 404: a channel without full-length videos has no `UULF` playlist.
async fn get(client: &reqwest::Client, url: &str) -> anyhow::Result<Option<Vec<u8>>> {
    let response = client.get(url).send().await.context("fetch the feed")?;
    let status = response.status();
    if status == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !status.is_success() {
        bail!("the feed answered with HTTP status {status}");
    }
    let bytes = response.bytes().await.context("read the feed")?;
    Ok(Some(bytes.to_vec()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ChannelId;

    #[tokio::test]
    #[ignore = "calls youtube.com; run with `just test-online`"]
    async fn fetches_a_real_feed() {
        crate::install_tls_provider();
        let channel = Channel {
            id: ChannelId::new("UCX6OQ3DkcsbYNE6H8uQQuVA"),
            name: String::new(),
            avatar_url: None,
        };
        let feed = fetch(&feed_client().unwrap(), &channel).await.unwrap();
        assert!(!feed.videos.is_empty());
    }
}
