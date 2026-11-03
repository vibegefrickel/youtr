//! The channel avatar: the `og:image` of the channel page, because the feed does not carry it.
//! The page is 1.3 to 2.4 MB, so the store keeps the URL.

use std::sync::Arc;

use anyhow::Context as _;
use tokio::{
    sync::{Semaphore, mpsc},
    task::JoinSet,
};

use crate::{model::ChannelId, msg::Msg};

/// The channel pages that load at the same time.
const PARALLEL: usize = 4;
const OG_IMAGE: &str = "<meta property=\"og:image\" content=\"";
/// The pixel size of the avatar. The channel pane draws it in 6 x 2 cells.
const AVATAR_SIZE: u32 = 88;

/// Sends `Msg::AvatarFound` for each channel. A failure goes to the log only, because the
/// newest thumbnail stands in. `base` is the site, `YOUTUBE_URL` outside of the tests.
pub(crate) async fn fetch_all(
    base: &str,
    channels: Vec<ChannelId>,
    tx: mpsc::UnboundedSender<Msg>,
) {
    if channels.is_empty() {
        return;
    }
    let client = match super::fetch::feed_client() {
        Ok(client) => client,
        Err(error) => {
            tracing::warn!(error = format!("{error:#}"), "fetch the avatars");
            return;
        }
    };
    let permits = Arc::new(Semaphore::new(PARALLEL));
    let mut tasks = JoinSet::new();
    for channel in channels {
        let (client, permits) = (client.clone(), Arc::clone(&permits));
        let base = base.to_owned();
        tasks.spawn(async move {
            let _permit = permits.acquire_owned().await;
            let result = fetch(&client, &base, &channel).await;
            (channel, result)
        });
    }
    while let Some(joined) = tasks.join_next().await {
        let Ok((channel, result)) = joined else {
            tracing::warn!("an avatar task panicked");
            continue;
        };
        match result {
            Ok(url) => {
                if tx.send(Msg::AvatarFound { channel, url }).is_err() {
                    return;
                }
            }
            Err(error) => tracing::warn!(%channel, error = format!("{error:#}"), "fetch an avatar"),
        }
    }
}

async fn fetch(
    client: &reqwest::Client,
    base: &str,
    channel: &ChannelId,
) -> anyhow::Result<String> {
    let response = client
        .get(channel.page_url(base))
        .send()
        .await
        .context("fetch the channel page")?;
    let status = response.status();
    anyhow::ensure!(
        status.is_success(),
        "the channel page answered with HTTP status {status}"
    );
    let html = response.text().await.context("read the channel page")?;
    avatar_url(&html).context("the channel page names no avatar")
}

/// The `og:image` URL at the size of the channel pane.
fn avatar_url(html: &str) -> Option<String> {
    let (_, rest) = html.split_once(OG_IMAGE)?;
    let (url, _) = rest.split_once('"')?;
    url.starts_with("https://").then(|| resized(url))
}

/// A yt3 URL carries its size as `=s900-`. A smaller size saves bytes and decode time.
fn resized(url: &str) -> String {
    let Some((head, tail)) = url.rsplit_once("=s") else {
        return url.to_owned();
    };
    let rest = tail.trim_start_matches(|character: char| character.is_ascii_digit());
    if rest.len() == tail.len() || !rest.starts_with('-') {
        return url.to_owned();
    }
    format!("{head}=s{AVATAR_SIZE}{rest}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        http::server::{Reply, Server},
        model::YOUTUBE_URL,
    };

    const PAGE: &str = "<meta property=\"og:image\" content=\"https://yt3.example/a=s900-c-k\">";

    async fn avatars(server: &Server, ids: &[&str]) -> Vec<Msg> {
        crate::install_tls_provider();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let channels = ids.iter().map(|id| ChannelId::new(*id)).collect();
        fetch_all(server.base(), channels, tx).await;
        let mut messages = Vec::new();
        while let Ok(message) = rx.try_recv() {
            messages.push(message);
        }
        messages
    }

    #[tokio::test]
    async fn a_channel_page_gives_the_small_avatar() {
        let server = Server::start(vec![("/channel/UCa", Reply::ok(PAGE))]).await;
        let messages = avatars(&server, &["UCa"]).await;
        assert!(matches!(
            messages.as_slice(),
            [Msg::AvatarFound { channel, url }]
                if channel.as_str() == "UCa" && url == "https://yt3.example/a=s88-c-k"
        ));
    }

    #[tokio::test]
    async fn a_failing_page_sends_nothing_and_the_others_still_load() {
        let server = Server::start(vec![
            ("/channel/UCgood", Reply::ok(PAGE)),
            ("/channel/UCbad", Reply::status(500)),
            ("/channel/UCplain", Reply::ok("<html>")),
        ])
        .await;
        let messages = avatars(&server, &["UCbad", "UCplain", "UCgood", "UCmissing"]).await;
        assert!(
            matches!(messages.as_slice(), [Msg::AvatarFound { channel, .. }] if channel.as_str() == "UCgood")
        );
    }

    #[tokio::test]
    async fn no_channels_send_no_request() {
        let server = Server::start(Vec::new()).await;
        assert!(avatars(&server, &[]).await.is_empty());
        assert!(server.requests().is_empty());
    }

    #[tokio::test]
    async fn the_fetch_stops_when_the_receiver_is_gone() {
        let server = Server::start(vec![("/channel/", Reply::ok(PAGE))]).await;
        crate::install_tls_provider();
        let (tx, rx) = mpsc::unbounded_channel();
        drop(rx);
        let channels = vec![ChannelId::new("UCa"), ChannelId::new("UCb")];
        let run = fetch_all(server.base(), channels, tx);
        tokio::time::timeout(std::time::Duration::from_secs(20), run)
            .await
            .unwrap();
        assert!(!server.requests().is_empty());
    }

    #[test]
    fn the_og_image_gives_a_small_avatar() {
        let html = concat!(
            "<html><meta property=\"og:title\" content=\"x\">",
            "<meta property=\"og:image\" content=\"https://yt3.googleusercontent.com/ab=s900-c-k-c0x00ffffff-no-rj\">"
        );
        assert_eq!(
            avatar_url(html).as_deref(),
            Some("https://yt3.googleusercontent.com/ab=s88-c-k-c0x00ffffff-no-rj")
        );
    }

    #[test]
    fn a_page_without_an_og_image_has_no_avatar() {
        assert_eq!(avatar_url("<html></html>"), None);
        assert_eq!(
            avatar_url("<meta property=\"og:image\" content=\"javascript:x\">"),
            None
        );
    }

    #[test]
    fn a_url_without_a_size_stays() {
        assert_eq!(resized("https://a/b=c"), "https://a/b=c");
        assert_eq!(resized("https://a/b=sx-y"), "https://a/b=sx-y");
    }

    #[tokio::test]
    #[ignore = "calls youtube.com; run with `just test-online`"]
    async fn fetches_a_real_avatar() {
        crate::install_tls_provider();
        let client = super::super::fetch::feed_client().unwrap();
        let url = fetch(
            &client,
            YOUTUBE_URL,
            &ChannelId::new("UCJquYOG5EL82sKTfH9aMA9Q"),
        )
        .await
        .unwrap();
        assert!(url.contains("=s88-"), "{url}");
    }
}
