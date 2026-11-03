//! The video files of the download directory. yt-dlp names each file `<title> [<id>].<ext>`,
//! so the id finds the file.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use crate::model::VideoId;

/// The file of the video, so `Enter` plays it without a new download.
pub(crate) fn find_downloaded(download_dir: &Path, video: &VideoId) -> Option<PathBuf> {
    video_files(download_dir)
        .find(|(id, _)| id == video)
        .map(|(_, path)| path)
}

/// The ids of every video file, from one directory read, for the grid markers.
pub(crate) fn downloaded_ids(download_dir: &Path) -> HashSet<VideoId> {
    video_files(download_dir).map(|(id, _)| id).collect()
}

/// A missing directory has no files.
fn video_files(download_dir: &Path) -> impl Iterator<Item = (VideoId, PathBuf)> {
    std::fs::read_dir(download_dir)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_file())
        .filter_map(|path| Some((video_id_of(&path)?, path)))
}

/// Only a video container counts, so a thumbnail or a temporary file of yt-dlp (`.part`,
/// `.part-Frag1`, `.ytdl`) gives no id.
fn video_id_of(path: &Path) -> Option<VideoId> {
    let extension = path.extension()?.to_str()?;
    if !is_video_extension(extension) {
        return None;
    }
    let stem = path.file_stem()?.to_str()?.strip_suffix(']')?;
    let (_, id) = stem.rsplit_once('[')?;
    (!id.is_empty()).then(|| VideoId::new(id))
}

fn is_video_extension(extension: &str) -> bool {
    matches!(
        extension.to_ascii_lowercase().as_str(),
        "mp4" | "mkv" | "webm" | "avi" | "mov" | "flv" | "wmv" | "mpeg" | "mpg" | "m4v" | "3gp"
    )
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::tempdir;

    use super::*;

    #[test]
    fn downloaded_ids_take_only_video_files() {
        let dir = tempdir().unwrap();
        let names = [
            "Title [abc12345678].mp4",
            "Other [xyz12345678].mp4.part",
            "Pic [pic12345678].webp",
            "Frag [frg12345678].mp4.part-Frag1",
        ];
        for name in names {
            fs::write(dir.path().join(name), b"x").unwrap();
        }
        let ids = downloaded_ids(dir.path());
        assert_eq!(ids, HashSet::from([VideoId::new("abc12345678")]));
        assert!(downloaded_ids(&dir.path().join("missing")).is_empty());
    }

    #[test]
    fn find_downloaded_finds_matching_file() {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("Title [abc123].mp4"), b"").unwrap();
        let found = find_downloaded(dir.path(), &VideoId::new("abc123"));
        assert_eq!(found, Some(dir.path().join("Title [abc123].mp4")));
    }

    #[test]
    fn find_downloaded_ignores_temporary_file() {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("Title [abc123].mp4.part"), b"").unwrap();
        let found = find_downloaded(dir.path(), &VideoId::new("abc123"));
        assert!(found.is_none());
    }

    #[test]
    fn find_downloaded_ignores_thumbnail() {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("Title [abc123].webp"), b"").unwrap();
        let found = find_downloaded(dir.path(), &VideoId::new("abc123"));
        assert!(found.is_none());
    }

    #[test]
    fn find_downloaded_ignores_other_id() {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("Other [xyz].mkv"), b"").unwrap();
        let found = find_downloaded(dir.path(), &VideoId::new("abc123"));
        assert!(found.is_none());
    }

    #[test]
    fn find_downloaded_missing_directory() {
        let found = find_downloaded(Path::new("/does/not/exist"), &VideoId::new("abc123"));
        assert!(found.is_none());
    }
}
