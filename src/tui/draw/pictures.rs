//! The pictures of the draw: the source trait, the centered cells of a picture, and the
//! picture of a channel entry or of the header as the shared frame asks for it.

use ratatui::{Frame, layout::Rect, style::Stylize as _, text::Line, widgets::Paragraph};
use ratatui_image::FontSize;

use crate::{
    thumbs::{ThumbCache, boxed_key, dimmed_key},
    tui::frame::{self, Shade},
};

/// The source of the pictures. The TUI passes the thumbnail cache. A test passes a fake that
/// starts no download.
pub(crate) trait Pictures {
    /// When the picture is ready, the pixel size of the picture. Else its load starts.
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

/// The pictures while the help or the downloads window is open: they load as usual and get no
/// placement.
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
/// Returns `false` while the picture loads and for an empty area.
pub(super) fn place_centered(
    pictures: &mut dyn Pictures,
    key: &str,
    url: &str,
    area: Rect,
) -> bool {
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
        x: area.x + area.width.saturating_sub(columns) / 2,
        y: area.y + area.height.saturating_sub(rows) / 2,
        width: columns,
        height: rows,
    }
}

/// The picture of one channel entry or of the header for the frame: the avatar, or until the
/// channel page names it, the newest thumbnail. Each box size has its own copy and Kitty id,
/// cut to the shape of the box, so the picture fills the box without a squish.
pub(super) struct EntryPicture<'a> {
    pictures: &'a mut dyn Pictures,
    /// The cache key and the URL of the picture. `None` before the first video.
    source: Option<(String, String)>,
    /// The copy that `size` found ready, with its pixel size, for the next `place`.
    ready: Option<(String, (u32, u32))>,
    /// A copy of the picture is ready, so the box needs no stand-in.
    placed: bool,
}

impl<'a> EntryPicture<'a> {
    /// One place gets one adapter, so `placed` tells about that place only.
    pub(super) fn new(pictures: &'a mut dyn Pictures, source: Option<(String, String)>) -> Self {
        Self {
            pictures,
            source,
            ready: None,
            placed: false,
        }
    }

    /// The frame cannot draw the stand-in, so the caller draws it when this is `false`.
    pub(super) fn placed(&self) -> bool {
        self.placed
    }
}

impl frame::Pictures for EntryPicture<'_> {
    fn size(&mut self, shade: Shade, columns: u16, rows: u16) -> Option<(u16, u16)> {
        let font = self.pictures.font_size();
        let columns = frame::square_columns(font, rows).min(columns);
        let (key, url) = self.source.as_ref()?;
        if columns == 0 || rows == 0 {
            return None;
        }
        let pixels = (
            u32::from(columns) * u32::from(font.width.max(1)),
            u32::from(rows) * u32::from(font.height.max(1)),
        );
        let bright = boxed_key(key, pixels);
        // After a focus change, the other copy shows until the wanted one is ready, so the box
        // does not go empty. This also loads both copies, so the next change is instant.
        let keys = match shade {
            Shade::Header => vec![bright],
            Shade::Bright => vec![bright, boxed_key(&dimmed_key(key), pixels)],
            Shade::Dimmed => vec![boxed_key(&dimmed_key(key), pixels), bright],
        };
        let pictures = &mut *self.pictures;
        self.ready = keys
            .into_iter()
            .find_map(|key| pictures.picture(&key, url).map(|size| (key, size)));
        self.ready.is_some().then_some((columns, rows))
    }

    fn place(&mut self, _shade: Shade, cells: Rect) -> bool {
        let Some((key, size)) = self.ready.take() else {
            return false;
        };
        let cells = centered_cells(size, self.pictures.font_size(), cells);
        self.pictures.place(&key, cells);
        self.placed = true;
        true
    }

    fn stand_in_size(&mut self, _shade: Shade, _columns: u16, _rows: u16) -> Option<(u16, u16)> {
        None
    }

    fn place_stand_in(&mut self, _shade: Shade, _cells: Rect) {}

    fn font_size(&self) -> FontSize {
        self.pictures.font_size()
    }
}

/// The dark grey `░` fill of a picture box without a picture.
pub(super) fn draw_stand_in(frame: &mut Frame<'_>, area: Rect) {
    let fill = Line::from("░".repeat(usize::from(area.width)));
    let lines = vec![fill; usize::from(area.height)];
    frame.render_widget(Paragraph::new(lines).dark_gray(), area);
}
