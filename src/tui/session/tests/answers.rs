//! The answers of the self check: crossterm reads them as keys, the loop hands them to the
//! pictures, and the other keys reach the app in their order.

use ratatui::layout::Rect;
use ratatui_image::picker::{Picker, ProtocolType};

use super::*;
use crate::pictures::kitty::answers::ANSWER_WAIT;

const FIXTURE: &[u8] = include_bytes!("../../../thumbs/fixtures/thumbnail.jpg");
const NEVER: &str = "http://127.0.0.1:1/never";

/// The answer of the terminal for the picture 1 that it no longer holds.
const LOST_ONE: &str = "\x1b_Gi=1,p=1;ENOENT: image not found\x1b\\";
/// An answer for a picture that youtr never sent.
const LOST_NINE: &str = "\x1b_Gi=9,p=1;ENOENT: image not found\x1b\\";

/// A cache with the self check on a Kitty terminal. Its files go into `dir`.
#[expect(deprecated, reason = "the only constructor that needs no terminal")]
fn thumbs(dir: &Path) -> (ThumbCache, mpsc::UnboundedReceiver<Msg>) {
    crate::install_tls_provider();
    let (tx, messages) = mpsc::unbounded_channel();
    let mut picker = Picker::from_fontsize((8, 16).into());
    picker.set_protocol_type(ProtocolType::Kitty);
    (
        ThumbCache::new(picker, dir.to_path_buf(), tx, true),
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

/// Reads `events` as the loop does. Returns `true` when one of them needs a draw.
fn input(
    session: &mut Session,
    thumbs: &mut ThumbCache,
    answer_keys: &mut AnswerKeys,
    events: Vec<Event>,
) -> bool {
    let now = Instant::now();
    events.into_iter().fold(false, |changed, event| {
        let read = read_event(answer_keys, event, now);
        let ControlFlow::Continue(draw) = session.on_input(thumbs, read) else {
            panic!("no event quits");
        };
        changed | draw
    })
}

/// Places the picture `a` and flushes the frame.
fn flush(thumbs: &mut ThumbCache) -> String {
    thumbs.place_picture("a", Rect::new(0, 0, 8, 3));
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

    let mut answer_keys = AnswerKeys::default();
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
    let mut answer_keys = AnswerKeys::default();
    let draw = input(&mut session, &mut thumbs, &mut answer_keys, keys(LOST_NINE));
    assert!(!draw);
    assert!(!thumbs.has_lost());
}

#[tokio::test]
async fn a_key_between_two_answers_reaches_the_app_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = filtering(dir.path());
    let (mut thumbs, _messages) = thumbs(dir.path());
    let mut answer_keys = AnswerKeys::default();
    let typed = format!("x{LOST_NINE}y{LOST_ONE}z");
    assert!(input(
        &mut session,
        &mut thumbs,
        &mut answer_keys,
        keys(&typed)
    ));
    assert_eq!(session.app.filter, "xyz");
    assert_eq!(answer_keys.wait(Instant::now()), None);
}

#[tokio::test]
async fn a_lone_alt_underscore_comes_back_after_the_hold() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = filtering(dir.path());
    let (mut thumbs, _messages) = thumbs(dir.path());
    let mut answer_keys = AnswerKeys::default();
    let start = Instant::now();
    let read = answer_keys.read(keys("\x1b_").remove(0), start);
    assert!(read.events.is_empty(), "the key can start an answer");
    assert_eq!(answer_keys.wait(start), Some(ANSWER_WAIT));
    assert!(
        answer_keys
            .release_stale(start + Duration::from_millis(10))
            .is_empty()
    );

    let events = answer_keys.release_stale(start + ANSWER_WAIT);
    assert_eq!(events, keys("\x1b_"));
    let read = KeyRead {
        events,
        ..KeyRead::default()
    };
    assert_eq!(
        session.on_input(&mut thumbs, read),
        ControlFlow::Continue(true)
    );
    assert_eq!(session.app.filter, "_");
    assert_eq!(answer_keys.wait(start + ANSWER_WAIT), None);
}

#[tokio::test]
async fn a_backspace_gives_the_held_key_back_first() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = filtering(dir.path());
    let (mut thumbs, _messages) = thumbs(dir.path());
    let mut answer_keys = AnswerKeys::default();
    let mut events = keys("\x1b_");
    events.push(Event::Key(KeyEvent::new(
        KeyCode::Backspace,
        KeyModifiers::NONE,
    )));
    assert!(input(&mut session, &mut thumbs, &mut answer_keys, events));
    // The `_` goes into the filter first, and the Backspace takes it out again.
    assert_eq!(session.app.filter, "");
    assert!(session.app.filtering());
}

#[tokio::test]
async fn a_resize_inside_an_answer_lets_no_letter_through() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = filtering(dir.path());
    let (mut thumbs, _messages) = thumbs(dir.path());
    let mut answer_keys = AnswerKeys::default();
    let mut events = keys(LOST_NINE);
    events.insert(5, Event::Resize(100, 40));
    events.insert(9, Event::FocusGained);
    assert!(input(&mut session, &mut thumbs, &mut answer_keys, events));
    assert_eq!(session.app.filter, "", "the letters of the answer stay out");
    assert_eq!(answer_keys.wait(Instant::now()), None, "the answer ended");
}

#[tokio::test]
async fn the_hold_ends_after_its_wait_and_no_hold_never_ends() {
    let quick = Duration::from_millis(5);
    let ended = tokio::time::timeout(Duration::from_secs(5), hold_end(Some(quick))).await;
    assert!(ended.is_ok());
    let ended = tokio::time::timeout(Duration::from_millis(50), hold_end(None)).await;
    assert!(ended.is_err(), "without a hold the branch stays quiet");
}
