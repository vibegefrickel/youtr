//! The outcome of one yt-dlp run: the written file, a video that is not out yet, or an error.

use std::path::PathBuf;

use anyhow::bail;

/// The error texts of yt-dlp for an announced video and for a video for the members first.
const NOT_OUT_YET_TEXTS: [&str; 4] = [
    "live event will begin",
    "Premieres in",
    "Premiere will begin",
    "members-only content",
];

/// A premiere, a live stream or a video for the members first. yt-dlp writes no file yet.
#[derive(Debug)]
struct NotOutYet;

impl std::fmt::Display for NotOutYet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the video is not out yet: a premiere, a live stream or members first")
    }
}

impl std::error::Error for NotOutYet {}

/// What one yt-dlp run left behind, so a pure function decides the outcome.
#[derive(Debug, Default)]
pub(super) struct Run {
    /// `None` when a signal ended yt-dlp.
    pub(super) exit: Option<i32>,
    pub(super) path: Option<PathBuf>,
    pub(super) live_status: Option<String>,
    /// The last lines of stderr.
    pub(super) stderr: Vec<String>,
}

impl Run {
    /// An error carries the exit status and the stderr lines.
    pub(super) fn outcome(self, program: &str) -> anyhow::Result<PathBuf> {
        let announced = self
            .stderr
            .iter()
            .any(|line| NOT_OUT_YET_TEXTS.iter().any(|text| line.contains(text)));
        // The match filter rejects a live video without a word and with exit status 0.
        let live = matches!(self.live_status.as_deref(), Some("is_upcoming" | "is_live"));
        if announced || (self.path.is_none() && live) {
            return Err(NotOutYet.into());
        }
        if self.exit != Some(0) {
            let status = self
                .exit
                .map_or_else(|| "signal".to_owned(), |code| code.to_string());
            bail!(
                "{program} exited with status {status}\n{}",
                self.stderr.join("\n")
            );
        }
        let Some(path) = self.path else {
            bail!("{program} finished but did not print the output file path");
        };
        if !path.exists() {
            bail!(
                "{program} printed a path that does not exist: {}",
                path.display()
            );
        }
        Ok(path)
    }
}

/// `true` when the video of the failed download is not out yet.
pub(crate) fn is_not_out_yet(error: &anyhow::Error) -> bool {
    error.downcast_ref::<NotOutYet>().is_some()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn run(exit: Option<i32>, path: Option<&Path>, live: Option<&str>, stderr: &[&str]) -> Run {
        Run {
            exit,
            path: path.map(Path::to_path_buf),
            live_status: live.map(str::to_owned),
            stderr: stderr.iter().map(|line| (*line).to_owned()).collect(),
        }
    }

    #[test]
    fn a_filtered_or_announced_video_is_not_out_yet() {
        let skipped = run(Some(0), None, Some("is_upcoming"), &[]).outcome("yt-dlp");
        assert!(is_not_out_yet(&skipped.unwrap_err()));
        let live = run(Some(0), None, Some("is_live"), &[]).outcome("yt-dlp");
        assert!(is_not_out_yet(&live.unwrap_err()));
        let announced = run(
            Some(1),
            None,
            None,
            &["ERROR: [youtube] abc: This live event will begin in a few moments."],
        );
        assert!(is_not_out_yet(&announced.outcome("yt-dlp").unwrap_err()));
        let premiere = run(
            Some(1),
            None,
            None,
            &["ERROR: [youtube] abc: Premieres in 3 hours"],
        );
        assert!(is_not_out_yet(&premiere.outcome("yt-dlp").unwrap_err()));
    }

    #[test]
    fn other_failures_keep_their_message() {
        let error = run(Some(1), None, None, &["ERROR: no network"])
            .outcome("yt-dlp")
            .unwrap_err();
        assert!(!is_not_out_yet(&error));
        assert!(format!("{error}").contains("status 1"));
        let silent = run(Some(0), None, Some("not_live"), &[]).outcome("yt-dlp");
        assert!(!is_not_out_yet(&silent.unwrap_err()));
        let signal = run(None, None, None, &[]).outcome("yt-dlp");
        assert!(format!("{}", signal.unwrap_err()).contains("signal"));
    }
}
