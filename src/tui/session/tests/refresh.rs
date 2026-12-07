//! The refresh rounds, the channel pages and the store saves.

use super::*;
use crate::model::{ChannelAbout, ChannelPage};

#[test]
fn a_refresh_round_merges_and_saves_at_its_end() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    session.on_message(Msg::FeedFetched(feed("UC1", "One", 2, 1)));
    assert_eq!(session.app.videos().len(), 2);
    assert!(Store::load(&session.paths).unwrap().feeds.is_empty());
    session.on_message(Msg::RefreshDone);
    let saved = Store::load(&session.paths).unwrap();
    assert_eq!(saved.feeds.len(), 1);
}

#[test]
fn a_quit_during_a_round_saves_the_feeds() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    session.app.refreshing = true;
    session.on_message(Msg::FeedFetched(feed("UC1", "One", 2, 1)));
    let key = KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE);
    assert!(session.on_event(&Event::Key(key)));
    assert_eq!(Store::load(&session.paths).unwrap().feeds.len(), 1);
}

#[test]
fn the_grid_size_survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let mut first = session(dir.path(), true);
    press(&mut first, '-');
    assert_eq!(View::load(&first.paths).grid_columns, Some(3));
    let again = session(dir.path(), true);
    assert_eq!(again.app.columns, 3);
    press(&mut first, '0');
    assert_eq!(
        View::load(&first.paths),
        View::default(),
        "the config size needs no entry"
    );
}

#[test]
fn an_empty_channel_list_names_the_import() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), false);
    assert!(!session.start_round());
    assert!(!session.app.refreshing);
    assert_eq!(session.app.status.left(0), NO_CHANNELS);
}

#[tokio::test]
async fn a_running_avatar_pass_starts_no_second_one() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    let running = tokio::spawn(std::future::pending::<()>());
    let id = running.id();
    session.avatars = Some(running);
    session.fetch_channel_pages(vec![ChannelId::new("UC1")]);
    assert_eq!(session.avatars.as_ref().map(JoinHandle::id), Some(id));
}

#[tokio::test]
async fn a_refresh_round_lists_the_videos_and_loads_the_channel_pages() {
    crate::install_tls_provider();
    let page = "<meta property=\"og:image\" content=\"https://yt3.example/a=s900-c\">";
    let server = Server::start(vec![("/channel/UC1", Reply::ok(page))]).await;
    let dir = tempfile::tempdir().unwrap();
    let (mut session, mut messages) = wired(dir.path(), true);
    session.site = server.base().to_owned();
    let list = "printf 'aaaaaaaaaaa\\t60\\tNA\\tNA\\t1600000000\\tOld video\\n'";
    session.config.yt_dlp = fake_program(dir.path(), "yt-dlp", list);
    session.app.store.sync_channels(&session.channels);
    assert!(!session.run(Some(Command::Refresh)));
    assert!(session.app.refreshing);
    assert_eq!(session.app.status.left(0), "refreshing…");
    while session.app.refreshing || session.app.store.channels_without_page().len() == 1 {
        let message = next(&mut messages).await;
        session.on_message(message);
    }
    assert_eq!(session.app.store.feeds.len(), 1);
    assert_eq!(session.app.store.feeds[0].videos.len(), 1);
    assert_eq!(Store::load(&session.paths).unwrap().feeds.len(), 1);
    let saved = Store::load(&session.paths).unwrap();
    assert_eq!(
        saved.feeds[0].channel.avatar_url.as_deref(),
        Some("https://yt3.example/a=s176-c")
    );
}

#[tokio::test]
async fn a_missing_yt_dlp_shows_the_name_and_the_install_hint() {
    let dir = tempfile::tempdir().unwrap();
    let (mut session, mut messages) = wired(dir.path(), true);
    assert!(session.start_round());
    let Msg::FeedFailed { channel, error } = next(&mut messages).await else {
        panic!("expected a failed list");
    };
    session.on_message(Msg::FeedFailed { channel, error });
    let error = session.app.status.error.clone().unwrap();
    assert!(
        error.starts_with("UC1: ") && error.contains("brew install yt-dlp"),
        "{error}"
    );
    assert!(matches!(next(&mut messages).await, Msg::RefreshDone));
}

#[test]
fn a_quit_outside_a_round_saves_too() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    session.on_message(Msg::FeedFetched(feed("UC1", "One", 2, 1)));
    assert!(session.run(Some(Command::Quit)));
    assert_eq!(Store::load(&session.paths).unwrap().feeds.len(), 1);
    assert!(!session.run(None));
}

#[test]
fn a_failed_save_shows_the_error_and_the_tui_goes_on() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    session.app.store.sync_channels(&session.channels);
    std::fs::write(&session.paths.cache_dir, b"a file, not a directory").unwrap();
    session.on_message(Msg::RefreshDone);
    assert!(
        session
            .app
            .status
            .error
            .as_deref()
            .unwrap()
            .starts_with("save: ")
    );
}

#[test]
fn a_failed_view_save_shows_the_error() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    std::fs::write(&session.paths.state_dir, b"a file, not a directory").unwrap();
    press(&mut session, '-');
    let error = session.app.status.error.clone().unwrap();
    assert!(error.starts_with("save the grid size: "), "{error}");
}

#[test]
fn the_avatar_of_the_channel_list_wins_over_the_channel_page() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    session.channels[0].avatar_url = Some("https://mine/avatar".to_owned());
    session.app.store.sync_channels(&session.channels);
    session.on_message(Msg::PageFound {
        channel: ChannelId::new("UC1"),
        page: ChannelPage {
            avatar_url: "https://yt3/page".to_owned(),
            about: ChannelAbout {
                handle: Some("@one".to_owned()),
                description: None,
            },
        },
    });
    let feed = &session.app.store.feeds[0];
    assert_eq!(
        feed.channel.avatar_url.as_deref(),
        Some("https://mine/avatar")
    );
    assert_eq!(
        feed.about
            .as_ref()
            .and_then(|about| about.handle.as_deref()),
        Some("@one")
    );
}

#[tokio::test]
async fn a_terminal_without_the_kitty_protocol_says_so_beside_the_first_round() {
    crate::install_tls_provider();
    let dir = tempfile::tempdir().unwrap();
    let (tx, _messages) = mpsc::unbounded_channel();
    let thumbs = ThumbCache::new(Start::without_kitty(), dir.path().join("thumbs"), tx, true);
    let (mut session, _session_messages) = wired(dir.path(), true);
    session.note_no_pictures(&thumbs);
    assert_eq!(session.app.status.left(0), NO_PICTURES);
    session.app.status.text.clear();
    assert!(session.start_round());
    session.note_no_pictures(&thumbs);
    assert_eq!(
        session.app.status.left(0),
        format!("{NO_PICTURES} · refreshing…")
    );
    let mut session = self::session(dir.path(), false);
    session.note_no_pictures(&thumbs);
    assert_eq!(
        session.app.status.left(0),
        format!("{NO_PICTURES} · {NO_CHANNELS}")
    );
    let kitty = ThumbCache::new(
        Start::for_kitty(frame::CellSize {
            width: 8,
            height: 16,
        }),
        dir.path().join("thumbs"),
        mpsc::unbounded_channel().0,
        true,
    );
    let mut session = self::session(dir.path(), false);
    session.note_no_pictures(&kitty);
    assert_eq!(session.app.status.left(0), NO_CHANNELS);
}

/// The failed load of an avatar.
fn dead_avatar(url: &str) -> Msg {
    Msg::ThumbFailed {
        key: "UC1-avatar".to_owned(),
        error: "404".to_owned(),
        dead_url: Some(url.to_owned()),
    }
}

#[test]
fn a_dead_avatar_url_leaves_the_store_so_the_page_loads_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    session.app.store.sync_channels(&session.channels);
    session.app.store.feeds[0].channel.avatar_url = Some("https://yt3/old".to_owned());
    assert!(!session.on_message(dead_avatar("https://yt3/other")));
    assert!(session.on_message(dead_avatar("https://yt3/old")));
    assert_eq!(session.app.store.feeds[0].channel.avatar_url, None);
    assert_eq!(
        session.app.store.channels_without_page(),
        [ChannelId::new("UC1")]
    );
}

#[test]
fn a_dead_avatar_of_the_channel_list_stays() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = session(dir.path(), true);
    session.channels[0].avatar_url = Some("https://mine/avatar".to_owned());
    session.app.store.sync_channels(&session.channels);
    assert!(!session.on_message(dead_avatar("https://mine/avatar")));
    assert_eq!(
        session.app.store.feeds[0].channel.avatar_url.as_deref(),
        Some("https://mine/avatar")
    );
}

#[tokio::test]
async fn a_round_that_ended_without_its_message_blocks_no_new_round() {
    let dir = tempfile::tempdir().unwrap();
    let (mut session, _messages) = wired(dir.path(), true);
    let dead = tokio::spawn(async {});
    while !dead.is_finished() {
        tokio::task::yield_now().await;
    }
    session.app.refreshing = true;
    session.round = Some(dead);
    assert!(
        session.start_round(),
        "a panic of the round must not block `r`"
    );
    assert!(!session.start_round(), "the new round blocks a second one");
}
