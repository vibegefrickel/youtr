//! A refresh round over all channels, for the TUI and for `youtr refresh`.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use anyhow::bail;
use jiff::Timestamp;
use tokio::{
    sync::{Semaphore, mpsc},
    task::JoinSet,
};

use crate::{
    config::{Channels, Config},
    feed::listing,
    model::{Channel, VideoId},
    msg::Msg,
    paths::Paths,
    store::Store,
};

/// Each list starts one or two yt-dlp processes, so a typo such as 100 must not start 200.
const MAX_PARALLEL_FETCHES: usize = 16;

/// Lists `config.parallel_fetches` channels at a time with yt-dlp. Each result goes out as
/// `Msg::FeedFetched` or `Msg::FeedFailed`, and `Msg::RefreshDone` ends the round. `base` is the
/// site. Outside of the tests, it is `YOUTUBE_URL`. `known` holds the publish dates of the
/// store, so a video that the store knows costs no date call.
pub(crate) async fn refresh_all(
    base: &str,
    config: &Config,
    channels: Vec<Channel>,
    known: HashMap<VideoId, Timestamp>,
    tx: mpsc::UnboundedSender<Msg>,
) {
    let permits = Arc::new(Semaphore::new(
        config.parallel_fetches.clamp(1, MAX_PARALLEL_FETCHES),
    ));
    let (config, known) = (Arc::new(config.clone()), Arc::new(known));
    let mut tasks = JoinSet::new();
    for channel in channels {
        let (permits, tx) = (Arc::clone(&permits), tx.clone());
        let (config, known) = (Arc::clone(&config), Arc::clone(&known));
        let base = base.to_owned();
        tasks.spawn(async move {
            let _permit = permits.acquire().await;
            fetch_and_send(&config, &base, channel, &known, &tx).await
        });
    }
    while let Some(result) = tasks.join_next().await {
        match result {
            Ok(true) => {}
            // The TUI quit. Dropping the set aborts the lists that still run.
            Ok(false) => return,
            Err(error) => tracing::warn!(%error, "a list task failed"),
        }
    }
    if tx.send(Msg::RefreshDone).is_err() {
        tracing::debug!("the TUI quit during the refresh round");
    }
}

/// If the TUI quit, the result is `false`.
async fn fetch_and_send(
    config: &Config,
    base: &str,
    channel: Channel,
    known: &HashMap<VideoId, Timestamp>,
    tx: &mpsc::UnboundedSender<Msg>,
) -> bool {
    let (feed, error) = match listing::fetch(config, base, &channel, known).await {
        Ok(fetched) => (Some(fetched.feed), fetched.date_error),
        Err(error) => {
            tracing::warn!(channel = %channel.id, error = format!("{error:#}"), "a list failed");
            (None, Some(format!("{error:#}")))
        }
    };
    let fetched = feed.is_none_or(|feed| tx.send(Msg::FeedFetched(feed)).is_ok());
    // A failed date run still merges the listed videos, and the error tells why new ones miss.
    let failed = error.is_none_or(|error| {
        tx.send(Msg::FeedFailed {
            channel: channel.id,
            error,
        })
        .is_ok()
    });
    fetched && failed
}

/// `youtr refresh`: one round without the TUI. The function merges the lists into the store,
/// saves only the feeds file and fails when every channel fails.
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
    // A failed date run follows the list of its channel, so it counts apart from a failed list.
    let mut listed = HashSet::new();
    let (mut failed, mut undated) = (0_usize, 0_usize);
    let mut cut = Vec::new();
    while let Ok(msg) = rx.try_recv() {
        match msg {
            Msg::FeedFetched(feed) => {
                listed.insert(feed.channel.id.clone());
                if store.misses_videos(&feed) {
                    println!("{}: {}", feed.channel.id, super::MISSED_VIDEOS);
                }
                cut.extend(store.merge(feed));
            }
            Msg::FeedFailed { channel, error } => {
                if listed.contains(&channel) {
                    undated += 1;
                } else {
                    failed += 1;
                }
                println!("{channel}: {error}");
            }
            _ => {}
        }
    }
    // Only the feeds and a fresh prune of the marks: the TUI can save marks while the round runs.
    store.save_feeds(paths)?;
    Store::forget_watched(paths, &cut)?;
    let videos: usize = store.feeds.iter().map(|feed| feed.videos.len()).sum();
    let listed = listed.len();
    println!(
        "{listed} channels listed, {failed} failed, {undated} without the new dates, {videos} videos"
    );
    anyhow::ensure!(listed > 0, "every channel failed: update yt-dlp");
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeSet, path::Path};

    use super::*;
    use crate::{
        model::{ChannelFeed, ChannelId, Video},
        player::fake_program,
    };

    /// A fake yt-dlp in `dir`: the channel `UCbad` fails, every other channel lists one old
    /// video, so no date run follows.
    fn fake_yt_dlp(dir: &Path, parallel: usize) -> Config {
        let body = "case \"$*\" in\n  *UCbad*) echo 'ERROR: no videos tab' >&2; exit 1 ;;\n  \
                    *) printf 'aaaaaaaaaaa\\t60\\tNA\\tNA\\t1600000000\\tOld video\\n' ;;\nesac\n";
        Config {
            yt_dlp: fake_program(dir, "yt-dlp", body),
            parallel_fetches: parallel,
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

    async fn round(config: &Config, ids: &[&str]) -> Vec<Msg> {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let channels = ids.iter().map(|id| channel(id)).collect();
        refresh_all("https://site", config, channels, HashMap::new(), tx).await;
        let mut messages = Vec::new();
        while let Ok(message) = rx.try_recv() {
            messages.push(message);
        }
        messages
    }

    #[tokio::test]
    async fn a_round_sends_each_channel_and_then_done() {
        let dir = tempfile::tempdir().unwrap();
        let messages = round(&fake_yt_dlp(dir.path(), 2), &["UCa", "UCb", "UCc"]).await;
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
    async fn a_failed_channel_does_not_stop_the_round() {
        let dir = tempfile::tempdir().unwrap();
        let messages = round(&fake_yt_dlp(dir.path(), 8), &["UCbad", "UCgood"]).await;
        let failed: Vec<&str> = messages
            .iter()
            .filter_map(|message| match message {
                Msg::FeedFailed { channel, error } => {
                    assert!(error.contains("no videos tab"), "{error}");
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
    async fn a_missing_yt_dlp_fails_each_channel_with_a_hint() {
        let dir = tempfile::tempdir().unwrap();
        let config = Config {
            yt_dlp: dir.path().join("missing").display().to_string(),
            ..Config::default()
        };
        let messages = round(&config, &["UCa"]).await;
        assert!(
            matches!(&messages[0], Msg::FeedFailed { error, .. } if error.contains("brew install yt-dlp")),
            "{messages:?}"
        );
    }

    #[tokio::test]
    async fn a_round_without_channels_only_ends() {
        let dir = tempfile::tempdir().unwrap();
        let messages = round(&fake_yt_dlp(dir.path(), 8), &[]).await;
        assert!(matches!(messages.as_slice(), [Msg::RefreshDone]));
    }

    #[tokio::test]
    async fn a_round_ends_quietly_when_the_receiver_is_gone() {
        let dir = tempfile::tempdir().unwrap();
        let config = fake_yt_dlp(dir.path(), 8);
        let (tx, rx) = mpsc::unbounded_channel();
        drop(rx);
        let run = refresh_all(
            "https://site",
            &config,
            vec![channel("UCa"), channel("UCb")],
            HashMap::new(),
            tx,
        );
        tokio::time::timeout(std::time::Duration::from_secs(20), run)
            .await
            .unwrap();
    }

    /// Valid ids for the runs that read `channels.toml`. `BAD` fails in the fake yt-dlp.
    const GOOD: &str = "UCgoodgoodgoodgoodgoodgo";
    const BAD: &str = "UCbadbadbadbadbadbadbadb";

    #[tokio::test]
    async fn the_once_run_merges_the_lists_and_saves_them() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::below(dir.path(), dir.path().to_path_buf());
        Channels::append(&paths, vec![channel(GOOD), channel(BAD)]).unwrap();
        refresh_once("https://site", &fake_yt_dlp(dir.path(), 8), &paths)
            .await
            .unwrap();
        let store = Store::load(&paths).unwrap();
        assert_eq!(store.feeds.len(), 2);
        let videos = |id: &str| {
            store
                .feeds
                .iter()
                .find(|feed| feed.channel.id.as_str() == id)
                .map_or(0, |feed| feed.videos.len())
        };
        assert_eq!(videos(GOOD), 1);
        assert_eq!(videos(BAD), 0);
    }

    /// The listed video of the fake yt-dlp is newer than every stored one, so the cap cuts the
    /// oldest stored video, and its mark leaves watched.json.
    #[tokio::test]
    async fn the_once_run_drops_the_marks_of_the_cut_videos() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::below(dir.path(), dir.path().to_path_buf());
        Channels::append(&paths, vec![channel(GOOD)]).unwrap();
        // The cap of the store, `store::merge::MAX_VIDEOS`.
        let cap: i64 = 100;
        let mut feed = ChannelFeed::new(channel(GOOD));
        let base = Timestamp::from_second(1_500_000_000).unwrap();
        for day in 0..cap {
            feed.videos.push(Video {
                id: VideoId::new(format!("old{day}")),
                channel: ChannelId::new(GOOD),
                title: String::new(),
                published: base - jiff::SignedDuration::from_hours(24 * day),
                is_short: false,
                duration: None,
            });
        }
        let last = VideoId::new(format!("old{}", cap - 1));
        let mut store = Store::default();
        store.feeds.push(feed);
        store.watched = BTreeSet::from([VideoId::new("old0"), last]);
        store.save(&paths).unwrap();
        refresh_once("https://site", &fake_yt_dlp(dir.path(), 8), &paths)
            .await
            .unwrap();
        let watched = Store::load(&paths).unwrap().watched;
        assert_eq!(watched, BTreeSet::from([VideoId::new("old0")]));
    }

    #[tokio::test]
    async fn the_once_run_needs_channels() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::below(dir.path(), dir.path().to_path_buf());
        let error = refresh_once("https://site", &Config::default(), &paths)
            .await
            .unwrap_err();
        assert!(error.to_string().contains("no channels"));
    }

    #[tokio::test]
    async fn the_once_run_fails_when_every_channel_fails() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::below(dir.path(), dir.path().to_path_buf());
        Channels::append(&paths, vec![channel(BAD)]).unwrap();
        let error = refresh_once("https://site", &fake_yt_dlp(dir.path(), 8), &paths)
            .await
            .unwrap_err();
        assert!(
            error.to_string().contains("every channel failed"),
            "{error}"
        );
    }
}
