//! The header above the grid names what the grid shows: the picture, the name and the facts of
//! the entry, then a rule. A channel shows its handle, its upload rhythm, its counts
//! and its description. `All` and `Unwatched` show the counts of the grid.

use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Modifier, Style, Stylize},
    text::{Line, Span},
    widgets::Paragraph,
};

use crate::{
    model::{ChannelFeed, Video},
    tui::{
        app::App,
        draw::{
            channels::{self, Entry},
            pictures::Pictures,
        },
        format,
    },
};

/// The header rows with the picture at the left. A narrow grid gets one row without a picture.
const HEADER_ROWS: u16 = 4;
/// The widest a header picture gets. A square of 4 rows takes about 8 columns.
const PICTURE_MAX_COLUMNS: u16 = 12;
/// The header shows the picture only with this much room beside it for the name.
const NAME_MIN_COLUMNS: u16 = 10;
/// The rows that the grid keeps below the 4-row header: one whole cell with 4 picture rows,
/// the frame, the title and the age. A shorter area gets the one-row header.
const GRID_MIN_ROWS: u16 = 8;

/// Draws the header of the entry that the grid shows. Returns the row of its rule, which
/// `draw_lines` draws, and the area below the rule. A tiny area gets no header.
pub(super) fn draw_header(
    frame: &mut Frame<'_>,
    app: &App,
    pictures: &mut dyn Pictures,
    area: Rect,
) -> (Option<Rect>, Rect) {
    if area.height < 3 || area.width < 8 {
        return (None, area);
    }
    let columns =
        channels::square_columns(pictures.font_size(), HEADER_ROWS).min(PICTURE_MAX_COLUMNS);
    // The widest picture sets the bound, so the header does not switch its form with the font.
    let room = area.width >= PICTURE_MAX_COLUMNS + 2 + NAME_MIN_COLUMNS
        && area.height >= HEADER_ROWS + 1 + GRID_MIN_ROWS;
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
            width: columns,
            ..header
        };
        channels::draw_entry_picture(frame, pictures, &entry, picture, channels::Shade::Header);
        let used = columns + 2;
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

/// The rows beside the picture, each cut to the width.
fn header_lines(app: &App, entry: &Entry<'_>, width: usize) -> Vec<Line<'static>> {
    let width = width.saturating_sub(1);
    match entry.feed {
        Some(feed) => channel_lines(app, entry, feed, width),
        None => pinned_lines(app, entry, width),
    }
}

/// The name and the handle, the age and the upload rhythm, the counts and the last refresh,
/// then the first line of the description.
fn channel_lines(
    app: &App,
    entry: &Entry<'_>,
    feed: &ChannelFeed,
    width: usize,
) -> Vec<Line<'static>> {
    let shown: Vec<&Video> = feed
        .full_length()
        .filter(|video| !app.not_out_yet.contains(&video.id))
        .collect();
    let description = feed
        .about
        .as_ref()
        .and_then(|about| about.description.as_deref())
        .and_then(|text| text.lines().map(str::trim).find(|line| !line.is_empty()))
        .unwrap_or_default();
    vec![
        padded(name_and_handle(entry, feed, width)),
        padded(vec![format::cut(&activity(entry, &shown), width).dim()]),
        padded(vec![
            format::cut(&counts(app, entry, feed, &shown), width).dim(),
        ]),
        padded(vec![format::cut(description, width).dim()]),
    ]
}

/// The bold name, then the handle in the room that the name leaves.
fn name_and_handle(entry: &Entry<'_>, feed: &ChannelFeed, width: usize) -> Vec<Span<'static>> {
    let name = name(entry, width);
    let room = width.saturating_sub(name.width() + 2);
    let handle = feed
        .about
        .as_ref()
        .and_then(|about| about.handle.as_deref())
        .map(|handle| format::cut(handle, room))
        .unwrap_or_default();
    let mut spans = vec![name];
    if !handle.is_empty() {
        spans.extend([Span::raw("  "), handle.dim()]);
    }
    spans
}

/// The age of the newest video and how often the channel uploads.
fn activity(entry: &Entry<'_>, shown: &[&Video]) -> String {
    let dates = shown.iter().map(|video| video.published);
    let rhythm = dates
        .clone()
        .min()
        .zip(dates.max())
        .and_then(|(oldest, newest)| format::rhythm(shown.len(), oldest, newest));
    joined([Some(entry.age(chrono::Utc::now())), rhythm])
}

/// What waits for the user, what is on disk, and how fresh the list is.
fn counts(app: &App, entry: &Entry<'_>, feed: &ChannelFeed, shown: &[&Video]) -> String {
    let downloaded = shown
        .iter()
        .filter(|video| app.downloads.files.contains(&video.id))
        .count();
    let unwatched = match entry.unwatched {
        0 => "all watched".to_owned(),
        unwatched => format!("{unwatched} unwatched"),
    };
    joined([
        Some(unwatched),
        (downloaded > 0).then(|| format!("{downloaded} downloaded")),
        feed.fetched_at
            .map(|fetched| format!("checked {}", format::age(fetched, chrono::Utc::now()))),
    ])
}

/// The non-empty parts, with a comma between each two.
fn joined<const N: usize>(parts: [Option<String>; N]) -> String {
    parts
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}

/// The name, then the age of the newest video, then the counts of the grid.
fn pinned_lines(app: &App, entry: &Entry<'_>, width: usize) -> Vec<Line<'static>> {
    let videos = app.videos().len();
    let plural = if videos == 1 { "" } else { "s" };
    let counts = format!("{videos} video{plural}, {} unwatched", entry.unwatched);
    vec![
        padded(vec![name(entry, width)]),
        padded(vec![
            format::cut(&entry.age(chrono::Utc::now()), width).dim(),
        ]),
        padded(vec![format::cut(&counts, width).dim()]),
    ]
}

/// The name and the age on the one row of a narrow grid. The draw cuts the age first.
fn one_line(entry: &Entry<'_>, width: usize) -> Line<'static> {
    let width = width.saturating_sub(1);
    let name = name(entry, width);
    let room = width.saturating_sub(name.width() + 2);
    let age = format::cut(&entry.age(chrono::Utc::now()), room);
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

/// A header row after one column of padding, so the text does not touch the divider.
fn padded(spans: Vec<Span<'static>>) -> Line<'static> {
    let mut line = vec![Span::raw(" ")];
    line.extend(spans);
    Line::from(line)
}
