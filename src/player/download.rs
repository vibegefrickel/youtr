//! One yt-dlp download with its progress lines.

use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
};

use anyhow::Context;
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    sync::mpsc,
};

use crate::{config::Config, model::VideoId, msg::Msg, player::outcome::Run};

/// The line prefixes of the progress template and of the live status `--print`.
const PROGRESS_PREFIX: &str = "youtr-progress ";
const STATUS_PREFIX: &str = "youtr-status ";
/// The last stderr lines go into the error.
const STDERR_LINES: usize = 20;

/// Sends `Msg::DownloadProgress` while yt-dlp runs. Returns the written file.
pub(crate) async fn download(
    config: &Config,
    download_dir: &Path,
    video: &VideoId,
    tx: mpsc::UnboundedSender<Msg>,
) -> anyhow::Result<PathBuf> {
    tokio::fs::create_dir_all(download_dir)
        .await
        .with_context(|| format!("create {}", download_dir.display()))?;
    let args = yt_dlp_arguments(config, download_dir, video);
    tracing::debug!(program = %config.yt_dlp, ?args, "spawn yt-dlp");
    let mut child = tokio::process::Command::new(&config.yt_dlp)
        .args(&args)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .with_context(|| format!("start {}", config.yt_dlp))?;
    let stdout = child.stdout.take().context("yt-dlp stdout is not piped")?;
    let stderr = child.stderr.take().context("yt-dlp stderr is not piped")?;
    let stderr_task = tokio::spawn(async move {
        let mut lines = VecDeque::with_capacity(STDERR_LINES + 1);
        let mut reader = BufReader::new(stderr).lines();
        while let Ok(Some(line)) = reader.next_line().await {
            lines.push_back(line);
            if lines.len() > STDERR_LINES {
                lines.pop_front();
            }
        }
        Vec::from(lines)
    });
    let mut run = Run::default();
    let mut reader = BufReader::new(stdout).lines();
    while let Some(line) = reader
        .next_line()
        .await
        .context("read the output of yt-dlp")?
    {
        if let Some(status) = line.strip_prefix(STATUS_PREFIX) {
            run.live_status = Some(status.trim().to_owned());
        } else if line.starts_with(PROGRESS_PREFIX) {
            if let Some(percent) = parse_progress(&line) {
                drop(tx.send(Msg::DownloadProgress {
                    video: video.clone(),
                    percent,
                }));
            }
        } else if !line.trim().is_empty() {
            // `--print` makes yt-dlp quiet, so the only other line is the file path.
            run.path = Some(PathBuf::from(line));
        }
    }
    let status = child.wait().await.context("wait for yt-dlp")?;
    run.stderr = stderr_task.await.unwrap_or_default();
    run.exit = status.code();
    run.outcome(&config.yt_dlp)
}

/// The arguments of the config come first.
fn yt_dlp_arguments(config: &Config, dir: &Path, video: &VideoId) -> Vec<String> {
    let mut args = config.yt_dlp_args.clone();
    args.extend([
        "--no-playlist".to_owned(),
        // A running live stream records for hours, and an upcoming premiere fails.
        "--match-filter".to_owned(),
        "!is_live & live_status!=is_upcoming".to_owned(),
        "--newline".to_owned(),
        // `--print` turns the progress off. `--progress` turns it on again.
        "--progress".to_owned(),
        "--no-colors".to_owned(),
        "-P".to_owned(),
        dir.to_string_lossy().into_owned(),
        "-o".to_owned(),
        "%(title)s [%(id)s].%(ext)s".to_owned(),
        "--progress-template".to_owned(),
        format!("download:{PROGRESS_PREFIX}%(progress._percent_str)s"),
        // The live status prints before the match filter runs, so a skip is visible.
        "--print".to_owned(),
        format!("pre_process:{STATUS_PREFIX}%(live_status)s"),
        "--print".to_owned(),
        "after_move:filepath".to_owned(),
        video.url(),
    ]);
    args
}

/// The percent of a progress line. `None` while yt-dlp knows no size (` N/A%`).
fn parse_progress(line: &str) -> Option<f32> {
    let rest = line.strip_prefix(PROGRESS_PREFIX)?;
    let token = rest.split_whitespace().next()?;
    token.strip_suffix('%')?.parse::<f32>().ok()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::tempdir;

    use super::*;

    #[test]
    fn yt_dlp_arguments_builds_command() {
        let config = Config {
            yt_dlp_args: vec!["--format".into(), "best".into()],
            ..Default::default()
        };
        let dir = Path::new("/tmp/downloads");
        let video = VideoId::new("abc123");
        let args = yt_dlp_arguments(&config, dir, &video);
        assert_eq!(
            args,
            vec![
                "--format",
                "best",
                "--no-playlist",
                "--match-filter",
                "!is_live & live_status!=is_upcoming",
                "--newline",
                "--progress",
                "--no-colors",
                "-P",
                "/tmp/downloads",
                "-o",
                "%(title)s [%(id)s].%(ext)s",
                "--progress-template",
                "download:youtr-progress %(progress._percent_str)s",
                "--print",
                "pre_process:youtr-status %(live_status)s",
                "--print",
                "after_move:filepath",
                "https://www.youtube-nocookie.com/embed/abc123",
            ]
        );
    }

    #[test]
    fn parse_progress_real_forms() {
        assert_eq!(parse_progress("youtr-progress  42.3%"), Some(42.3));
        assert_eq!(parse_progress("youtr-progress 100%"), Some(100.0));
        assert_eq!(parse_progress("youtr-progress  N/A%"), None);
        assert_eq!(parse_progress("other line"), None);
    }

    #[tokio::test]
    async fn download_runs_fake_yt_dlp() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempdir().unwrap();
        let script = dir.path().join("yt-dlp");
        let output = dir.path().join("Video [abc123].mp4");
        fs::write(
            &script,
            format!(
                "#!/bin/sh\necho 'youtr-progress  42.3% 00:51'\necho 'youtr-progress 100% NA'\necho '{}'\n",
                output.display()
            ),
        )
        .unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        fs::write(&output, b"").unwrap();
        let config = Config {
            yt_dlp: script.display().to_string(),
            ..Default::default()
        };
        let (tx, mut rx) = mpsc::unbounded_channel();
        let video = VideoId::new("abc123");
        assert_eq!(
            download(&config, dir.path(), &video, tx).await.unwrap(),
            output
        );
        for expected in [42.3, 100.0] {
            let Some(Msg::DownloadProgress { video: id, percent }) = rx.recv().await else {
                panic!("no progress message");
            };
            assert_eq!((id, percent), (video.clone(), expected));
        }
    }
}
