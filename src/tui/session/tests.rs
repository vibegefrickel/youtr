//! Session tests: downloads, marks, messages and the saved files.

use std::{collections::HashSet, path::Path};

use chrono::Utc;
use crossterm::event::KeyEvent;

use super::*;
use crate::{
    http::server::{Reply, Server},
    model::ChannelId,
    tui::{
        app::{Command, Pane, Running, tests::feed},
        keys::Action,
    },
};

const FEED: &[u8] = include_bytes!("../../feed/fixtures/feed.xml");

/// Writes empty files into the download directory of the session.
fn files(session: &Session, names: &[&str]) -> PathBuf {
    let dir = session.download_dir();
    std::fs::create_dir_all(&dir).unwrap();
    for name in names {
        std::fs::write(dir.join(name), b"").unwrap();
    }
    dir
}

fn press(session: &mut Session, character: char) {
    let key = KeyEvent::new(KeyCode::Char(character), KeyModifiers::NONE);
    assert!(!session.on_event(&Event::Key(key)));
}

/// A session on a tempdir. `with_channel` follows the channel `UC1`.
fn session(root: &Path, with_channel: bool) -> Session {
    wired(root, with_channel).0
}

/// The session and the receiver of the messages of its tasks.
fn wired(root: &Path, with_channel: bool) -> (Session, mpsc::UnboundedReceiver<Msg>) {
    let paths = Paths::below(root, root.to_path_buf());
    let channels = with_channel
        .then(|| feed("UC1", "One", 2, 1).channel)
        .into_iter()
        .collect();
    let (tx, messages) = mpsc::unbounded_channel();
    // Programs that do not exist, so no test starts yt-dlp or mpv by accident.
    let config = Config {
        mpv: root.join("no-mpv").display().to_string(),
        yt_dlp: root.join("no-yt-dlp").display().to_string(),
        ..Config::default()
    };
    let session = Session::new(config, paths, channels, Store::default(), tx);
    (session, messages)
}

/// An executable shell script in `dir`. Returns its path for a config value.
fn script(dir: &Path, name: &str, body: &str) -> String {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path.display().to_string()
}

async fn next(messages: &mut mpsc::UnboundedReceiver<Msg>) -> Msg {
    tokio::time::timeout(std::time::Duration::from_secs(20), messages.recv())
        .await
        .unwrap()
        .unwrap()
}

fn mouse(kind: MouseEventKind) -> Event {
    Event::Mouse(crossterm::event::MouseEvent {
        kind,
        column: 1,
        row: 1,
        modifiers: KeyModifiers::NONE,
    })
}

#[tokio::test]
async fn enter_plays_a_file_or_queues_the_download() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    session.on_message(Msg::FeedFetched(feed("UC1", "One", 2, 1)));
    files(&session, &["One video 0 [UC1-0].mp4"]);
    session.open(VideoId::new("UC1-0"));
    assert!(session.app.downloaded.contains(&VideoId::new("UC1-0")));
    assert!(session.app.queue.is_empty());
    let error = session.app.status.error.take().unwrap_or_default();
    assert!(error.starts_with("mpv: "), "the play runs: {error}");
    session.open(VideoId::new("UC1-1"));
    assert_eq!(session.app.queue, [VideoId::new("UC1-1")]);
    assert_eq!(session.app.play_after, Some(VideoId::new("UC1-1")));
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
        session.app.downloads = vec![running(&video)];
        session.on_message(Msg::DownloadDone {
            video,
            path: folder.join(names[index]),
        });
    };
    session.app.request_download(VideoId::new("UC1-0"));
    done(&mut session, 0);
    assert_eq!(session.app.play_after, None);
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
    assert_eq!(session.app.downloaded, downloaded);
}

#[test]
fn shift_w_then_y_marks_the_entry_and_erases_only_its_files() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    session.on_message(Msg::FeedFetched(feed("UC1", "One", 3, 1)));
    session.app.store.watched.insert(VideoId::new("UC1-2"));
    let names = ["a [UC1-0].mp4", "c [UC1-2].mp4", "notes.txt"];
    let folder = files(&session, &names);
    session.scan_downloads();
    press(&mut session, 'W');
    assert_eq!(
        session.app.status.question.as_deref(),
        Some("mark 2 videos as watched and erase 1 file? y/n")
    );
    press(&mut session, 'y');
    assert_eq!(session.app.status.question, None);
    assert!(!folder.join(names[0]).exists());
    assert!(folder.join(names[1]).exists() && folder.join(names[2]).exists());
    let watched = Store::load(&session.paths).unwrap().watched;
    assert!(
        ["UC1-0", "UC1-1", "UC1-2"]
            .iter()
            .all(|id| watched.contains(&VideoId::new(*id)))
    );
}

#[test]
fn w_deletes_only_the_file_of_the_watched_video() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    session.on_message(Msg::FeedFetched(feed("UC1", "One", 2, 1)));
    let names = [
        "One video 0 [UC1-0].mp4",
        "One video 0 [UC1-0].webp",
        "One video 1 [UC1-1].mp4",
        "notes.txt",
    ];
    let folder = files(&session, &names);
    session.scan_downloads();
    session.app.pane = Pane::Videos;
    press(&mut session, 'w');
    let video = VideoId::new("UC1-0");
    assert!(!folder.join(names[0]).exists());
    assert!(names[1..].iter().all(|name| folder.join(name).exists()));
    assert_eq!(
        session.app.downloaded,
        HashSet::from([VideoId::new("UC1-1")])
    );
    assert!(
        Store::load(&session.paths)
            .unwrap()
            .watched
            .contains(&video)
    );
    assert!(session.app.queue.is_empty());
    press(&mut session, 'w');
    assert_eq!(session.app.queue, [video], "the unmark queues it again");
}

#[test]
fn a_refresh_round_merges_and_saves_at_its_end() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    session.on_message(Msg::FeedFetched(feed("UC1", "One", 2, 1)));
    assert_eq!(session.app.videos().len(), 2);
    assert!(Store::load(&session.paths).unwrap().feeds.is_empty());
    session.on_message(Msg::RefreshDone);
    let saved = Store::load(&session.paths).unwrap();
    assert_eq!(saved.feeds.len(), 1);
}

#[test]
fn a_quit_during_a_round_saves_the_feeds() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    session.app.refreshing = true;
    session.on_message(Msg::FeedFetched(feed("UC1", "One", 2, 1)));
    let key = KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE);
    assert!(session.on_event(&Event::Key(key)));
    assert_eq!(Store::load(&session.paths).unwrap().feeds.len(), 1);
}

#[test]
fn a_video_that_is_not_out_yet_leaves_the_grid_and_the_queue() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    session.on_message(Msg::FeedFetched(feed("UC1", "One", 2, 1)));
    session.app.downloads = vec![running(&VideoId::new("UC1-0"))];
    session.on_message(Msg::NotOutYet {
        video: VideoId::new("UC1-0"),
    });
    assert!(session.app.downloads.is_empty());
    assert_eq!(session.app.videos().len(), 1);
    assert_eq!(session.app.status.text, "\"One video 0\" is not out yet");
    session.app.rebuild_queue(7, Utc::now());
    assert!(!session.app.queue.contains(&VideoId::new("UC1-0")));
}

#[test]
fn the_grid_size_survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let mut first = session(dir.path(), true);
    press(&mut first, '-');
    assert_eq!(View::load(&first.paths).grid_columns, Some(3));
    let again = session(dir.path(), true);
    assert_eq!(again.app.columns, 3);
    press(&mut first, '0');
    assert_eq!(
        View::load(&first.paths),
        View::default(),
        "the config size needs no entry"
    );
}

#[test]
fn messages_set_the_status_line() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    session.on_message(Msg::FeedFetched(feed("UC1", "One", 1, 1)));
    session.on_message(Msg::FeedFailed {
        channel: ChannelId::new("UC1"),
        error: "timeout".to_owned(),
    });
    assert_eq!(session.app.status.left(0), "One: timeout");
    session.app.status.error = None;
    session.app.refreshing = true;
    session.on_message(Msg::RefreshDone);
    assert!(!session.app.refreshing);
    assert!(session.app.status.left(0).starts_with("refreshed "));
    session.on_message(Msg::PlayerExited {
        video: VideoId::new("UC1-0"),
        success: false,
    });
    assert_eq!(session.app.status.left(0), "mpv failed");
}

#[test]
fn a_download_shows_its_progress_and_ends() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    session.on_message(Msg::FeedFetched(feed("UC1", "One", 1, 1)));
    let video = VideoId::new("UC1-0");
    session.app.downloads = vec![running(&video)];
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
    assert!(session.app.downloads.is_empty());
    assert!(session.app.downloaded.contains(&video));
    assert!(!session.app.store.watched.contains(&video));
    assert_eq!(session.app.status.left(0), "downloaded \"One video 0\"");
}

#[test]
fn an_empty_channel_list_names_the_import() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), false);
    assert!(!session.start_round());
    assert!(!session.app.refreshing);
    assert_eq!(session.app.status.left(0), NO_CHANNELS);
}

#[test]
fn a_pointer_move_needs_no_draw() {
    let mouse = |kind| {
        Event::Mouse(crossterm::event::MouseEvent {
            kind,
            column: 1,
            row: 1,
            modifiers: KeyModifiers::NONE,
        })
    };
    assert!(!changes_screen(&mouse(MouseEventKind::Moved)));
    assert!(!changes_screen(&Event::FocusLost));
    assert!(changes_screen(&mouse(MouseEventKind::ScrollDown)));
    assert!(changes_screen(&Event::Resize(80, 24)));
    let key = KeyEvent::new(KeyCode::Char('j'), KeyModifiers::NONE);
    assert!(changes_screen(&Event::Key(key)));
}

#[test]
fn ctrl_c_quits_also_during_the_filter_input() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    press(&mut session, '/');
    press(&mut session, 'q');
    assert_eq!(session.app.filter, "q", "q goes into the filter");
    let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
    assert!(session.on_event(&Event::Key(ctrl_c)));
}

#[tokio::test]
async fn a_running_avatar_pass_starts_no_second_one() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    let running = tokio::spawn(std::future::pending::<()>());
    let id = running.id();
    session.avatars = Some(running);
    session.fetch_avatars(vec![ChannelId::new("UC1")]);
    assert_eq!(session.avatars.as_ref().map(JoinHandle::id), Some(id));
}

#[tokio::test]
async fn a_refresh_round_fetches_the_feeds_and_the_avatars_of_the_site() {
    crate::install_tls_provider();
    let page = "<meta property=\"og:image\" content=\"https://yt3.example/a=s900-c\">";
    let server = Server::start(vec![
        ("playlist_id=UULF1", Reply::ok(FEED)),
        ("/channel/UC1", Reply::ok(page)),
    ])
    .await;
    let dir = tempfile::tempdir().unwrap();
    let (mut session, mut messages) = wired(dir.path(), true);
    session.site = server.base().to_owned();
    session.app.store.sync_channels(&session.channels);
    assert!(!session.run(Some(Command::Refresh)));
    assert!(session.app.refreshing);
    assert_eq!(session.app.status.left(0), "refreshing…");
    while session.app.refreshing || session.app.store.channels_without_avatar().len() == 1 {
        let message = next(&mut messages).await;
        session.on_message(message);
    }
    assert_eq!(session.app.store.feeds.len(), 1);
    assert_eq!(Store::load(&session.paths).unwrap().feeds.len(), 1);
    let saved = Store::load(&session.paths).unwrap();
    assert_eq!(
        saved.feeds[0].channel.avatar_url.as_deref(),
        Some("https://yt3.example/a=s88-c")
    );
}

#[tokio::test]
async fn a_failed_feed_shows_the_name_and_the_error() {
    crate::install_tls_provider();
    let server = Server::start(vec![("playlist_id=", Reply::status(500))]).await;
    let dir = tempfile::tempdir().unwrap();
    let (mut session, mut messages) = wired(dir.path(), true);
    session.site = server.base().to_owned();
    assert!(session.start_round());
    let Msg::FeedFailed { channel, error } = next(&mut messages).await else {
        panic!("expected a failed feed");
    };
    session.on_message(Msg::FeedFailed { channel, error });
    let error = session.app.status.error.clone().unwrap();
    assert!(
        error.starts_with("UC1: ") && error.contains("500"),
        "{error}"
    );
    assert!(matches!(next(&mut messages).await, Msg::RefreshDone));
}

#[tokio::test]
async fn a_download_reports_its_progress_and_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let (mut session, mut messages) = wired(dir.path(), true);
    session.on_message(Msg::FeedFetched(feed("UC1", "One", 2, 1)));
    let folder = files(&session, &["One video 0 [UC1-0].mp4"]);
    let file = folder.join("One video 0 [UC1-0].mp4");
    session.config.yt_dlp = script(
        dir.path(),
        "yt-dlp",
        &format!("echo 'youtr-progress  50.0% x'\necho '{}'", file.display()),
    );
    session.app.request_download(VideoId::new("UC1-1"));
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
    session.config.yt_dlp = script(dir.path(), "yt-dlp", "echo 'youtr-status is_upcoming'");
    session.app.request_download(VideoId::new("UC1-0"));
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
    session.config.yt_dlp = script(dir.path(), "yt-dlp", "echo 'ERROR: boom' >&2\nexit 1");
    session.app.request_download(VideoId::new("UC1-0"));
    assert!(session.start_next_download());
    let message = next(&mut messages).await;
    assert!(matches!(&message, Msg::DownloadFailed { error, .. } if error.contains("boom")));
    session.on_message(message);
    assert!(session.app.downloads.is_empty());
    assert!(session.app.failed.contains(&VideoId::new("UC1-0")));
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
async fn mpv_ending_well_or_badly_sets_the_status() {
    let dir = tempfile::tempdir().unwrap();
    let (mut session, mut messages) = wired(dir.path(), true);
    session.on_message(Msg::FeedFetched(feed("UC1", "One", 2, 1)));
    files(&session, &["a [UC1-0].mp4"]);
    for (body, text) in [("exit 0", "mpv ended"), ("exit 1", "mpv failed")] {
        session.config.mpv = script(dir.path(), "mpv", body);
        assert!(!session.run(Some(Command::Open(VideoId::new("UC1-0")))));
        assert_eq!(session.app.status.left(0), "playing \"One video 0\"");
        let message = next(&mut messages).await;
        assert!(matches!(message, Msg::PlayerExited { .. }));
        session.on_message(message);
        assert_eq!(session.app.status.left(0), text);
    }
}

#[tokio::test]
async fn a_stream_pipes_yt_dlp_into_mpv() {
    let dir = tempfile::tempdir().unwrap();
    let (mut session, mut messages) = wired(dir.path(), true);
    session.on_message(Msg::FeedFetched(feed("UC1", "One", 2, 1)));
    let sink = dir.path().join("stream");
    session.config.yt_dlp = script(dir.path(), "yt-dlp", "echo streamed");
    session.config.mpv = script(dir.path(), "mpv", &format!("cat > {}", sink.display()));
    assert!(!session.run(Some(Command::Stream(VideoId::new("UC1-1")))));
    assert_eq!(session.app.status.left(0), "streaming \"One video 1\"");
    assert!(matches!(
        next(&mut messages).await,
        Msg::PlayerExited { success: true, .. }
    ));
    assert_eq!(std::fs::read_to_string(sink).unwrap(), "streamed\n");
}

#[tokio::test]
async fn a_stream_without_yt_dlp_shows_the_error() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    assert!(!session.run(Some(Command::Stream(VideoId::new("UC1-1")))));
    assert!(
        session
            .app
            .status
            .error
            .as_deref()
            .unwrap()
            .contains("no-yt-dlp")
    );
}

#[test]
fn the_browser_and_the_clipboard_get_the_url() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    let (opened, copied) = (dir.path().join("opened"), dir.path().join("copied"));
    session.helpers.open = script(
        dir.path(),
        "open",
        &format!("echo \"$1\" > {}", opened.display()),
    );
    session.helpers.copy = script(dir.path(), "pbcopy", &format!("cat > {}", copied.display()));
    assert!(!session.run(Some(Command::Browse("https://a/b".into()))));
    assert_eq!(session.app.status.left(0), "opened https://a/b");
    assert!(!session.run(Some(Command::Copy("https://a/c".into()))));
    assert_eq!(session.app.status.left(0), "copied https://a/c");
    assert_eq!(std::fs::read_to_string(opened).unwrap(), "https://a/b\n");
    assert_eq!(std::fs::read_to_string(copied).unwrap(), "https://a/c");
}

#[test]
fn a_failing_helper_shows_the_error() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    session.helpers.open = script(dir.path(), "open", "exit 1");
    session.helpers.copy = dir.path().join("none").display().to_string();
    session.run(Some(Command::Browse("https://a/b".into())));
    assert!(
        session
            .app
            .status
            .error
            .as_deref()
            .unwrap()
            .contains("failed")
    );
    session.run(Some(Command::Copy("https://a/c".into())));
    assert!(
        session
            .app
            .status
            .error
            .as_deref()
            .unwrap()
            .starts_with("run ")
    );
}

#[test]
fn a_quit_outside_a_round_saves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    session.on_message(Msg::FeedFetched(feed("UC1", "One", 2, 1)));
    assert!(session.run(Some(Command::Quit)));
    assert!(Store::load(&session.paths).unwrap().feeds.is_empty());
    assert!(!session.run(None));
}

#[test]
fn a_mark_command_saves_the_watched_list() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    session.on_message(Msg::FeedFetched(feed("UC1", "One", 2, 1)));
    session.app.store.watched.insert(VideoId::new("UC1-0"));
    session.run(Some(Command::Marked {
        video: VideoId::new("UC1-0"),
        watched: true,
    }));
    assert!(
        Store::load(&session.paths)
            .unwrap()
            .watched
            .contains(&VideoId::new("UC1-0"))
    );
    session.app.store.watched.remove(&VideoId::new("UC1-0"));
    session.run(Some(Command::Marked {
        video: VideoId::new("UC1-0"),
        watched: false,
    }));
    assert!(
        !Store::load(&session.paths)
            .unwrap()
            .watched
            .contains(&VideoId::new("UC1-0"))
    );
    assert!(session.app.queue.contains(&VideoId::new("UC1-0")));
}

#[test]
fn a_failed_save_shows_the_error_and_the_tui_goes_on() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    std::fs::write(&session.paths.cache_dir, b"a file, not a directory").unwrap();
    session.on_message(Msg::RefreshDone);
    assert!(
        session
            .app
            .status
            .error
            .as_deref()
            .unwrap()
            .starts_with("save: ")
    );
}

#[test]
fn a_failed_view_save_shows_the_error() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    std::fs::write(&session.paths.state_dir, b"a file, not a directory").unwrap();
    press(&mut session, '-');
    let error = session.app.status.error.clone().unwrap();
    assert!(error.starts_with("save the grid size: "), "{error}");
}

#[test]
fn a_file_that_cannot_go_shows_the_error_and_stays_listed() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    let video = VideoId::new("UC1-0");
    session.app.downloaded.insert(video.clone());
    session.delete_file(&video, &dir.path().join("gone.mp4"));
    assert!(
        session
            .app
            .status
            .error
            .as_deref()
            .unwrap()
            .starts_with("delete ")
    );
    assert!(session.app.downloaded.contains(&video));
}

#[test]
fn events_without_an_action_change_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    session.app.status.error = Some("kept".into());
    assert!(!session.on_event(&Event::Resize(100, 40)));
    assert!(!session.on_event(&Event::FocusGained));
    assert!(!session.on_event(&mouse(MouseEventKind::Moved)));
    let function_key = KeyEvent::new(KeyCode::F(5), KeyModifiers::NONE);
    assert!(!session.on_event(&Event::Key(function_key)));
    assert_eq!(session.app.status.error.as_deref(), Some("kept"));
}

#[test]
fn a_mouse_click_or_wheel_clears_the_error_and_reaches_the_app() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    session.app.status.error = Some("old".into());
    let click = mouse(MouseEventKind::Down(crossterm::event::MouseButton::Left));
    assert!(!session.on_event(&click));
    assert_eq!(session.app.status.error, None);
    session.app.status.error = Some("old".into());
    assert!(!session.on_event(&mouse(MouseEventKind::ScrollDown)));
    assert_eq!(session.app.status.error, None);
}

#[test]
fn a_key_clears_the_error_of_the_status_line() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    session.app.status.error = Some("old".into());
    press(&mut session, 'j');
    assert_eq!(session.app.status.error, None);
}

#[test]
fn the_filter_input_takes_the_keys_until_enter() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    session.on_message(Msg::FeedFetched(feed("UC1", "One", 2, 1)));
    press(&mut session, '/');
    press(&mut session, 'x');
    assert_eq!(session.app.filter, "x");
    let enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
    assert!(!session.on_event(&Event::Key(enter)));
    assert!(!session.app.filtering);
}

#[test]
fn a_missing_download_dir_scans_as_empty() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    session.scan_downloads();
    assert!(session.app.downloaded.is_empty());
}

#[test]
fn a_thumbnail_message_changes_no_state() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    session.on_message(Msg::ThumbReady { key: "a".into() });
    session.on_message(Msg::ThumbFailed {
        key: "a".into(),
        error: "x".into(),
    });
    assert_eq!(session.app.status.error, None);
}

/// A running download without a percent yet.
fn running(video: &VideoId) -> Running {
    Running {
        video: video.clone(),
        percent: None,
    }
}

#[tokio::test]
async fn several_downloads_run_at_once_up_to_the_config() {
    let dir = tempfile::tempdir().unwrap();
    let (mut session, _messages) = wired(dir.path(), true);
    session.on_message(Msg::FeedFetched(feed("UC1", "One", 4, 1)));
    session.config.yt_dlp = script(dir.path(), "yt-dlp", "sleep 30");
    session.config.parallel_downloads = 3;
    for index in 0..4 {
        session
            .app
            .request_download(VideoId::new(format!("UC1-{index}")));
    }
    assert!(session.start_next_download());
    assert_eq!(session.app.downloads.len(), 3);
    assert_eq!(session.download_tasks.len(), 3);
    assert_eq!(
        session.app.status.left(session.app.queue.len()),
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
    session.config.yt_dlp = script(dir.path(), "yt-dlp", "sleep 30");
    session.app.request_download(VideoId::new("UC1-0"));
    assert!(session.start_next_download());
    session.app.apply(Action::Downloads);
    let command = session.app.apply(Action::Cancel);
    assert_eq!(
        command,
        Some(Command::CancelDownload(VideoId::new("UC1-0")))
    );
    assert!(!session.run(command));
    assert!(session.download_tasks.is_empty());
    assert!(session.app.downloads.is_empty());
    assert_eq!(session.app.status.progress, None);
    assert_eq!(session.app.status.text, "cancelled \"One video 0\"");
    let partial = folder.join("One video 0 [UC1-0].mp4.part");
    for _ in 0..50 {
        if !partial.exists() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(!partial.exists(), "the partial file is gone");
    assert!(
        messages.try_recv().is_err(),
        "a stopped download sends nothing"
    );
}

#[test]
fn the_clock_redraws_at_the_next_full_minute() {
    let at = |second, milli| {
        chrono::NaiveDate::from_ymd_opt(2025, 11, 5)
            .and_then(|date| date.and_hms_milli_opt(17, 42, second, milli))
            .unwrap()
    };
    let wait = |second, milli| until_next_minute(at(second, milli)).as_millis();
    assert_eq!(wait(0, 0), 60_000);
    assert_eq!(wait(30, 0), 30_000);
    assert_eq!(wait(59, 999), 1);
    // A leap second waits the shortest time and does not wrap.
    assert_eq!(wait(59, 1_500), 1);
}
