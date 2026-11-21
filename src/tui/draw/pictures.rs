//! The pictures of the draw: the source trait, the centered cells of a picture, the bright and
//! the dimmed copy, and the picture of a channel entry or of the header as the shared frame asks
//! for it.

use ratatui::{layout::Rect, style::Color};
use tuilibr::{
    icons::{Icon, Look, render},
    terminal::Palette,
};

use crate::{
    pictures::shape::copies::{Bitmap, dimmed},
    thumbs::{ThumbCache, boxed_key, dimmed_key},
    tui::{
        app::{App, Pane},
        frame::{self, CellSize, Glyph, Shade},
    },
};

/// The source of the pictures. The TUI passes the thumbnail cache. A test passes a fake that
/// starts no download.
pub(crate) trait Pictures {
    /// When the picture is ready, the pixel size of the picture. Else its load starts.
    fn picture(&mut self, key: &str, url: &str) -> Option<(u32, u32)>;
    /// Whether the store holds this picture. A stand-in needs no download.
    fn picture_cached(&mut self, key: &str) -> bool;
    /// Stores a rendered stand-in under its own key.
    fn insert_picture(&mut self, key: String, bitmap: Bitmap);
    /// The colours of the terminal theme, for a rendered stand-in.
    fn palette(&self) -> Palette;
    /// Puts the picture on these cells in the frame that the TUI draws now.
    fn place(&mut self, key: &str, cells: Rect);
    /// An overlay covers the screen: the frame that the TUI draws now shows no picture, and a
    /// later `place` in this frame does nothing. The pictures still load.
    fn hide(&mut self);
    /// The pixel size of one terminal cell.
    fn cell_size(&self) -> CellSize;
    /// Without the Kitty protocol, no picture comes, so a picture box only takes room.
    fn shows_pictures(&self) -> bool;
}

impl Pictures for ThumbCache {
    fn picture(&mut self, key: &str, url: &str) -> Option<(u32, u32)> {
        self.get(key, url)
    }

    fn picture_cached(&mut self, key: &str) -> bool {
        self.has_picture(key)
    }

    fn insert_picture(&mut self, key: String, bitmap: Bitmap) {
        self.store_icon(key, bitmap);
    }

    fn palette(&self) -> Palette {
        self.terminal_palette()
    }

    fn place(&mut self, key: &str, cells: Rect) {
        self.place_picture(key, cells);
    }

    fn hide(&mut self) {
        self.hide_pictures();
    }

    fn cell_size(&self) -> CellSize {
        self.cell_pixels()
    }

    fn shows_pictures(&self) -> bool {
        self.kitty_protocol()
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
    pictures.place(key, centered_cells(size, pictures.cell_size(), area));
    true
}

/// The cells cannot dim a picture. So while the channel pane has the focus, the header and the
/// grid of the video pane place the dimmed copies of their pictures.
pub(super) fn videos_dimmed(app: &App) -> bool {
    app.pane == Pane::Channels
}

/// The keys of the bright and the dimmed copy of `key`, the wanted copy first. After a focus
/// change, the other copy shows until the wanted copy is ready, so the box does not go empty.
pub(super) fn shaded_keys(key: &str, dimmed: bool) -> [String; 2] {
    let (bright, dark) = (key.to_owned(), dimmed_key(key));
    if dimmed {
        [dark, bright]
    } else {
        [bright, dark]
    }
}

/// The cells of a picture of `size` pixels that fills `area` without a change of its aspect.
pub(super) fn centered_cells((width, height): (u32, u32), cell: CellSize, area: Rect) -> Rect {
    let (cell_width, cell_height) = (f64::from(cell.width.max(1)), f64::from(cell.height.max(1)));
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

/// The picture of one channel entry or of the header for the frame. When the channel page names
/// the avatar, the entry shows it. Before that, the entry shows the newest thumbnail. Each box
/// size has its own copy and Kitty id, cut to the shape of the box. So the picture fills the
/// box without a squish.
pub(super) struct EntryPicture<'a> {
    pictures: &'a mut dyn Pictures,
    /// The cache key and the URL of the picture. `None` before the first video.
    source: Option<(String, String)>,
    /// The stand-in before the picture is ready, and the glyph without the Kitty protocol.
    icon: Icon,
    /// The copy that `size` found ready, for the next `place`.
    ready: Option<String>,
    /// The icon that `stand_in_size` rendered, for the next `place_stand_in`.
    stand_in: Option<String>,
}

impl<'a> EntryPicture<'a> {
    /// One place gets one adapter with its picture source and its stand-in icon.
    pub(super) fn new(
        pictures: &'a mut dyn Pictures,
        source: Option<(String, String)>,
        icon: Icon,
    ) -> Self {
        Self {
            pictures,
            source,
            icon,
            ready: None,
            stand_in: None,
        }
    }
}

impl frame::Pictures for EntryPicture<'_> {
    fn size(&mut self, shade: Shade, columns: u16, rows: u16) -> Option<(u16, u16)> {
        let cell = self.pictures.cell_size();
        let columns = frame::square_columns(cell, rows).min(columns);
        let (key, url) = self.source.as_ref()?;
        if columns == 0 || rows == 0 {
            return None;
        }
        let pixels = (
            u32::from(columns) * u32::from(cell.width.max(1)),
            u32::from(rows) * u32::from(cell.height.max(1)),
        );
        // While the wanted copy loads, the other copy also loads, so the next focus change waits
        // for no load.
        let keys = shaded_keys(key, shade == Shade::Dimmed).map(|key| boxed_key(&key, pixels));
        let pictures = &mut *self.pictures;
        self.ready = keys
            .into_iter()
            .find(|key| pictures.picture(key, url).is_some());
        self.ready.is_some().then_some((columns, rows))
    }

    /// The copy has the pixels of the cells of `size`, so it fills them without a scale.
    fn place(&mut self, _shade: Shade, cells: Rect) -> bool {
        let Some(key) = self.ready.take() else {
            return false;
        };
        self.pictures.place(&key, cells);
        true
    }

    /// The icon fills the picture box until the thumbnail or the avatar is ready.
    fn stand_in_size(&mut self, shade: Shade, columns: u16, rows: u16) -> Option<(u16, u16)> {
        let cell = self.pictures.cell_size();
        let columns = frame::square_columns(cell, rows).min(columns);
        if columns == 0 || rows == 0 {
            return None;
        }
        let pixels = (
            u32::from(columns) * u32::from(cell.width.max(1)),
            u32::from(rows) * u32::from(cell.height.max(1)),
        );
        let base = format!("icon:{}", self.icon.name());
        let base = if shade == Shade::Dimmed {
            dimmed_key(&base)
        } else {
            base
        };
        let key = boxed_key(&base, pixels);
        if !self.pictures.picture_cached(&key) {
            let bitmap = render(
                self.icon,
                Look::badge(Color::DarkGray),
                &self.pictures.palette(),
                pixels,
            )?;
            let bitmap = if shade == Shade::Dimmed {
                dimmed(&bitmap)
            } else {
                bitmap
            };
            self.pictures.insert_picture(key.clone(), bitmap);
        }
        self.stand_in = Some(key);
        Some((columns, rows))
    }

    fn place_stand_in(&mut self, _shade: Shade, cells: Rect) {
        if let Some(key) = self.stand_in.take() {
            self.pictures.place(&key, cells);
        }
    }

    fn cell_size(&self) -> CellSize {
        self.pictures.cell_size()
    }

    fn shows_pictures(&self) -> bool {
        self.pictures.shows_pictures()
    }

    fn glyph(&mut self, _shade: Shade) -> Option<Glyph> {
        Some(Glyph {
            symbol: self.icon.glyph(),
            color: Color::DarkGray,
        })
    }
}
