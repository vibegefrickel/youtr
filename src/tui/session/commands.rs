//! The commands of the app state: refresh rounds, the player, the grid size and the macOS
//! helpers.

use std::io;

use tuilibr::{cells::to_u16, programs};

use crate::{
    config::Channels,
    feed,
    model::ChannelId,
    player,
    store::View,
    tui::{app::Command, session::Session},
};

impl Session {
    /// When the user quits, the result is `true`.
    pub(super) fn run(&mut self, command: Option<Command>) -> bool {
        match command {
            Some(Command::Quit) => {
                // A quit keeps the feeds of a running round and the marks after a failed save.
                self.save();
                return true;
            }
            Some(Command::GridColumns(columns)) => self.remember_columns(columns),
            Some(Command::Stream(video)) => {
                match player::stream(&self.config, &video, self.tx.clone()) {
                    Ok(()) => {
                        self.app.status.text =
                            format!("streaming \"{}\"", self.app.title_or_id(&video));
                    }
                    Err(error) => self.app.status.error = Some(format!("{error:#}")),
                }
            }
            Some(Command::Refresh) => self.refresh(),
            Some(Command::CancelDownload(video)) => self.cancel_download(&video),
            Some(Command::DeleteChannel(channel)) => self.delete_channel(&channel),
            Some(Command::Open(video)) => self.open(video),
            Some(Command::Marked { video, watched }) => self.marked(&video, watched),
            Some(Command::MarkedAll(videos)) => self.marked_all(&videos),
            Some(Command::Browse(url)) => {
                let result = programs::open(&self.helpers.open, &url);
                self.report(result, "opened", &url);
            }
            Some(Command::Copy(url)) => {
                let result = programs::copy(&self.helpers.copy, &url);
                self.report(result, "copied", &url);
            }
            None => {}
        }
        false
    }

    /// `:delete`: the channel leaves `channels.toml`, the next refresh rounds and the store.
    /// The file keeps the comments of the user. A failed write changes nothing.
    fn delete_channel(&mut self, channel: &ChannelId) {
        if let Err(error) = Channels::remove(&self.paths, channel) {
            tracing::error!(%channel, "the delete failed: {error:#}");
            self.app.status.error = Some(format!("{error:#}"));
            return;
        }
        let name = self
            .app
            .feed(channel)
            .map_or_else(|| channel.to_string(), |feed| feed.channel.name.clone());
        self.channels.retain(|known| known.id != *channel);
        self.app.remove_channel(&self.channels, channel);
        self.app.status.text = format!("deleted {name}");
        self.save_feeds();
    }

    /// A manual refresh loads only the missing channel pages, as the start does, because each
    /// page is about 2 MB.
    fn refresh(&mut self) {
        if self.start_round() {
            self.fetch_channel_pages(self.app.store.channels_without_page());
        }
    }

    /// One refresh round at a time. A round that ended without `RefreshDone` blocks no new one.
    /// When a new round started, the result is `true`.
    pub(super) fn start_round(&mut self) -> bool {
        let running = self.app.refreshing
            && self
                .round
                .as_ref()
                .is_some_and(|round| !round.is_finished());
        if self.channels.is_empty() || running {
            return false;
        }
        self.app.refreshing = true;
        "refreshing…".clone_into(&mut self.app.status.text);
        let config = self.config.clone();
        let channels = self.channels.clone();
        let tx = self.tx.clone();
        let site = self.site.clone();
        let known = self.app.store.dates();
        self.round = Some(tokio::spawn(async move {
            feed::refresh_all(&site, &config, channels, known, tx).await;
        }));
        true
    }

    /// One pass at a time: each channel page is 1.3 to 2.4 MB.
    pub(super) fn fetch_channel_pages(&mut self, channels: Vec<ChannelId>) {
        let running = self
            .avatars
            .as_ref()
            .is_some_and(|pass| !pass.is_finished());
        if channels.is_empty() || running {
            return;
        }
        let tx = self.tx.clone();
        let site = self.site.clone();
        self.avatars = Some(tokio::spawn(async move {
            feed::avatar::fetch_all(&site, channels, tx).await;
        }));
    }

    /// The size of the config needs no entry.
    fn remember_columns(&mut self, columns: usize) {
        let view = View {
            grid_columns: (columns != self.app.default_columns).then(|| to_u16(columns)),
        };
        if let Err(error) = view.save(&self.paths) {
            tracing::warn!(error = format!("{error:#}"), "save the grid size");
            self.app.status.error = Some(format!("save the grid size: {error:#}"));
        }
    }

    /// The status of a hand-over to macOS. The error of `programs` names the program.
    fn report(&mut self, result: io::Result<()>, done: &str, url: &str) {
        match result {
            Ok(()) => self.app.status.text = format!("{done} {url}"),
            Err(error) => {
                tracing::warn!(error = %error, url, "hand the URL to macOS");
                self.app.status.error = Some(error.to_string());
            }
        }
    }
}
