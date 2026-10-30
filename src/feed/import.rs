//! `youtr import <file>`: reads the `subscriptions.csv` of a Google Takeout export (columns
//! `Channel Id`, `Channel Url`, `Channel Title`) and adds the channels to `channels.toml`.
//! Channels that are in the file already keep their place.

use std::path::Path;

use anyhow::bail;
// The skeleton does not use this crate yet. The feed worker removes this line.
use csv as _;

use crate::paths::Paths;

pub(crate) fn run(_paths: &Paths, _file: &Path) -> anyhow::Result<()> {
    bail!("import is not implemented yet (docs/PLAN.md, milestone 1)")
}
