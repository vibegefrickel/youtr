//! The commands of the app state: refresh rounds, the player, the grid size and the macOS
//! helpers.

use crate::{
    feed,
    model::ChannelId,
    player,
    store::View,
    tui::{
        app::Command,
        session::{Session, desktop},
    },
};

impl Session {
    /// When the user quits, the result is `true`.
    pub(super) fn run(&mut self, command: Option<Command>) -> bool {
        match command {
            Some(Command::Quit) => {
                // The round saves at its end. A quit before that keeps the feeds that arrived.
                if self.app.refreshing {
                    self.save();
                }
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
            Some(Command::Open(video)) => self.open(video),
            Some(Command::Marked { video, watched }) => self.marked(&video, watched),
            Some(Command::MarkedAll(videos)) => self.marked_all(&videos),
            Some(Command::Browse(url)) => {
                self.report(
                    desktop::open_in_browser(&self.helpers.open, &url),
                    "opened",
                    &url,
                );
            }
            Some(Command::Copy(url)) => {
                self.report(
                    desktop::copy_to_clipboard(&self.helpers.copy, &url),
                    "copied",
                    &url,
                );
            }
            None => {}
        }
        false
    }

    /// A manual refresh also loads every channel page again. The start loads only the missing ones.
    fn refresh(&mut self) {
        if self.start_round() {
            let channels = self
                .channels
                .iter()
                .map(|channel| channel.id.clone())
                .collect();
            self.fetch_channel_pages(channels);
        }
    }

    /// One refresh round at a time. When a new round started, the result is `true`.
    pub(super) fn start_round(&mut self) -> bool {
        if self.channels.is_empty() || self.app.refreshing {
            return false;
        }
        self.app.refreshing = true;
        "refreshing…".clone_into(&mut self.app.status.text);
        let config = self.config.clone();
        let channels = self.channels.clone();
        let tx = self.tx.clone();
        let site = self.site.clone();
        let known = self.app.store.dates();
        tokio::spawn(async move { feed::refresh_all(&site, &config, channels, known, tx).await });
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
            grid_columns: (columns != self.app.default_columns)
                .then(|| u16::try_from(columns).unwrap_or(u16::MAX)),
        };
        if let Err(error) = view.save(&self.paths) {
            tracing::warn!(error = format!("{error:#}"), "save the grid size");
            self.app.status.error = Some(format!("save the grid size: {error:#}"));
        }
    }

    fn report(&mut self, result: anyhow::Result<()>, done: &str, url: &str) {
        match result {
            Ok(()) => self.app.status.text = format!("{done} {url}"),
            Err(error) => {
                tracing::warn!(error = format!("{error:#}"), url, "hand the URL to macOS");
                self.app.status.error = Some(format!("{error:#}"));
            }
        }
    }
}
