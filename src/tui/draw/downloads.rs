//! The downloads window (`s`): the running downloads with a progress bar, then the queue. It
//! has the size of the help window.

use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style, Stylize},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Padding, Paragraph},
};

use crate::tui::{
    app::{App, Running},
    format, help,
};

/// The rows of one entry: the title, the progress bar, an empty row.
const ENTRY_ROWS: u16 = 3;

/// Draws the window over the screen. The draw keeps the cursor inside the entries, because a
/// download can end while the window is open.
pub(super) fn draw_downloads(frame: &mut Frame<'_>, app: &mut App) {
    let Some((rect, _)) = help::window(frame.area()) else {
        return;
    };
    let count = app.download_entries().len();
    let cursor = app
        .downloads_window
        .unwrap_or_default()
        .min(count.saturating_sub(1));
    app.downloads_window = Some(cursor);
    frame.render_widget(Clear, rect);
    let title = format!(
        " downloads: {} running, {} queued ",
        app.downloads.len(),
        app.queue.len()
    );
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::new().fg(Color::Yellow))
        .padding(Padding::horizontal(1))
        .title(title)
        .title_bottom(
            Line::from(" j k select · c cancels · esc closes ".dark_gray()).right_aligned(),
        );
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    if count == 0 {
        frame.render_widget(Paragraph::new("No downloads.".dark_gray()), inner);
        return;
    }
    let per_page = usize::from((inner.height / ENTRY_ROWS).max(1));
    let offset = cursor.saturating_sub(per_page - 1);
    let entries = app.download_entries();
    for (slot, (video, running)) in entries.iter().enumerate().skip(offset).take(per_page) {
        let y = inner.y + u16::try_from(slot - offset).unwrap_or(u16::MAX) * ENTRY_ROWS;
        let area = Rect {
            y,
            height: 2,
            ..inner
        }
        .intersection(inner);
        let title = app.title_of(video).unwrap_or(video.as_str());
        let mut lines = entry_lines(title, *running, usize::from(area.width));
        // The window has the focus, so the selected title gets reverse video, as the selected
        // chat in schnattr. The bar keeps its colors.
        if slot == cursor
            && let Some(title) = lines.first_mut()
        {
            title.style = Style::new().add_modifier(Modifier::REVERSED);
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
        None => Line::from("queued".dark_gray()),
        Some(Running { percent: None, .. }) => Line::from("starting…".dark_gray()),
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
        Span::styled(
            "░".repeat(bar_width - filled),
            Style::new().fg(Color::DarkGray),
        ),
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
