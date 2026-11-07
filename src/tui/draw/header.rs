//! The header above the grid, as the chat header of schnattr: the picture, the name, the age of
//! the newest video and the counts, then a rule.

use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Modifier, Style, Stylize},
    text::{Line, Span},
    widgets::Paragraph,
};

use crate::tui::{
    app::App,
    draw::{
        channels::{self, Entry},
        pictures::Pictures,
    },
    format,
};

/// The header rows with the picture at the left. A narrow grid gets one row without a picture.
const HEADER_ROWS: u16 = 4;
/// The box of the square picture: four rows high with a terminal cell of 1:2.
const PICTURE_COLUMNS: u16 = 8;
/// The widest a header picture gets, as in schnattr.
const PICTURE_MAX_COLUMNS: u16 = 12;
/// A picture shows only with this much room beside it for the name.
const NAME_MIN_COLUMNS: u16 = 10;

/// Draws the header of the entry that the grid shows. Returns the row of its rule, for the
/// joint in the divider, and the area below the rule. A tiny area gets no header.
pub(super) fn draw_header(
    frame: &mut Frame<'_>,
    app: &App,
    pictures: &mut dyn Pictures,
    area: Rect,
) -> (Option<Rect>, Rect) {
    if area.height < 3 || area.width < 8 {
        return (None, area);
    }
    let room = area.width >= PICTURE_MAX_COLUMNS + 2 + NAME_MIN_COLUMNS;
    let height = if room { HEADER_ROWS } else { 1 };
    let [header, rule, below] = Layout::vertical([
        Constraint::Length(height),
        Constraint::Length(1),
        Constraint::Min(1),
    ])
    .areas(area);
    let entry = channels::entry(app, app.channel_cursor);
    let text = if room {
        let picture = Rect {
            x: header.x + 1,
            width: PICTURE_COLUMNS,
            ..header
        };
        channels::draw_entry_picture(frame, pictures, &entry, picture, "header");
        let used = PICTURE_COLUMNS + 2;
        Rect {
            x: header.x + used,
            width: header.width.saturating_sub(used),
            ..header
        }
    } else {
        header
    };
    let width = usize::from(text.width);
    let lines = if room {
        header_lines(app, &entry, width)
    } else {
        vec![one_line(&entry, width)]
    };
    frame.render_widget(Paragraph::new(lines), text);
    (Some(rule), below)
}

/// The name, then the age of the newest video, then the counts of the grid.
fn header_lines(app: &App, entry: &Entry<'_>, width: usize) -> Vec<Line<'static>> {
    let width = width.saturating_sub(1);
    let videos = app.videos().len();
    let plural = if videos == 1 { "" } else { "s" };
    let counts = format!("{videos} video{plural}, {} unwatched", entry.unwatched);
    vec![
        padded(vec![name(entry, width)]),
        padded(vec![format::cut(&age(entry), width).dim()]),
        padded(vec![format::cut(&counts, width).dim()]),
    ]
}

/// The name and the age on the one row of a narrow grid. The age gets cut first.
fn one_line(entry: &Entry<'_>, width: usize) -> Line<'static> {
    let width = width.saturating_sub(1);
    let name = name(entry, width);
    let room = width.saturating_sub(name.width() + 2);
    let age = format::cut(&age(entry), room);
    let mut spans = vec![name];
    if !age.is_empty() {
        spans.extend([Span::raw("  "), age.dim()]);
    }
    padded(spans)
}

/// The bold name, cut to the width.
fn name(entry: &Entry<'_>, width: usize) -> Span<'static> {
    Span::styled(
        format::cut(entry.name, width),
        Style::new().add_modifier(Modifier::BOLD),
    )
}

/// The age of the newest video, empty before the first video.
fn age(entry: &Entry<'_>) -> String {
    entry
        .latest
        .map(|video| format::age(video.published, chrono::Utc::now()))
        .unwrap_or_default()
}

/// A header row after one column of padding at the left, as in schnattr.
fn padded(spans: Vec<Span<'static>>) -> Line<'static> {
    let mut line = vec![Span::raw(" ")];
    line.extend(spans);
    Line::from(line)
}
