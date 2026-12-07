//! The URL keys, the filter, the help and the grid columns.

use super::*;

#[test]
fn o_and_y_hand_out_the_url_under_the_cursor() {
    let mut app = grid(2);
    assert_eq!(
        app.apply(Action::OpenInBrowser),
        Some(Command::Browse(
            "https://www.youtube-nocookie.com/embed/UC1-0".to_owned()
        ))
    );
    assert_eq!(
        app.apply(Action::Yes),
        Some(Command::Copy(
            "https://www.youtube-nocookie.com/embed/UC1-0".to_owned()
        ))
    );
    assert_eq!(
        app.apply(Action::Stream),
        Some(Command::Stream(VideoId::new("UC1-0")))
    );
    app.pane = Pane::Channels;
    assert_eq!(
        app.apply(Action::Yes),
        Some(Command::Copy(
            "https://www.youtube.com/channel/UC1".to_owned()
        ))
    );
    app.apply(Action::First);
    assert_eq!(app.apply(Action::OpenInBrowser), None);
}

#[test]
fn the_filter_narrows_the_channel_list_and_esc_clears_it() {
    let mut store = Store::default();
    store.merge(feed("a", "Rick Beato", 1, 1));
    store.merge(feed("b", "Steve Wallis", 1, 2));
    store.merge(feed("c", "Venus Theory", 1, 3));
    let mut app = App::new(store, 2);
    let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
    app.apply(Action::Filter);
    assert!(app.filtering());
    for character in "ST".chars() {
        app.filter_key(key(KeyCode::Char(character)));
    }
    assert_eq!(app.filter.text(), "ST");
    let names = |app: &App| -> Vec<String> {
        app.order
            .iter()
            .filter_map(|channel| app.feed(channel))
            .map(|feed| feed.channel.name.clone())
            .collect()
    };
    assert_eq!(names(&app), ["Steve Wallis"]);
    assert_eq!(app.selected_channel().map(ChannelId::as_str), Some("b"));
    app.filter_key(key(KeyCode::Backspace));
    assert_eq!(names(&app), ["Steve Wallis", "Venus Theory"]);
    app.filter_key(key(KeyCode::Char('q')));
    assert!(names(&app).is_empty());
    assert_eq!(app.channel_cursor, 0);
    app.filter_key(key(KeyCode::Backspace));
    app.filter_key(key(KeyCode::Enter));
    assert!(!app.filtering());
    assert_eq!(app.status.text, "filter: S · Esc clears");
    // An edit of the kept filter, then Esc: the note of the older text goes too.
    assert_eq!(app.apply(Action::Filter), None);
    app.filter_key(key(KeyCode::Char('t')));
    app.filter_key(key(KeyCode::Esc));
    assert_eq!(names(&app).len(), 3);
    assert_eq!(app.status.text, "", "the note of the older text goes");
    assert_eq!(app.apply(Action::Filter), None);
    app.filter_key(key(KeyCode::Char('S')));
    app.filter_key(key(KeyCode::Enter));
    app.apply(Action::Last);
    let chosen = app.selected_channel().cloned();
    assert!(chosen.is_some());
    assert_eq!(app.apply(Action::Back), None);
    assert_eq!(names(&app).len(), 3);
    assert_eq!(
        app.selected_channel(),
        chosen.as_ref(),
        "Esc keeps the selection"
    );
    assert_eq!(app.status.text, "", "the note goes with the filter");
    assert_eq!(app.apply(Action::Back), Some(Command::Quit));
}

#[test]
fn the_help_opens_with_a_question_mark_and_any_key_closes_it() {
    let mut app = grid(2);
    assert_eq!(app.apply(Action::Help), None);
    assert_eq!(app.mode(), Mode::Help);
    assert_eq!(
        app.apply(Action::Quit),
        None,
        "q closes the help and does not quit"
    );
    assert_ne!(app.mode(), Mode::Help);
    assert_eq!(app.apply(Action::Quit), Some(Command::Quit));
}

#[test]
fn plus_and_minus_change_the_columns_within_their_limits() {
    let mut app = grid(9);
    assert_eq!(app.apply(Action::ZoomIn), Some(Command::GridColumns(1)));
    assert_eq!(app.status.text, "1 column");
    assert_eq!(app.apply(Action::ZoomIn), None, "one column is the least");
    for _ in 0..10 {
        app.apply(Action::ZoomOut);
    }
    assert_eq!(app.columns, MAX_COLUMNS);
    assert_eq!(app.apply(Action::ZoomReset), Some(Command::GridColumns(2)));
    app.pane = Pane::Channels;
    assert_eq!(
        app.apply(Action::ZoomOut),
        Some(Command::GridColumns(3)),
        "both panes"
    );
}

#[test]
fn the_config_columns_stay_within_the_limits() {
    let app = App::new(Store::default(), 10);
    assert_eq!(
        (app.columns, app.default_columns),
        (MAX_COLUMNS, MAX_COLUMNS)
    );
    assert_eq!(App::new(Store::default(), 0).columns, 1);
}

#[test]
fn a_word_delete_in_the_filter_narrows_the_list_again() {
    let mut store = Store::default();
    store.merge(feed("a", "Rick Beato", 1, 1));
    store.merge(feed("b", "Steve Wallis", 1, 2));
    let mut app = App::new(store, 2);
    app.apply(Action::Filter);
    for character in "steve x".chars() {
        app.filter_key(KeyEvent::new(KeyCode::Char(character), KeyModifiers::NONE));
    }
    assert!(app.order.is_empty());
    app.filter_key(KeyEvent::new(KeyCode::Char('w'), KeyModifiers::CONTROL));
    assert_eq!(app.filter.text(), "steve ");
    assert_eq!(app.order.len(), 1);
    app.filter_key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
    assert_eq!(app.filter.text(), "");
    assert_eq!(app.order.len(), 2);
}

#[test]
fn ctrl_u_clears_the_whole_filter_from_the_middle() {
    let mut app = App::new(Store::default(), 2);
    app.apply(Action::Filter);
    for character in "steve".chars() {
        app.filter_key(KeyEvent::new(KeyCode::Char(character), KeyModifiers::NONE));
    }
    app.filter_key(KeyEvent::new(KeyCode::Left, KeyModifiers::NONE));
    app.filter_key(KeyEvent::new(KeyCode::Left, KeyModifiers::NONE));
    app.filter_key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
    assert_eq!(app.filter.text(), "");
}

#[test]
fn alt_and_a_letter_types_the_letter() {
    let mut app = App::new(Store::default(), 2);
    app.apply(Action::Filter);
    app.filter_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::ALT));
    assert_eq!(app.filter.text(), "x");
}

#[test]
fn ctrl_b_hides_the_channels_in_minimal_and_esc_shows_them_again() {
    use crate::tui::frame::Layout;
    let mut app = grid(2);
    app.pane = Pane::Channels;
    assert_eq!(app.apply(Action::ToggleList), None);
    assert!(!app.panes.list_shown());
    assert_eq!(app.panes.layout(), Layout::Minimal);
    assert_eq!(app.pane, Pane::Videos, "the videos take the focus");
    app.apply(Action::ToggleList);
    assert!(app.panes.list_shown());
    assert_eq!(app.panes.layout(), Layout::Maximal);

    app.apply(Action::ToggleList);
    app.apply(Action::Back);
    assert_eq!(app.pane, Pane::Channels);
    assert!(app.panes.list_shown(), "esc shows the channels again");
    assert_eq!(app.panes.layout(), Layout::Maximal);
}
