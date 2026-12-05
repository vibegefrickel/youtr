//! The help screens: every key in two columns of sections (`?`), and the commands of the command
//! line (`:help`). Any key or click closes them.

use ratatui::{Frame, layout::Rect};

use crate::tui::{
    app::COMMANDS,
    frame::{self, HelpView, Section},
};

/// The `:` commands with their `about` texts, from the table of the command line.
const COMMAND_ROWS: [(&str, &str); COMMANDS.len()] = {
    let mut rows = [("", ""); COMMANDS.len()];
    let mut index = 0;
    while index < rows.len() {
        rows[index] = (COMMANDS[index].name, COMMANDS[index].about);
        index += 1;
    }
    rows
};

/// Two columns of sections. The whole help fits the box that an 80x26 terminal gives it.
const COLUMNS: [&[Section<'static>]; 2] = [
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
                ("/ esc", "filter by name / clear it"),
                ("r", "refresh channels, avatars"),
            ],
        ),
        (
            "youtr",
            &[
                ("+ -", "larger / smaller pictures"),
                ("0", "the size of the config"),
                ("B ctrl+b", "boxes / hide the channels"),
                ("? :", "this help / commands"),
                ("z d", "downloads, x cancels"),
                ("q ctrl+c", "quit"),
                ("y", "confirm, any key cancels"),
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
                ("o b  y", "open in browser, copy URL"),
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
const TEXT_WIDTH: u16 = 25;
/// The help box keeps a margin of 4 columns and 2 rows, so on 80x26 it has 76x24 cells.
const BOX_ON_80X26: (u16, u16) = (80 - 4, 26 - 2);
// Both columns, the gap, the padding and the border fit the box on 80 columns.
const _: () = assert!(frame::help_width(KEY_WIDTH, TEXT_WIDTH) <= BOX_ON_80X26.0);

/// The keys of the help for the frame.
const VIEW: HelpView<'static> = HelpView {
    title: "youtr keys",
    columns: COLUMNS,
    key_width: KEY_WIDTH,
    text_width: TEXT_WIDTH,
    hint: None,
};

/// The `:help` page: the commands with the `about` texts of the table.
const COMMANDS_VIEW: HelpView<'static> = HelpView {
    title: "youtr commands",
    columns: [&[(": then a name, tab completes", &COMMAND_ROWS)], &[]],
    key_width: KEY_WIDTH,
    text_width: TEXT_WIDTH,
    hint: None,
};

/// The help box in the middle of the screen, over the panes. `commands` picks the `:help` page.
pub(crate) fn draw(frame: &mut Frame<'_>, commands: bool) {
    let view = if commands { &COMMANDS_VIEW } else { &VIEW };
    frame::draw_help(frame, frame.area(), view);
}

/// The size of the help box in `area`. The downloads window takes the same size, so both
/// windows have one box.
pub(crate) fn size(area: Rect) -> (u16, u16) {
    frame::help::help_size(area, &VIEW)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The widths are fixed, so the draw cuts a longer key or description without a sign.
    #[test]
    fn every_entry_fits_its_column_and_the_box_fits_80x26() {
        assert_eq!(VIEW.first_misfit(), None);
        assert!(VIEW.fits(Rect::new(0, 0, 80, 26)));
    }

    /// The box on 80x26 shows every key and every description whole.
    #[test]
    fn an_80x26_screen_shows_every_key() {
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 26)).unwrap();
        terminal.draw(|frame| draw(frame, false)).unwrap();
        let buffer = terminal.backend().buffer();
        let rows: Vec<String> = (0..26)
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
    fn the_commands_page_lists_each_command_with_its_about_text() {
        assert_eq!(COMMANDS_VIEW.first_misfit(), None);
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 26)).unwrap();
        terminal.draw(|frame| draw(frame, true)).unwrap();
        let text = frame::buffer::text(terminal.backend().buffer());
        for spec in COMMANDS {
            let entry = format!(
                "{:<width$}{}",
                spec.name,
                spec.about,
                width = usize::from(KEY_WIDTH)
            );
            assert!(text.contains(&entry), "{entry:?} is missing in\n{text}");
        }
    }

    #[test]
    fn a_narrow_screen_gets_one_column() {
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(60, 50)).unwrap();
        terminal.draw(|frame| draw(frame, false)).unwrap();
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
