//! Download and playback: yt-dlp for one video with its progress, and the video files of the
//! download directory. mpv plays a file or a stream.

mod download;
mod files;
mod mpv;
mod outcome;

pub(crate) use download::download;
pub(crate) use files::{downloaded_ids, erase_partial, find_downloaded};
pub(crate) use mpv::{play, stream};
pub(crate) use outcome::is_not_out_yet;

/// A fake program in `dir` for the tests: a shell script with `body`, mode 0o755.
#[cfg(test)]
pub(crate) fn fake_program(dir: &std::path::Path, name: &str, body: &str) -> String {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{body}")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path.display().to_string()
}
