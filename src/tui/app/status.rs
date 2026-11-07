//! The text of the message row and the mode of the status bar.

/// A question wins over everything. The download progress and the error share the line, and
/// the text shows only when neither is there.
#[derive(Debug, Default)]
pub(crate) struct Status {
    /// A question that waits for `y`, or the filter while the user types it.
    pub(crate) question: Option<String>,
    pub(crate) text: String,
    pub(crate) error: Option<String>,
    pub(crate) progress: Option<String>,
}

impl Status {
    /// The line for the screen. `queued` is the length of the download queue.
    pub(crate) fn left(&self, queued: usize) -> String {
        if let Some(question) = &self.question {
            return question.clone();
        }
        let progress = self.progress.as_ref().map(|progress| match queued {
            0 => progress.clone(),
            _ => format!("{progress} · {queued} queued"),
        });
        match (progress, &self.error) {
            (Some(progress), Some(error)) => format!("{progress} · {error}"),
            (Some(progress), None) => progress,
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
    /// A `W` question waits for `y`.
    Confirm,
    /// The help screen is open.
    Help,
    /// The downloads window is open.
    Downloads,
}

impl Mode {
    /// The name in the long block.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Normal => "NORMAL",
            Self::Filter => "FILTER",
            Self::Confirm => "CONFIRM",
            Self::Help => "HELP",
            Self::Downloads => "DOWNLOADS",
        }
    }

    /// The letter in the short block. A question gets `?`, as in schnattr.
    pub(crate) fn letter(self) -> char {
        match self {
            Self::Confirm => '?',
            other => other.name().chars().next().unwrap_or('?'),
        }
    }
}

impl super::App {
    /// The mode in the order in which the input takes the keys: the filter input first, then the
    /// help screen, the downloads window and the question.
    pub(crate) fn mode(&self) -> Mode {
        if self.filtering {
            Mode::Filter
        } else if self.help {
            Mode::Help
        } else if self.downloads_window.is_some() {
            Mode::Downloads
        } else if self.pending_marks.is_some() {
            Mode::Confirm
        } else {
            Mode::Normal
        }
    }
}
