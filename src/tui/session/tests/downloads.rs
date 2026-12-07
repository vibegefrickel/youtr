//! The downloads: Enter, the queue, yt-dlp runs, progress, cancel and the hidden videos.

use super::*;

#[tokio::test]
async fn enter_plays_a_file_or_queues_the_download() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    session.on_message(Msg::FeedFetched(feed("UC1", "One", 2, 1)));
    files(&session, &["One video 0 [UC1-0].mp4"]);
    session.open(VideoId::new("UC1-0"));
    assert!(session.app.downloads.files.contains(&VideoId::new("UC1-0")));
    assert!(session.app.downloads.queue.is_empty());
    let error = session.app.status.error.take().unwrap_or_default();
    assert!(error.starts_with("mpv: "), "the play runs: {error}");
    session.open(VideoId::new("UC1-1"));
    assert_eq!(session.app.downloads.queue, [VideoId::new("UC1-1")]);
    assert_eq!(
        session.app.downloads.play_after,
        Some(VideoId::new("UC1-1"))
    );
}

#[tokio::test]
async fn a_finished_download_plays_only_the_video_of_enter() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    session.on_message(Msg::FeedFetched(feed("UC1", "One", 3, 1)));
    let names = ["a [UC1-0].mp4", "b [UC1-1].mp4", "c [UC1-2].mp4"];
    let folder = files(&session, &names);
    let done = |session: &mut Session, index: usize| {
        let video = VideoId::new(format!("UC1-{index}"));
        session.app.downloads.running = vec![running(&video)];
        session.on_message(Msg::DownloadDone {
            video,
            path: folder.join(names[index]),
        });
    };
    session.app.downloads.request(VideoId::new("UC1-0"));
    done(&mut session, 0);
    assert_eq!(session.app.downloads.play_after, None);
    assert!(session.app.status.error.take().is_some(), "the play runs");
    session.app.store.watched.insert(VideoId::new("UC1-1"));
    done(&mut session, 1);
    assert!(
        !folder.join(names[1]).exists(),
        "a watched video loses its file"
    );
    done(&mut session, 2);
    assert_eq!(session.app.status.left(0), "downloaded \"One video 2\"");
    assert!(folder.join(names[0]).exists() && folder.join(names[2]).exists());
    let downloaded = HashSet::from([VideoId::new("UC1-0"), VideoId::new("UC1-2")]);
    assert_eq!(session.app.downloads.files, downloaded);
}

#[test]
fn d_on_a_watched_video_keeps_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    session.on_message(Msg::FeedFetched(feed("UC1", "One", 1, 1)));
    let folder = files(&session, &["a [UC1-0].mp4"]);
    let video = VideoId::new("UC1-0");
    session.app.store.watched.insert(video.clone());
    assert!(session.app.downloads.want(video.clone()));
    session.app.downloads.running = vec![running(&video)];
    session.on_message(Msg::DownloadDone {
        video: video.clone(),
        path: folder.join("a [UC1-0].mp4"),
    });
    assert!(folder.join("a [UC1-0].mp4").exists());
    assert_eq!(session.app.downloads.files, HashSet::from([video]));
}

#[test]
fn w_during_the_run_of_d_deletes_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    session.on_message(Msg::FeedFetched(feed("UC1", "One", 1, 1)));
    let folder = files(&session, &["a [UC1-0].mp4"]);
    let video = VideoId::new("UC1-0");
    assert!(session.app.downloads.want(video.clone()));
    session.app.downloads.running = vec![running(&video)];
    session.app.store.watched.insert(video.clone());
    session.app.downloads.forget(std::slice::from_ref(&video));
    session.on_message(Msg::DownloadDone {
        video,
        path: folder.join("a [UC1-0].mp4"),
    });
    assert!(!folder.join("a [UC1-0].mp4").exists());
    assert!(session.app.downloads.files.is_empty());
}

#[test]
fn a_video_that_is_not_out_yet_leaves_the_grid_and_the_queue() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    session.on_message(Msg::FeedFetched(feed("UC1", "One", 2, 1)));
    assert!(session.app.downloads.want(VideoId::new("UC1-0")));
    session.app.downloads.running = vec![running(&VideoId::new("UC1-0"))];
    session.on_message(Msg::NotOutYet {
        video: VideoId::new("UC1-0"),
    });
    assert!(session.app.downloads.running.is_empty());
    assert_eq!(session.app.videos().len(), 1);
    assert_eq!(session.app.status.text, "\"One video 0\" is not out yet");
    assert!(session.app.downloads.wanted.is_empty());
    session.app.rebuild_queue(7, Timestamp::now());
    assert!(!session.app.downloads.queue.contains(&VideoId::new("UC1-0")));
}

#[test]
fn a_download_shows_its_progress_and_ends() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    session.on_message(Msg::FeedFetched(feed("UC1", "One", 1, 1)));
    let video = VideoId::new("UC1-0");
    session.app.downloads.running = vec![running(&video)];
    session.on_message(Msg::DownloadProgress {
        video: video.clone(),
        percent: 42.3,
    });
    let expected = "Downloading \"One video 0\" 42%";
    assert_eq!(session.app.status.left(0), expected);
    session.on_message(Msg::DownloadDone {
        video: video.clone(),
        path: dir.path().join("One video 0 [UC1-0].mp4"),
    });
    assert!(session.app.downloads.running.is_empty());
    assert!(session.app.downloads.files.contains(&video));
    assert!(!session.app.store.watched.contains(&video));
    assert_eq!(session.app.status.left(0), "downloaded \"One video 0\"");
}

#[tokio::test]
async fn a_download_reports_its_progress_and_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let (mut session, mut messages) = wired(dir.path(), true);
    session.on_message(Msg::FeedFetched(feed("UC1", "One", 2, 1)));
    let folder = files(&session, &["One video 0 [UC1-0].mp4"]);
    let file = folder.join("One video 0 [UC1-0].mp4");
    session.config.yt_dlp = fake_program(
        dir.path(),
        "yt-dlp",
        &format!(
            "echo 'youtr-progress  50.0% x'\necho 'youtr-file {}'",
            file.display()
        ),
    );
    session.app.downloads.request(VideoId::new("UC1-1"));
    assert!(session.start_next_download());
    assert_eq!(
        session.app.status.progress.as_deref(),
        Some("Downloading \"One video 1\"")
    );
    assert!(matches!(
        next(&mut messages).await,
        Msg::DownloadProgress { percent, .. } if (percent - 50.0).abs() < f32::EPSILON
    ));
    let Msg::DownloadDone { video, path } = next(&mut messages).await else {
        panic!("expected the file");
    };
    assert_eq!((video.as_str(), path), ("UC1-1", file));
}

#[tokio::test]
async fn a_download_of_an_upcoming_video_ends_as_not_out_yet() {
    let dir = tempfile::tempdir().unwrap();
    let (mut session, mut messages) = wired(dir.path(), true);
    session.on_message(Msg::FeedFetched(feed("UC1", "One", 2, 1)));
    session.config.yt_dlp = fake_program(dir.path(), "yt-dlp", "echo 'youtr-status is_upcoming'");
    session.app.downloads.request(VideoId::new("UC1-0"));
    assert!(session.start_next_download());
    let message = next(&mut messages).await;
    assert!(matches!(&message, Msg::NotOutYet { video } if video.as_str() == "UC1-0"));
    session.on_message(message);
    assert_eq!(session.app.videos().len(), 1);
}

#[tokio::test]
async fn a_failing_yt_dlp_fails_the_download_and_the_queue_moves_on() {
    let dir = tempfile::tempdir().unwrap();
    let (mut session, mut messages) = wired(dir.path(), true);
    session.on_message(Msg::FeedFetched(feed("UC1", "One", 2, 1)));
    session.config.yt_dlp = fake_program(dir.path(), "yt-dlp", "echo 'ERROR: boom' >&2\nexit 1");
    session.app.downloads.request(VideoId::new("UC1-0"));
    assert!(session.start_next_download());
    let message = next(&mut messages).await;
    assert!(matches!(&message, Msg::DownloadFailed { error, .. } if error.contains("boom")));
    session.on_message(message);
    assert!(session.app.downloads.running.is_empty());
    assert!(
        session
            .app
            .downloads
            .failed
            .contains(&VideoId::new("UC1-0"))
    );
    assert!(
        session
            .app
            .status
            .error
            .as_deref()
            .unwrap()
            .starts_with("download failed")
    );
    assert!(!session.start_next_download());
}

#[tokio::test]
async fn nothing_in_the_queue_starts_no_download() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    assert!(!session.start_next_download());
    assert_eq!(session.app.status.progress, None);
}

#[tokio::test]
async fn several_downloads_run_at_once_up_to_the_config() {
    let dir = tempfile::tempdir().unwrap();
    let (mut session, _messages) = wired(dir.path(), true);
    session.on_message(Msg::FeedFetched(feed("UC1", "One", 4, 1)));
    session.config.yt_dlp = fake_program(dir.path(), "yt-dlp", "sleep 30");
    session.config.parallel_downloads = 3;
    for index in 0..4 {
        session
            .app
            .downloads
            .request(VideoId::new(format!("UC1-{index}")));
    }
    assert!(session.start_next_download());
    assert_eq!(session.app.downloads.running.len(), 3);
    assert_eq!(session.download_tasks.len(), 3);
    assert_eq!(
        session.app.status.left(session.app.downloads.queue.len()),
        "Downloading 3 videos · 1 queued"
    );
    assert!(!session.start_next_download(), "all places are taken");
}

#[tokio::test]
async fn c_stops_yt_dlp_and_erases_the_partial_files() {
    let dir = tempfile::tempdir().unwrap();
    let (mut session, mut messages) = wired(dir.path(), true);
    session.on_message(Msg::FeedFetched(feed("UC1", "One", 1, 1)));
    let folder = files(&session, &["One video 0 [UC1-0].mp4.part"]);
    session.config.yt_dlp = fake_program(dir.path(), "yt-dlp", "sleep 30");
    session.app.downloads.request(VideoId::new("UC1-0"));
    assert!(session.start_next_download());
    session.app.apply(Action::Downloads);
    let command = session.app.apply(Action::Cancel);
    assert_eq!(
        command,
        Some(Command::CancelDownload(VideoId::new("UC1-0")))
    );
    assert!(!session.run(command));
    assert!(session.download_tasks.is_empty());
    assert!(session.app.downloads.running.is_empty());
    assert_eq!(session.app.status.progress, None);
    assert_eq!(session.app.status.text, "cancelled \"One video 0\"");
    // An Enter right after the cancel waits for the erase, so the erase misses the new run.
    session.app.downloads.request(VideoId::new("UC1-0"));
    assert!(!session.start_next_download());
    let partial = folder.join("One video 0 [UC1-0].mp4.part");
    let message = next(&mut messages).await;
    assert!(!partial.exists(), "the partial file is gone");
    assert!(
        matches!(&message, Msg::PartialErased { video } if video.as_str() == "UC1-0"),
        "a stopped download sends only the end of the erase: {message:?}"
    );
    session.on_message(message);
    assert!(session.start_next_download());
    assert!(session.app.downloads.is_running(&VideoId::new("UC1-0")));
}

#[test]
fn a_late_end_message_after_a_cancel_keeps_the_new_enter() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    session.on_message(Msg::FeedFetched(feed("UC1", "One", 2, 1)));
    let video = VideoId::new("UC1-0");
    session.app.downloads.running = vec![running(&video)];
    assert!(session.app.downloads.cancel(&video));
    session.app.downloads.request(video.clone());
    // yt-dlp ended before the cancel, so its message comes after the new Enter.
    session.on_message(Msg::DownloadFailed {
        video: video.clone(),
        error: "late".to_owned(),
    });
    session.on_message(Msg::NotOutYet {
        video: video.clone(),
    });
    assert_eq!(session.app.downloads.play_after, Some(video.clone()));
    assert_eq!(session.app.downloads.queue, std::slice::from_ref(&video));
    assert!(!session.app.downloads.failed.contains(&video));
    assert_eq!(session.app.status.error, None);
    assert_eq!(session.app.videos().len(), 2);
}
