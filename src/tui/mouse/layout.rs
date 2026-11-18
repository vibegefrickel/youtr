//! The screen areas of the last draw and the hit test on them.

use ratatui::layout::{Position, Rect};

/// The layout is empty until the first draw.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct ScreenLayout {
    pub(crate) screen: Rect,
    /// The whole panes, for the wheel. In the maximal layout, the areas inside the boxes.
    pub(crate) channels: Rect,
    pub(crate) videos: Rect,
    /// The channel cursor index and the rows of each visible entry.
    pub(crate) entries: Vec<(usize, Rect)>,
    /// The video index and the rect of each visible grid cell.
    pub(crate) cells: Vec<(usize, Rect)>,
}

/// A list index under a screen position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Target {
    Channel(usize),
    Video(usize),
}

impl ScreenLayout {
    pub(super) fn target(&self, position: Position) -> Option<Target> {
        let hit = |areas: &[(usize, Rect)]| {
            areas
                .iter()
                .find(|(_, rect)| rect.contains(position))
                .map(|(index, _)| *index)
        };
        hit(&self.entries)
            .map(Target::Channel)
            .or_else(|| hit(&self.cells).map(Target::Video))
    }
}
