//! The left part of the status line.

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
