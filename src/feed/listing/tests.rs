//! Tests of the yt-dlp list and the dates.

use std::path::Path;

use super::*;
use crate::{model::ChannelId, player::fake_program};

/// An executable fake yt-dlp in `dir`: it prints `list` for a list run and `dates` for a
/// date run, and it writes its arguments to `calls`.
fn fake_yt_dlp(dir: &Path, list: &str, dates: &str) -> Config {
    scripted_yt_dlp(dir, list, &format!("printf '{dates}'"))
}

/// A fake yt-dlp whose date run is the shell command `date_run`.
fn scripted_yt_dlp(dir: &Path, list: &str, date_run: &str) -> Config {
    let calls = dir.join("calls");
    let body = format!(
        "echo \"$@\" >> '{}'\ncase \"$*\" in\n  *--flat-playlist*) printf '{list}' ;;\n  *) {date_run} ;;\nesac\n",
        calls.display()
    );
    Config {
        yt_dlp: fake_program(dir, "yt-dlp", &body),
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
    let known_date = Timestamp::from_second(1_700_000_000).unwrap();
    let known = HashMap::from([(VideoId::new("bbbbbbbbbbb"), known_date)]);
    let fetched = fetch(&config, "https://site", &channel(), &known)
        .await
        .unwrap();
    assert_eq!(fetched.date_error, None);
    let feed = fetched.feed;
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
        feed.videos[2].published.as_second(),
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
    let known = HashMap::from([(VideoId::new("aaaaaaaaaaa"), Timestamp::now())]);
    let feed = fetch(&config, "https://site", &channel(), &known)
        .await
        .unwrap()
        .feed;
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
    let config = Config {
        yt_dlp: fake_program(
            dir.path(),
            "yt-dlp",
            "echo 'ERROR: This channel does not have a videos tab' >&2\nexit 1\n",
        ),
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

#[tokio::test]
async fn a_failed_date_run_names_its_reason_and_keeps_the_dates_that_came() {
    let dir = tempfile::tempdir().unwrap();
    let list = "aaaaaaaaaaa\\t60\\tNA\\tNA\\tNA\\tNew\\nbbbbbbbbbbb\\t60\\tNA\\tNA\\tNA\\tOther\\n";
    let bot = "echo 'ERROR: Sign in to confirm you are not a bot' >&2; exit 1";
    let config = scripted_yt_dlp(dir.path(), list, bot);
    let fetched = fetch(&config, "https://site", &channel(), &HashMap::new())
        .await
        .unwrap();
    assert!(fetched.feed.videos.is_empty(), "new videos wait for a date");
    let error = fetched.date_error.unwrap_or_default();
    assert!(error.contains("not a bot"), "{error}");
    // A byte that is not UTF-8 in stderr keeps the reason.
    let broken = "printf '\\377 warning\\nERROR: blocked\\n' >&2; exit 1";
    let config = scripted_yt_dlp(dir.path(), list, broken);
    let fetched = fetch(&config, "https://site", &channel(), &HashMap::new())
        .await
        .unwrap();
    let error = fetched.date_error.unwrap_or_default();
    assert!(error.contains("ERROR: blocked"), "{error}");
    let one = format!("printf 'aaaaaaaaaaa\\t1793640048\\tnot_live\\n'; {bot}");
    let config = scripted_yt_dlp(dir.path(), list, &one);
    let fetched = fetch(&config, "https://site", &channel(), &HashMap::new())
        .await
        .unwrap();
    assert_eq!(fetched.feed.videos.len(), 1);
    assert_eq!(fetched.date_error, None, "one date is enough");
}

#[tokio::test]
async fn a_date_run_that_times_out_keeps_the_dates_that_came() {
    let dir = tempfile::tempdir().unwrap();
    // `exec` makes the sleep the yt-dlp process, so the kill closes the pipes.
    let run = "printf 'aaaaaaaaaaa\\t1793640048\\tnot_live\\n'; exec sleep 30";
    let config = scripted_yt_dlp(dir.path(), "", run);
    let ids = [VideoId::new("aaaaaaaaaaa")];
    let started = std::time::Instant::now();
    // The timeout leaves room for a slow shell start under load. The sleep ends after 30 s.
    let found = details(&config, &[&ids[0]], Duration::from_secs(5))
        .await
        .unwrap();
    assert!(started.elapsed() < Duration::from_secs(10));
    assert_eq!(found.len(), 1);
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
            approximate: Timestamp::from_second(100).ok(),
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
    .unwrap()
    .feed;
    assert!(!feed.videos.is_empty());
    assert!(feed.videos.iter().all(|video| video.duration.is_some()));
}

#[test]
fn a_list_in_an_unknown_format_is_an_error_and_an_empty_list_is_not() {
    assert!(
        read_list("").unwrap() == (Vec::new(), 0),
        "a channel without videos"
    );
    let error = read_list("Some new line format of yt-dlp\n").unwrap_err();
    assert!(error.to_string().contains("no list line"), "{error}");
    // A members-only entry is readable and only stays out of the list. It still counts, so the
    // gap check sees a full list.
    let members = "abcdefghijk\t600\tsubscriber_only\tnot_live\tNA\tTitle\n";
    assert_eq!(read_list(members).unwrap(), (Vec::new(), 1));
}
