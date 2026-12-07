//! mpv in its own window, on a downloaded file or on a stream from yt-dlp.

use std::{ffi::OsString, path::Path, process::Stdio};

use anyhow::Context;
use tokio::{process::Child, sync::mpsc};

use crate::{
    config::Config,
    model::VideoId,
    msg::Msg,
    player::download::{ProcessGroup, last_lines},
};

/// yt-dlp merges separate video and audio up to 1080p, for a stream and for a download. If these
/// streams do not exist, yt-dlp takes the best single file.
const STREAM_FORMAT: &str = "bv*[height<=1080]+ba/b";

/// Starts mpv on the file and returns at once. When mpv ends, `Msg::PlayerExited` follows.
pub(crate) fn play(
    config: &Config,
    path: &Path,
    video: &VideoId,
    tx: mpsc::UnboundedSender<Msg>,
) -> anyhow::Result<()> {
    let arguments = [path.as_os_str().to_owned()];
    spawn_mpv(config, &arguments, Stdio::null(), None, video, tx)
}

/// Plays the video without a download: yt-dlp writes the stream to its stdout and mpv reads it
/// from its stdin. mpv cannot fetch the stream URLs itself, because YouTube answers its requests
/// with 403. When mpv ends, yt-dlp and its children end too, for example the ffmpeg of a merge.
pub(crate) fn stream(
    config: &Config,
    video: &VideoId,
    tx: mpsc::UnboundedSender<Msg>,
) -> anyhow::Result<()> {
    let mut source = tokio::process::Command::new(&config.yt_dlp)
        .args(stream_arguments(config, video))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .process_group(0)
        .spawn()
        .with_context(|| format!("start {}", config.yt_dlp))?;
    let group = ProcessGroup(source.id());
    let output = source.stdout.take().context("yt-dlp stdout is not piped")?;
    let errors = source.stderr.take().context("yt-dlp stderr is not piped")?;
    let source = Source {
        child: source,
        group,
        stderr: last_lines(errors),
    };
    let input: Stdio = output.try_into().context("pipe yt-dlp into mpv")?;
    // `-` reads stdin. The window opens at once, so it shows while the stream buffers.
    let arguments = ["--force-window=immediate".into(), "-".into()];
    spawn_mpv(config, &arguments, input, Some(source), video, tx)
}

/// The arguments of the config. If they pick no format, `STREAM_FORMAT` follows them. Without a
/// format, yt-dlp takes the best video, up to 8K.
pub(super) fn format_arguments(config: &Config) -> Vec<String> {
    let mut args = config.yt_dlp_args.clone();
    if !args.iter().any(|arg| picks_format(arg)) {
        args.extend(["-f".into(), STREAM_FORMAT.into()]);
    }
    args
}

/// The yt-dlp command line of a stream to stdout.
fn stream_arguments(config: &Config, video: &VideoId) -> Vec<String> {
    let mut args = format_arguments(config);
    args.extend(["--no-playlist", "--quiet", "--no-warnings", "-o", "-"].map(str::to_owned));
    args.push(video.url());
    args
}

/// `-f`, `-fbest`, `--format` and `--format=best` pick a format. `--format-sort` does not.
fn picks_format(arg: &str) -> bool {
    arg == "--format" || arg.starts_with("--format=") || arg.starts_with("-f")
}

/// The yt-dlp of a stream, with the last lines of its stderr for the log of a failed stream.
struct Source {
    child: Child,
    group: ProcessGroup,
    stderr: tokio::task::JoinHandle<Vec<String>>,
}

/// One mpv in its own window. A task waits for its end, ends the stream source, and sends
/// `Msg::PlayerExited`.
fn spawn_mpv(
    config: &Config,
    arguments: &[OsString],
    input: Stdio,
    source: Option<Source>,
    video: &VideoId,
    tx: mpsc::UnboundedSender<Msg>,
) -> anyhow::Result<()> {
    let mut command = tokio::process::Command::new(&config.mpv);
    command
        .args(&config.mpv_args)
        .args(arguments)
        .stdin(input)
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    tracing::debug!(program = %config.mpv, ?command, "spawn mpv");
    let mut child = command
        .spawn()
        .with_context(|| format!("start {}", config.mpv))?;
    let video = video.clone();
    tokio::spawn(async move {
        let success = match child.wait().await {
            Ok(status) => status.success(),
            Err(error) => {
                tracing::warn!(%video, %error, "wait for mpv");
                false
            }
        };
        if let Some(mut source) = source {
            // The system can reuse the group id of an ended yt-dlp, so the kill must not hit it.
            if source.child.try_wait().is_ok_and(|status| status.is_some()) {
                source.group.disarm();
            }
            drop(source.group);
            if let Err(error) = source.child.kill().await {
                tracing::debug!(%error, "the stream source ended already");
            }
            if !success {
                let stderr = source.stderr.await.unwrap_or_default().join("\n");
                tracing::warn!(%video, %stderr, "the stream failed");
            }
        }
        drop(tx.send(Msg::PlayerExited { video, success }));
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::tempdir;

    use super::*;
    use crate::player::fake_program;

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
        let arguments = dir.path().join("arguments");
        let input = dir.path().join("input");
        let config = Config {
            yt_dlp: fake_program(dir.path(), "yt-dlp", "echo \"stream of $@\"\n"),
            mpv: fake_program(
                dir.path(),
                "mpv",
                &format!(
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

    #[tokio::test]
    async fn the_end_of_mpv_stops_the_children_of_yt_dlp() {
        let dir = tempdir().unwrap();
        let late = dir.path().join("late");
        // The child stands in for the ffmpeg of a merge: it writes a file after a second.
        let script = fake_program(
            dir.path(),
            "yt-dlp",
            &format!("(sleep 1; touch '{}') &\nsleep 30\n", late.display()),
        );
        let config = Config {
            yt_dlp: script,
            mpv: "/usr/bin/true".into(),
            ..Default::default()
        };
        let (tx, mut rx) = mpsc::unbounded_channel();
        stream(&config, &VideoId::new("abc123"), tx).unwrap();
        assert!(matches!(rx.recv().await, Some(Msg::PlayerExited { .. })));
        tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
        assert!(!late.exists(), "the child of yt-dlp went on after mpv");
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

    #[test]
    fn a_format_sort_of_the_config_keeps_the_stream_format() {
        let config = Config {
            yt_dlp_args: vec!["--format-sort".into(), "res".into()],
            ..Default::default()
        };
        let args = stream_arguments(&config, &VideoId::new("abc123"));
        assert!(args.contains(&STREAM_FORMAT.to_owned()));
        assert!(picks_format("--format=18") && picks_format("-f18") && picks_format("--format"));
    }
}
