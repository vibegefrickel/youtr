//! The video pane: a grid of cells with the thumbnail, the title line and the age line.

use chrono::{DateTime, Utc};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Margin, Rect},
    style::{Color, Modifier, Style, Stylize},
    text::Line,
    widgets::{Block, Paragraph},
};
use ratatui_image::FontSize;

use crate::{
    model::Video,
    tui::{
        app::{App, Pane},
        draw::{self, Pictures},
        format,
    },
};

/// The sizes of the grid cells for one pane area.
struct Grid {
    area: Rect,
    column_width: u16,
    /// The rows of the picture inside the frame of the cell.
    picture_rows: u16,
    cell_height: u16,
    rows: usize,
}

impl Grid {
    /// The picture inside the thumbnail box is 16:9 in pixels. The rows follow from the inner
    /// width and the pixel size of a terminal cell, at least 4.
    fn new(area: Rect, columns: usize, font: FontSize) -> Self {
        let column_width = area.width / u16::try_from(columns).unwrap_or(u16::MAX).max(1);
        let inner_width = u32::from(column_width.saturating_sub(3));
        let (cell_width, cell_height) =
            (u32::from(font.width.max(1)), u32::from(font.height.max(1)));
        let pixel_height = inner_width * cell_width * 9 / 16;
        let rows = (pixel_height + cell_height / 2) / cell_height;
        let picture_rows = u16::try_from(rows).unwrap_or(u16::MAX).max(4);
        // The frame around the picture, the title line and the age line. The rows touch.
        let cell_height = picture_rows + 2 + 2;
        Self {
            area,
            column_width,
            picture_rows,
            cell_height,
            rows: usize::from(area.height / cell_height).max(1),
        }
    }

    /// The cell without the empty column that separates it from the next one.
    fn cell(&self, row: usize, column: usize) -> Rect {
        Rect {
            x: self.area.x + column as u16 * self.column_width,
            y: self.area.y + row as u16 * self.cell_height,
            width: self.column_width.saturating_sub(1),
            height: self.cell_height,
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
    let inner = area.inner(Margin::new(1, 0));
    let grid = Grid::new(inner, app.columns, pictures.font_size());
    app.grid_rows = grid.rows;
    app.keep_video_visible();
    app.mouse.layout.cells = draw_cells(frame, app, pictures, &grid, inner);
}

/// Draws the cells of the visible rows. Returns the video index and the rect of each.
fn draw_cells(
    frame: &mut Frame<'_>,
    app: &App,
    pictures: &mut dyn Pictures,
    grid: &Grid,
    inner: Rect,
) -> Vec<(usize, Rect)> {
    let videos = app.videos();
    if videos.is_empty() {
        frame.render_widget(Paragraph::new("no videos yet").dim(), inner);
        return Vec::new();
    }
    let first = app.video_scroll * app.columns;
    let now = Utc::now();
    let mut cells = Vec::new();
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
        draw_cell(frame, pictures, video, grid, cell, &state, now);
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
        cells.push((index, cell));
    }
    cells
}

/// What a grid cell shows besides the video itself.
struct CellState {
    cursor: bool,
    watched: bool,
    /// The download state: the file exists, it downloads now, or it waits.
    marker: Option<&'static str>,
}

/// One grid cell: one frame around the thumbnail, the title line and the age line.
fn draw_cell(
    frame: &mut Frame<'_>,
    pictures: &mut dyn Pictures,
    video: &Video,
    grid: &Grid,
    cell: Rect,
    state: &CellState,
    now: DateTime<Utc>,
) {
    let border = if state.cursor {
        Style::new().fg(Color::Yellow).add_modifier(Modifier::BOLD)
    } else {
        Style::new().fg(Color::DarkGray)
    };
    // One frame holds the picture, the title and the age, so the selection marks all three.
    let block = Block::bordered().border_style(border);
    let inner = block.inner(cell);
    frame.render_widget(block, cell);
    let [picture, title, meta] = Layout::vertical([
        Constraint::Length(grid.picture_rows),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(inner);
    let (title, meta) = (
        title.inner(Margin::new(1, 0)),
        meta.inner(Margin::new(1, 0)),
    );
    // The thumbs module serves a grey, dimmed variant of the picture for a watched video.
    let key = if state.watched {
        format!("{}:watched", video.id)
    } else {
        video.id.to_string()
    };
    if !draw::place_centered(pictures, &key, &video.id.thumbnail_url(), picture) {
        frame.render_widget(Paragraph::new(video.id.as_str()).dim().centered(), picture);
    }
    let text = if state.watched {
        Style::new().add_modifier(Modifier::DIM)
    } else {
        Style::new()
    };
    let lines: Vec<Line<'_>> = format::wrap_title(&video.title, usize::from(title.width), 1)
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
    frame.render_widget(Paragraph::new(parts.join(" ")).style(text), meta);
}
