//! The channel page: the avatar (`og:image`), the handle and the description, because the feed
//! carries none of them. The page is 1.3 to 2.4 MB, so the store keeps what it found.

use std::sync::Arc;

use anyhow::Context as _;
use tokio::{
    sync::{Semaphore, mpsc},
    task::JoinSet,
};

use crate::{
    model::{ChannelAbout, ChannelId, ChannelPage},
    msg::Msg,
};

/// The channel pages that load at the same time.
const PARALLEL: usize = 4;
const OG_IMAGE: &str = "<meta property=\"og:image\" content=\"";
/// The JSON object of the own channel in the page data. A recommended channel has no such object.
const METADATA: &str = "\"channelMetadataRenderer\":";
/// The pixel size of the avatar. The channel pane draws it in 6 x 2 cells.
const AVATAR_SIZE: u32 = 88;

/// Sends `Msg::PageFound` for each channel. A failure goes to the log only, because the
/// newest thumbnail stands in. `base` is the site. Outside of the tests, it is `YOUTUBE_URL`.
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
            Ok(page) => {
                if tx.send(Msg::PageFound { channel, page }).is_err() {
                    return;
                }
            }
            Err(error) => {
                tracing::warn!(%channel, error = format!("{error:#}"), "fetch a channel page");
            }
        }
    }
}

async fn fetch(
    client: &reqwest::Client,
    base: &str,
    channel: &ChannelId,
) -> anyhow::Result<ChannelPage> {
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
    let avatar_url = avatar_url(&html).context("the channel page names no avatar")?;
    Ok(ChannelPage {
        avatar_url,
        about: about(&html),
    })
}

/// The part of the channel metadata that youtr reads. serde skips the other keys.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Metadata {
    #[serde(default)]
    description: String,
    vanity_channel_url: Option<String>,
}

/// The handle and the description. A page without the metadata gives an empty `ChannelAbout`,
/// so the start does not load the page again.
fn about(html: &str) -> ChannelAbout {
    let Some(metadata) = html.split_once(METADATA).and_then(|(_, rest)| {
        // The object ends inside the page, so only the first JSON value counts.
        serde_json::Deserializer::from_str(rest)
            .into_iter::<Metadata>()
            .next()?
            .ok()
    }) else {
        return ChannelAbout::default();
    };
    let description = metadata.description.trim();
    ChannelAbout {
        handle: metadata.vanity_channel_url.as_deref().and_then(handle),
        description: (!description.is_empty()).then(|| description.to_owned()),
    }
}

/// The `@name` at the end of the vanity URL. YouTube percent-encodes a handle with characters
/// outside ASCII, as in `@%E3%81%B2%E3%81%8B%E3%81%8D%E3%82%93` (measured on 2026-11-07).
fn handle(url: &str) -> Option<String> {
    let (_, name) = url.rsplit_once("/@")?;
    let name = percent_decoded(name)?;
    let plain =
        !name.is_empty() && !name.contains(['/', '?']) && !name.chars().any(char::is_control);
    plain.then(|| format!("@{name}"))
}

/// The UTF-8 text of `%XX` escapes. A broken escape or invalid UTF-8 gives `None`.
fn percent_decoded(text: &str) -> Option<String> {
    let mut decoded = Vec::with_capacity(text.len());
    let mut bytes = text.bytes();
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let hex = [bytes.next()?, bytes.next()?];
            decoded.push(u8::from_str_radix(std::str::from_utf8(&hex).ok()?, 16).ok()?);
        } else {
            decoded.push(byte);
        }
    }
    String::from_utf8(decoded).ok()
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
            [Msg::PageFound { channel, page }]
                if channel.as_str() == "UCa" && page.avatar_url == "https://yt3.example/a=s88-c-k"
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
            matches!(messages.as_slice(), [Msg::PageFound { channel, .. }] if channel.as_str() == "UCgood")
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
    fn the_metadata_gives_the_handle_and_the_description() {
        let html = concat!(
            "<script>var ytInitialData = {\"metadata\":{\"channelMetadataRenderer\":{",
            "\"title\":\"Tom\",\"description\":\"Hi, I'm Tom \\u0026 co.\\n\\nMore.\\n\",",
            "\"vanityChannelUrl\":\"http://www.youtube.com/@TomScottGo\",\"isFamilySafe\":true}},",
            "\"other\":{\"description\":\"not this\"}};</script>"
        );
        assert_eq!(
            about(html),
            ChannelAbout {
                handle: Some("@TomScottGo".to_owned()),
                description: Some("Hi, I'm Tom & co.\n\nMore.".to_owned()),
            }
        );
    }

    #[test]
    fn a_page_without_metadata_or_with_odd_values_has_an_empty_about() {
        assert_eq!(about("<html></html>"), ChannelAbout::default());
        assert_eq!(
            about("\"channelMetadataRenderer\":{\"title\""),
            ChannelAbout::default()
        );
        let html = concat!(
            "\"channelMetadataRenderer\":{\"description\":\"  \",",
            "\"vanityChannelUrl\":\"http://www.youtube.com/@%E6%97\"}"
        );
        assert_eq!(about(html), ChannelAbout::default(), "a broken escape");
        assert_eq!(handle("http://www.youtube.com/channel/UC1"), None);
        assert_eq!(handle("http://www.youtube.com/@"), None);
        assert_eq!(handle("http://www.youtube.com/@a%2Fb"), None);
        assert_eq!(handle("http://www.youtube.com/@a%0A"), None);
        assert_eq!(handle("http://www.youtube.com/@a%zz"), None);
    }

    #[test]
    fn a_percent_encoded_handle_reads_as_text() {
        assert_eq!(
            handle("http://www.youtube.com/@%E3%81%B2%E3%81%8B%E3%81%8D%E3%82%93").as_deref(),
            Some("@ひかきん")
        );
        assert_eq!(
            handle("http://www.youtube.com/@%EA%B9%80%EC%A7%84%EC%A7%9C").as_deref(),
            Some("@김진짜")
        );
    }

    #[test]
    fn a_url_without_a_size_stays() {
        assert_eq!(resized("https://a/b=c"), "https://a/b=c");
        assert_eq!(resized("https://a/b=sx-y"), "https://a/b=sx-y");
    }

    #[tokio::test]
    #[ignore = "calls youtube.com; run with `just test-online`"]
    async fn fetches_a_real_channel_page() {
        crate::install_tls_provider();
        let client = super::super::fetch::feed_client().unwrap();
        let page = fetch(
            &client,
            YOUTUBE_URL,
            &ChannelId::new("UCJquYOG5EL82sKTfH9aMA9Q"),
        )
        .await
        .unwrap();
        assert!(page.avatar_url.contains("=s88-"), "{page:?}");
        assert!(
            page.about
                .handle
                .is_some_and(|handle| handle.starts_with('@'))
        );
    }
}
