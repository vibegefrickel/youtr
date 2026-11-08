//! The help screen (`?`): every key in two columns of sections. Any key or click closes it.

use ratatui::{
    Frame,
    layout::{Constraint, Rect},
};

use crate::tui::frame::{self, COLUMN_GAP, HelpView, Section};

/// Two columns of sections. The whole help fits the box that an 80x24 terminal gives it.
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
            "youtr",
            &[
                ("+ -", "larger / smaller pictures"),
                ("0", "the size of the config"),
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
                ("o y", "open in browser / copy URL"),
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
const KEY_WIDTH: u16 = 9;
const TEXT_WIDTH: u16 = 26;
/// The help box keeps a margin of 4 columns and 2 rows, so on 80x24 it has 76x22 cells.
const BOX_ON_80X24: (u16, u16) = (80 - 4, 24 - 2);
// Both columns, the gap, the padding and the border fit the box on 80 columns.
const _: () = assert!(2 * (KEY_WIDTH + TEXT_WIDTH) + COLUMN_GAP + 4 <= BOX_ON_80X24.0);

/// The help box in the middle of the screen, over the panes.
pub(crate) fn draw(frame: &mut Frame<'_>) {
    let view = HelpView {
        title: "youtr keys",
        columns: COLUMNS,
        key_width: KEY_WIDTH,
        text_width: TEXT_WIDTH,
    };
    frame::draw_help(frame, frame.area(), &view);
}

/// The box of the help in `area`, in the size that `frame::draw_help` gives it. The downloads
/// window takes the same box, so both windows have one size. Returns `None` on a tiny screen.
pub(crate) fn window(area: Rect) -> Option<Rect> {
    if area.width < 10 || area.height < 4 {
        return None;
    }
    let column = KEY_WIDTH + TEXT_WIDTH;
    let two_columns = 2 * column + COLUMN_GAP + 4;
    let one_column_height = rows(&COLUMNS.concat()) + 2;
    // One column only when two do not fit the width and one fits the height.
    let (width, height) =
        if area.width < two_columns + 4 && one_column_height <= area.height.saturating_sub(2) {
            (column + 4, one_column_height)
        } else {
            let rows = COLUMNS.iter().map(|sections| rows(sections)).max();
            (two_columns, rows.unwrap_or_default() + 2)
        };
    // The same margins as the help box: 4 columns and 2 rows.
    Some(area.centered(
        Constraint::Length(width.min(area.width.saturating_sub(4))),
        Constraint::Length(height.min(area.height.saturating_sub(2))),
    ))
}

/// The rows of one column as the help draws it.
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
        assert!(height <= BOX_ON_80X24.1, "{height} rows");
    }

    /// The box on 80x24 shows every key and every description whole.
    #[test]
    fn an_80x24_screen_shows_every_key() {
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 24)).unwrap();
        terminal.draw(draw).unwrap();
        let buffer = terminal.backend().buffer();
        let rows: Vec<String> = (0..24)
            .map(|y| (0..80).map(|x| buffer[(x, y)].symbol()).collect())
            .collect();
        for (_, keys) in COLUMNS.iter().flat_map(|column| column.iter()) {
            for (name, text) in *keys {
                let entry = format!("{name:<width$}{text}", width = usize::from(KEY_WIDTH));
                assert!(
                    rows.iter().any(|row| row.contains(&entry)),
                    "{entry:?} is missing or cut in\n{}",
                    rows.join("\n")
                );
            }
        }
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

    /// The downloads window takes `window`, so `window` must find the box that the frame draws.
    #[test]
    fn the_window_is_the_box_of_the_help() {
        for (width, height) in [(100, 30), (80, 24), (60, 50), (60, 20), (40, 12)] {
            let mut terminal =
                ratatui::Terminal::new(ratatui::backend::TestBackend::new(width, height)).unwrap();
            terminal.draw(draw).unwrap();
            let rect = window(Rect::new(0, 0, width, height)).unwrap();
            let buffer = terminal.backend().buffer();
            assert_eq!(buffer[(rect.x, rect.y)].symbol(), "┌", "{width}x{height}");
            assert_eq!(
                buffer[(rect.right() - 1, rect.bottom() - 1)].symbol(),
                "┘",
                "{width}x{height}"
            );
        }
    }
}
