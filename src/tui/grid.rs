//! The video pane: a grid of cells with the thumbnail, 2 title lines and the age line.

use chrono::{DateTime, Utc};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style, Stylize},
    text::Line,
    widgets::{Block, Paragraph},
};
use ratatui_image::{Resize, StatefulImage};

use crate::{
    model::Video,
    tui::{
        app::{App, Pane},
        draw::{Pictures, pane_block},
        format,
    },
};

/// The sizes of the grid cells for one pane area.
struct Grid {
    area: Rect,
    column_width: u16,
    thumbnail_height: u16,
    cell_height: u16,
    rows: usize,
}

impl Grid {
    /// The thumbnail box is 16:9 in pixels. A cell is about twice as high as wide, so the rows
    /// are the inner width times 9 / 32, at least 4.
    fn new(area: Rect, columns: usize) -> Self {
        let column_width = area.width / u16::try_from(columns).unwrap_or(u16::MAX).max(1);
        let inner_width = column_width.saturating_sub(3);
        let picture_rows = ((inner_width * 9 + 16) / 32).max(4);
        let thumbnail_height = picture_rows + 2;
        // The thumbnail, 2 title lines, the age line and 1 empty line.
        let cell_height = thumbnail_height + 4;
        Self {
            area,
            column_width,
            thumbnail_height,
            cell_height,
            rows: usize::from(area.height / cell_height).max(1),
        }
    }

    /// The cell without the empty column and line that separate it from the next one.
    fn cell(&self, row: usize, column: usize) -> Rect {
        Rect {
            x: self.area.x + column as u16 * self.column_width,
            y: self.area.y + row as u16 * self.cell_height,
            width: self.column_width.saturating_sub(1),
            height: self.cell_height - 1,
        }
        .intersection(self.area)
    }
}

pub(crate) fn draw_videos(
    frame: &mut Frame<'_>,
    app: &mut App,
    pictures: &mut dyn Pictures,
    area: Rect,
) {
    let name = app
        .selected_channel()
        .and_then(|channel| app.feed(channel))
        .map_or("All", |feed| feed.channel.name.as_str());
    let block = pane_block(format!(" {name} "), app.pane == Pane::Videos);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let grid = Grid::new(inner, app.columns);
    app.grid_rows = grid.rows;
    app.keep_video_visible();
    let app = &*app;
    let videos = app.videos();
    if videos.is_empty() {
        frame.render_widget(Paragraph::new("no videos yet").dim(), inner);
        return;
    }
    let first = app.video_scroll * app.columns;
    let now = Utc::now();
    let shown = videos.iter().enumerate().skip(first);
    for (index, video) in shown.take(grid.rows * app.columns) {
        let slot = index - first;
        let cell = grid.cell(slot / app.columns, slot % app.columns);
        let cursor = index == app.video_cursor;
        let focused = cursor && app.pane == Pane::Videos;
        let state = CellState {
            cursor: focused,
            watched: app.store.watched.contains(&video.id),
            marker: app.download_marker(&video.id),
        };
        draw_cell(frame, pictures, video, &grid, cell, &state, now);
        if cursor && !focused {
            frame.render_widget(
                Paragraph::new("▸"),
                Rect {
                    width: 1,
                    height: 1,
                    ..cell
                },
            );
        }
    }
}

/// What a grid cell shows besides the video itself.
struct CellState {
    cursor: bool,
    watched: bool,
    /// The download state: the file exists, it downloads now, or it waits.
    marker: Option<&'static str>,
}

/// One grid cell: the thumbnail box, 2 title lines and the age line.
fn draw_cell(
    frame: &mut Frame<'_>,
    pictures: &mut dyn Pictures,
    video: &Video,
    grid: &Grid,
    cell: Rect,
    state: &CellState,
    now: DateTime<Utc>,
) {
    let [thumbnail, title, meta] = Layout::vertical([
        Constraint::Length(grid.thumbnail_height),
        Constraint::Length(2),
        Constraint::Length(1),
    ])
    .areas(cell);
    let border = if state.cursor {
        Style::new().fg(Color::Yellow).add_modifier(Modifier::BOLD)
    } else {
        Style::new().fg(Color::DarkGray)
    };
    let block = Block::bordered().border_style(border);
    let picture = block.inner(thumbnail);
    frame.render_widget(block, thumbnail);
    // The thumbs module serves a grey, dimmed variant of the picture for a watched video.
    let key = if state.watched {
        format!("{}:watched", video.id)
    } else {
        video.id.to_string()
    };
    match pictures.picture(&key, &video.id.thumbnail_url()) {
        Some(protocol) => frame.render_stateful_widget(
            StatefulImage::new().resize(Resize::Fit(None)),
            picture,
            protocol,
        ),
        None => frame.render_widget(Paragraph::new(video.id.as_str()).dim().centered(), picture),
    }
    let text = if state.watched {
        Style::new().add_modifier(Modifier::DIM)
    } else {
        Style::new()
    };
    let lines: Vec<Line<'_>> = format::wrap_title(&video.title, usize::from(title.width), 2)
        .into_iter()
        .map(Line::from)
        .collect();
    frame.render_widget(Paragraph::new(lines).style(text), title);
    let mut parts: Vec<String> = Vec::new();
    if state.watched {
        parts.push("●".to_owned());
    }
    parts.extend(state.marker.map(str::to_owned));
    parts.push(format::age(video.published, now));
    let mut line = parts.join(" ");
    if let Some(views) = video.views {
        line = format!("{line} · {}", format::views(views));
    }
    frame.render_widget(Paragraph::new(line).style(text), meta);
}
