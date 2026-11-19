//! The header above the grid names what the grid shows: the picture, the name and the facts of
//! the entry, then a rule. A channel shows its handle, its upload rhythm, its counts
//! and its description. `All` and `Unwatched` show the counts of the grid.

use jiff::Timestamp;
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style, Stylize},
    text::{Line, Span},
    widgets::Paragraph,
};
use tuilibr::time::{self, AgeStyle};

use crate::{
    model::{ChannelFeed, Video},
    tui::{
        app::App,
        draw::{
            channels::{self, Entry},
            pictures::{EntryPicture, Pictures, draw_stand_in, videos_dimmed},
        },
        format,
        frame::{self, HEADER_ROWS},
    },
};

/// The rows that the grid keeps below the 4-row header: one whole cell with 4 picture rows,
/// the frame, the title and the age. A shorter area gets the one-row header.
const GRID_MIN_ROWS: u16 = 8;
/// The lowest area with the 4-row header: the header, its rule and one whole grid cell.
const PICTURE_MIN_HEIGHT: u16 = HEADER_ROWS + 1 + GRID_MIN_ROWS;

/// Draws the header of the entry that the grid shows, with its rule. Returns the area below
/// the rule. A tiny area gets no header. The picture dims with the video pane.
pub(super) fn draw_header(
    frame: &mut Frame<'_>,
    app: &App,
    pictures: &mut dyn Pictures,
    area: Rect,
) -> Rect {
    let entry = channels::entry(app, app.channel_cursor);
    let mut picture = EntryPicture::new(pictures, entry.picture_source());
    let draw = if videos_dimmed(app) {
        frame::draw_dimmed_header
    } else {
        frame::draw_header
    };
    let Some(areas) = draw(frame, Some(&mut picture), area, PICTURE_MIN_HEIGHT) else {
        return area;
    };
    if !areas.single_row && !picture.placed() {
        // The picture box ends one column before the text.
        let width = areas.text.x.saturating_sub(area.x + 2);
        draw_stand_in(
            frame,
            Rect {
                x: area.x + 1,
                width,
                ..areas.text
            },
        );
    }
    let width = usize::from(areas.text.width);
    let lines = if areas.single_row {
        vec![one_line(&entry, width)]
    } else {
        header_lines(app, &entry, width)
    };
    frame.render_widget(Paragraph::new(lines), areas.text);
    areas.below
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
        .map_or_default(|handle| format::cut(handle, room));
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
    joined([Some(entry.age(Timestamp::now())), rhythm])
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
        feed.fetched_at.map(|fetched| {
            format!(
                "checked {}",
                time::age(fetched, Timestamp::now(), AgeStyle::Plain)
            )
        }),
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
        padded(vec![format::cut(&entry.age(Timestamp::now()), width).dim()]),
        padded(vec![format::cut(&counts, width).dim()]),
    ]
}

/// The name and the age on the one row of a narrow grid. The draw cuts the age first.
fn one_line(entry: &Entry<'_>, width: usize) -> Line<'static> {
    let width = width.saturating_sub(1);
    let name = name(entry, width);
    let room = width.saturating_sub(name.width() + 2);
    let age = format::cut(&entry.age(Timestamp::now()), room);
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
