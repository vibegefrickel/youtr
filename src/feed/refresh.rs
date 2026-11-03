//! A refresh round over all channels, for the TUI and for `youtr refresh`.

use std::sync::Arc;

use anyhow::bail;
use tokio::{
    sync::{Semaphore, mpsc},
    task::JoinSet,
};

use crate::{
    config::{Channels, Config},
    feed::fetch::{feed_client, fetch},
    model::Channel,
    msg::Msg,
    paths::Paths,
    store::Store,
};

/// Fetches `config.parallel_fetches` channels at a time. Each result goes out as
/// `Msg::FeedFetched` or `Msg::FeedFailed`, and `Msg::RefreshDone` ends the round.
pub(crate) async fn refresh_all(
    config: &Config,
    channels: Vec<Channel>,
    tx: mpsc::UnboundedSender<Msg>,
) {
    let client = match feed_client() {
        Ok(client) => client,
        Err(error) => {
            tracing::warn!(error = format!("{error:#}"), "start the refresh round");
            send_failures(&channels, &error, &tx);
            send_done(&tx);
            return;
        }
    };
    let permits = Arc::new(Semaphore::new(config.parallel_fetches.max(1)));
    let mut tasks = JoinSet::new();
    for channel in channels {
        let (client, permits, tx) = (client.clone(), Arc::clone(&permits), tx.clone());
        tasks.spawn(async move {
            let _permit = permits.acquire().await;
            fetch_and_send(&client, channel, &tx).await
        });
    }
    while let Some(result) = tasks.join_next().await {
        match result {
            Ok(true) => {}
            // The TUI quit. Dropping the set aborts the fetches that still run.
            Ok(false) => return,
            Err(error) => tracing::warn!(%error, "a fetch task failed"),
        }
    }
    send_done(&tx);
}

fn send_done(tx: &mpsc::UnboundedSender<Msg>) {
    if tx.send(Msg::RefreshDone).is_err() {
        tracing::debug!("the TUI quit during the refresh round");
    }
}

/// Without a client no channel loads, so each one fails with the same error.
fn send_failures(channels: &[Channel], error: &anyhow::Error, tx: &mpsc::UnboundedSender<Msg>) {
    for channel in channels {
        let failed = Msg::FeedFailed {
            channel: channel.id.clone(),
            error: format!("{error:#}"),
        };
        if tx.send(failed).is_err() {
            return;
        }
    }
}

/// `false` when the TUI quit.
async fn fetch_and_send(
    client: &reqwest::Client,
    channel: Channel,
    tx: &mpsc::UnboundedSender<Msg>,
) -> bool {
    let msg = match fetch(client, &channel).await {
        Ok(feed) => Msg::FeedFetched(feed),
        Err(error) => {
            tracing::warn!(channel = %channel.id, error = format!("{error:#}"), "a feed failed");
            Msg::FeedFailed {
                channel: channel.id,
                error: format!("{error:#}"),
            }
        }
    };
    tx.send(msg).is_ok()
}

/// `youtr refresh`: one round without the TUI, merged into the store and saved.
#[expect(clippy::print_stdout, reason = "`youtr refresh` is a CLI command")]
pub(crate) async fn refresh_once(config: &Config, paths: &Paths) -> anyhow::Result<()> {
    let channels = Channels::load(paths)?.channels;
    if channels.is_empty() {
        bail!("no channels: run `youtr import <subscriptions.csv>`");
    }
    let mut store = Store::load(paths)?;
    store.sync_channels(&channels);
    let (tx, mut rx) = mpsc::unbounded_channel();
    refresh_all(config, channels, tx).await;
    let (mut fetched, mut failed) = (0_usize, 0_usize);
    while let Ok(msg) = rx.try_recv() {
        match msg {
            Msg::FeedFetched(feed) => {
                fetched += 1;
                store.merge(feed);
            }
            Msg::FeedFailed { .. } => failed += 1,
            _ => {}
        }
    }
    store.save(paths)?;
    let videos: usize = store.feeds.iter().map(|feed| feed.videos.len()).sum();
    println!("{fetched} feeds fetched, {failed} failed, {videos} videos");
    Ok(())
}
