//! The Atom XML of a feed as a [`ChannelFeed`].

use anyhow::{Context, bail};
use chrono::Utc;

use crate::model::{Channel, ChannelFeed, ChannelId, Video, VideoId};

const CHANNEL_PREFIX: &str = "yt:channel:";
const LONG_FORM_PREFIX: &str = "yt:playlist:UULF";
const VIDEO_PREFIX: &str = "yt:video:";

/// Parses a channel feed or a full-length playlist feed.
pub(super) fn parse(xml: &[u8]) -> anyhow::Result<ChannelFeed> {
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
    // The playlist feed has the title `Videos`. Both feeds name the channel as the author.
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
        about: None,
    })
}

/// feed-rs rejects an empty `<media:description></media:description>`, which YouTube writes for
/// a video without a description.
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

/// `None` for an entry that is no video or has no date.
fn parse_entry(channel: &ChannelId, entry: &feed_rs::model::Entry) -> Option<Video> {
    let Some(id) = entry.id.strip_prefix(VIDEO_PREFIX) else {
        tracing::debug!(entry = %entry.id, "skip an entry that is not a video");
        return None;
    };
    let Some(published) = entry.published.or(entry.updated) else {
        tracing::debug!(entry = %entry.id, "skip an entry without a date");
        return None;
    };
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
        duration: None,
    })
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
}
