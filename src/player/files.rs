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

/// Erases what stopped yt-dlp runs of the videos leave. These are the `.part` and `.ytdl`
/// files, the single streams before the merge and the temp file of the merge. A finished video
/// file and a thumbnail stay. One directory read serves all videos. Returns the erased count.
pub(crate) fn erase_partial(download_dir: &Path, videos: &[VideoId]) -> usize {
    files(download_dir)
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| videos.iter().any(|video| is_partial_of(name, video)))
        })
        .filter(|path| match std::fs::remove_file(path) {
            Ok(()) => true,
            Err(error) => {
                tracing::warn!(path = %path.display(), %error, "erase a partial download");
                false
            }
        })
        .count()
}

/// If the name is a temp file of a yt-dlp run of the video, the result is `true`. The last
/// `[…]` must hold the id, because a title can hold the id of another video in brackets.
fn is_partial_of(name: &str, video: &VideoId) -> bool {
    let Some(tail) = name
        .rsplit_once('[')
        .and_then(|(_, rest)| rest.strip_prefix(video.as_str()))
        .and_then(|rest| rest.strip_prefix("]."))
    else {
        return false;
    };
    // A single stream is `<title> [<id>].f<format>.<ext>`, for example `f251-drc.webm`.
    let stream = tail
        .strip_prefix('f')
        .and_then(|rest| rest.split_once('.'))
        .is_some_and(|(format, _)| {
            !format.is_empty()
                && format
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        });
    // yt-dlp writes these suffixes in lower case.
    let last = tail.rsplit_once('.').map(|(_, extension)| extension);
    stream
        || tail.starts_with("temp.")
        || matches!(last, Some("part" | "ytdl"))
        || tail.contains(".part-Frag")
}

fn video_files(download_dir: &Path) -> impl Iterator<Item = (VideoId, PathBuf)> {
    files(download_dir).filter_map(|path| Some((video_id_of(&path)?, path)))
}

/// The files of the download directory. A missing directory has no files.
fn files(download_dir: &Path) -> impl Iterator<Item = PathBuf> {
    std::fs::read_dir(download_dir)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_file())
}

/// Only a media container counts, so a thumbnail or a temporary file of yt-dlp (`.part`,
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
        "mp4"
            | "mkv"
            | "webm"
            | "avi"
            | "mov"
            | "flv"
            | "wmv"
            | "mpeg"
            | "mpg"
            | "m4v"
            | "3gp"
            | "m4a"
            | "mp3"
            | "opus"
            | "ogg"
            | "aac"
            | "flac"
            | "wav"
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
    fn find_downloaded_finds_audio_file() {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("Title [abcdefghijk].m4a"), b"").unwrap();
        let found = find_downloaded(dir.path(), &VideoId::new("abcdefghijk"));
        assert_eq!(found, Some(dir.path().join("Title [abcdefghijk].m4a")));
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

    #[test]
    fn erase_partial_keeps_finished_files_and_other_videos() {
        let dir = tempdir().unwrap();
        let names = [
            "Done [abc12345678].mp4",
            "Done [abc12345678].f399.mp4.part",
            "Done [abc12345678].f251.webm",
            "Done [abc12345678].f140.m4a",
            "Done [abc12345678].m4a.part",
            "Done [abc12345678].mp4.ytdl",
            "Done [abc12345678].temp.mp4",
            "Done [abc12345678].webp",
            "Other [xyz12345678].mp4.part",
            "Reaction to [abc12345678] [xyz12345678].mp4.part",
        ];
        for name in names {
            fs::write(dir.path().join(name), b"x").unwrap();
        }
        assert_eq!(erase_partial(dir.path(), &[VideoId::new("abc12345678")]), 6);
        let mut left: Vec<String> = fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(
            left,
            [
                "Done [abc12345678].mp4",
                "Done [abc12345678].webp",
                "Other [xyz12345678].mp4.part",
                "Reaction to [abc12345678] [xyz12345678].mp4.part",
            ]
        );
        assert_eq!(
            erase_partial(&dir.path().join("missing"), &[VideoId::new("a")]),
            0
        );
    }
}
