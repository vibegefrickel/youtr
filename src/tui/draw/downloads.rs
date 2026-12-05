//! The downloads window (`z d`): the running downloads with a progress bar, then the queue. It
//! has the size of the help window.

use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use tuilibr::cells::to_u16;

use crate::tui::{
    app::{App, Running},
    format,
    frame::{self, selection},
    help,
};

/// The rows of one entry: the title, the progress bar, an empty row.
const ENTRY_ROWS: u16 = 3;

/// Draws the window over the screen. The draw keeps the cursor inside the entries, because a
/// download can end while the window is open.
pub(super) fn draw_downloads(frame: &mut Frame<'_>, app: &mut App) {
    let area = frame.area();
    let count = app.downloads.entries().len();
    let cursor = app.window_cursor();
    app.select_window_entry(cursor);
    let title = format!(
        "Downloads: {} running, {} queued",
        app.downloads.running.len(),
        app.downloads.queue.len()
    );
    // Any key closes the help, but not this window, so the box has no hint.
    let inner = frame::dialog_box(frame, area, &title, help::size(area), None);
    if count == 0 {
        frame.render_widget(
            Paragraph::new(Span::styled("No downloads.", frame::dim())),
            inner,
        );
        return;
    }
    let per_page = usize::from((inner.height / ENTRY_ROWS).max(1));
    let offset = cursor.saturating_sub(per_page - 1);
    let entries = app.downloads.entries();
    for (slot, (video, running)) in entries.iter().enumerate().skip(offset).take(per_page) {
        let y = inner.y + to_u16(slot - offset) * ENTRY_ROWS;
        let area = Rect {
            y,
            height: 2,
            ..inner
        }
        .intersection(inner);
        let title = app.title_or_id(video);
        let mut lines = entry_lines(title, *running, usize::from(area.width));
        // The window has the focus, so the selected title gets the accent ground of the focused
        // pane. The bar keeps its colors.
        if slot == cursor
            && let Some(title) = lines.first_mut()
        {
            title.style = selection();
            let padding = usize::from(area.width).saturating_sub(title.width());
            title.spans.push(Span::raw(" ".repeat(padding)));
        }
        frame.render_widget(Paragraph::new(lines), area);
    }
}

/// The title in bold, then the bar and the percent of a running download, or `queued`.
fn entry_lines(title: &str, running: Option<&Running>, width: usize) -> Vec<Line<'static>> {
    let title = Line::from(Span::styled(
        format::cut(title, width),
        Style::new().add_modifier(Modifier::BOLD),
    ));
    let state = match running {
        None => Line::from(Span::styled("queued", frame::dim())),
        Some(Running { percent: None, .. }) => Line::from(Span::styled("starting…", frame::dim())),
        Some(Running {
            percent: Some(percent),
            ..
        }) => progress_bar(*percent, width),
    };
    vec![title, state]
}

/// `████████░░░░  42%`: the bar fills the width beside the percent.
fn progress_bar(percent: f32, width: usize) -> Line<'static> {
    let label = format!(" {percent:>3.0}%");
    let bar_width = width.saturating_sub(label.len());
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "the share is clamped to 0..=1 and the width is a few hundred columns"
    )]
    let filled = ((percent / 100.0).clamp(0.0, 1.0) * bar_width as f32).round() as usize;
    Line::from(vec![
        Span::styled("█".repeat(filled), Style::new().fg(Color::Yellow)),
        Span::styled("░".repeat(bar_width - filled), frame::dim()),
        Span::raw(label),
    ])
}

#[cfg(test)]
mod tests {
    use super::progress_bar;

    fn text(percent: f32, width: usize) -> String {
        progress_bar(percent, width)
            .spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect()
    }

    #[test]
    fn the_bar_fills_the_width_beside_the_percent() {
        assert_eq!(text(0.0, 15), "░░░░░░░░░░   0%");
        assert_eq!(text(50.0, 15), "█████░░░░░  50%");
        assert_eq!(text(100.0, 15), "██████████ 100%");
        assert_eq!(text(250.0, 15), "██████████ 250%", "the bar stops at full");
        assert_eq!(text(42.0, 3), "  42%", "no room for a bar");
    }
}
