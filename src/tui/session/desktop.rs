//! The macOS helpers for `o` and `y`.

use std::{io::Write as _, process::Stdio};

use anyhow::Context;

/// `open` hands the URL to the default browser and returns after a moment.
pub(super) fn open_in_browser(url: &str) -> anyhow::Result<()> {
    let status = std::process::Command::new("open")
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .context("run open")?;
    anyhow::ensure!(status.success(), "open failed: {status}");
    Ok(())
}

pub(super) fn copy_to_clipboard(url: &str) -> anyhow::Result<()> {
    let mut child = std::process::Command::new("pbcopy")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .context("run pbcopy")?;
    child
        .stdin
        .take()
        .context("pbcopy has no stdin")?
        .write_all(url.as_bytes())
        .context("write to pbcopy")?;
    let status = child.wait().context("wait for pbcopy")?;
    anyhow::ensure!(status.success(), "pbcopy failed: {status}");
    Ok(())
}
