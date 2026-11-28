//! The JSON files of the store.

use std::path::Path;

use anyhow::Context;
use serde::{Serialize, de::DeserializeOwned};

/// If the file does not exist, the result is `None`.
pub(super) fn read_json<T: DeserializeOwned>(path: &Path) -> anyhow::Result<Option<T>> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error).with_context(|| format!("read {}", path.display())),
    };
    serde_json::from_slice(&bytes)
        .map(Some)
        .with_context(|| format!("parse {}", path.display()))
}

/// Writes through a temporary file, so a crash of the app leaves the old file intact. `write` is
/// `write_atomic` for data, or `write_atomic_unsynced` for a file that holds nothing to lose.
pub(super) fn write_json<T: Serialize>(
    path: &Path,
    value: &T,
    write: fn(&Path, &[u8], Option<u32>) -> std::io::Result<()>,
) -> anyhow::Result<()> {
    let text =
        serde_json::to_vec(value).with_context(|| format!("serialize {}", path.display()))?;
    write(path, &text, None).with_context(|| format!("write {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_file_reads_as_none() {
        let dir = tempfile::tempdir().unwrap();
        let value: Option<Vec<u8>> = read_json(&dir.path().join("none.json")).unwrap();
        assert_eq!(value, None);
    }

    #[test]
    fn a_file_with_broken_json_names_its_path() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("broken.json");
        std::fs::write(&path, "{").unwrap();
        let error = read_json::<Vec<u8>>(&path).unwrap_err();
        assert!(format!("{error:#}").contains("broken.json"), "{error:#}");
    }

    #[test]
    fn a_directory_in_place_of_the_file_is_a_read_error() {
        let dir = tempfile::tempdir().unwrap();
        read_json::<Vec<u8>>(dir.path()).unwrap_err();
    }

    #[test]
    fn write_creates_the_directory_and_leaves_no_temporary_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("below/a.json");
        write_json(&path, &vec![1_u8, 2], tuilibr::files::write_atomic).unwrap();
        assert_eq!(read_json::<Vec<u8>>(&path).unwrap(), Some(vec![1, 2]));
        assert_eq!(
            std::fs::read_dir(path.parent().unwrap()).unwrap().count(),
            1
        );
    }

    #[test]
    fn a_path_without_a_parent_is_a_write_error() {
        assert!(write_json(Path::new("/"), &1_u8, tuilibr::files::write_atomic).is_err());
    }
}
