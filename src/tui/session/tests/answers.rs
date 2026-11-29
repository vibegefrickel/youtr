//! The answers of the self check. crossterm reads them as keys, and the loop hands them to the
//! pictures. The other keys reach the app in their order.

use ratatui::layout::Rect;

use super::*;
use crate::{
    pictures::kitty::answers::ANSWER_WAIT,
    terminal::{answers::LateAnswerFilter, start::Start},
    tui::Pictures as _,
};

const FIXTURE: &[u8] = include_bytes!("../../../thumbs/fixtures/thumbnail.jpg");
const NEVER: &str = "http://127.0.0.1:1/never";

/// The answer of the terminal for the picture 1 that it lost.
const LOST_ONE: &str = "\x1b_Gi=1,p=1;ENOENT: image not found\x1b\\";
/// An answer for a picture that youtr never sent.
const LOST_NINE: &str = "\x1b_Gi=9,p=1;ENOENT: image not found\x1b\\";

/// A cache with the self check on a Kitty terminal. Its files go into `dir`.
fn thumbs(dir: &Path) -> (ThumbCache, mpsc::UnboundedReceiver<Msg>) {
    crate::install_tls_provider();
    let (tx, messages) = mpsc::unbounded_channel();
    (
        ThumbCache::new(
            Start::for_kitty(frame::CellSize {
                width: 8,
                height: 16,
            }),
            dir.to_path_buf(),
            tx,
            true,
        ),
        messages,
    )
}

/// The key events that crossterm reads for `bytes`: an `ESC` makes the next key an Alt key.
fn keys(bytes: &str) -> Vec<Event> {
    let mut alt = false;
    let mut events = Vec::new();
    for character in bytes.chars() {
        if character == '\x1b' {
            alt = true;
            continue;
        }
        let modifiers = if alt {
            KeyModifiers::ALT
        } else {
            KeyModifiers::NONE
        };
        alt = false;
        events.push(Event::Key(KeyEvent::new(
            KeyCode::Char(character),
            modifiers,
        )));
    }
    events
}

/// Reads `events` as the loop does. When one of them needs a draw, the result is `true`.
fn input(
    session: &mut Session,
    thumbs: &mut ThumbCache,
    answer_keys: &mut LateAnswerFilter,
    events: Vec<Event>,
) -> bool {
    let now = Instant::now();
    events.into_iter().fold(false, |changed, event| {
        let read = answer_keys.read(event, now);
        let ControlFlow::Continue(draw) = session.on_input(thumbs, read) else {
            panic!("no event quits");
        };
        changed | draw
    })
}

/// Places the picture `a` and flushes the frame.
fn flush(thumbs: &mut ThumbCache) -> String {
    thumbs.place("a", Rect::new(0, 0, 8, 3));
    let mut out = Vec::new();
    thumbs.flush(&mut out).unwrap();
    String::from_utf8(out).unwrap()
}

/// A session in the filter input, so the order of the keys shows in the filter text.
fn filtering(root: &Path) -> Session {
    let mut session = session(root, true);
    session.on_message(Msg::FeedFetched(feed("UC1", "One", 2, 1)));
    press(&mut session, '/');
    session
}

#[tokio::test]
async fn an_answer_marks_a_picture_lost_and_the_next_flush_sends_it_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    let (mut thumbs, mut messages) = thumbs(dir.path());
    std::fs::write(dir.path().join("a.jpg"), FIXTURE).unwrap();
    assert!(thumbs.get("a", NEVER).is_none());
    assert!(matches!(next(&mut messages).await, Msg::ThumbReady { .. }));
    assert!(thumbs.get("a", NEVER).is_some());
    assert!(flush(&mut thumbs).contains("a=T,"));
    // The terminal keeps the placement, so the same frame sends nothing.
    assert_eq!(flush(&mut thumbs), "");

    let mut answer_keys = LateAnswerFilter::new(LateAnswers::default());
    let draw = input(&mut session, &mut thumbs, &mut answer_keys, keys(LOST_ONE));
    assert!(draw, "a lost picture needs a draw");
    assert!(thumbs.has_lost());
    assert_eq!(answer_keys.wait(Instant::now()), None, "no key waits");
    assert_eq!(session.app.status.error, None);

    let out = flush(&mut thumbs);
    assert!(out.contains("a=T,") && out.contains("i=1,"), "{out:?}");
    assert!(!thumbs.has_lost());
}

#[tokio::test]
async fn an_answer_for_an_unknown_picture_needs_no_draw() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    let (mut thumbs, _messages) = thumbs(dir.path());
    let mut answer_keys = LateAnswerFilter::new(LateAnswers::default());
    let draw = input(&mut session, &mut thumbs, &mut answer_keys, keys(LOST_NINE));
    assert!(!draw);
    assert!(!thumbs.has_lost());
}

#[tokio::test]
async fn a_key_between_two_answers_reaches_the_app_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = filtering(dir.path());
    let (mut thumbs, _messages) = thumbs(dir.path());
    let mut answer_keys = LateAnswerFilter::new(LateAnswers::default());
    let typed = format!("x{LOST_NINE}y{LOST_ONE}z");
    assert!(input(
        &mut session,
        &mut thumbs,
        &mut answer_keys,
        keys(&typed)
    ));
    assert_eq!(session.app.filter.text(), "xyz");
    assert_eq!(answer_keys.wait(Instant::now()), None);
}

#[tokio::test]
async fn a_lone_alt_underscore_comes_back_after_the_hold() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = filtering(dir.path());
    let (mut thumbs, _messages) = thumbs(dir.path());
    let mut answer_keys = LateAnswerFilter::new(LateAnswers::default());
    let start = Instant::now();
    let read = answer_keys.read(keys("\x1b_").remove(0), start);
    assert!(read.events.is_empty(), "the key can start an answer");
    assert_eq!(answer_keys.wait(start), Some(ANSWER_WAIT));
    assert!(
        answer_keys
            .release_stale(start + Duration::from_millis(10))
            .events
            .is_empty()
    );

    let read = answer_keys.release_stale(start + ANSWER_WAIT);
    assert_eq!(read.events, keys("\x1b_"));
    assert!(read.answers.is_empty());
    assert_eq!(
        session.on_input(&mut thumbs, read),
        ControlFlow::Continue(true)
    );
    assert_eq!(session.app.filter.text(), "_");
    assert_eq!(answer_keys.wait(start + ANSWER_WAIT), None);
}

#[tokio::test]
async fn a_backspace_gives_the_held_key_back_first() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = filtering(dir.path());
    let (mut thumbs, _messages) = thumbs(dir.path());
    let mut answer_keys = LateAnswerFilter::new(LateAnswers::default());
    let mut events = keys("\x1b_");
    events.push(Event::Key(KeyEvent::new(
        KeyCode::Backspace,
        KeyModifiers::NONE,
    )));
    assert!(input(&mut session, &mut thumbs, &mut answer_keys, events));
    // The `_` goes into the filter first, and the Backspace takes it out again.
    assert_eq!(session.app.filter.text(), "");
    assert!(session.app.filtering());
}

#[tokio::test]
async fn a_resize_inside_an_answer_lets_no_letter_through() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = filtering(dir.path());
    let (mut thumbs, _messages) = thumbs(dir.path());
    let mut answer_keys = LateAnswerFilter::new(LateAnswers::default());
    let mut events = keys(LOST_NINE);
    events.insert(5, Event::Resize(100, 40));
    events.insert(9, Event::FocusGained);
    assert!(input(&mut session, &mut thumbs, &mut answer_keys, events));
    assert_eq!(
        session.app.filter.text(),
        "",
        "the letters of the answer stay out"
    );
    assert_eq!(answer_keys.wait(Instant::now()), None, "the answer ended");
}

#[tokio::test]
async fn a_drawn_frame_sends_the_stand_in_through_the_cache() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    session.on_message(Msg::FeedFetched(feed("UC1", "One", 2, 1)));
    let (mut thumbs, _messages) = thumbs(dir.path());
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 30)).unwrap();
    let mut frame = |thumbs: &mut ThumbCache| {
        terminal
            .draw(|frame| draw::draw(frame, &mut session.app, thumbs))
            .unwrap();
        let mut out = Vec::new();
        thumbs.flush(&mut out).unwrap();
        String::from_utf8(out).unwrap()
    };
    // The thumbnails cannot load, so the icon stands in for each of them.
    let first = frame(&mut thumbs);
    assert!(first.contains("a=T,"), "{first:?}");
    // The icon stays in the cache, and the terminal keeps its placements.
    assert_eq!(frame(&mut thumbs), "");
}

#[tokio::test]
async fn ctrl_c_in_the_input_ends_the_loop() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    let (mut thumbs, _messages) = thumbs(dir.path());
    let key = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
    let read = LateAnswerFilter::new(LateAnswers::default()).read(Event::Key(key), Instant::now());
    assert_eq!(session.on_input(&mut thumbs, read), ControlFlow::Break(()));
}

#[tokio::test]
async fn a_burst_of_messages_costs_one_drain() {
    let dir = tempfile::tempdir().unwrap();
    let (mut session, mut messages) = wired(dir.path(), true);
    session
        .tx
        .send(Msg::FeedFetched(feed("UC1", "One", 2, 1)))
        .unwrap();
    let first = Msg::ThumbReady {
        key: "a".to_owned(),
    };
    assert!(session.drain_messages(first, &mut messages));
    assert_eq!(session.app.videos().len(), 2, "the queued feed arrived");
    messages.try_recv().unwrap_err();
}
