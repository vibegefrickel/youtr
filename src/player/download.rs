//! One yt-dlp download with its progress lines.

use std::path::{Path, PathBuf};

use anyhow::Context;
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    sync::mpsc,
};

use crate::{config::Config, model::VideoId, msg::Msg, player::outcome::Run};

/// The line prefix of the progress template.
const PROGRESS_PREFIX: &str = "youtr-progress ";
/// The line prefix of the live status that yt-dlp prints before its match filter runs.
const STATUS_PREFIX: &str = "youtr-status ";
/// The stderr lines that an error keeps.
const STDERR_LINES: usize = 20;

/// Runs yt-dlp and sends `Msg::DownloadProgress` while it runs. Returns the written file.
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
        let mut lines = Vec::new();
        let mut reader = BufReader::new(stderr).lines();
        while let Ok(Some(line)) = reader.next_line().await {
            lines.push(line);
            if lines.len() > STDERR_LINES {
                lines.remove(0);
            }
        }
        lines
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
            if let Some((percent, eta)) = parse_progress(&line) {
                drop(tx.send(Msg::DownloadProgress {
                    video: video.clone(),
                    percent,
                    eta,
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

/// The command line of one download. The arguments of the config come first.
fn yt_dlp_arguments(config: &Config, dir: &Path, video: &VideoId) -> Vec<String> {
    let mut args = Vec::new();
    args.extend_from_slice(&config.yt_dlp_args);
    args.push("--no-playlist".into());
    // A running live stream records for hours, and an upcoming premiere fails.
    args.push("--match-filter".into());
    args.push("!is_live & live_status!=is_upcoming".into());
    args.push("--newline".into());
    // `--print` turns the progress off. `--progress` turns it on again.
    args.push("--progress".into());
    args.push("--no-colors".into());
    args.push("-P".into());
    args.push(dir.as_os_str().to_string_lossy().into_owned());
    args.push("-o".into());
    args.push("%(title)s [%(id)s].%(ext)s".into());
    args.push("--progress-template".into());
    args.push(format!(
        "download:{PROGRESS_PREFIX}%(progress._percent_str)s %(progress._eta_str)s"
    ));
    // The live status prints before the match filter runs, so a skip is visible.
    args.push("--print".into());
    args.push(format!("pre_process:{STATUS_PREFIX}%(live_status)s"));
    args.push("--print".into());
    args.push("after_move:filepath".into());
    args.push(video.url());
    args
}

/// The percent and the ETA of a progress line.
fn parse_progress(line: &str) -> Option<(f32, Option<String>)> {
    let rest = line.strip_prefix(PROGRESS_PREFIX)?.trim();
    let mut parts = rest.split_whitespace();
    let percent = parse_percent(parts.next()?)?;
    let eta = parts.next().and_then(parse_eta);
    Some((percent, eta))
}

fn parse_percent(token: &str) -> Option<f32> {
    token.trim().strip_suffix('%')?.parse::<f32>().ok()
}

/// `None` when yt-dlp knows no ETA yet.
fn parse_eta(token: &str) -> Option<String> {
    let token = token.trim();
    if token.eq_ignore_ascii_case("unknown") || token == "NA" {
        return None;
    }
    Some(token.into())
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
                "download:youtr-progress %(progress._percent_str)s %(progress._eta_str)s",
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
        assert_eq!(
            parse_progress("youtr-progress  42.3% 00:51"),
            Some((42.3, Some("00:51".into())))
        );
        assert_eq!(
            parse_progress("youtr-progress 100% NA"),
            Some((100.0, None))
        );
        assert_eq!(
            parse_progress("youtr-progress 100% Unknown"),
            Some((100.0, None))
        );
        assert_eq!(parse_progress("youtr-progress  N/A% 00:00"), None);
        assert_eq!(parse_progress("other line"), None);
    }

    #[tokio::test]
    async fn download_runs_fake_yt_dlp() {
        let dir = tempdir().unwrap();
        let script_path = dir.path().join("yt-dlp");
        let output_path = dir.path().join("Video [abc123].mp4");
        let script = format!(
            "#!/bin/sh\n\
             echo 'youtr-progress  42.3% 00:51'\n\
             echo 'youtr-progress 100% NA'\n\
             echo '{}'\n",
            output_path.display()
        );
        fs::write(&script_path, script).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut permissions = fs::metadata(&script_path).unwrap().permissions();
            permissions.set_mode(0o755);
            fs::set_permissions(&script_path, permissions).unwrap();
        }
        fs::write(&output_path, b"").unwrap();

        let config = Config {
            yt_dlp: script_path.to_string_lossy().into_owned(),
            ..Default::default()
        };
        let (tx, mut rx) = mpsc::unbounded_channel();
        let video = VideoId::new("abc123");

        let result = download(&config, dir.path(), &video, tx).await.unwrap();
        assert_eq!(result, output_path);

        let first = rx.recv().await.unwrap();
        assert!(matches!(
            &first,
            Msg::DownloadProgress {
                video: id,
                percent: 42.3,
                eta: Some(eta),
            } if id.as_str() == "abc123" && eta.as_str() == "00:51"
        ));

        let second = rx.recv().await.unwrap();
        assert!(matches!(
            &second,
            Msg::DownloadProgress {
                video: id,
                percent: 100.0,
                eta: None,
            } if id.as_str() == "abc123"
        ));
    }
}
