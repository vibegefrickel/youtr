//! The channel page: the avatar (`og:image`), the handle and the description, because the yt-dlp
//! list names none of them. The page is 1.3 to 2.4 MB, so the store keeps what it found.

use std::{sync::Arc, time::Duration};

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
/// A channel page loads in 0.5 to 0.9 s. A slow answer must not hold the pass forever.
const PAGE_TIMEOUT: Duration = Duration::from_secs(20);
/// The pixel size of the avatar. The header draws it up to 4 rows high, about 160 pixels on a
/// Retina screen, so a smaller avatar gets soft when the terminal scales it up.
const AVATAR_SIZE: u32 = 176;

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
    let client = match page_client() {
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

/// The HTTP client of the channel pages.
pub(super) fn page_client() -> anyhow::Result<reqwest::Client> {
    crate::http::http_client(PAGE_TIMEOUT)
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
mod tests;
