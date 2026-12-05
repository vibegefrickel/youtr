//! The two bottom rows. The status bar works as the status line of vim. It shows the
//! mode block and, in the center, the hint of the mode or the second keys of a prefix. At the right, it shows the entry of the
//! grid, the unwatched total and the date and time. Under it, the message row shows the filter
//! input, the command line, the question or the status text. Two spaces separate the parts, never a divider.

use jiff::ZonedDateTime;
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Style},
    text::Span,
};
use tuilibr::time;

use super::channels;
use crate::tui::{
    app::{App, Mode, Overlay},
    frame::{self, BarText, BarView, ModeView, OmniboxView, QuestionView, Tone, truncate_width},
    keys::PREFIX_KEYS,
};

/// How many cells of the entry name the right edge shows.
const NAME_CELLS: usize = 40;

/// The status bar in the current local time.
pub(super) fn draw_bar(frame: &mut Frame<'_>, app: &App, area: Rect) {
    render_bar(frame, app, area, &ZonedDateTime::now());
}

/// The bar, left to right: the mode block, the hint centered in the free room, the right edge.
/// If the hint does not fit whole, the right edge gives up its groups from the left. The right
/// edge keeps the time whole as long as the bar has room.
fn render_bar(frame: &mut Frame<'_>, app: &App, area: Rect, now: &ZonedDateTime) {
    let mode = app.mode();
    let (right, time) = right_groups(app, now);
    let view = BarView {
        mode: ModeView {
            name: mode.name().to_owned(),
            short_name: mode.letter().to_string(),
            color: mode_color(mode),
        },
        left: Vec::new(),
        middle: vec![middle(app)],
        right,
        time,
        icons: Vec::new(),
    };
    frame::draw_bar(frame, view, area, 0);
}

/// After a prefix key, the second keys. Else the hint of the mode.
fn middle(app: &App) -> BarText {
    if let Some(prefix) = app.keys.pending()
        && let Some(text) = frame::prefix_hint(&PREFIX_KEYS, prefix, Style::new())
    {
        return text;
    }
    BarText {
        parts: hint(app).iter().map(|part| (*part).to_owned()).collect(),
        style: Style::new(),
        keep_end: false,
    }
}

/// The message row goes through the shared omnibox. It shows the question or the typed filter.
/// Else it shows the download progress with the error or with the status text. An error is red.
pub(super) fn draw_message(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let inset = Rect::new(
        area.x + 1,
        area.y,
        area.width.saturating_sub(1),
        area.height,
    );
    let text = app
        .status
        .left(app.downloads.queue.len())
        .lines()
        .collect::<Vec<_>>()
        .join(" ");
    let view = if let Some(question) = app.question_view() {
        // The hint of the bar names the keys, so the row shows only the question.
        OmniboxView::Question(QuestionView {
            answers: &[],
            cancel: "",
            ..question
        })
    } else if app.filtering() {
        OmniboxView::Typed {
            prompt: Span::raw("/"),
            field: &app.filter,
            right: None,
            cursor: true,
        }
    } else if let Some(Overlay::Command(line)) = &app.overlay {
        OmniboxView::Typed {
            prompt: Span::raw(":"),
            field: &line.field,
            right: (!line.candidates.is_empty()).then(|| Span::raw(line.candidates.join("  "))),
            cursor: true,
        }
    } else {
        let tone = if app.status.error.is_some() {
            Tone::Alert
        } else {
            Tone::Note
        };
        OmniboxView::Status {
            text: &text,
            tone,
            keep_end: false,
        }
    };
    frame::draw_omnibox(frame, inset, &view);
}

/// The color of the mode block names the mode without the text. NORMAL gets red, the filter
/// gets the selection blue, a question gets the light red of an error and the windows get the
/// hint cyan. The colors come only from the 16-colour palette, so the theme of the terminal picks
/// the shades.
const fn mode_color(mode: Mode) -> Color {
    match mode {
        Mode::Normal => Color::Red,
        Mode::Filter | Mode::Command => Color::Blue,
        Mode::Confirm => Color::LightRed,
        Mode::Help | Mode::Downloads => Color::LightCyan,
    }
}

/// The parts of the hint: the keys of the mode and what they do.
fn hint(app: &App) -> Vec<&'static str> {
    match (app.mode(), &app.overlay) {
        (Mode::Confirm, Some(Overlay::Confirm(question))) => {
            vec![question.hint(), "other key cancels"]
        }
        // A question without its overlay does not happen: the mode follows the overlay.
        (Mode::Normal | Mode::Confirm, _) => Vec::new(),
        (Mode::Filter, _) => vec!["enter keeps", "esc clears"],
        (Mode::Command, _) => vec!["tab completes", "enter runs", "esc closes"],
        (Mode::Help, _) => vec!["any key closes"],
        (Mode::Downloads, _) => vec!["j k select", "x cancels", "esc closes"],
    }
}

/// The right edge: the entry that the grid shows and the unwatched total over all channels,
/// then the date and the time.
fn right_groups(app: &App, now: &ZonedDateTime) -> (Vec<String>, String) {
    let mut groups = Vec::with_capacity(2);
    groups.push(truncate_width(
        channels::name(app, app.channel_cursor),
        NAME_CELLS,
    ));
    let unwatched: usize = app.unwatched_all().count();
    if unwatched > 0 {
        groups.push(format!("{unwatched} unwatched"));
    }
    (groups, time::bar_time(now))
}

#[cfg(test)]
mod tests;
