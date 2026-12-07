//! The `:` command line: Tab, Enter, Esc, `:help` and `:delete` with its question.

use super::*;

/// Types `text` into the command line, one key per character.
fn type_line(app: &mut App, text: &str) {
    for character in text.chars() {
        app.command_key(KeyEvent::new(KeyCode::Char(character), KeyModifiers::NONE));
    }
}

fn key(app: &mut App, code: KeyCode) -> Option<Command> {
    app.command_key(KeyEvent::new(code, KeyModifiers::NONE))
}

/// Two channels, with the cursor on `Two`.
fn two_channels() -> App {
    let mut store = Store::default();
    store.merge(feed("UC1", "One", 2, 1));
    store.merge(feed("UC2", "Two", 2, 2));
    let mut app = App::new(store, 2);
    app.apply(Action::Last);
    assert_eq!(app.selected_channel(), Some(&ChannelId::new("UC2")));
    app
}

#[test]
fn tab_completes_and_esc_closes_without_a_run() {
    let mut app = two_channels();
    app.apply(Action::CommandLine);
    assert_eq!(app.mode(), Mode::Command);
    type_line(&mut app, "he");
    key(&mut app, KeyCode::Tab);
    let Some(Overlay::Command(line)) = &app.overlay else {
        panic!("the command line is closed");
    };
    assert_eq!(line.field.text(), "help");
    assert_eq!(key(&mut app, KeyCode::Esc), None);
    assert_eq!(app.overlay, None);
}

#[test]
fn help_opens_the_help_of_the_commands() {
    let mut app = two_channels();
    app.apply(Action::CommandLine);
    type_line(&mut app, "help");
    assert_eq!(key(&mut app, KeyCode::Enter), None);
    assert_eq!(app.overlay, Some(Overlay::Commands));
    assert_eq!(app.mode(), Mode::Help);
    app.apply(Action::Down);
    assert_eq!(app.overlay, None, "any key closes it");
}

#[test]
fn an_unknown_command_or_a_bang_on_help_names_the_error() {
    let mut app = two_channels();
    for (line, error) in [
        ("nope", "unknown command: nope"),
        ("help!", "no ! for :help"),
    ] {
        app.apply(Action::CommandLine);
        type_line(&mut app, line);
        assert_eq!(key(&mut app, KeyCode::Enter), None);
        assert_eq!(app.status.error.as_deref(), Some(error));
        assert_eq!(app.overlay, None);
    }
}

#[test]
fn delete_asks_and_y_deletes_the_selected_channel() {
    let mut app = two_channels();
    app.apply(Action::CommandLine);
    type_line(&mut app, "delete");
    assert_eq!(key(&mut app, KeyCode::Enter), None);
    assert_eq!(
        app.status.question.as_deref(),
        Some("delete Two from channels.toml?")
    );
    assert_eq!(
        app.answer_question(true),
        Some(Command::DeleteChannel(ChannelId::new("UC2")))
    );
    assert_eq!(app.status.question, None);
}

#[test]
fn delete_keeps_the_channel_when_the_answer_is_no() {
    let mut app = two_channels();
    app.apply(Action::CommandLine);
    type_line(&mut app, "delete");
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.answer_question(false), None);
    assert_eq!(app.status.text, "nothing deleted");
}

#[test]
fn delete_bang_asks_nothing() {
    let mut app = two_channels();
    app.apply(Action::CommandLine);
    type_line(&mut app, "delete!");
    assert_eq!(
        key(&mut app, KeyCode::Enter),
        Some(Command::DeleteChannel(ChannelId::new("UC2")))
    );
    assert_eq!(app.overlay, None);
}

#[test]
fn delete_on_a_pinned_entry_deletes_nothing() {
    let mut app = two_channels();
    app.apply(Action::First);
    app.apply(Action::CommandLine);
    type_line(&mut app, "delete!");
    assert_eq!(key(&mut app, KeyCode::Enter), None);
    assert_eq!(app.status.text, "select a channel to delete");
}

#[test]
fn remove_channel_drops_the_feed_and_the_queue() {
    let mut app = two_channels();
    app.downloads.queue.push_back(VideoId::new("UC2-0"));
    app.downloads.queue.push_back(VideoId::new("UC1-0"));
    let kept = [Channel {
        id: ChannelId::new("UC1"),
        name: "One".into(),
        avatar_url: None,
    }];
    app.remove_channel(&kept, &ChannelId::new("UC2"));
    assert_eq!(app.order, [ChannelId::new("UC1")]);
    assert_eq!(
        app.video_cursor, 0,
        "the grid starts at the top, not at the end"
    );
    assert!(app.feed(&ChannelId::new("UC2")).is_none());
    assert_eq!(app.downloads.queue, [VideoId::new("UC1-0")]);
}
