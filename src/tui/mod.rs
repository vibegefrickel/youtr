//! The terminal UI: the channel list on the left, the thumbnail grid on the right, a status
//! line at the bottom, and vim keys.
//!
//! The skeleton has the signatures only. Milestone 1 of `docs/PLAN.md` fills them in.

use anyhow::bail;
// The skeleton does not use these crates yet. The TUI worker removes these three lines.
use crossterm as _;
use ratatui as _;
use unicode_width as _;

use crate::{config::Config, paths::Paths};

/// Loads the store, starts the first refresh and runs the event loop until `q`.
#[expect(
    clippy::unused_async,
    reason = "stub until the TUI worker implements it"
)]
pub(crate) async fn run(_config: Config, _paths: Paths) -> anyhow::Result<()> {
    bail!("the TUI is not implemented yet (docs/PLAN.md, milestone 1)")
}
