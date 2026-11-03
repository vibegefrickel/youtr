//! The pictures of the draw: the source trait and the centered cells of a picture.

use ratatui::layout::Rect;
use ratatui_image::FontSize;

use crate::thumbs::ThumbCache;

/// The source of the pictures. The TUI passes the thumbnail cache, a test passes a fake that
/// starts no download.
pub(crate) trait Pictures {
    /// The pixel size of the picture when it is ready. Else its load starts.
    fn picture(&mut self, key: &str, url: &str) -> Option<(u32, u32)>;
    /// Puts the picture on these cells in the frame that the TUI draws now.
    fn place(&mut self, key: &str, cells: Rect);
    /// The pixel size of one terminal cell.
    fn font_size(&self) -> FontSize;
}

impl Pictures for ThumbCache {
    fn picture(&mut self, key: &str, url: &str) -> Option<(u32, u32)> {
        self.get(key, url)
    }

    fn place(&mut self, key: &str, cells: Rect) {
        self.place_picture(key, cells);
    }

    fn font_size(&self) -> FontSize {
        self.cell_pixels()
    }
}

/// The pictures while the help screen is open: they load as usual and get no placement.
pub(super) struct Hidden<'a>(pub(super) &'a mut dyn Pictures);

impl Pictures for Hidden<'_> {
    fn picture(&mut self, key: &str, url: &str) -> Option<(u32, u32)> {
        self.0.picture(key, url)
    }

    fn place(&mut self, _key: &str, _cells: Rect) {}

    fn font_size(&self) -> FontSize {
        self.0.font_size()
    }
}

/// Places the picture in the middle of the area, as large as its aspect allows, in whole cells.
/// `false` while the picture loads and for an empty area.
pub(super) fn place_centered(
    pictures: &mut dyn Pictures,
    key: &str,
    url: &str,
    area: Rect,
) -> bool {
    // A picture needs at least one cell, and `centered_cells` subtracts from the area size.
    if area.is_empty() {
        return false;
    }
    let Some(size) = pictures.picture(key, url) else {
        return false;
    };
    pictures.place(key, centered_cells(size, pictures.font_size(), area));
    true
}

/// The cells of a picture of `size` pixels that fills `area` without a change of its aspect.
pub(super) fn centered_cells((width, height): (u32, u32), font: FontSize, area: Rect) -> Rect {
    let (cell_width, cell_height) = (f64::from(font.width.max(1)), f64::from(font.height.max(1)));
    let (area_width, area_height) = (
        f64::from(area.width) * cell_width,
        f64::from(area.height) * cell_height,
    );
    let scale = (area_width / f64::from(width.max(1))).min(area_height / f64::from(height.max(1)));
    let cells = |pixels: u32, cell: f64, limit: u16| {
        let count = (f64::from(pixels) * scale / cell).round();
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "the count is rounded, positive and at most the area"
        )]
        let count = count.clamp(1.0, f64::from(limit)) as u16;
        count
    };
    let columns = cells(width, cell_width, area.width.max(1));
    let rows = cells(height, cell_height, area.height.max(1));
    Rect {
        x: area.x + (area.width - columns) / 2,
        y: area.y + (area.height - rows) / 2,
        width: columns,
        height: rows,
    }
}
