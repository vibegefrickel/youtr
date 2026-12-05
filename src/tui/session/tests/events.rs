//! The terminal events, the messages of the tasks and the redraw clock.

use super::*;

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
    assert!(
        changes_screen(&Event::FocusGained),
        "the pictures go out again"
    );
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
    assert_eq!(session.app.filter.text(), "q", "q goes into the filter");
    let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
    assert!(session.on_event(&Event::Key(ctrl_c)));
}

#[test]
fn ctrl_c_quits_also_in_the_help_and_the_downloads_window() {
    let dir = tempfile::tempdir().unwrap();
    let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
    for (keys, mode) in [("?", Mode::Help), ("zd", Mode::Downloads)] {
        let mut session = session(dir.path(), true);
        keys.chars().for_each(|key| press(&mut session, key));
        assert_eq!(session.app.mode(), mode);
        assert!(session.on_event(&Event::Key(ctrl_c)));
    }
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
    assert_eq!(session.app.filter.text(), "x");
    let enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
    assert!(!session.on_event(&Event::Key(enter)));
    assert!(!session.app.filtering());
}

#[test]
fn a_thumbnail_message_changes_no_state() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    session.on_message(Msg::ThumbReady { key: "a".into() });
    session.on_message(Msg::ThumbFailed {
        key: "a".into(),
        error: "x".into(),
        dead_url: None,
    });
    assert_eq!(session.app.status.error, None);
}

#[test]
fn b_toggles_the_layout_of_the_run_and_the_config_keeps_its_value() {
    use crate::tui::frame::Layout;
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::below(dir.path(), dir.path().to_path_buf());
    let (tx, _messages) = mpsc::unbounded_channel();
    let config = Config {
        layout: Layout::Maximal,
        ..Config::default()
    };
    let mut session = Session::new(config, paths, Vec::new(), Store::default(), tx);
    assert_eq!(
        session.app.panes.layout(),
        Layout::Maximal,
        "the config sets the start"
    );
    press(&mut session, 'B');
    assert_eq!(session.app.panes.layout(), Layout::Minimal);
    assert_eq!(session.config.layout, Layout::Maximal);
    press(&mut session, 'B');
    assert_eq!(session.app.panes.layout(), Layout::Maximal);
    // The filter input takes `B` as a letter.
    press(&mut session, '/');
    press(&mut session, 'B');
    assert_eq!(
        (session.app.panes.layout(), session.app.filter.text()),
        (Layout::Maximal, "B")
    );
}

#[test]
fn a_key_without_an_action_closes_the_help() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    press(&mut session, '?');
    assert_eq!(session.app.mode(), Mode::Help);
    let mut release = KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE);
    release.kind = KeyEventKind::Release;
    assert!(!session.on_event(&Event::Key(release)));
    assert_eq!(session.app.mode(), Mode::Help, "a release keeps the help");
    session.app.status.error = Some("old error".to_owned());
    press(&mut session, 'x');
    assert_eq!(session.app.mode(), Mode::Normal);
    assert_eq!(
        session.app.status.error, None,
        "the close clears the error, as a key action does"
    );
}
