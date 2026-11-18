//! The short texts of the grid and the header. They are the age of a video, the upload rhythm
//! of a channel and the cut title.

use jiff::Timestamp;

use crate::tui::frame;

/// A relative age reads faster than a date in a dense grid.
pub(crate) fn age(published: Timestamp, now: Timestamp) -> String {
    let hours = now.duration_since(published).as_hours();
    let days = hours / 24;
    let (count, unit) = if hours < 1 {
        return "just now".to_owned();
    } else if hours < 24 {
        (hours, "hour")
    } else if days < 7 {
        (days, "day")
    } else if days < 30 {
        (days / 7, "week")
    } else if days < 365 {
        ((days / 30).max(1), "month")
    } else {
        (days / 365, "year")
    };
    let plural = if count == 1 { "" } else { "s" };
    format!("{count} {unit}{plural} ago")
}

/// The length of a video as a player shows it: `4:05`, or `1:02:03` from one hour.
pub(crate) fn duration(seconds: u32) -> String {
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// How often a channel uploads, from `count` videos between `oldest` and `newest`. A rate
/// tells more about a channel than the count of videos that the store happens to keep.
pub(crate) fn rhythm(count: usize, oldest: Timestamp, newest: Timestamp) -> Option<String> {
    const DAY: i64 = 24;
    let gaps = i64::try_from(count.checked_sub(1)?).ok()?;
    let span = newest.duration_since(oldest).as_hours();
    if gaps == 0 || span <= 0 {
        return None;
    }
    let text = if span <= gaps * DAY {
        per(round_div(gaps * DAY, span), "day")
    } else if span <= gaps * DAY * 7 {
        per(round_div(gaps * DAY * 7, span), "week")
    } else if span <= gaps * DAY * 30 {
        per(round_div(gaps * DAY * 30, span), "month")
    } else if span <= gaps * DAY * 365 {
        every(round_div(span, gaps * DAY * 30), "month")
    } else {
        every(round_div(span, gaps * DAY * 365), "year")
    };
    Some(text)
}

/// `about 3 videos a week`.
fn per(count: i64, unit: &str) -> String {
    let plural = if count == 1 { "" } else { "s" };
    format!("about {count} video{plural} a {unit}")
}

/// `about 1 video every 2 months`, or `a month` for one.
fn every(count: i64, unit: &str) -> String {
    if count == 1 {
        format!("about 1 video a {unit}")
    } else {
        format!("about 1 video every {count} {unit}s")
    }
}

/// The quotient of two positive numbers, rounded half up.
fn round_div(dividend: i64, divisor: i64) -> i64 {
    (2 * dividend + divisor) / (2 * divisor)
}

/// One line of at most `width` columns. Line breaks and runs of spaces become one space, because
/// a title or a description of YouTube can hold them. When text is missing, the line ends in
/// `…`. The cut falls inside a word, so the line stays full.
pub(crate) fn cut(text: &str, width: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    frame::truncate_width(&line, width)
}

#[cfg(test)]
mod tests {
    use jiff::SignedDuration;

    use super::*;

    fn days(count: i64) -> SignedDuration {
        SignedDuration::from_hours(24 * count)
    }

    fn ago(duration: SignedDuration) -> String {
        let now = Timestamp::now();
        age(now - duration, now)
    }

    #[test]
    fn age_names_each_unit() {
        assert_eq!(ago(SignedDuration::from_mins(20)), "just now");
        assert_eq!(ago(SignedDuration::from_hours(1)), "1 hour ago");
        assert_eq!(ago(SignedDuration::from_hours(3)), "3 hours ago");
        assert_eq!(ago(days(2)), "2 days ago");
        assert_eq!(ago(days(21)), "3 weeks ago");
        assert_eq!(ago(days(65)), "2 months ago");
        assert_eq!(ago(days(400)), "1 year ago");
        assert_eq!(ago(days(800)), "2 years ago");
    }

    #[test]
    fn duration_reads_as_in_a_player() {
        assert_eq!(duration(0), "0:00");
        assert_eq!(duration(245), "4:05");
        assert_eq!(duration(1365), "22:45");
        assert_eq!(duration(3723), "1:02:03");
    }

    #[test]
    fn rhythm_names_the_rate_in_the_nearest_unit() {
        let now = Timestamp::now();
        let rhythm = |count, span| rhythm(count, now - days(span), now);
        assert_eq!(rhythm(15, 7).as_deref(), Some("about 2 videos a day"));
        assert_eq!(rhythm(15, 14).as_deref(), Some("about 1 video a day"));
        assert_eq!(rhythm(15, 35).as_deref(), Some("about 3 videos a week"));
        assert_eq!(rhythm(15, 98).as_deref(), Some("about 1 video a week"));
        assert_eq!(rhythm(15, 210).as_deref(), Some("about 2 videos a month"));
        assert_eq!(rhythm(15, 420).as_deref(), Some("about 1 video a month"));
        assert_eq!(
            rhythm(15, 1260).as_deref(),
            Some("about 1 video every 3 months")
        );
        assert_eq!(
            rhythm(3, 1460).as_deref(),
            Some("about 1 video every 2 years")
        );
        assert_eq!(rhythm(2, 400).as_deref(), Some("about 1 video a year"));
    }

    #[test]
    fn rhythm_needs_two_videos_at_different_times() {
        let now = Timestamp::now();
        assert_eq!(rhythm(0, now, now), None);
        assert_eq!(rhythm(1, now - days(9), now), None);
        assert_eq!(rhythm(5, now, now), None);
    }

    #[test]
    fn a_long_title_cuts_inside_a_word_to_one_full_line() {
        assert_eq!(
            cut("Did the AI bubble just pop this week", 16),
            "Did the AI bubb…"
        );
        assert_eq!(cut("A Verylongwordtitle that goes on", 10), "A Verylon…");
    }

    #[test]
    fn a_short_title_stays_whole_and_the_spaces_collapse() {
        assert_eq!(cut("Short", 15), "Short");
        assert_eq!(cut("Two\nlines  and   tabs\t", 40), "Two lines and tabs");
        assert_eq!(cut("Short", 0), "");
    }

    #[test]
    fn a_wide_character_counts_two_columns() {
        assert_eq!(cut("日本語のタイトル", 6), "日本…");
    }
}
