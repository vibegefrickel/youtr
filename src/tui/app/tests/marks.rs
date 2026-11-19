//! The watched mark, `W` and its question.

use super::*;

#[test]
fn w_toggles_the_watched_mark() {
    let mut app = grid(2);
    app.downloads.queue.push_back(VideoId::new("UC1-0"));
    app.downloads.play_after = Some(VideoId::new("UC1-0"));
    let marked = app.apply(Action::ToggleWatched);
    let video = VideoId::new("UC1-0");
    assert_eq!(
        marked,
        Some(Command::Marked {
            video: video.clone(),
            watched: true
        })
    );
    assert!(app.store.watched.contains(&video));
    assert!(app.downloads.queue.is_empty());
    assert_eq!(app.downloads.play_after, None);
    app.apply(Action::ToggleWatched);
    assert!(!app.store.watched.contains(&video));
    app.pane = Pane::Channels;
    assert_eq!(app.apply(Action::ToggleWatched), None);
}

#[test]
fn mark_all_asks_first_and_any_other_key_cancels() {
    let mut app = grid(3);
    app.store.watched.insert(VideoId::new("UC1-2"));
    app.downloads.files.insert(VideoId::new("UC1-0"));
    assert_eq!(app.apply(Action::MarkAllWatched), None);
    assert_eq!(
        app.status.question.as_deref(),
        Some("mark 2 videos as watched and erase 1 file?")
    );
    assert_eq!(app.apply(Action::Quit), None);
    assert_eq!(app.status.question, None);
    assert_eq!(app.store.watched.len(), 1);
    app.apply(Action::MarkAllWatched);
    let Some(Command::MarkedAll(videos)) = app.apply(Action::Yes) else {
        panic!("`y` confirms the marks");
    };
    assert_eq!(videos.len(), 2);
    assert_eq!(app.store.watched.len(), 3);
    app.apply(Action::MarkAllWatched);
    assert_eq!(app.status.question, None);
    assert_eq!(app.status.text, "no unwatched videos");
}

#[test]
fn mark_all_skips_the_videos_that_are_not_out_yet() {
    let mut app = grid(3);
    app.not_out_yet.insert(VideoId::new("UC1-0"));
    app.apply(Action::MarkAllWatched);
    assert_eq!(
        app.status.question.as_deref(),
        Some("mark 2 videos as watched?")
    );
    let Some(Command::MarkedAll(videos)) = app.apply(Action::Yes) else {
        panic!("`y` confirms the marks");
    };
    assert!(!videos.contains(&VideoId::new("UC1-0")));
}

#[test]
fn the_help_and_the_zoom_keys_cancel_a_question_too() {
    let mut app = grid(3);
    for action in [Action::Help, Action::ZoomOut] {
        app.apply(Action::MarkAllWatched);
        assert_eq!(app.apply(action), None);
        assert_eq!(app.overlay, None);
        assert_eq!(app.columns, 2);
    }
}
