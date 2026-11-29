//! The loop: it draws first, then reads the events until a quit or the end of the reader.

use ratatui::{TerminalOptions, Viewport, backend::CrosstermBackend, layout::Rect};

use super::*;
use crate::terminal::answers::LateAnswerFilter;

/// A terminal of 100x30 cells that writes into `file`. The fixed viewport asks no real terminal
/// for its size.
fn screen(file: &Path) -> Terminal<CrosstermBackend<std::fs::File>> {
    let viewport = Viewport::Fixed(Rect::new(0, 0, 100, 30));
    let backend = CrosstermBackend::new(std::fs::File::create(file).unwrap());
    Terminal::with_options(backend, TerminalOptions { viewport }).unwrap()
}

/// One read of the reader thread with the key `Ctrl-c`.
fn ctrl_c() -> Filtered {
    let key = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
    LateAnswerFilter::new(LateAnswers::default()).read(Event::Key(key), Instant::now())
}

/// Runs the loop on a session with the channel `UC1` and without videos, so no picture loads.
/// The result and the bytes that the loop wrote come back.
async fn run(read: Option<io::Result<Filtered>>) -> (anyhow::Result<()>, String) {
    let dir = tempfile::tempdir().unwrap();
    let (mut session, messages) = wired(dir.path(), true);
    let (mut thumbs, _messages) = thumbs(dir.path());
    let (tx, events) = mpsc::unbounded_channel();
    if let Some(read) = read {
        tx.send(read).unwrap();
    } else {
        drop(tx);
    }
    let file = dir.path().join("screen");
    let mut terminal = screen(&file);
    let result = session
        .run_loop(&mut terminal, &mut thumbs, messages, events)
        .await;
    drop(terminal);
    let out = String::from_utf8_lossy(&std::fs::read(file).unwrap()).into_owned();
    (result, out)
}

#[tokio::test]
async fn the_loop_draws_first_and_ends_at_ctrl_c() {
    let (result, out) = run(Some(Ok(ctrl_c()))).await;
    result.unwrap();
    assert!(out.contains("no videos yet"), "the first frame: {out:?}");
}

#[tokio::test]
async fn the_loop_ends_when_the_reader_ends() {
    let (result, _) = run(None).await;
    result.unwrap();
}

#[tokio::test]
async fn a_read_error_ends_the_loop_with_the_error() {
    let error = io::Error::other("the terminal went away");
    let (result, _) = run(Some(Err(error))).await;
    let error = format!("{:#}", result.unwrap_err());
    assert!(error.starts_with("read the terminal"), "{error}");
}
