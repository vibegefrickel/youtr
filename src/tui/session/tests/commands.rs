//! mpv, the streams, the browser and the clipboard.

use super::*;

#[tokio::test]
async fn mpv_ending_well_or_badly_sets_the_status() {
    let dir = tempfile::tempdir().unwrap();
    let (mut session, mut messages) = wired(dir.path(), true);
    session.on_message(Msg::FeedFetched(feed("UC1", "One", 2, 1)));
    files(&session, &["a [UC1-0].mp4"]);
    for (body, text) in [("exit 0", "mpv ended"), ("exit 1", "mpv failed")] {
        session.config.mpv = fake_program(dir.path(), "mpv", body);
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
    session.config.yt_dlp = fake_program(dir.path(), "yt-dlp", "echo streamed");
    session.config.mpv = fake_program(dir.path(), "mpv", &format!("cat > {}", sink.display()));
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
    session.helpers.open = fake_program(
        dir.path(),
        "open",
        &format!("echo \"$2\" > {}", opened.display()),
    );
    session.helpers.copy =
        fake_program(dir.path(), "pbcopy", &format!("cat > {}", copied.display()));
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
    session.helpers.open = fake_program(dir.path(), "open", "exit 1");
    session.helpers.copy = dir.path().join("none").display().to_string();
    session.run(Some(Command::Browse("https://a/b".into())));
    assert!(
        session
            .app
            .status
            .error
            .as_deref()
            .unwrap()
            .contains("exited with status 1")
    );
    session.run(Some(Command::Copy("https://a/c".into())));
    assert!(
        session
            .app
            .status
            .error
            .as_deref()
            .unwrap()
            .contains("none: No such file")
    );
}

/// Types `:` and the line, then Enter, as the keys of the terminal.
fn command(session: &mut Session, line: &str) {
    press(session, ':');
    line.chars().for_each(|key| press(session, key));
    let enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
    assert!(!session.on_event(&Event::Key(enter)));
}

#[test]
fn delete_bang_cuts_the_channel_out_of_the_file_and_the_session() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    std::fs::create_dir_all(&session.paths.config_dir).unwrap();
    let file = session.paths.channels_file();
    std::fs::write(&file, "# mine\n[[channel]]\nid = \"UC1\"\nname = \"One\"\n").unwrap();
    session.on_message(Msg::FeedFetched(feed("UC1", "One", 2, 1)));
    session.app.apply(Action::Last);
    command(&mut session, "delete!");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "# mine\n");
    assert!(session.channels.is_empty());
    assert!(session.app.order.is_empty());
    assert_eq!(session.app.status.text, "deleted One");
    // A round that started before the delete sends the channel late: it stays gone.
    assert!(!session.on_message(Msg::FeedFetched(feed("UC1", "One", 2, 1))));
    assert!(session.app.feed(&ChannelId::new("UC1")).is_none());
}

#[test]
fn a_failed_delete_keeps_the_channel_and_names_the_error() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    session.on_message(Msg::FeedFetched(feed("UC1", "One", 2, 1)));
    session.app.apply(Action::Last);
    command(&mut session, "delete!");
    let error = session.app.status.error.clone().unwrap_or_default();
    assert!(error.contains("channels.toml"), "{error}");
    assert_eq!(session.channels.len(), 1);
    assert_eq!(session.app.order, [ChannelId::new("UC1")]);
}

#[test]
fn a_late_failure_of_a_deleted_channel_shows_no_error() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), false);
    let failed = Msg::FeedFailed {
        channel: ChannelId::new("UC1"),
        error: "gone".into(),
    };
    assert!(!session.on_message(failed));
    assert_eq!(session.app.status.error, None);
}
