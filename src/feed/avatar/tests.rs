//! Tests of the channel page: the avatar, the handle and the description.

use super::*;
use crate::{
    http::server::{Reply, Server},
    model::YOUTUBE_URL,
};

const PAGE: &str = "<meta property=\"og:image\" content=\"https://yt3.example/a=s900-c-k\">";

async fn avatars(server: &Server, ids: &[&str]) -> Vec<Msg> {
    crate::install_tls_provider();
    let (tx, mut rx) = mpsc::unbounded_channel();
    let channels = ids.iter().map(|id| ChannelId::new(*id)).collect();
    fetch_all(server.base(), channels, tx).await;
    let mut messages = Vec::new();
    while let Ok(message) = rx.try_recv() {
        messages.push(message);
    }
    messages
}

#[tokio::test]
async fn a_channel_page_gives_the_small_avatar() {
    let server = Server::start(vec![("/channel/UCa", Reply::ok(PAGE))]).await;
    let messages = avatars(&server, &["UCa"]).await;
    assert!(matches!(
        messages.as_slice(),
        [Msg::PageFound { channel, page }]
            if channel.as_str() == "UCa" && page.avatar_url == "https://yt3.example/a=s176-c-k"
    ));
}

#[tokio::test]
async fn a_failing_page_sends_nothing_and_the_others_still_load() {
    let server = Server::start(vec![
        ("/channel/UCgood", Reply::ok(PAGE)),
        ("/channel/UCbad", Reply::status(500)),
        ("/channel/UCplain", Reply::ok("<html>")),
    ])
    .await;
    let messages = avatars(&server, &["UCbad", "UCplain", "UCgood", "UCmissing"]).await;
    assert!(
        matches!(messages.as_slice(), [Msg::PageFound { channel, .. }] if channel.as_str() == "UCgood")
    );
}

#[tokio::test]
async fn no_channels_send_no_request() {
    let server = Server::start(Vec::new()).await;
    assert!(avatars(&server, &[]).await.is_empty());
    assert!(server.requests().is_empty());
}

#[tokio::test]
async fn the_fetch_stops_when_the_receiver_is_gone() {
    let server = Server::start(vec![("/channel/", Reply::ok(PAGE))]).await;
    crate::install_tls_provider();
    let (tx, rx) = mpsc::unbounded_channel();
    drop(rx);
    let channels = vec![ChannelId::new("UCa"), ChannelId::new("UCb")];
    let run = fetch_all(server.base(), channels, tx);
    tokio::time::timeout(Duration::from_secs(20), run)
        .await
        .unwrap();
    assert!(!server.requests().is_empty());
}

#[test]
fn the_og_image_gives_a_small_avatar() {
    let html = concat!(
        "<html><meta property=\"og:title\" content=\"x\">",
        "<meta property=\"og:image\" content=\"https://yt3.googleusercontent.com/ab=s900-c-k-c0x00ffffff-no-rj\">"
    );
    assert_eq!(
        avatar_url(html).as_deref(),
        Some("https://yt3.googleusercontent.com/ab=s176-c-k-c0x00ffffff-no-rj")
    );
}

#[test]
fn a_page_without_an_og_image_has_no_avatar() {
    assert_eq!(avatar_url("<html></html>"), None);
    assert_eq!(
        avatar_url("<meta property=\"og:image\" content=\"javascript:x\">"),
        None
    );
}

#[test]
fn the_metadata_gives_the_handle_and_the_description() {
    let html = concat!(
        "<script>var ytInitialData = {\"metadata\":{\"channelMetadataRenderer\":{",
        "\"title\":\"Tom\",\"description\":\"Hi, I'm Tom \\u0026 co.\\n\\nMore.\\n\",",
        "\"vanityChannelUrl\":\"http://www.youtube.com/@TomScottGo\",\"isFamilySafe\":true}},",
        "\"other\":{\"description\":\"not this\"}};</script>"
    );
    assert_eq!(
        about(html),
        ChannelAbout {
            handle: Some("@TomScottGo".to_owned()),
            description: Some("Hi, I'm Tom & co.\n\nMore.".to_owned()),
        }
    );
}

#[test]
fn a_page_without_metadata_or_with_odd_values_has_an_empty_about() {
    assert_eq!(about("<html></html>"), ChannelAbout::default());
    assert_eq!(
        about("\"channelMetadataRenderer\":{\"title\""),
        ChannelAbout::default()
    );
    let html = concat!(
        "\"channelMetadataRenderer\":{\"description\":\"  \",",
        "\"vanityChannelUrl\":\"http://www.youtube.com/@%E6%97\"}"
    );
    assert_eq!(about(html), ChannelAbout::default(), "a broken escape");
    assert_eq!(handle("http://www.youtube.com/channel/UC1"), None);
    assert_eq!(handle("http://www.youtube.com/@"), None);
    assert_eq!(handle("http://www.youtube.com/@a%2Fb"), None);
    assert_eq!(handle("http://www.youtube.com/@a%0A"), None);
    assert_eq!(handle("http://www.youtube.com/@a%zz"), None);
}

#[test]
fn a_percent_encoded_handle_reads_as_text() {
    assert_eq!(
        handle("http://www.youtube.com/@%E3%81%B2%E3%81%8B%E3%81%8D%E3%82%93").as_deref(),
        Some("@ひかきん")
    );
    assert_eq!(
        handle("http://www.youtube.com/@%EA%B9%80%EC%A7%84%EC%A7%9C").as_deref(),
        Some("@김진짜")
    );
}

#[test]
fn a_url_without_a_size_stays() {
    assert_eq!(resized("https://a/b=c"), "https://a/b=c");
    assert_eq!(resized("https://a/b=sx-y"), "https://a/b=sx-y");
}

#[tokio::test]
#[ignore = "calls youtube.com; run with `just test-online`"]
async fn fetches_a_real_channel_page() {
    crate::install_tls_provider();
    let client = crate::http::http_client(PAGE_TIMEOUT).unwrap();
    let page = fetch(
        &client,
        YOUTUBE_URL,
        &ChannelId::new("UCJquYOG5EL82sKTfH9aMA9Q"),
    )
    .await
    .unwrap();
    assert!(page.avatar_url.contains("=s176-"), "{page:?}");
    assert!(
        page.about
            .handle
            .is_some_and(|handle| handle.starts_with('@'))
    );
}
