//! The short texts of the grid and the header: the age of a video, the upload rhythm of a
//! channel and the cut title.

use chrono::{DateTime, Utc};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// A relative age reads faster than a date in a dense grid.
pub(crate) fn age(published: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let hours = (now - published).num_hours();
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
pub(crate) fn rhythm(count: usize, oldest: DateTime<Utc>, newest: DateTime<Utc>) -> Option<String> {
    const DAY: i64 = 24;
    let gaps = i64::try_from(count.checked_sub(1)?).ok()?;
    let span = (newest - oldest).num_hours();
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

/// One line of at most `width` columns. When text is missing, the line ends in `…`.
pub(crate) fn cut(text: &str, width: usize) -> String {
    wrap_title(text, width, 1)
        .into_iter()
        .next()
        .unwrap_or_default()
}

/// Wraps on spaces into at most `lines` lines of `width` columns. A cut title ends in `…`, so
/// the reader sees that text is missing.
pub(crate) fn wrap_title(title: &str, width: usize, lines: usize) -> Vec<String> {
    if width == 0 || lines == 0 {
        return Vec::new();
    }
    let mut wrapped: Vec<String> = Vec::new();
    let mut current = String::new();
    for piece in title
        .split_whitespace()
        .flat_map(|word| split_long(word, width))
    {
        // The first piece of a line always fits, also a character wider than the line.
        if !current.is_empty() {
            if current.width() + 1 + piece.width() > width {
                wrapped.push(std::mem::take(&mut current));
            } else {
                current.push(' ');
            }
        }
        current.push_str(&piece);
    }
    if !current.is_empty() {
        wrapped.push(current);
    }
    if wrapped.len() > lines {
        wrapped.truncate(lines);
        if let Some(last) = wrapped.last_mut() {
            *last = with_ellipsis(last, width);
        }
    }
    wrapped
}

/// The text in at most `width` cells. A cut text ends in `…`, so the reader sees that text is
/// missing. Unlike `cut`, this keeps the spaces between the parts of the status bar.
pub(crate) fn truncate(text: &str, width: usize) -> String {
    if text.width() <= width {
        return text.to_owned();
    }
    if width == 0 {
        return String::new();
    }
    let mut kept = before_ellipsis(text, width);
    kept.push('…');
    kept
}

/// The start of the text that leaves one cell for the `…`.
fn before_ellipsis(text: &str, width: usize) -> String {
    let mut kept = String::new();
    let mut used = 0;
    for character in text.chars() {
        let character_width = character.width().unwrap_or(0);
        if used + character_width + 1 > width {
            break;
        }
        kept.push(character);
        used += character_width;
    }
    kept
}

/// A word wider than the cell breaks between characters, because it never fits on a line.
fn split_long(word: &str, width: usize) -> Vec<String> {
    let mut pieces = vec![String::new()];
    let mut used = 0;
    for character in word.chars() {
        let character_width = character.width().unwrap_or(0);
        if used + character_width > width && used > 0 {
            pieces.push(String::new());
            used = 0;
        }
        if let Some(piece) = pieces.last_mut() {
            piece.push(character);
        }
        used += character_width;
    }
    pieces
}

/// Cuts the line so that the `…` still fits into the width.
fn with_ellipsis(line: &str, width: usize) -> String {
    let mut kept = before_ellipsis(line, width).trim_end().to_owned();
    kept.push('…');
    kept
}

#[cfg(test)]
mod tests {
    use chrono::Duration;

    use super::*;

    fn ago(duration: Duration) -> String {
        let now = Utc::now();
        age(now - duration, now)
    }

    #[test]
    fn age_names_each_unit() {
        assert_eq!(ago(Duration::minutes(20)), "just now");
        assert_eq!(ago(Duration::hours(1)), "1 hour ago");
        assert_eq!(ago(Duration::hours(3)), "3 hours ago");
        assert_eq!(ago(Duration::days(2)), "2 days ago");
        assert_eq!(ago(Duration::days(21)), "3 weeks ago");
        assert_eq!(ago(Duration::days(65)), "2 months ago");
        assert_eq!(ago(Duration::days(400)), "1 year ago");
        assert_eq!(ago(Duration::days(800)), "2 years ago");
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
        let now = Utc::now();
        let rhythm = |count, days| rhythm(count, now - Duration::days(days), now);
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
        let now = Utc::now();
        assert_eq!(rhythm(0, now, now), None);
        assert_eq!(rhythm(1, now - Duration::days(9), now), None);
        assert_eq!(rhythm(5, now, now), None);
    }

    #[test]
    fn a_long_title_wraps_into_two_lines_with_an_ellipsis() {
        let lines = wrap_title("The quick brown fox jumps over the lazy dog", 15, 2);
        assert_eq!(lines, ["The quick brown", "fox jumps over…"]);
        assert!(lines.iter().all(|line| line.width() <= 15));
    }

    #[test]
    fn a_long_title_cuts_to_one_line_with_an_ellipsis() {
        let lines = wrap_title("Did the AI bubble just pop this week", 16, 1);
        assert_eq!(lines.len(), 1);
        assert!(lines[0].ends_with('…'), "{lines:?}");
        assert!(lines[0].width() <= 16, "{lines:?}");
    }

    #[test]
    fn a_short_title_stays_whole() {
        assert_eq!(wrap_title("Short", 15, 2), ["Short"]);
        assert_eq!(wrap_title("Short", 0, 2), Vec::<String>::new());
    }

    #[test]
    fn a_wide_word_breaks_between_characters() {
        assert_eq!(wrap_title("abcdefghij", 4, 3), ["abcd", "efgh", "ij"]);
        assert_eq!(wrap_title("日本語のタイトル", 6, 1), ["日本…"]);
        assert_eq!(wrap_title("日本", 1, 2), ["日", "本"]);
    }
}
