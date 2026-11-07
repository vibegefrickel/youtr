//! The data that every module shares: channels, videos and the feed of a channel. The types
//! hold facts only. Fetching, storing and drawing live in their own modules.

use std::{collections::HashSet, fmt};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// The site that the feeds and the channel pages come from.
pub(crate) const YOUTUBE_URL: &str = "https://www.youtube.com";

/// The `UC...` id of a channel, as in `https://www.youtube.com/channel/UC...`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub(crate) struct ChannelId(String);

impl ChannelId {
    pub(crate) fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }

    /// The public Atom feed of the full-length uploads: the `UULF` playlist of the channel. It
    /// holds no shorts and no live streams. The feed needs no API key and no login.
    pub(crate) fn feed_url(&self, base: &str) -> String {
        let rest = self.0.strip_prefix("UC").unwrap_or(&self.0);
        format!("{base}/feeds/videos.xml?playlist_id=UULF{rest}")
    }

    /// The thumbnail cache key of an avatar. A short hash of the URL is part of it, so a new
    /// avatar gets a new cache file. The key stays in `[A-Za-z0-9_-]`.
    pub(crate) fn avatar_key(&self, url: &str) -> String {
        // FNV-1a gives the same hash in every run. The hasher of the standard library does not.
        let hash = url.bytes().fold(0x811c_9dc5_u32, |hash, byte| {
            (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
        });
        format!("{}-{hash:08x}", self.0)
    }

    /// The channel page, for `o` and `y` in the channel pane.
    pub(crate) fn url(&self) -> String {
        self.page_url(YOUTUBE_URL)
    }

    /// The channel page below `base`, which a test points at a local server.
    pub(crate) fn page_url(&self, base: &str) -> String {
        format!("{base}/channel/{}", self.0)
    }

    /// The feed of all uploads, for a channel without a `UULF` playlist. It holds shorts and
    /// live streams too.
    pub(crate) fn channel_feed_url(&self, base: &str) -> String {
        format!("{base}/feeds/videos.xml?channel_id={}", self.0)
    }
}

impl fmt::Display for ChannelId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The 11-character id of a video, as in `https://www.youtube-nocookie.com/embed/<id>`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub(crate) struct VideoId(String);

impl VideoId {
    pub(crate) fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }

    /// The URL that yt-dlp gets, `o` opens and `y` copies. The nocookie domain of YouTube sets
    /// no tracking cookies in the browser, and yt-dlp reads it like a normal video URL.
    pub(crate) fn url(&self) -> String {
        format!("https://www.youtube-nocookie.com/embed/{}", self.0)
    }

    /// The 320x180 thumbnail without letterbox bars. The feed names `hqdefault.jpg`
    /// (480x360 with bars), so youtr builds this URL itself.
    pub(crate) fn thumbnail_url(&self) -> String {
        format!("https://i.ytimg.com/vi/{}/mqdefault.jpg", self.0)
    }
}

impl fmt::Display for VideoId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// One followed channel, as in `channels.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Channel {
    pub(crate) id: ChannelId,
    pub(crate) name: String,
    /// The avatar picture that a fetch found, or `None`. The feed does not carry it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) avatar_url: Option<String>,
}

/// One entry of a channel feed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Video {
    pub(crate) id: VideoId,
    pub(crate) channel: ChannelId,
    pub(crate) title: String,
    pub(crate) published: DateTime<Utc>,
    /// The feed links a short as `https://www.youtube.com/shorts/<id>`. youtr hides it.
    pub(crate) is_short: bool,
    /// The length in seconds. The yt-dlp list names it. The feeds do not, so a video from the
    /// feeds has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) duration: Option<u32>,
}

/// The feed of one channel as youtr keeps it: the newest entries first, shorts included, so
/// a filter change needs no new fetch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ChannelFeed {
    pub(crate) channel: Channel,
    pub(crate) videos: Vec<Video>,
    /// The time of the last successful fetch. `None` for a channel that never loaded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) fetched_at: Option<DateTime<Utc>>,
    /// The facts of the channel page. The value is `None` until a channel page loads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) about: Option<ChannelAbout>,
}

/// The facts of the channel page that the feed does not carry, for the header of the grid.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ChannelAbout {
    /// The handle with its `@`, as in `@veritasium`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) handle: Option<String>,
    /// The description of the channel, as plain text with line breaks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) description: Option<String>,
}

/// What one load of a channel page found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ChannelPage {
    pub(crate) avatar_url: String,
    pub(crate) about: ChannelAbout,
}

impl ChannelFeed {
    pub(crate) fn new(channel: Channel) -> Self {
        Self {
            channel,
            videos: Vec::new(),
            fetched_at: None,
            about: None,
        }
    }

    /// The full-length videos, newest first. This is what the grid shows.
    pub(crate) fn full_length(&self) -> impl Iterator<Item = &Video> {
        self.videos.iter().filter(|video| !video.is_short)
    }

    /// The newest full-length video outside `hidden`. The channel list sorts by its date.
    pub(crate) fn latest_shown(&self, hidden: &HashSet<VideoId>) -> Option<&Video> {
        self.full_length()
            .filter(|video| !hidden.contains(&video.id))
            .max_by_key(|video| video.published)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn video(id: &str, days_ago: i64, is_short: bool) -> Video {
        Video {
            id: VideoId::new(id),
            channel: ChannelId::new("UC1"),
            title: id.into(),
            published: Utc::now() - chrono::Duration::days(days_ago),
            is_short,
            duration: None,
        }
    }

    #[test]
    fn latest_shown_skips_shorts_and_hidden_videos() {
        let mut feed = ChannelFeed::new(Channel {
            id: ChannelId::new("UC1"),
            name: "one".into(),
            avatar_url: None,
        });
        feed.videos = vec![
            video("short", 0, true),
            video("old", 5, false),
            video("new", 2, false),
        ];
        let none = HashSet::new();
        assert_eq!(
            feed.latest_shown(&none).map(|video| video.id.as_str()),
            Some("new")
        );
        let hidden = HashSet::from([VideoId::new("new")]);
        assert_eq!(
            feed.latest_shown(&hidden).map(|video| video.id.as_str()),
            Some("old")
        );
        assert_eq!(feed.full_length().count(), 2);
    }

    #[test]
    fn the_avatar_key_follows_the_url() {
        let channel = ChannelId::new("UC1");
        let key = channel.avatar_key("https://a/1");
        assert!(key.starts_with("UC1-") && key.len() == 12, "{key}");
        assert_eq!(key, channel.avatar_key("https://a/1"));
        assert_ne!(key, channel.avatar_key("https://a/2"));
    }

    #[test]
    fn urls() {
        assert_eq!(
            VideoId::new("abc").url(),
            "https://www.youtube-nocookie.com/embed/abc"
        );
        assert_eq!(
            VideoId::new("abc").thumbnail_url(),
            "https://i.ytimg.com/vi/abc/mqdefault.jpg"
        );
        assert!(
            ChannelId::new("UCab")
                .feed_url(YOUTUBE_URL)
                .ends_with("playlist_id=UULFab")
        );
        assert!(
            ChannelId::new("UC1")
                .channel_feed_url(YOUTUBE_URL)
                .ends_with("channel_id=UC1")
        );
    }
}
