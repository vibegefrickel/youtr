//! Session tests: downloads, marks, messages and the saved files.

use std::{collections::HashSet, path::Path};

use chrono::Utc;
use crossterm::event::KeyEvent;

use super::*;
use crate::{
    model::ChannelId,
    tui::app::{Pane, tests::feed},
};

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
    let paths = Paths {
        config_dir: root.join("config"),
        cache_dir: root.join("cache"),
        state_dir: root.join("state"),
        home: root.to_path_buf(),
    };
    let channels = with_channel
        .then(|| feed("UC1", "One", 2, 1).channel)
        .into_iter()
        .collect();
    let (tx, _messages) = mpsc::unbounded_channel();
    // A program that does not exist, so no test starts mpv.
    let config = Config {
        mpv: root.join("no-mpv").display().to_string(),
        ..Config::default()
    };
    Session::new(config, paths, channels, Store::default(), tx)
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
        session.app.download = Some(video.clone());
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
    session.app.download = Some(VideoId::new("UC1-0"));
    session.on_message(Msg::NotOutYet {
        video: VideoId::new("UC1-0"),
    });
    assert_eq!(session.app.download, None);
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
    session.app.download = Some(video.clone());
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
    assert_eq!(session.app.download, None);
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
