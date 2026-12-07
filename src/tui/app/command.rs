//! The `:` command line: the table of the commands, Tab completion and the run of a typed line.
//! A command is for a rare or destructive action without a key.

use crossterm::event::{KeyCode, KeyEvent};
use tuilibr::text_field::{TextField, line_edit_for_key};

use crate::{
    model::{Channel, ChannelId, VideoId},
    tui::{
        app::{App, Command, Overlay, Question},
        frame::{self, CommandSpec},
    },
};

/// What a typed line can run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LineCommand {
    Delete,
    Help,
}

/// Every command, in the order of Tab and of the help screen.
pub(crate) const COMMANDS: [CommandSpec<'static, LineCommand>; 2] = [
    CommandSpec {
        name: "delete",
        about: "delete channel, ! skips y",
        asks: true,
        takes_args: false,
        command: LineCommand::Delete,
    },
    CommandSpec {
        name: "help",
        about: "show this help",
        asks: false,
        takes_args: false,
        command: LineCommand::Help,
    },
];

/// The typed line and the names that the last Tab found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct CommandLine {
    pub(crate) field: TextField,
    pub(crate) candidates: Vec<&'static str>,
}

impl App {
    pub(super) fn start_command(&mut self) {
        self.overlay = Some(Overlay::Command(CommandLine::default()));
    }

    /// A key while the user types a command. Tab completes, Enter runs, and Esc closes. The other
    /// keys edit the text.
    pub(crate) fn command_key(&mut self, key: KeyEvent) -> Option<Command> {
        let Some(Overlay::Command(line)) = &mut self.overlay else {
            return None;
        };
        match key.code {
            KeyCode::Esc => self.overlay = None,
            KeyCode::Enter => return self.run_line(),
            KeyCode::Tab => {
                let (text, candidates) = frame::complete_command(&COMMANDS, line.field.text());
                line.field.set_text(text);
                line.candidates = candidates;
            }
            _ => {
                if let Some(edit) = line_edit_for_key(&key)
                    && line.field.edit_text(edit)
                {
                    line.candidates.clear();
                }
            }
        }
        None
    }

    /// The line closes. The command runs, or the message row says why it does not.
    fn run_line(&mut self) -> Option<Command> {
        let Some(Overlay::Command(line)) = self.overlay.take() else {
            return None;
        };
        match frame::parse_command(&COMMANDS, line.field.text()) {
            Ok(Some(parsed)) => match parsed.command {
                LineCommand::Delete => self.ask_delete(parsed.bang),
                LineCommand::Help => {
                    self.overlay = Some(Overlay::Commands);
                    None
                }
            },
            Ok(None) => None,
            Err(error) => {
                self.status.error = Some(error.to_string());
                None
            }
        }
    }

    /// `:delete` asks first, because the channel leaves `channels.toml`. `:delete!` asks nothing.
    fn ask_delete(&mut self, bang: bool) -> Option<Command> {
        let Some(channel) = self.selected_channel().cloned() else {
            "select a channel to delete".clone_into(&mut self.status.text);
            return None;
        };
        if bang {
            return Some(Command::DeleteChannel(channel));
        }
        let name = self
            .feed(&channel)
            .map_or(channel.as_str(), |feed| feed.channel.name.as_str());
        self.status.question = Some(format!("delete {name} from channels.toml?"));
        self.overlay = Some(Overlay::Confirm(Question::Delete(channel)));
        None
    }

    /// The channel leaves the store, the list and the download queue. Running downloads and the
    /// downloaded files stay. `channels` is the list without the channel.
    pub(crate) fn remove_channel(&mut self, channels: &[Channel], channel: &ChannelId) {
        let videos: Vec<VideoId> = self.feed(channel).map_or_else(Vec::new, |feed| {
            feed.videos.iter().map(|video| video.id.clone()).collect()
        });
        self.downloads.forget(&videos);
        let selected = self.selected_channel() == Some(channel);
        self.keep_selection(|app| app.store.sync_channels(channels));
        // The selected video went with its channel, so the new entry starts at its top.
        if selected {
            self.video_cursor = 0;
            self.video_scroll = 0;
        }
    }
}
