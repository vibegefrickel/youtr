//! The macOS programs behind `o` and `y`.

/// The programs behind `o` and `y`. A test points them at scripts.
pub(super) struct Helpers {
    pub(super) open: String,
    pub(super) copy: String,
}

impl Default for Helpers {
    fn default() -> Self {
        Self {
            open: "open".into(),
            copy: "pbcopy".into(),
        }
    }
}
