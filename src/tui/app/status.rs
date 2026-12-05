//! The text of the message row and the mode of the status bar.

use crate::{
    model::{ChannelId, VideoId},
    tui::app::{CommandLine, WindowCursor},
};

/// The download progress shares the line with the error.
/// When there is no error, the progress shares the line with the text.
#[derive(Debug, Default)]
pub(crate) struct Status {
    /// The question of `W` or `:delete` that waits for `y`.
    pub(crate) question: Option<String>,
    pub(crate) text: String,
    pub(crate) error: Option<String>,
    pub(crate) progress: Option<String>,
}

impl Status {
    /// The line for the screen. `queued` is the length of the download queue.
    pub(crate) fn left(&self, queued: usize) -> String {
        let progress = self.progress.as_ref().map(|progress| match queued {
            0 => progress.clone(),
            _ => format!("{progress} · {queued} queued"),
        });
        // The automatic queue downloads most of the time, so a notice shows beside the progress.
        match (progress, &self.error) {
            (Some(progress), Some(error)) => format!("{progress} · {error}"),
            (Some(progress), None) if self.text.is_empty() => progress,
            (Some(progress), None) => format!("{} · {progress}", self.text),
            (None, Some(error)) => error.clone(),
            (None, None) => self.text.clone(),
        }
    }
}

/// What the keys do now. The status bar shows the mode in its block, as vim does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    Normal,
    /// The user types the `/` filter.
    Filter,
    /// The user types a `:` command.
    Command,
    /// A question of `W` or `:delete` waits for `y`.
    Confirm,
    /// The help screen is open.
    Help,
    /// The downloads window is open.
    Downloads,
}

impl Mode {
    /// The name in the long block.
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Normal => "NORMAL",
            Self::Filter => "FILTER",
            Self::Command => "COMMAND",
            Self::Confirm => "CONFIRM",
            Self::Help => "HELP",
            Self::Downloads => "DOWNLOADS",
        }
    }

    /// The letter in the short block. A question gets `?`, because the sign reads as a question
    /// in one cell.
    pub(crate) fn letter(self) -> char {
        match self {
            Self::Confirm => '?',
            other => other.name().chars().next().unwrap_or('?'),
        }
    }
}

/// What takes the keys before the panes. Only one overlay is open at a time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Overlay {
    /// The user types the `/` filter, so the letters go into it.
    Filter,
    /// The user types a `:` command, so the letters go into the line.
    Command(CommandLine),
    /// A question that waits for its `y`.
    Confirm(Question),
    /// The help screen of the keys.
    Help,
    /// The help screen of the commands (`:help`).
    Commands,
    /// The downloads window (`z d`) with its cursor.
    Downloads(WindowCursor),
}

/// What a `y` confirms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Question {
    /// `W`: these videos get the watched mark.
    MarkAll(Vec<VideoId>),
    /// `:delete`: this channel leaves `channels.toml`.
    Delete(ChannelId),
}

impl Question {
    /// The answer of `y` in the message row.
    pub(crate) const fn answers(&self) -> &'static [(char, &'static str)] {
        match self {
            Self::MarkAll(_) => &[('y', "mark")],
            Self::Delete(_) => &[('y', "delete")],
        }
    }

    /// The key of the answer in the hint of the bar.
    pub(crate) const fn hint(&self) -> &'static str {
        match self {
            Self::MarkAll(_) => "y marks all",
            Self::Delete(_) => "y deletes",
        }
    }
}

impl super::App {
    /// The mode of the status bar follows the overlay.
    pub(crate) const fn mode(&self) -> Mode {
        match &self.overlay {
            None => Mode::Normal,
            Some(Overlay::Filter) => Mode::Filter,
            Some(Overlay::Command(_)) => Mode::Command,
            Some(Overlay::Confirm(_)) => Mode::Confirm,
            Some(Overlay::Help | Overlay::Commands) => Mode::Help,
            Some(Overlay::Downloads(_)) => Mode::Downloads,
        }
    }

    /// `true` while the user types the filter, so the session sends the letters there.
    pub(crate) fn filtering(&self) -> bool {
        self.overlay == Some(Overlay::Filter)
    }

    /// `true` while the user types a command, so the session sends the letters there.
    pub(crate) const fn commanding(&self) -> bool {
        matches!(self.overlay, Some(Overlay::Command(_)))
    }

    /// `true` while the help, the downloads window or a question waits. Then a click counts as
    /// a key, and the wheel does nothing.
    pub(crate) const fn waits_for_a_key(&self) -> bool {
        matches!(
            self.overlay,
            Some(Overlay::Help | Overlay::Commands | Overlay::Confirm(_) | Overlay::Downloads(_))
        )
    }
}
