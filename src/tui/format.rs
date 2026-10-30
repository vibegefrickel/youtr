//! The short texts of the grid: the age of a video, its view count and its wrapped title.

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

/// The view count in the short form of YouTube, so the age line fits a narrow cell.
pub(crate) fn views(count: u64) -> String {
    let (unit, suffix) = match count {
        0..1_000 => return count.to_string(),
        1_000..1_000_000 => (1_000, "K"),
        1_000_000..1_000_000_000 => (1_000_000, "M"),
        _ => (1_000_000_000, "B"),
    };
    let tenths = count * 10 / unit;
    match (tenths / 10, tenths % 10) {
        (whole, 0) => format!("{whole}{suffix}"),
        (whole, fraction) if whole < 10 => format!("{whole}.{fraction}{suffix}"),
        (whole, _) => format!("{whole}{suffix}"),
    }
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
        let needed = if current.is_empty() {
            piece.width()
        } else {
            current.width() + 1 + piece.width()
        };
        if needed > width {
            wrapped.push(std::mem::take(&mut current));
        } else if !current.is_empty() {
            current.push(' ');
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

/// A word wider than the cell breaks between characters, else it would never fit.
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
    let mut kept = String::new();
    let mut used = 0;
    for character in line.chars() {
        let character_width = character.width().unwrap_or(0);
        if used + character_width + 1 > width {
            break;
        }
        kept.push(character);
        used += character_width;
    }
    let mut kept = kept.trim_end().to_owned();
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
    fn views_use_the_short_form() {
        assert_eq!(views(320), "320");
        assert_eq!(views(1_000), "1K");
        assert_eq!(views(1_520), "1.5K");
        assert_eq!(views(320_400), "320K");
        assert_eq!(views(999_999), "999K");
        assert_eq!(views(1_100_000), "1.1M");
        assert_eq!(views(2_000_000_000), "2B");
    }

    #[test]
    fn a_long_title_wraps_into_two_lines_with_an_ellipsis() {
        let lines = wrap_title("The quick brown fox jumps over the lazy dog", 15, 2);
        assert_eq!(lines, ["The quick brown", "fox jumps over…"]);
        assert!(lines.iter().all(|line| line.width() <= 15));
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
    }
}
