- Never run a git command in this repository. This rule includes `git rm --cached`, `git restore`
  and the read-only commands `git status`, `git diff` and `git log`. Read files to see changes.
  Delete files with `rm`.
  The maintainer does all git work.
- Follow AGENTS.md. Run `just check` before you report. Use no abbreviations. Keep pure code
  motion pure.
- Do not edit `docs/PLAN.md`, `AGENTS.md` or `README.md`. Put notes for them in your report.
- Do not change `Cargo.toml`, `Cargo.lock`, `src/main.rs`, `src/model.rs`, `src/msg.rs`,
  `src/config.rs` or `src/paths.rs`. If your module needs a change there, write the exact
  change into your report. The orchestrator applies it.
- Tests must not call youtube.com. Use fixture files. A test that needs the network is
  `#[ignore]` and runs only with `YOUTR_TEST_ONLINE=1` (`just test-online`).
