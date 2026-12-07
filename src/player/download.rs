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

use crate::{
    config::Config,
    model::VideoId,
    msg::Msg,
    player::{mpv::format_arguments, outcome::Run},
};

/// The line prefixes of the progress template, of the live status `--print` and of the file
/// path. A `--print` of the user config prints other lines, and youtr ignores them.
const PROGRESS_PREFIX: &str = "youtr-progress ";
const STATUS_PREFIX: &str = "youtr-status ";
const FILE_PREFIX: &str = "youtr-file ";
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
    // A background process group that reads the terminal gets SIGTTIN and hangs, so stdin is
    // empty.
    let mut child = tokio::process::Command::new(&config.yt_dlp)
        .args(&args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .process_group(0)
        .spawn()
        .with_context(|| format!("start {}", config.yt_dlp))?;
    let mut group = ProcessGroup(child.id());
    let stdout = child.stdout.take().context("yt-dlp stdout is not piped")?;
    let stderr = child.stderr.take().context("yt-dlp stderr is not piped")?;
    let stderr_task = last_lines(stderr);
    let mut run = Run::default();
    let mut shown = 0.0_f32;
    let mut reader = BufReader::new(stdout).lines();
    while let Some(line) = reader
        .next_line()
        .await
        .context("read the output of yt-dlp")?
    {
        if let Some(status) = line.strip_prefix(STATUS_PREFIX) {
            run.live_status = Some(status.trim().to_owned());
        } else if line.starts_with(PROGRESS_PREFIX) {
            // yt-dlp loads the video and then the audio, each from 0 to 100 %. The percent
            // never goes back, so it stays at 100 % during the audio and the merge.
            // The views show whole percents, so a step of 0.1 % sends no message and no redraw.
            if let Some(percent) =
                parse_progress(&line).filter(|percent| percent.floor() > shown.floor())
            {
                shown = percent;
                drop(tx.send(Msg::DownloadProgress {
                    video: video.clone(),
                    percent,
                }));
            }
        } else if let Some(path) = line.strip_prefix(FILE_PREFIX) {
            run.path = Some(PathBuf::from(path));
        }
    }
    let status = child.wait().await.context("wait for yt-dlp")?;
    group.disarm();
    run.stderr = stderr_task.await.unwrap_or_default();
    run.exit = status.code();
    run.outcome(&config.yt_dlp)
}

/// Reads stderr to its end and keeps the last lines, because yt-dlp puts the reason of a failure
/// there.
pub(super) fn last_lines(
    stderr: tokio::process::ChildStderr,
) -> tokio::task::JoinHandle<Vec<String>> {
    tokio::spawn(async move {
        let mut lines = VecDeque::with_capacity(STDERR_LINES + 1);
        let mut reader = BufReader::new(stderr).lines();
        while let Ok(Some(line)) = reader.next_line().await {
            lines.push_back(line);
            if lines.len() > STDERR_LINES {
                lines.pop_front();
            }
        }
        Vec::from(lines)
    })
}

/// The drop kills the process group of yt-dlp. The download future drops on a cancel, on a quit
/// and at the end of the mpv of a stream.
/// `kill_on_drop` stops only yt-dlp. The ffmpeg of a merge then goes on and writes a
/// `.temp.mp4` after the erase of the partial files.
pub(super) struct ProcessGroup(pub(super) Option<u32>);

impl ProcessGroup {
    /// yt-dlp ended by itself, so its group needs no kill.
    pub(super) const fn disarm(&mut self) {
        self.0 = None;
    }
}

impl Drop for ProcessGroup {
    fn drop(&mut self) {
        let Some(group) = self.0 else {
            return;
        };
        // A negative id names a process group. The standard library has no safe call for it.
        let killed = std::process::Command::new("kill")
            .args(["-KILL", "--", &format!("-{group}")])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
        if let Err(error) = killed {
            tracing::warn!(group, %error, "kill the process group of yt-dlp");
        }
    }
}

/// The arguments of the config come first, so a later flag of youtr overrides them.
fn yt_dlp_arguments(config: &Config, dir: &Path, video: &VideoId) -> Vec<String> {
    let mut args = format_arguments(config);
    args.extend([
        // A cut file must keep its partial name, even with `--no-part` in the user config.
        "--part".to_owned(),
        "--no-playlist".to_owned(),
        // A running live stream records for hours, and an upcoming premiere fails. yt-dlp joins
        // several `--match-filter` with OR, so a filter of the user lets a live stream pass.
        "--break-match-filters".to_owned(),
        "!is_live & live_status!=is_upcoming".to_owned(),
        "--newline".to_owned(),
        // `--print` turns the progress off. `--progress` turns it on again.
        "--progress".to_owned(),
        "--no-colors".to_owned(),
        "-P".to_owned(),
        dir.to_string_lossy().into_owned(),
        "-o".to_owned(),
        // APFS takes 255 bytes per name. `B` cuts the title at a UTF-8 boundary, and the
        // suffixes of the partial files still fit.
        "%(title).200B [%(id)s].%(ext)s".to_owned(),
        "--progress-template".to_owned(),
        format!("download:{PROGRESS_PREFIX}%(progress._percent_str)s"),
        // The live status prints before the match filter runs, so a skip is visible.
        "--print".to_owned(),
        format!("pre_process:{STATUS_PREFIX}%(live_status)s"),
        "--print".to_owned(),
        format!("after_move:{FILE_PREFIX}%(filepath)s"),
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
    use crate::player::fake_program;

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
                "--part",
                "--no-playlist",
                "--break-match-filters",
                "!is_live & live_status!=is_upcoming",
                "--newline",
                "--progress",
                "--no-colors",
                "-P",
                "/tmp/downloads",
                "-o",
                "%(title).200B [%(id)s].%(ext)s",
                "--progress-template",
                "download:youtr-progress %(progress._percent_str)s",
                "--print",
                "pre_process:youtr-status %(live_status)s",
                "--print",
                "after_move:youtr-file %(filepath)s",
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
        let dir = tempdir().unwrap();
        let output = dir.path().join("Video [abc123].mp4");
        let script = fake_program(
            dir.path(),
            "yt-dlp",
            &format!(
                "echo 'youtr-progress  42.3% 00:51'\necho 'youtr-progress 100% NA'\n\
                 echo 'youtr-progress   3.0% 00:02'\necho 'youtr-progress 100% NA'\n\
                 echo 'a title of a user --print'\necho 'youtr-file {}'\n",
                output.display()
            ),
        );
        fs::write(&output, b"").unwrap();
        let config = Config {
            yt_dlp: script,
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
        assert!(
            rx.try_recv().is_err(),
            "the audio part sends no lower percent"
        );
    }

    #[tokio::test]
    async fn a_dropped_download_stops_the_children_of_yt_dlp() {
        let dir = tempdir().unwrap();
        let late = dir.path().join("late.temp.mp4");
        let started = dir.path().join("started");
        // The child stands in for the ffmpeg of a merge: it writes a file after two seconds. The
        // margin lets the cancel kill it also on a busy machine.
        let script = fake_program(
            dir.path(),
            "yt-dlp",
            &format!(
                "(sleep 2; touch '{}') &\ntouch '{}'\nsleep 30\n",
                late.display(),
                started.display()
            ),
        );
        let config = Config {
            yt_dlp: script,
            ..Default::default()
        };
        let (tx, _rx) = mpsc::unbounded_channel();
        let folder = dir.path().to_path_buf();
        let task = tokio::spawn(async move {
            drop(download(&config, &folder, &VideoId::new("abc123"), tx).await);
        });
        // A busy machine starts the script late, so the wait ends at the start, at most after
        // 20 seconds.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while !started.exists() && std::time::Instant::now() < deadline {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        assert!(started.exists(), "the fake yt-dlp did not start");
        task.abort();
        drop(task.await);
        tokio::time::sleep(std::time::Duration::from_millis(2500)).await;
        assert!(
            !late.exists(),
            "the child of yt-dlp went on after the cancel"
        );
    }
}
