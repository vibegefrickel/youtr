//! The help screen (`?`): every key in two columns of sections. Any key or click closes it.

use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Padding, Paragraph},
};

/// A heading and its keys with what they do.
type Section = (&'static str, &'static [(&'static str, &'static str)]);

/// Two columns of sections. The whole help fits an 80x24 terminal.
const COLUMNS: [&[Section]; 2] = [
    &[
        (
            "Move",
            &[
                ("j k", "down / up"),
                ("h l", "channels / videos"),
                ("g g  G", "first / last"),
                ("ctrl+d u", "half a page down / up"),
                ("esc", "back to the channels"),
            ],
        ),
        (
            "Channels",
            &[
                ("enter l", "show the videos"),
                ("/", "filter by name"),
                ("esc", "clear the filter"),
                ("r", "refresh channels, avatars"),
            ],
        ),
        (
            "Grid",
            &[
                ("+ -", "larger / smaller pictures"),
                ("0", "the size of the config"),
            ],
        ),
        (
            "youtr",
            &[
                ("?", "this help"),
                ("s", "downloads, c cancels"),
                ("q ctrl+c", "quit"),
                ("y", "confirm, other key cancels"),
            ],
        ),
    ],
    &[
        (
            "Videos",
            &[
                ("enter", "play, download first"),
                ("p", "stream, no download"),
                ("w", "watched on / off"),
                ("d", "download, no play"),
                ("W", "mark all as watched"),
                ("o", "open in the browser"),
                ("y", "copy the URL"),
            ],
        ),
        (
            "Markers",
            &[
                ("●", "watched"),
                ("✓", "downloaded"),
                ("↓", "downloads now"),
                ("…", "waits for its download"),
            ],
        ),
        (
            "Mouse",
            &[
                ("wheel", "select under the pointer"),
                ("click", "select"),
                ("2x click", "show the videos / play"),
                ("right", "stream the video"),
                ("middle", "watched on / off"),
            ],
        ),
    ],
];
/// The column of the keys, then of the descriptions.
const KEY_WIDTH: u16 = 10;
const TEXT_WIDTH: u16 = 26;
const GAP: u16 = 2;
// On a terminal of 80 columns, both columns, the gap, the padding and the border leave a margin
// on each side.
const _: () = assert!(2 * (KEY_WIDTH + TEXT_WIDTH) + GAP + 4 <= 80 - 2);

/// The help box in the middle of the screen, over the panes.
pub(crate) fn draw(frame: &mut Frame<'_>) {
    let Some((rect, wide)) = window(frame.area()) else {
        return;
    };
    let column = KEY_WIDTH + TEXT_WIDTH;
    let inner = draw_window(frame, rect, " youtr keys ");
    if !wide {
        frame.render_widget(Paragraph::new(lines(&COLUMNS.concat())), inner);
        return;
    }
    let [left, _, right] = Layout::horizontal([
        Constraint::Length(column),
        Constraint::Length(GAP),
        Constraint::Length(column),
    ])
    .areas(inner);
    for (sections, area) in COLUMNS.iter().zip([left, right]) {
        frame.render_widget(Paragraph::new(lines(sections)), area);
    }
}

/// Clears `rect` and draws the yellow frame with the title, so the help and the downloads
/// window look the same. Returns the area inside the frame.
pub(crate) fn draw_window(frame: &mut Frame<'_>, rect: Rect, title: &str) -> Rect {
    frame.render_widget(Clear, rect);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::new().fg(Color::Yellow))
        .padding(Padding::horizontal(1))
        .title(title);
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    inner
}

/// The rect of the help in the middle of `area`, and whether it has two columns. The downloads
/// window takes the same rect, so both windows have one size. Returns `None` on a tiny screen.
pub(crate) fn window(area: Rect) -> Option<(Rect, bool)> {
    if area.width < 10 || area.height < 4 {
        return None;
    }
    let column = KEY_WIDTH + TEXT_WIDTH;
    let two_columns = 2 * column + GAP + 4;
    // A narrow screen gets one column with every section, so no description gets cut.
    let wide = area.width >= two_columns;
    let (width, height) = if wide {
        let rows = COLUMNS.iter().map(|sections| rows(sections)).max();
        (two_columns, rows.unwrap_or_default() + 2)
    } else {
        (column + 4, rows(&COLUMNS.concat()) + 2)
    };
    let rect = area.centered(
        Constraint::Length(width.min(area.width)),
        Constraint::Length(height.min(area.height)),
    );
    Some((rect, wide))
}

/// One column: a heading per section, a key per row, an empty row between sections.
fn lines(sections: &[Section]) -> Vec<Line<'static>> {
    let heading = Style::new().fg(Color::Yellow).add_modifier(Modifier::BOLD);
    let key = Style::new().add_modifier(Modifier::BOLD);
    let mut out = Vec::new();
    for (index, (title, keys)) in sections.iter().enumerate() {
        if index > 0 {
            out.push(Line::default());
        }
        out.push(Line::styled(*title, heading));
        out.extend(keys.iter().map(|(name, text)| {
            Line::from(vec![
                Span::styled(
                    format!("{name:<width$}", width = usize::from(KEY_WIDTH)),
                    key,
                ),
                Span::raw(*text),
            ])
        }));
    }
    out
}

/// The rows of one column as `lines` draws it.
fn rows(sections: &[Section]) -> u16 {
    let keys: usize = sections.iter().map(|(_, keys)| keys.len() + 2).sum();
    u16::try_from(keys.saturating_sub(1)).unwrap_or(u16::MAX)
}

#[cfg(test)]
mod tests {
    use unicode_width::UnicodeWidthStr as _;

    use super::*;

    /// The widths are fixed, so the draw cuts a longer key or description without a sign.
    #[test]
    fn every_entry_fits_its_column_and_the_box_fits_80x24() {
        for (title, keys) in COLUMNS.iter().flat_map(|column| column.iter()) {
            assert!(
                title.width() <= usize::from(KEY_WIDTH + TEXT_WIDTH),
                "{title}"
            );
            for (name, text) in *keys {
                assert!(name.width() < usize::from(KEY_WIDTH), "{name}");
                assert!(text.width() <= usize::from(TEXT_WIDTH), "{text}");
            }
        }
        let height = COLUMNS.iter().map(|sections| rows(sections)).max().unwrap() + 2;
        assert!(height <= 24, "{height} rows");
    }

    #[test]
    fn a_narrow_screen_gets_one_column() {
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(60, 50)).unwrap();
        terminal.draw(draw).unwrap();
        let text: String = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(ratatui::buffer::Cell::symbol)
            .collect();
        for line in [
            "channels / videos",
            "refresh channels, avatars",
            "stream, no download",
        ] {
            assert!(text.contains(line), "{line} is cut");
        }
    }
}
