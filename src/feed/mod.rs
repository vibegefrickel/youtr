//! The channel feeds: fetch the Atom XML of a channel, turn it into a [`ChannelFeed`], and run
//! a refresh round over all channels.
//!
//! The skeleton has the signatures only. Milestone 1 of `docs/PLAN.md` fills them in.

pub(crate) mod import;

use anyhow::bail;
// The skeleton does not use these crates yet. The feed worker removes these two lines.
use feed_rs as _;
use reqwest as _;
use tokio::sync::mpsc;

use crate::{
    config::Config,
    model::{Channel, ChannelFeed},
    msg::Msg,
    paths::Paths,
};

/// Parses the Atom XML of one channel feed. A `/shorts/` link marks a short.
pub(crate) fn parse(_xml: &[u8]) -> anyhow::Result<ChannelFeed> {
    bail!("feed parsing is not implemented yet (docs/PLAN.md, milestone 1)")
}

/// One refresh round: fetches every channel, `config.parallel_fetches` at a time. Each result
/// goes out as `Msg::FeedFetched` or `Msg::FeedFailed`, then `Msg::RefreshDone` ends the round.
/// The caller merges the feeds into the store.
#[expect(
    clippy::unused_async,
    reason = "stub until the feed worker implements it"
)]
pub(crate) async fn refresh_all(
    _config: &Config,
    _channels: Vec<Channel>,
    tx: mpsc::UnboundedSender<Msg>,
) {
    if tx.send(Msg::RefreshDone).is_err() {
        tracing::debug!("the TUI quit during the refresh round");
    }
}

/// `youtr refresh`: fetches every channel in `channels.toml`, merges the feeds into the store
/// and saves it.
#[expect(
    clippy::unused_async,
    reason = "stub until the feed worker implements it"
)]
pub(crate) async fn refresh_once(_config: &Config, _paths: &Paths) -> anyhow::Result<()> {
    bail!("feed fetching is not implemented yet (docs/PLAN.md, milestone 1)")
}
