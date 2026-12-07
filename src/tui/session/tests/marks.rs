//! The watched marks and the video files that a mark erases.

use super::*;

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
        Some("mark 2 videos as watched and erase 1 file?")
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
fn an_unmapped_key_cancels_the_question() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    session.on_message(Msg::FeedFetched(feed("UC1", "One", 2, 1)));
    press(&mut session, 'W');
    assert!(session.app.question_view().is_some());
    press(&mut session, 'x');
    assert_eq!(session.app.question_view().map(|view| view.text), None);
    assert_eq!(session.app.status.text, "nothing marked");
    assert!(session.app.store.watched.is_empty());
}

#[test]
fn an_answer_clears_the_old_error() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    session.on_message(Msg::FeedFetched(feed("UC1", "One", 2, 1)));
    session.app.status.error = Some("download failed".to_owned());
    press(&mut session, 'W');
    press(&mut session, 'x');
    assert_eq!(session.app.status.error, None);
    assert_eq!(session.app.status.left(0), "nothing marked");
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
        "One video 0 [UC1-0].f399.mp4.part",
    ];
    let folder = files(&session, &names);
    session.scan_downloads();
    session.app.pane = Pane::Videos;
    press(&mut session, 'w');
    let video = VideoId::new("UC1-0");
    assert!(!folder.join(names[0]).exists());
    assert!(names[1..4].iter().all(|name| folder.join(name).exists()));
    assert!(
        !folder.join(names[4]).exists(),
        "the partial file of a quit goes"
    );
    assert_eq!(
        session.app.downloads.files,
        HashSet::from([VideoId::new("UC1-1")])
    );
    assert!(
        Store::load(&session.paths)
            .unwrap()
            .watched
            .contains(&video)
    );
    assert!(session.app.downloads.queue.is_empty());
    press(&mut session, 'w');
    assert_eq!(
        session.app.downloads.queue,
        [video],
        "the unmark queues it again"
    );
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
    assert!(
        !session.paths.feeds_file().exists(),
        "a mark writes only the watched file"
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
    assert!(session.app.downloads.queue.contains(&VideoId::new("UC1-0")));
}

#[test]
fn a_file_that_cannot_go_shows_the_error_and_stays_listed() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    let video = VideoId::new("UC1-0");
    session.app.downloads.files.insert(video.clone());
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
    assert!(session.app.downloads.files.contains(&video));
}

#[test]
fn a_missing_download_dir_scans_as_empty() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    session.scan_downloads();
    assert!(session.app.downloads.files.is_empty());
}

#[test]
fn w_stops_the_running_download_of_the_video() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    session.on_message(Msg::FeedFetched(feed("UC1", "One", 2, 1)));
    let video = VideoId::new("UC1-0");
    session.app.downloads.running.push(running(&video));
    session.app.pane = Pane::Videos;
    press(&mut session, 'w');
    assert!(!session.app.downloads.is_running(&video));
}
