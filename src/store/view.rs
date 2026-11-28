//! `view.json`: the view settings that survive a restart.

use serde::{Deserialize, Serialize};

use crate::{paths::Paths, store::files};

#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct View {
    /// The grid columns of `+` and `-`. `None` means `grid_columns` of the config.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) grid_columns: Option<u16>,
}

impl View {
    /// A missing or broken file gives the defaults. The file holds no data to lose.
    pub(crate) fn load(paths: &Paths) -> Self {
        files::read_json(&paths.view_file())
            .inspect_err(|error| tracing::warn!(error = format!("{error:#}"), "load the view"))
            .ok()
            .flatten()
            .unwrap_or_default()
    }

    pub(crate) fn save(&self, paths: &Paths) -> anyhow::Result<()> {
        // `load` takes a broken file as the defaults, so the write needs no disk flush.
        files::write_json(
            &paths.view_file(),
            self,
            tuilibr::files::write_atomic_unsynced,
        )
    }
}
