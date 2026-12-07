//! The data that every module shares: channels, videos and the video list of a channel. The types
//! hold facts only. Fetching, storing and drawing live in their own modules.

use std::{collections::HashSet, fmt};

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

/// The site that the channel lists and the channel pages come from.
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

    /// `UC` and 22 characters of `[A-Za-z0-9_-]`. A handle or a URL in its place fails every
    /// list run with an error that does not name the id.
    pub(crate) fn is_valid(&self) -> bool {
        self.0.len() == 24
            && self.0.starts_with("UC")
            && self
                .0
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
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

    /// The 320x180 thumbnail without letterbox bars. `hqdefault.jpg` is 480x360 with black bars,
    /// so youtr builds this URL itself.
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
    /// The avatar picture that a channel page named, or `None`. The yt-dlp list does not name it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) avatar_url: Option<String>,
}

/// One video of a channel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Video {
    pub(crate) id: VideoId,
    pub(crate) channel: ChannelId,
    pub(crate) title: String,
    pub(crate) published: Timestamp,
    /// The yt-dlp list holds no shorts. A store from the time of the Atom feeds can still hold
    /// shorts, and youtr hides them.
    pub(crate) is_short: bool,
    /// The length in seconds. The yt-dlp list names it. A video from the time of the Atom feeds
    /// has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) duration: Option<u32>,
}

/// The videos of one channel as youtr keeps them, the newest first. The type keeps the name
/// from the time of the Atom feeds, and so does the store file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ChannelFeed {
    pub(crate) channel: Channel,
    pub(crate) videos: Vec<Video>,
    /// The time of the last successful fetch. `None` for a channel that never loaded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) fetched_at: Option<Timestamp>,
    /// The facts of the channel page. The value is `None` until a channel page loads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) about: Option<ChannelAbout>,
    /// The avatar that the channel page named. `channel.avatar_url` is the avatar of
    /// `channels.toml` if it names one, else this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) page_avatar_url: Option<String>,
    /// The entries of the last list, with the premieres and the new videos without a date that
    /// `videos` leaves out. Only the gap check of a merge reads it, so the store does not keep it.
    #[serde(skip)]
    pub(crate) listed: usize,
}

/// The facts of the channel page that the yt-dlp list does not name, for the header of the grid.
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
    pub(crate) const fn new(channel: Channel) -> Self {
        Self {
            channel,
            videos: Vec::new(),
            fetched_at: None,
            about: None,
            page_avatar_url: None,
            listed: 0,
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
    use jiff::SignedDuration;

    fn video(id: &str, days_ago: i64, is_short: bool) -> Video {
        Video {
            id: VideoId::new(id),
            channel: ChannelId::new("UC1"),
            title: id.into(),
            published: Timestamp::now() - SignedDuration::from_hours(24 * days_ago),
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
        assert_eq!(
            ChannelId::new("UC1").url(),
            "https://www.youtube.com/channel/UC1"
        );
    }
}
