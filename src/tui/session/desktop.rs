//! The macOS helpers for `o` and `y`.

use std::{io::Write as _, process::Stdio};

use anyhow::Context;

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

/// `open` hands the URL to the default browser and returns after a moment.
pub(super) fn open_in_browser(program: &str, url: &str) -> anyhow::Result<()> {
    let status = std::process::Command::new(program)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .with_context(|| format!("run {program}"))?;
    anyhow::ensure!(status.success(), "{program} failed: {status}");
    Ok(())
}

pub(super) fn copy_to_clipboard(program: &str, url: &str) -> anyhow::Result<()> {
    let mut child = std::process::Command::new(program)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("run {program}"))?;
    child
        .stdin
        .take()
        .context("the clipboard program has no stdin")?
        .write_all(url.as_bytes())
        .with_context(|| format!("write to {program}"))?;
    let status = child
        .wait()
        .with_context(|| format!("wait for {program}"))?;
    anyhow::ensure!(status.success(), "{program} failed: {status}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::{fs, os::unix::fs::PermissionsExt, path::Path};

    use super::*;

    fn script(dir: &Path, name: &str, body: &str) -> String {
        let path = dir.join(name);
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        path.display().to_string()
    }

    #[test]
    fn open_passes_the_url_as_the_only_argument() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("arguments");
        let program = script(
            dir.path(),
            "open",
            &format!("echo \"$#:$1\" > {}", log.display()),
        );
        open_in_browser(&program, "https://example.org/x").unwrap();
        assert_eq!(
            fs::read_to_string(log).unwrap(),
            "1:https://example.org/x\n"
        );
    }

    #[test]
    fn a_failing_open_names_the_program_and_the_status() {
        let dir = tempfile::tempdir().unwrap();
        let program = script(dir.path(), "open", "exit 3");
        let error = open_in_browser(&program, "https://example.org").unwrap_err();
        assert!(error.to_string().contains("failed"), "{error}");
    }

    #[test]
    fn a_missing_open_program_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("none").display().to_string();
        let error = open_in_browser(&program, "https://example.org").unwrap_err();
        assert!(error.to_string().starts_with("run "), "{error}");
    }

    #[test]
    fn copy_writes_the_url_to_the_stdin_of_the_program() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("clipboard");
        let program = script(dir.path(), "pbcopy", &format!("cat > {}", log.display()));
        copy_to_clipboard(&program, "https://example.org/y").unwrap();
        assert_eq!(fs::read_to_string(log).unwrap(), "https://example.org/y");
    }

    #[test]
    fn a_failing_copy_program_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let program = script(dir.path(), "pbcopy", "cat > /dev/null; exit 1");
        let error = copy_to_clipboard(&program, "https://example.org").unwrap_err();
        assert!(error.to_string().contains("failed"), "{error}");
    }

    #[test]
    fn a_missing_copy_program_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("none").display().to_string();
        assert!(copy_to_clipboard(&program, "https://example.org").is_err());
    }
}
