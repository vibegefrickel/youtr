//! The channel avatar: the `og:image` of the channel page. The Atom feed does not carry it. The
//! page is 1 to 2.5 MB, so youtr fetches it one time per channel and keeps the URL in the store.

use std::sync::Arc;

use anyhow::Context as _;
use tokio::{
    sync::{Semaphore, mpsc},
    task::JoinSet,
};

use crate::{model::ChannelId, msg::Msg};

/// The channel pages that load at the same time.
const PARALLEL: usize = 4;
/// The meta tag that holds the avatar URL.
const OG_IMAGE: &str = "<meta property=\"og:image\" content=\"";
/// The size of the avatar in pixels. The channel pane draws it in 6 x 2 cells.
const AVATAR_SIZE: u32 = 88;

/// Fetches the avatar of each channel and sends `Msg::AvatarFound`. A failure goes to the log
/// only, because the newest thumbnail stays as the channel picture.
pub(crate) async fn fetch_all(channels: Vec<ChannelId>, tx: mpsc::UnboundedSender<Msg>) {
    if channels.is_empty() {
        return;
    }
    let client = match super::build_client() {
        Ok(client) => client,
        Err(error) => {
            tracing::warn!("{error:#}");
            return;
        }
    };
    let permits = Arc::new(Semaphore::new(PARALLEL));
    let mut tasks = JoinSet::new();
    for channel in channels {
        let (client, permits) = (client.clone(), Arc::clone(&permits));
        tasks.spawn(async move {
            let _permit = permits.acquire_owned().await;
            let result = fetch(&client, &channel).await;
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
            Err(error) => tracing::warn!(%channel, "avatar: {error:#}"),
        }
    }
}

/// One channel page, read for its `og:image`.
async fn fetch(client: &reqwest::Client, channel: &ChannelId) -> anyhow::Result<String> {
    let response = client
        .get(channel.url())
        .send()
        .await
        .context("request failed")?;
    let status = response.status();
    anyhow::ensure!(
        status.is_success(),
        "the server answered with status {status}"
    );
    let html = response.text().await.context("read the channel page")?;
    avatar_url(&html).context("the channel page names no avatar")
}

/// The `og:image` URL of the page, at the size of the channel pane.
fn avatar_url(html: &str) -> Option<String> {
    let (_, rest) = html.split_once(OG_IMAGE)?;
    let (url, _) = rest.split_once('"')?;
    url.starts_with("https://").then(|| resized(url))
}

/// The yt3 URLs carry their size as `=s900-`. A smaller size saves bytes and decode time.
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
        let client = super::super::build_client().unwrap();
        let url = fetch(&client, &ChannelId::new("UCJquYOG5EL82sKTfH9aMA9Q"))
            .await
            .unwrap();
        assert!(url.contains("=s88-"), "{url}");
    }
}
