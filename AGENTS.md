# AGENTS.md

This file is the entry point for each person and coding agent that works on youtr. Read it
first. Then read `docs/PLAN.md` for the design and the open work.

## What this is

youtr is a terminal browser for the YouTube channels that you follow, written in Rust. It reads
the public RSS feed of each channel, shows the full-length videos as a thumbnail grid, downloads
a selected video with yt-dlp and plays the file in mpv.

- youtr is a viewer. It adds, edits and deletes nothing in the TUI. `youtr import` writes the
  channel list from a Google Takeout CSV. The user edits `channels.toml` by hand for the rest.
- youtr hides shorts. The feed marks a short with a `/shorts/` link.
- youtr calls no YouTube API and needs no login. It fetches feeds, thumbnails and, for the
  avatar, the channel page. It fetches nothing else.
- The target is macOS on Apple Silicon, in Ghostty. Pictures go through the Kitty graphics
  protocol, as in schnattr and viewr.
- The maintainer is the only user today. Write user-facing texts for other people anyway.
- youtr is not published. The maintainer tests youtr until the end of 2026. The first release
  comes in Q1 2027 at the earliest. Until then, the Codeberg repository holds only the source.
  The dotfiles install clones it and runs `just install`.

The stack: ratatui 0.30, crossterm 0.29, ratatui-image 11, tokio, reqwest with rustls, feed-rs,
clap, serde, toml, tracing. youtr links no native library. It starts `yt-dlp` and `mpv` from
PATH.

## Build, test, run

```sh
just                 # = just check: fmt --check, clippy -D warnings, nextest, rustdoc, cargo deny
just fix             # clippy --fix + cargo fmt
just test [FILTER]   # cargo nextest (falls back to cargo test)
just test-online     # also the ignored tests that call youtube.com (YOUTR_TEST_ONLINE=1)
just coverage        # line coverage summary (cargo-llvm-cov)
just build | run | install | uninstall
just hooks           # install the pre-commit hook (fmt + clippy). `git commit -n` skips it once
just fmt | lint | doc | deny | outdated   # the single steps
just dist            # arm64 binary in dist/ (dist profile, ad-hoc codesign, sha256)
just render          # dist + the filled formula and install.sh in dist/, publishes nothing
just release         # check + tag + Codeberg release + tap (maintainer only)
```

CAUTION: Do not run `just release`, `just publish` or `just tap` unless the maintainer asks for it.
These recipes publish to Codeberg and push the Homebrew tap. The release is postponed to Q1 2027
at the earliest. Do not prepare or change release steps before that date. Keep the recipes and
the templates in `packaging/` as they are.

Plain cargo works too. Homebrew's rustup is keg-only, so run
`export PATH="/opt/homebrew/opt/rustup/bin:$PATH"` first. The justfile does this itself.

The repository sets the toolchain channel, the formatter and the lints:

- `rust-toolchain.toml`: the current stable with rustfmt, clippy and rust-analyzer.
- `rustfmt.toml`: the 2024 style edition. Format on save.
- `Cargo.toml` `[lints]` and `clippy.toml`: the lint table and its thresholds.
- `deny.toml`: permissive licenses only, crates.io only.

Logs: `~/.local/state/youtr/youtr.log`. `YOUTR_LOG=debug youtr` raises the level.
`YOUTR_HOME=/tmp/x youtr` moves the config, cache and state directories below one root.

## Rules

### Code style

- **Functions stay small.** The clippy threshold for lines is 150. Functions take fewer than 7
  arguments. A dispatcher is a thin `match` over methods.
- **Pure code motion stays pure.** A refactor does not change behavior. Features come
  separately.
- **Idiomatic, short Rust.** Use `let else`, `is_some_and`, iterators and small functions. Give
  each function a one-line doc comment that says why, not what.
- **Lints are configuration, not attributes.** The lint set is in `Cargo.toml`. A local
  exception is `#[expect(lint, reason = "...")]`, never a bare `#[allow]`.
- **No `unwrap` or `expect` outside tests.** clippy enforces this.
- **No `unsafe`.** `Cargo.toml` denies it.
- **Every item is `pub(crate)`, never `pub`.** youtr is a binary crate. `unreachable_pub` fails on
  a bare `pub`.
- **One formatter, one style.** rustfmt with `rustfmt.toml`. The hook runs `cargo fmt --check`.
- **No abbreviations** in names. Write `channel`, not `chan`. Write `thumbnail` in types and
  `thumbs` only as the module name.
- **Language:** code, comments and docs are in English. Docs follow ASD-STE100 Simplified
  Technical English.
- **The background tasks talk to the TUI through `Msg`** (`src/msg.rs`) over one
  `mpsc::UnboundedSender`. No task touches the app state.
- **Shared types live in `src/model.rs`.** A module adds no second `Video` type.

### Tests

- Unit tests sit next to the code in a `tests` module. A large `tests` module goes into a sibling
  `tests.rs` file (`#[cfg(test)] mod tests;`). Fixture files sit in a `fixtures/`
  directory of the module.
- No test calls youtube.com. A test that needs the network is `#[ignore]` and runs only with
  `just test-online`.
- A test writes files only below a `tempfile::tempdir()`.

## Layout

```
src/main.rs        clap: `youtr`, `youtr import <csv>`, `youtr refresh`, `youtr paths`, logging, tokio
src/paths.rs       the XDG directories and the file names
src/config.rs      config.toml (Config) and channels.toml (Channels)
src/model.rs       ChannelId, VideoId, Channel, Video, ChannelFeed
src/msg.rs         Msg: what the background tasks send to the TUI loop
src/http.rs        the HTTP client of feeds, avatars and thumbnails, and its test server (http/server.rs)
src/feed/          the parse (parse.rs), the fetch (fetch.rs), the refresh round (refresh.rs),
                   the avatars (avatar.rs), the Takeout import (import.rs)
src/store/         the store and the channel order (mod.rs), the merge (merge.rs), view.json
                   (view.rs), the JSON files (files.rs)
src/thumbs/        the cache and its LRU (mod.rs), the background load (load.rs), the Kitty commands (kitty.rs)
src/player/        the yt-dlp run (download.rs), its result (outcome.rs), the video files (files.rs), mpv (mpv.rs)
src/tui/           terminal setup (mod.rs), session/ (event loop, commands, messages, downloads,
                   desktop), app/ (state, lists, navigation, marks, filter, queue, downloads
                   window), mouse/ (handler, layout), draw/ (layout, channels, header, grid,
                   pictures, downloads window, status bar), keys, format, help
docs/PLAN.md       the design, the milestones and the open questions
packaging/         the Homebrew formula and the installer templates
```

## Gotchas

- The feed names `hqdefault.jpg` (480x360 with black bars). youtr builds the
  `mqdefault.jpg` URL (320x180, no bars) from the video id instead.
- youtr fetches the `UULF` playlist feed of a channel, not the channel feed. That feed holds
  no shorts and no live streams. It holds 15 entries. The store keeps older videos after a
  merge.
- `unused_crate_dependencies` is a warning, and `just check` makes it an error. The module
  stubs hold `use crate_name as _;` lines for crates that no code uses yet. Remove the line
  when your code uses the crate.
- The TUI owns stdout. Never print. Use `tracing`.

## Workflow for agents

- Read `docs/PLAN.md` before a change. Update it when a milestone closes.
- Run `just check` before you report. The pre-commit hook runs fmt and clippy only.
- Workers of the herdr-worktrees skill follow `.claude/worker-rules.md`. They run no git and
  change no shared file.
- The maintainer does all git work. Report the changed files and a Conventional Commits
  message (`type(scope): description`).
