# AGENTS.md

This file is the entry point for each person and coding agent that works on youtr. Read it
first. Then read `docs/PLAN.md` for the design and the open work.

## What this is

youtr is a terminal browser for the YouTube channels that you follow, written in Rust. It lists
the full-length videos of each channel with yt-dlp, shows them as a thumbnail grid, downloads a
selected video with yt-dlp and plays the file in mpv. yt-dlp is required: youtr has no other
source for the videos.

- youtr is a viewer. It adds, edits and deletes nothing in the TUI. `youtr import` writes the
  channel list from a Google Takeout CSV. The user edits `channels.toml` by hand for the rest.
- youtr shows no shorts and no live streams. The `/videos` tab of a channel holds neither.
- youtr calls no YouTube API and needs no login. yt-dlp lists the `/videos` tab of each
  channel and gets the date of each new video. youtr itself fetches the thumbnails and, for
  the avatar, the channel page. It fetches nothing else.
- The target is macOS on Apple Silicon, in Ghostty. Pictures go through the Kitty graphics
  protocol.
- The maintainer is the only user today. Write user-facing texts for other people anyway.
- youtr has no release, and none comes before Q1 2027. A user clones the repository and runs
  `just install`. The dotfiles install does the same.

The stack is ratatui 0.30, crossterm 0.29, tokio, reqwest with rustls, clap, serde, toml, jiff
and tracing. The shared screen frame comes from the library crate `tuilibr`, a path dependency on
the sibling checkout `../tuilibr`. youtr links no native library. It starts `yt-dlp` and `mpv`
from PATH.

## Build, test, run

```sh
just                 # = just check: fmt --check, the copy checks, clippy -D warnings, nextest, rustdoc, cargo deny
just fix             # clippy --fix + cargo fmt
just test [FILTER]   # cargo nextest (falls back to cargo test)
just test-online     # also the ignored tests that call youtube.com (YOUTR_TEST_ONLINE=1)
just coverage        # line coverage summary (cargo-llvm-cov)
just build | run | install | uninstall
just hooks           # install the pre-commit hook (fmt + clippy). `git commit -n` skips it once
just fmt | lint | doc | deny | outdated   # the single steps
just pictures-check                       # the copied picture module matches its SOURCE
```

Plain cargo works too. Homebrew's rustup is keg-only. Before you run cargo, run
`export PATH="/opt/homebrew/opt/rustup/bin:$PATH"`. The justfile does this itself.

The repository sets the toolchain channel, the formatter and the lints:

- `rust-toolchain.toml`: the current stable with rustfmt, clippy and rust-analyzer.
- `rustfmt.toml`: the 2024 style edition. Format on save.
- `Cargo.toml` `[lints]` and `clippy.toml`: the lint table and its thresholds.
- `deny.toml`: only permissive licenses, and only crates from crates.io.

youtr writes its log to `~/.local/state/youtr/youtr.log`. `YOUTR_LOG=debug youtr` raises the
level.
`YOUTR_HOME=/tmp/x youtr` moves the config, cache and state directories below one root.
`YOUTR_KITTY_SELF_CHECK=0 youtr` turns the self check of the picture placements off.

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
  `tests.rs` file (`#[cfg(test)] mod tests;`). If that file grows past about 300 lines, split it
  into a `tests/` directory: `mod.rs` holds the shared helpers, and each topic gets one file.
  Fixture files sit in a `fixtures/` directory of the module.
- No test calls youtube.com. A test that needs the network is `#[ignore]` and runs only with
  `just test-online`.
- A test writes files only below a `tempfile::tempdir()`.

## Layout

```
src/main.rs        clap: `youtr`, `youtr import <csv>`, `youtr refresh`, `youtr paths`, logging, tokio
src/paths.rs       the XDG directories and the file names
src/config.rs      config.toml (Config, Layout) and channels.toml (Channels)
src/model.rs       ChannelId, VideoId, Channel, Video, ChannelFeed
src/msg.rs         Msg: what the background tasks send to the TUI loop
src/http.rs        the HTTP client of avatars and thumbnails, and its test server (http/server.rs)
src/feed/          the yt-dlp list (listing.rs), the refresh round (refresh.rs), the channel
                   pages (avatar.rs), the Takeout import (import.rs)
src/store/         the store and the channel order (mod.rs), the merge (merge.rs), view.json
                   (view.rs), the JSON files (files.rs)
src/thumbs/        the cache and its LRU (mod.rs), the download and the decode (load.rs)
src/player/        the yt-dlp run (download.rs), its result (outcome.rs), the video files (files.rs), mpv (mpv.rs)
src/tui/           terminal setup (mod.rs), session/ (event loop, commands, messages, downloads,
                   desktop), app/ (state, lists, navigation, marks, filter, queue, downloads
                   window), mouse/ (handler, layout), draw/ (layout and pane boxes, channels,
                   header, grid, pictures and the frame adapter, downloads window, status bar),
                   keys, format, help
../tuilibr/        the shared screen frame, a sibling crate (path dependency), with its own AGENTS.md
src/pictures/      the shared picture module (decode, resize, shape, jobs, the Kitty layer), a
                   copy of a master module (SOURCE holds the sha256 of each file)
tests/fixtures/    the picture files of the tests of the picture module, a copy (SOURCE)
docs/PLAN.md       the design, the milestones and the open questions
```

## Gotchas

- `hqdefault.jpg` is 480x360 with black bars. youtr builds the `mqdefault.jpg` URL (320x180,
  no bars) from the video id instead.
- The Atom feeds of YouTube fail for most channels since 2026-11-07, so youtr does not use
  them. yt-dlp lists the `/videos` tab. That list holds 15 entries, and the store keeps older
  videos after a merge. The module `feed/` and the type `ChannelFeed` keep their old names.
- `unused_crate_dependencies` is a warning, and `just check` makes it an error. The module
  stubs hold `use crate_name as _;` lines for crates that no code uses yet. When your code uses
  the crate, remove the line.
- The TUI owns stdout. Never print. Use `tracing`.
- The frame is the crate `tuilibr` (`pub(crate) use tuilibr::frame;` in `src/tui/mod.rs`). A
  frame change goes into `../tuilibr`. Run `just check` there, then `just check` here. The plan
  of the crate is `../tuilibr/docs/plan.md`. The maintainer commits the crate before the app.
- `src/pictures/` and `tests/fixtures/` are copies of a master module, and a sync writes them.
  Do not edit them. Change the master copy, then run its sync. `just pictures-check` (part of
  `just check`) compares each file with its sha256 in the `SOURCE` of the directory. If
  `SOURCE` does not name a file, it fails. The module moves into `tuilibr` in phase 3 of its plan.
- `mod pictures;` has `#[expect(dead_code, unused_imports, ...)]`, because youtr does not use
  every item of the copy. If a sync makes an expectation unfulfilled, remove that lint from the
  attribute. Do not put an attribute into a copied file.
- The picture module gates its native decoders on the features `heic`, `jxl`, `turbo` and
  `sips`. youtr turns none of them on. `Cargo.toml` names them in `unexpected_cfgs` and in
  `[features]`, so rustc knows the names. The `kitty-*` features pick the parts of the Kitty
  layer that youtr calls.
- crossterm reads an answer of the terminal as key presses. The event loop sends each event
  through the answer reader of the module first. A key that can start an answer (Alt+`_`)
  reaches the app up to 50 ms later. The reader lets a resize and a focus change pass at once,
  and it keeps the held keys of an answer.

## Workflow for agents

- Read `docs/PLAN.md` before a change. When a milestone closes, update `docs/PLAN.md`.
- Run `just check` before you report. The pre-commit hook runs fmt and clippy only.
- Workers of the herdr-worktrees skill follow `.claude/worker-rules.md`. They run no git and
  change no shared file.
- The maintainer does all git work. Report the changed files and a Conventional Commits
  message (`type(scope): description`).
