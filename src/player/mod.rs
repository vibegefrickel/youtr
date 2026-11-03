//! Download and playback: run yt-dlp for one video, report its progress, find a file that is
//! downloaded already, and start mpv on the file.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use anyhow::{Context, bail};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::mpsc;

use crate::{config::Config, model::VideoId, msg::Msg};

/// Finds a downloaded video file by its id so the user can watch it without a new download.
pub(crate) fn find_downloaded(download_dir: &Path, video: &VideoId) -> Option<PathBuf> {
    video_files(download_dir)
        .find(|(id, _)| id == video)
        .map(|(_, path)| path)
}

/// The ids of the video files in the directory from one directory read, for the grid markers.
pub(crate) fn downloaded_ids(download_dir: &Path) -> HashSet<VideoId> {
    video_files(download_dir).map(|(id, _)| id).collect()
}

/// The video files of the directory with their ids. A missing directory has none.
pub(crate) fn video_files(download_dir: &Path) -> impl Iterator<Item = (VideoId, PathBuf)> {
    std::fs::read_dir(download_dir)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_file())
        .filter_map(|path| Some((video_id_of(&path)?, path)))
}

/// The id of a file named `<title> [<id>].<ext>`. Only a video container counts, so a thumbnail
/// or a temporary file of yt-dlp (`.part`, `.part-Frag1`, `.ytdl`) gives no id.
fn video_id_of(path: &Path) -> Option<VideoId> {
    let extension = path.extension()?.to_str()?;
    if !is_video_extension(extension) {
        return None;
    }
    let stem = path.file_stem()?.to_str()?.strip_suffix(']')?;
    let (_, id) = stem.rsplit_once('[')?;
    (!id.is_empty()).then(|| VideoId::new(id))
}

/// Checks whether a file extension is a video container so thumbnails do not match.
fn is_video_extension(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "mp4" | "mkv" | "webm" | "avi" | "mov" | "flv" | "wmv" | "mpeg" | "mpg" | "m4v" | "3gp"
    )
}

/// Builds the yt-dlp command line that downloads one video into the configured directory.
fn yt_dlp_arguments(config: &Config, dir: &Path, video: &VideoId) -> Vec<String> {
    let mut args = Vec::new();
    args.extend_from_slice(&config.yt_dlp_args);
    args.push("--no-playlist".into());
    // A running live stream records for hours and an upcoming premiere fails. Both stay out.
    args.push("--match-filter".into());
    args.push("!is_live & live_status!=is_upcoming".into());
    args.push("--newline".into());
    args.push("--progress".into());
    args.push("--no-colors".into());
    args.push("-P".into());
    args.push(dir.as_os_str().to_string_lossy().into_owned());
    args.push("-o".into());
    args.push("%(title)s [%(id)s].%(ext)s".into());
    args.push("--progress-template".into());
    args.push("download:youtr-progress %(progress._percent_str)s %(progress._eta_str)s".into());
    args.push("--print".into());
    args.push("after_move:filepath".into());
    args.push(video.watch_url());
    args
}

/// Parses a progress line from yt-dlp so the TUI can show the percent and the ETA.
fn parse_progress(line: &str) -> Option<(f32, Option<String>)> {
    let rest = line.strip_prefix("youtr-progress ")?.trim();
    let mut parts = rest.split_whitespace();
    let percent = parse_percent(parts.next()?)?;
    let eta = parts.next().and_then(parse_eta);
    Some((percent, eta))
}

/// Converts the percent string that yt-dlp emits into a number.
fn parse_percent(token: &str) -> Option<f32> {
    token.trim().strip_suffix('%')?.parse::<f32>().ok()
}

/// Converts the ETA string that yt-dlp emits into display text.
fn parse_eta(token: &str) -> Option<String> {
    let token = token.trim();
    if token.eq_ignore_ascii_case("unknown") || token == "NA" {
        return None;
    }
    Some(token.into())
}

/// Runs yt-dlp for the video and sends `Msg::DownloadProgress` while it runs. Returns the path
/// of the written file.
pub(crate) async fn download(
    config: &Config,
    download_dir: &Path,
    video: &VideoId,
    tx: mpsc::UnboundedSender<Msg>,
) -> anyhow::Result<PathBuf> {
    tokio::fs::create_dir_all(download_dir)
        .await
        .with_context(|| format!("cannot create {}", download_dir.display()))?;
    let args = yt_dlp_arguments(config, download_dir, video);
    tracing::debug!(program = %config.yt_dlp, ?args, "spawn yt-dlp");

    let mut child = tokio::process::Command::new(&config.yt_dlp)
        .args(&args)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .with_context(|| format!("{} not found", config.yt_dlp))?;

    let stdout = child.stdout.take().context("yt-dlp stdout is not piped")?;
    let stderr = child.stderr.take().context("yt-dlp stderr is not piped")?;

    let stderr_task = tokio::spawn(async move {
        let mut lines = Vec::new();
        let mut reader = BufReader::new(stderr).lines();
        while let Ok(Some(line)) = reader.next_line().await {
            lines.push(line);
            if lines.len() > 20 {
                lines.remove(0);
            }
        }
        lines
    });

    let mut path = None;
    let mut reader = BufReader::new(stdout).lines();
    while let Some(line) = reader.next_line().await? {
        if line.starts_with("youtr-progress ") {
            if let Some((percent, eta)) = parse_progress(&line) {
                drop(tx.send(Msg::DownloadProgress {
                    video: video.clone(),
                    percent,
                    eta,
                }));
            }
        } else if !line.trim().is_empty() {
            path = Some(PathBuf::from(line));
        }
    }

    let status = child.wait().await?;
    let stderr_lines = stderr_task.await.unwrap_or_default();

    if !status.success() {
        let code = status
            .code()
            .map_or_else(|| "signal".to_owned(), |code| code.to_string());
        bail!(
            "{} exited with status {}\n{}",
            config.yt_dlp,
            code,
            stderr_lines.join("\n")
        );
    }

    let Some(path) = path else {
        bail!(
            "{} finished but did not print the output file path",
            config.yt_dlp
        );
    };
    if !path.exists() {
        bail!(
            "{} printed a path that does not exist: {}",
            config.yt_dlp,
            path.display()
        );
    }
    Ok(path)
}

/// Starts mpv on the file in its own window and returns at once. `Msg::PlayerExited` follows
/// when mpv ends.
pub(crate) fn play(
    config: &Config,
    path: &Path,
    video: &VideoId,
    tx: mpsc::UnboundedSender<Msg>,
) -> anyhow::Result<()> {
    let mut command = tokio::process::Command::new(&config.mpv);
    command
        .args(&config.mpv_args)
        .arg(path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    tracing::debug!(program = %config.mpv, ?command, "spawn mpv");

    let mut child = command
        .spawn()
        .with_context(|| format!("{} not found", config.mpv))?;

    let video_clone = video.clone();
    tokio::spawn(async move {
        let success = match child.wait().await {
            Ok(status) => status.success(),
            Err(_) => false,
        };
        drop(tx.send(Msg::PlayerExited {
            video: video_clone,
            success,
        }));
    });

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::tempdir;

    use super::*;

    #[test]
    fn downloaded_ids_take_only_video_files() {
        let dir = tempdir().unwrap();
        let names = [
            "Title [abc12345678].mp4",
            "Other [xyz12345678].mp4.part",
            "Pic [pic12345678].webp",
            "Frag [frg12345678].mp4.part-Frag1",
        ];
        for name in names {
            fs::write(dir.path().join(name), b"x").unwrap();
        }
        let ids = downloaded_ids(dir.path());
        assert_eq!(ids, HashSet::from([VideoId::new("abc12345678")]));
        assert!(downloaded_ids(&dir.path().join("missing")).is_empty());
    }

    #[test]
    fn find_downloaded_finds_matching_file() {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("Title [abc123].mp4"), b"").unwrap();
        let found = find_downloaded(dir.path(), &VideoId::new("abc123"));
        assert_eq!(found, Some(dir.path().join("Title [abc123].mp4")));
    }

    #[test]
    fn find_downloaded_ignores_temporary_file() {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("Title [abc123].mp4.part"), b"").unwrap();
        let found = find_downloaded(dir.path(), &VideoId::new("abc123"));
        assert!(found.is_none());
    }

    #[test]
    fn find_downloaded_ignores_thumbnail() {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("Title [abc123].webp"), b"").unwrap();
        let found = find_downloaded(dir.path(), &VideoId::new("abc123"));
        assert!(found.is_none());
    }

    #[test]
    fn find_downloaded_ignores_other_id() {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("Other [xyz].mkv"), b"").unwrap();
        let found = find_downloaded(dir.path(), &VideoId::new("abc123"));
        assert!(found.is_none());
    }

    #[test]
    fn find_downloaded_missing_directory() {
        let found = find_downloaded(Path::new("/does/not/exist"), &VideoId::new("abc123"));
        assert!(found.is_none());
    }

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
                "after_move:filepath",
                "https://youtu.be/abc123",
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

    #[tokio::test]
    async fn play_runs_program_and_reports_exit() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("video.mp4");
        fs::write(&path, b"").unwrap();
        let config = Config {
            mpv: "/usr/bin/true".into(),
            ..Default::default()
        };
        let (tx, mut rx) = mpsc::unbounded_channel();
        let video = VideoId::new("abc123");

        play(&config, &path, &video, tx).unwrap();

        let msg = rx.recv().await.unwrap();
        assert!(matches!(
            &msg,
            Msg::PlayerExited {
                video: id,
                success: true,
            } if id.as_str() == "abc123"
        ));
    }
}
