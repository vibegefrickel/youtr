//! Tests of the yt-dlp list and the dates.

use std::{os::unix::fs::PermissionsExt, path::Path};

use super::*;
use crate::model::ChannelId;

/// An executable fake yt-dlp in `dir`: it prints `list` for a list run and `dates` for a
/// date run, and it writes its arguments to `calls`.
fn fake_yt_dlp(dir: &Path, list: &str, dates: &str) -> Config {
    let path = dir.join("yt-dlp");
    let calls = dir.join("calls");
    let body = format!(
        "#!/bin/sh\necho \"$@\" >> '{}'\ncase \"$*\" in\n  *--flat-playlist*) printf '{list}' ;;\n  *) printf '{dates}' ;;\nesac\n",
        calls.display()
    );
    std::fs::write(&path, body).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    Config {
        yt_dlp: path.display().to_string(),
        ..Config::default()
    }
}

fn channel() -> Channel {
    Channel {
        id: ChannelId::new("UC1"),
        name: "One".into(),
        avatar_url: None,
    }
}

#[tokio::test]
async fn the_list_and_the_dates_give_the_full_length_videos() {
    let dir = tempfile::tempdir().unwrap();
    let list = "aaaaaaaaaaa\\t1365.0\\tNA\\tNA\\tNA\\tNew video\\n\
                bbbbbbbbbbb\\tNA\\tpublic\\tnot_live\\tNA\\tKnown video\\n\
                ccccccccccc\\t600\\tNA\\tNA\\tNA\\tPremiere\\n\
                ddddddddddd\\t900\\tsubscriber_only\\tNA\\tNA\\tMembers\\n\
                eeeeeeeeeee\\t300\\tNA\\tNA\\t1600000000\\tOld video\\nnot an entry\\n";
    let dates = "aaaaaaaaaaa\\t1793640048\\tnot_live\\nccccccccccc\\tNA\\tis_upcoming\\n";
    let config = fake_yt_dlp(dir.path(), list, dates);
    let known_date = DateTime::from_timestamp(1_700_000_000, 0).unwrap();
    let known = HashMap::from([(VideoId::new("bbbbbbbbbbb"), known_date)]);
    let feed = fetch(&config, "https://site", &channel(), &known)
        .await
        .unwrap();
    let videos: Vec<_> = feed
        .videos
        .iter()
        .map(|video| (video.id.as_str(), video.title.as_str(), video.duration))
        .collect();
    assert_eq!(
        videos,
        [
            ("aaaaaaaaaaa", "New video", Some(1365)),
            ("bbbbbbbbbbb", "Known video", None),
            ("eeeeeeeeeee", "Old video", Some(300)),
        ],
        "the premiere has no date yet"
    );
    assert_eq!(feed.videos[1].published, known_date);
    assert_eq!(
        feed.videos[2].published.timestamp(),
        1_600_000_000,
        "an old video keeps the approximate date"
    );
    assert!(feed.fetched_at.is_some());
    let calls = std::fs::read_to_string(dir.path().join("calls")).unwrap();
    let calls: Vec<&str> = calls.lines().collect();
    assert!(
        calls[0].contains("https://site/channel/UC1/videos"),
        "{calls:?}"
    );
    assert!(
        calls[1].contains("embed/aaaaaaaaaaa") && calls[1].contains("embed/ccccccccccc"),
        "one date run for the new videos: {calls:?}"
    );
    assert!(
        !calls[1].contains("bbbbbbbbbbb"),
        "a known video costs no call"
    );
    assert!(
        !calls[1].contains("ddddddddddd"),
        "a members-only video costs no call"
    );
    assert!(
        !calls[1].contains("eeeeeeeeeee"),
        "an old video costs no call"
    );
}

#[tokio::test]
async fn known_videos_need_no_date_run() {
    let dir = tempfile::tempdir().unwrap();
    let config = fake_yt_dlp(dir.path(), "aaaaaaaaaaa\\t60\\tNA\\tNA\\tNA\\tOld\\n", "");
    let known = HashMap::from([(VideoId::new("aaaaaaaaaaa"), Utc::now())]);
    let feed = fetch(&config, "https://site", &channel(), &known)
        .await
        .unwrap();
    assert_eq!(feed.videos.len(), 1);
    let calls = std::fs::read_to_string(dir.path().join("calls")).unwrap();
    assert_eq!(calls.lines().count(), 1);
}

#[tokio::test]
async fn a_failing_or_missing_yt_dlp_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let config = Config {
        yt_dlp: dir.path().join("missing").display().to_string(),
        ..Config::default()
    };
    let error = fetch(&config, "https://site", &channel(), &HashMap::new())
        .await
        .unwrap_err();
    assert!(
        format!("{error:#}").contains("brew install yt-dlp"),
        "{error:#}"
    );
    let path = dir.path().join("yt-dlp");
    std::fs::write(
        &path,
        "#!/bin/sh\necho 'ERROR: This channel does not have a videos tab' >&2\nexit 1\n",
    )
    .unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    let config = Config {
        yt_dlp: path.display().to_string(),
        ..Config::default()
    };
    let error = fetch(&config, "https://site", &channel(), &HashMap::new())
        .await
        .unwrap_err();
    assert!(
        format!("{error:#}").contains("does not have a videos tab"),
        "{error:#}"
    );
}

#[test]
fn the_lines_parse_only_with_a_valid_id() {
    assert_eq!(parse_listed("short\t1\tNA\tNA\tNA\tx"), None);
    assert_eq!(parse_listed("aaaaaaaaaaa\t12\tNA\tNA\tNA"), None);
    assert_eq!(
        parse_listed("aaaaaaaaaaa\t12\tNA\tis_upcoming\tNA\tSoon"),
        None
    );
    assert_eq!(
        parse_listed("aaaaaaaaaaa\tNA\tpublic\tNA\t100\tA title\twith a tab"),
        Some(Listed {
            id: VideoId::new("aaaaaaaaaaa"),
            title: "A title\twith a tab".to_owned(),
            duration: None,
            approximate: DateTime::from_timestamp(100, 0),
        })
    );
    let dated = |line| {
        parse_details(line)
            .filter(|(_, details)| details.is_out())
            .and_then(|(_, details)| details.published)
    };
    assert_eq!(dated("aaaaaaaaaaa\tNA\tnot_live"), None);
    assert_eq!(dated("aaaaaaaaaaa\t100\tis_live"), None);
    assert!(dated("aaaaaaaaaaa\t100\twas_live").is_some());
    assert_eq!(parse_details("short\t100\tnot_live"), None);
    assert!(!is_video_id("aaaaaaaaaa!"));
}

#[tokio::test]
#[ignore = "calls youtube.com; run with `just test-online`"]
async fn lists_a_real_channel() {
    let channel = Channel {
        id: ChannelId::new("UCHnyfMqiRRG1u-2MsSQLbXA"),
        name: "Veritasium".into(),
        avatar_url: None,
    };
    let feed = fetch(
        &Config::default(),
        crate::model::YOUTUBE_URL,
        &channel,
        &HashMap::new(),
    )
    .await
    .unwrap();
    assert!(!feed.videos.is_empty());
    assert!(feed.videos.iter().all(|video| video.duration.is_some()));
}
