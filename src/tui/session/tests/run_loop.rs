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
/// The result, the bytes that the loop wrote and whether the store saved come back. The loop gets
/// no shutdown.
async fn run(read: Option<io::Result<Filtered>>) -> (anyhow::Result<()>, String, bool) {
    let (tx, events) = mpsc::unbounded_channel();
    if let Some(read) = read {
        tx.send(read).unwrap();
    } else {
        drop(tx);
    }
    run_until(events, std::future::pending()).await
}

/// Runs the loop with these events and this shutdown, as `run` does.
async fn run_until(
    events: mpsc::UnboundedReceiver<io::Result<Filtered>>,
    shutdown: impl Future<Output = ()>,
) -> (anyhow::Result<()>, String, bool) {
    let dir = tempfile::tempdir().unwrap();
    let (mut session, messages) = wired(dir.path(), true);
    let (mut thumbs, _messages) = thumbs(dir.path());
    let file = dir.path().join("screen");
    let mut terminal = screen(&file);
    let result = session
        .run_loop(&mut terminal, &mut thumbs, messages, events, shutdown)
        .await;
    drop(terminal);
    let out = String::from_utf8_lossy(&std::fs::read(file).unwrap()).into_owned();
    (result, out, session.paths.watched_file().exists())
}

#[tokio::test]
async fn the_loop_draws_first_and_ends_at_ctrl_c() {
    let (result, out, saved) = run(Some(Ok(ctrl_c()))).await;
    result.unwrap();
    assert!(saved);
    assert!(out.contains("no videos yet"), "the first frame: {out:?}");
}

#[tokio::test]
async fn the_loop_ends_when_the_reader_ends() {
    let (result, _, saved) = run(None).await;
    result.unwrap();
    assert!(saved);
}

#[tokio::test]
async fn a_read_error_ends_the_loop_with_the_error() {
    let error = io::Error::other("the terminal went away");
    let (result, _, saved) = run(Some(Err(error))).await;
    let error = format!("{:#}", result.unwrap_err());
    assert!(error.starts_with("read the terminal"), "{error}");
    assert!(saved);
}

#[tokio::test]
async fn a_shutdown_saves_and_ends_the_loop() {
    let (_tx, events) = mpsc::unbounded_channel();
    let (result, out, saved) = run_until(events, std::future::ready(())).await;
    result.unwrap();
    assert!(out.contains("no videos yet"), "the first frame: {out:?}");
    assert!(saved);
}
