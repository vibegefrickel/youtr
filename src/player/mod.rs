//! Download and playback: run yt-dlp for one video, report its progress, find a file that is
//! downloaded already, and start mpv on the file or on the stream.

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
    // The live status prints before the match filter runs, so a skip is visible.
    args.push("--print".into());
    args.push(format!("pre_process:{STATUS_PREFIX}%(live_status)s"));
    args.push("--print".into());
    args.push("after_move:filepath".into());
    args.push(video.url());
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

    let mut run = Run::default();
    let mut reader = BufReader::new(stdout).lines();
    while let Some(line) = reader.next_line().await? {
        if let Some(status) = line.strip_prefix(STATUS_PREFIX) {
            run.live_status = Some(status.trim().to_owned());
        } else if line.starts_with("youtr-progress ") {
            if let Some((percent, eta)) = parse_progress(&line) {
                drop(tx.send(Msg::DownloadProgress {
                    video: video.clone(),
                    percent,
                    eta,
                }));
            }
        } else if !line.trim().is_empty() {
            run.path = Some(PathBuf::from(line));
        }
    }

    let status = child.wait().await?;
    run.stderr = stderr_task.await.unwrap_or_default();
    run.exit = status.code();
    run.outcome(&config.yt_dlp)
}

/// The line prefix of the live status that yt-dlp prints before its match filter runs.
const STATUS_PREFIX: &str = "youtr-status ";

/// The error texts of yt-dlp for a video that is announced but not out yet, or out for the
/// members of the channel first.
const NOT_OUT_YET_TEXTS: [&str; 4] = [
    "live event will begin",
    "Premieres in",
    "Premiere will begin",
    "members-only content",
];

/// The video is an upcoming premiere, a live stream or a video for the members first, so yt-dlp
/// writes no file yet. The TUI hides such a video until the next start.
#[derive(Debug)]
pub(crate) struct NotOutYet;

impl std::fmt::Display for NotOutYet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the video is not out yet: a premiere, a live stream or members first")
    }
}

impl std::error::Error for NotOutYet {}

/// `true` when the download error means that the video is not out yet.
pub(crate) fn is_not_out_yet(error: &anyhow::Error) -> bool {
    error.downcast_ref::<NotOutYet>().is_some()
}

/// What one yt-dlp run left behind, so a pure function can decide the outcome.
#[derive(Debug, Default)]
struct Run {
    /// The exit code. `None` when a signal ended yt-dlp.
    exit: Option<i32>,
    path: Option<PathBuf>,
    live_status: Option<String>,
    /// The last 20 lines of stderr.
    stderr: Vec<String>,
}

impl Run {
    /// The written file, `NotOutYet`, or an error with the exit status and the stderr lines.
    fn outcome(self, program: &str) -> anyhow::Result<PathBuf> {
        let announced = self
            .stderr
            .iter()
            .any(|line| NOT_OUT_YET_TEXTS.iter().any(|text| line.contains(text)));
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

/// Starts mpv on the file in its own window and returns at once. `Msg::PlayerExited` follows
/// when mpv ends.
pub(crate) fn play(
    config: &Config,
    path: &Path,
    video: &VideoId,
    tx: mpsc::UnboundedSender<Msg>,
) -> anyhow::Result<()> {
    let arguments = [path.as_os_str().to_owned()];
    spawn_mpv(
        config,
        &arguments,
        std::process::Stdio::null(),
        None,
        video,
        tx,
    )
}

/// Plays the video without a download: yt-dlp writes the stream to its stdout and mpv reads it
/// from its stdin. mpv cannot fetch the stream URLs itself, because YouTube answers its requests
/// with 403. When mpv ends, the yt-dlp process ends too.
pub(crate) fn stream(
    config: &Config,
    video: &VideoId,
    tx: mpsc::UnboundedSender<Msg>,
) -> anyhow::Result<()> {
    let mut source = tokio::process::Command::new(&config.yt_dlp)
        .args(stream_arguments(config, video))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .with_context(|| format!("{} not found", config.yt_dlp))?;
    let output = source.stdout.take().context("yt-dlp stdout is not piped")?;
    let input: std::process::Stdio = output.try_into().context("pipe yt-dlp into mpv")?;
    // `-` reads stdin. The window opens at once, so it shows while the stream buffers.
    let arguments = ["--force-window=immediate".into(), "-".into()];
    spawn_mpv(config, &arguments, input, Some(source), video, tx)
}

/// The yt-dlp command line of a stream to stdout. A format of `yt_dlp_args` wins over ours.
fn stream_arguments(config: &Config, video: &VideoId) -> Vec<String> {
    let mut args = config.yt_dlp_args.clone();
    let picks_format = args
        .iter()
        .any(|arg| arg == "-f" || arg.starts_with("--format") || arg.starts_with("-f"));
    if !picks_format {
        args.extend(["-f".into(), STREAM_FORMAT.into()]);
    }
    args.extend(["--no-playlist", "--quiet", "--no-warnings", "-o", "-"].map(str::to_owned));
    args.push(video.url());
    args
}

/// Separate video and audio up to 1080p, merged into the pipe, else the best single file.
const STREAM_FORMAT: &str = "bv*[height<=1080]+ba/b";

/// One mpv in its own window. A task waits for its end, ends the stream source when there is
/// one, and sends `Msg::PlayerExited`.
fn spawn_mpv(
    config: &Config,
    arguments: &[std::ffi::OsString],
    input: std::process::Stdio,
    source: Option<tokio::process::Child>,
    video: &VideoId,
    tx: mpsc::UnboundedSender<Msg>,
) -> anyhow::Result<()> {
    let mut command = tokio::process::Command::new(&config.mpv);
    command
        .args(&config.mpv_args)
        .args(arguments)
        .stdin(input)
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
        if let Some(mut source) = source
            && let Err(error) = source.kill().await
        {
            tracing::debug!(%error, "the stream source ended already");
        }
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

    #[tokio::test]
    async fn stream_pipes_yt_dlp_into_mpv() {
        let dir = tempdir().unwrap();
        let executable = |name: &str, body: String| {
            use std::os::unix::fs::PermissionsExt;
            let path = dir.path().join(name);
            fs::write(&path, format!("#!/bin/sh\n{body}")).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
            path.display().to_string()
        };
        let arguments = dir.path().join("arguments");
        let input = dir.path().join("input");
        let config = Config {
            yt_dlp: executable("yt-dlp", "echo \"stream of $@\"\n".into()),
            mpv: executable(
                "mpv",
                format!(
                    "printf '%s\\n' \"$@\" > '{}'\ncat > '{}'\n",
                    arguments.display(),
                    input.display()
                ),
            ),
            ..Default::default()
        };
        let (tx, mut rx) = mpsc::unbounded_channel();
        stream(&config, &VideoId::new("abc123"), tx).unwrap();
        assert!(matches!(
            rx.recv().await,
            Some(Msg::PlayerExited { success: true, .. })
        ));
        assert_eq!(
            fs::read_to_string(&arguments).unwrap(),
            "--force-window=immediate\n-\n"
        );
        assert_eq!(
            fs::read_to_string(&input).unwrap(),
            "stream of -f bv*[height<=1080]+ba/b --no-playlist --quiet --no-warnings -o - https://www.youtube-nocookie.com/embed/abc123\n"
        );
    }

    #[test]
    fn a_format_of_the_config_wins_over_the_stream_format() {
        let config = Config {
            yt_dlp_args: vec!["-f".into(), "18".into()],
            ..Default::default()
        };
        let args = stream_arguments(&config, &VideoId::new("abc123"));
        assert_eq!(args.iter().filter(|arg| *arg == "-f").count(), 1);
        assert_eq!(args[..2], ["-f", "18"]);
    }
}
