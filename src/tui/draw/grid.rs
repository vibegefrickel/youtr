//! The video pane: a grid of cells with the thumbnail, the title line and the age line.

use jiff::Timestamp;
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Margin, Rect},
    style::{Modifier, Style, Stylize},
    widgets::{Block, Paragraph},
};
use tuilibr::{
    cells::to_u16,
    time::{self, AgeStyle, LengthStyle},
};
use unicode_width::UnicodeWidthStr as _;

use crate::{
    model::Video,
    tui::{
        app::{App, Pane},
        draw::pictures::{Pictures, place_centered, shaded_keys, videos_dimmed},
        format,
        frame::CellSize,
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

/// What a grid cell shows besides the video itself.
struct CellState {
    /// The cell of the video cursor while the video pane has the focus.
    focused: bool,
    watched: bool,
    /// The video pane has no focus, so the thumbnail shows its dimmed copy.
    dimmed: bool,
    /// The download marker: the file exists, it downloads now, or it waits.
    marker: Option<&'static str>,
}

impl Grid {
    /// The picture is 16:9 in pixels. Its rows follow from the inner width and the pixel size
    /// of a terminal cell, at least 4.
    fn new(area: Rect, columns: usize, cell: CellSize) -> Self {
        let column_width = area.width / to_u16(columns).max(1);
        let inner_width = u32::from(column_width.saturating_sub(3));
        let (cell_width, cell_height) =
            (u32::from(cell.width.max(1)), u32::from(cell.height.max(1)));
        let pixel_height = inner_width * cell_width * 9 / 16;
        let rows = (pixel_height + cell_height / 2) / cell_height;
        let picture_rows = u16::try_from(rows).unwrap_or(u16::MAX).max(4);
        // The picture rows, then 2 rows for the frame, then the title line and the age line. The
        // rows touch.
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
            x: self.area.x + to_u16(column) * self.column_width,
            y: self.area.y + to_u16(row) * self.cell_height,
            width: self.column_width.saturating_sub(1),
            height: self.cell_height,
        }
        .intersection(self.area)
    }
}

/// What the draw of the grid hands back to the app. The draw borrows the shown videos from the
/// app, so the caller stores these values after the draw.
pub(super) struct DrawnGrid {
    pub(super) rows: usize,
    pub(super) scroll: usize,
    /// The video index and the rect of each drawn cell, for the mouse.
    pub(super) cells: Vec<(usize, Rect)>,
}

pub(super) fn draw_videos(
    frame: &mut Frame<'_>,
    app: &App,
    videos: &[&Video],
    pictures: &mut dyn Pictures,
    area: Rect,
) -> DrawnGrid {
    let inner = area.inner(Margin::new(1, 0));
    let grid = Grid::new(inner, app.columns, pictures.cell_size());
    let scroll = grid_scroll(app, grid.rows, videos.len());
    let cells = draw_cells(frame, app, videos, pictures, &grid, inner, scroll);
    DrawnGrid {
        rows: grid.rows,
        scroll,
        cells,
    }
}

/// The cursor stays visible, and a taller grid scrolls back, so no rows stay empty below the
/// last video.
fn grid_scroll(app: &App, rows: usize, count: usize) -> usize {
    app.video_scroll_for(rows)
        .min(count.div_ceil(app.columns).saturating_sub(rows))
}

/// Returns the video index and the rect of each drawn cell, for the mouse.
fn draw_cells(
    frame: &mut Frame<'_>,
    app: &App,
    videos: &[&Video],
    pictures: &mut dyn Pictures,
    grid: &Grid,
    inner: Rect,
    scroll: usize,
) -> Vec<(usize, Rect)> {
    if videos.is_empty() {
        frame.render_widget(Paragraph::new("no videos yet").dim(), inner);
        return Vec::new();
    }
    let first = scroll * app.columns;
    let now = Timestamp::now();
    let mut cells = Vec::new();
    let shown = videos.iter().enumerate().skip(first);
    for (index, video) in shown.take(grid.rows * app.columns) {
        let slot = index - first;
        let cell = grid.cell(slot / app.columns, slot % app.columns);
        let state = CellState {
            focused: index == app.video_cursor && app.pane == Pane::Videos,
            watched: app.store.watched.contains(&video.id),
            dimmed: videos_dimmed(app),
            marker: app.downloads.marker(&video.id),
        };
        draw_cell(frame, pictures, video, grid, cell, &state, now);
        cells.push((index, cell));
    }
    cells
}

/// One frame holds the picture, the title and the age, so the selection marks all three.
fn draw_cell(
    frame: &mut Frame<'_>,
    pictures: &mut dyn Pictures,
    video: &Video,
    grid: &Grid,
    cell: Rect,
    state: &CellState,
    now: Timestamp,
) {
    // The cursor shows only in the focused grid, so only one pane shows a selection frame. The
    // frame takes the accent of the shared frame, like every highlight of the active state.
    let border = if state.focused {
        crate::tui::frame::accent_bold()
    } else {
        Style::new().fg(crate::tui::frame::box_color(false))
    };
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
    // The thumbnail cache greys and dims the picture of the `:watched` key.
    let key = if state.watched {
        format!("{}:watched", video.id)
    } else {
        video.id.to_string()
    };
    let url = video.id.thumbnail_url();
    let [wanted, other] = shaded_keys(&key, state.dimmed);
    if !place_centered(pictures, &wanted, &url, picture)
        && !place_centered(pictures, &other, &url, picture)
    {
        frame.render_widget(Paragraph::new(video.id.as_str()).dim().centered(), picture);
    }
    let text = if state.watched {
        Style::new().add_modifier(Modifier::DIM)
    } else {
        Style::new()
    };
    let line = format::cut(&video.title, usize::from(title.width));
    frame.render_widget(Paragraph::new(line).style(text), title);
    let age = time::age(video.published, now, AgeStyle::Plain);
    let parts: Vec<&str> = [state.watched.then_some("●"), state.marker, Some(&age)]
        .into_iter()
        .flatten()
        .collect();
    let mut line = parts.join(" ");
    // The length shows before the play how much time the video takes. A narrow cell drops it,
    // so the age never gets cut.
    if let Some(seconds) = video.duration {
        let with_length = format!(
            "{line} · {}",
            time::media_length(u64::from(seconds), LengthStyle::Short)
        );
        if with_length.width() <= usize::from(meta.width) {
            line = with_length;
        }
    }
    frame.render_widget(Paragraph::new(line).style(text), meta);
}
