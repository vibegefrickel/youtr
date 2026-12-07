# AGENTS.md

This file is the entry point for each person and coding agent that works on youtr. Read it
first. Then read `docs/PLAN.md` for the design and the open work.

## What this is

youtr is a terminal browser for the YouTube channels that you follow, written in Rust. It lists
the full-length videos of each channel with yt-dlp and shows them as a thumbnail grid. It
downloads a selected video with yt-dlp and plays the file in mpv. yt-dlp is required: youtr has no other
source for the videos.

- youtr is a viewer. The TUI adds and edits no channel. `:delete` removes the selected channel
  from `channels.toml` and keeps the comments of the user. `youtr import` writes the channel list
  from a Google Takeout CSV. The user edits `channels.toml` by hand for the rest.
- youtr shows no shorts and no live streams. The `/videos` tab of a channel holds neither.
- youtr calls no YouTube API and needs no login. yt-dlp lists the `/videos` tab of each
  channel and gets the date of each new video. youtr itself fetches the thumbnails and, for
  the avatar, the channel page. It fetches nothing else.
- The target is macOS on Apple Silicon, in Ghostty. Pictures go through the Kitty graphics
  protocol.
- The maintainer is the only user today. Write user-facing texts for other people anyway.
- youtr has no release, and none comes before Q1 2027. A user clones the repository and runs
  `just install`. The dotfiles install does the same.

The stack is ratatui 0.30, crossterm 0.29, tokio, reqwest with rustls (aws-lc-rs), clap, serde,
toml, jiff and tracing. The shared screen frame and the picture module come from the library crate
`tuilibr`, a path dependency on the sibling checkout `../tuilibr`. youtr links no system library.
aws-lc-sys builds C code in each clean build. youtr starts `yt-dlp` and `mpv` from PATH.

## Build, test, run

```sh
just                 # = just check: fmt --check, clippy with denied warnings, nextest, rustdoc, cargo deny, audit
just fix             # clippy --fix + cargo fmt
just test [FILTER]   # cargo nextest (falls back to cargo test)
just test-online     # also the ignored tests that call youtube.com (YOUTR_TEST_ONLINE=1)
just coverage        # line coverage summary (cargo-llvm-cov)
just build | run | install | uninstall
just fmt | lint | doc | deny | outdated   # the single steps
just audit           # TOML and justfile format, spelling, unused dev-dependencies (taplo, typos, cargo-shear)
```

Plain cargo works too. Homebrew's rustup is keg-only. Before you run cargo, run
`export PATH="/opt/homebrew/opt/rustup/bin:$PATH"`. The justfile does this itself.

The repository sets the toolchain channel, the formatter and the lints:

- `rust-toolchain.toml`: the current stable with rustfmt, clippy and rust-analyzer.
- `rustfmt.toml`: the 2024 style edition. Format on save.
- `Cargo.toml` `[lints]` and `clippy.toml`: the lint table and its thresholds.
- `deny.toml`: only permissive licenses, and only crates from crates.io.

youtr writes its log to `~/.local/state/youtr/youtr.log`. At 10 MiB, the log moves to
`youtr.log.1`. `YOUTR_LOG=debug youtr` raises the level.
`YOUTR_HOME=/tmp/x youtr` moves the config, cache and state directories below one root. A
relative `XDG_*_HOME` counts as unset.
`YOUTR_KITTY_SELF_CHECK=0 youtr` turns the self check of the picture placements off.

## Rules

### Code style

- **Functions stay small.** The clippy thresholds are 150 lines and a cognitive complexity of
  25, as in the shared crate. Functions take fewer than 7 arguments. A dispatcher is a thin `match` over methods.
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

- Unit tests sit next to the code in a `tests` module. A large `tests` module goes into its own
  file `tests.rs` (`#[cfg(test)] mod tests;`). The module then becomes a directory: `name/mod.rs`
  holds the code and `name/tests.rs` the tests. clippy (`self_named_module_files`) rejects a
  `name.rs` next to a `name/` directory. If the tests grow past about 300 lines, split them into
  a `tests/` directory: `mod.rs` holds the shared helpers, and each topic gets one file. Fixture
  files sit in a `fixtures/` directory of the module.
- No test calls youtube.com. A test that needs the network is `#[ignore]` and runs only with
  `just test-online`.
- A test writes files only below a `tempfile::tempdir()`.

## Layout

```
src/main.rs        clap: `youtr`, `youtr import <csv>`, `youtr refresh`, `youtr paths`, logging, tokio,
                   the app name of the picture module
src/paths.rs       the XDG directories (`tuilibr::dirs::AppDirs`) and the file names
src/config.rs      config.toml (Config with a frame::Layout) and channels.toml (Channels)
src/model.rs       ChannelId, VideoId, Channel, Video, ChannelFeed
src/msg.rs         Msg: what the background tasks send to the TUI loop
src/http/          the HTTP client of avatars and thumbnails (mod.rs), and its test server (server.rs)
src/feed/          the yt-dlp list (listing/), the refresh round (refresh.rs), the channel
                   pages (avatar/), the Takeout import (import.rs)
src/store/         the store and the channel order (mod.rs), the merge (merge.rs), view.json
                   (view.rs), the JSON files (files.rs)
src/thumbs/        the cache on `PictureStore` and its `Pictures` impl (mod.rs), the download and
                   the decode (load.rs)
src/player/        the yt-dlp run (download.rs), its result (outcome.rs), the video files (files.rs), mpv (mpv.rs)
src/tui/           terminal setup (mod.rs), session/ (event loop, commands, messages, downloads,
                   the helper programs), app/ (state, lists, navigation, marks, filter, the command
                   line, queue, downloads window), mouse/ (handler, layout), draw/ (layout and pane boxes, channels,
                   header, grid, pictures and the frame adapter, downloads window, status bar),
                   keys, format, help
../tuilibr/        the shared screen frame and the picture module (decode, resize, shape, jobs,
                   the Kitty layer), a sibling crate (path dependency), with its own AGENTS.md
docs/PLAN.md       the handoff, the facts, the design and the open work
```

## Gotchas

- `hqdefault.jpg` is 480x360 with black bars. youtr builds the `mqdefault.jpg` URL (320x180,
  no bars) from the video id instead.
- The Atom feeds of YouTube fail for most channels since 2026-11-07, so youtr does not use
  them. yt-dlp lists the `/videos` tab. That list holds 15 entries, and the store keeps older
  videos after a merge. The module `feed/` and the type `ChannelFeed` keep their old names.
- cargo denies a dependency that no target uses (`[lints.cargo] unused_dependencies`). It never
  checks `[dev-dependencies]`. `just audit` runs cargo-shear for those.
- The TUI owns stdout. Never print. Use `tracing`.
- The frame, the picture module, the terminal session, the text field and the time texts come
  from the crate `tuilibr`. `src/tui/mod.rs` has `pub(crate) use tuilibr::frame;`, and
  `src/main.rs` has `pub(crate) use tuilibr::{pictures, terminal};`.
  - `tuilibr::time` gives the age, the video length, the bar time and the minute clock.
    `src/tui/format.rs` keeps only the rhythm and the cut title.
  - `terminal::Session` enters and restores the terminal. `terminal::start::query` asks the
    terminal at the start. `terminal::spawn_filtered_reader` reads the events on its own thread.
  - The start query picks the transfer medium of the pictures. A local terminal gets a temp
    file. A terminal that reads no file gets direct data.
  - A change of a shared part goes into `../tuilibr`. Run `just check` there, then `just check`
    here. The plan of the crate is `../tuilibr/docs/plan.md`. The maintainer commits the crate
    before the app.
- The picture module gates its native decoders on the features `turbo`, `heic`, `jxl` and
  `sips`. youtr turns none of them on. The dev-dependency turns on `test-support`, which builds
  the test-only items of the module such as `Screen::self_checks`. A `#[cfg(test)]` item of the
  crate is invisible to the tests of youtr.
- `frame::accent()` is the one color of everything active: the bright white of the palette.
  A highlight of the active state goes through `frame::selection()`, `unfocused_selection()`,
  `pill()`, `selected_pill()` or `accent()`, never through an own color literal. A test asserts
  `frame::accent()`, never a color name.
- `ThumbCache::new` sets the app name of the picture module, because every part of the module
  that reads the name runs behind the cache. The thumbnail cache key, the thread names and the
  temp files carry it, also in the tests. Without the call, the key says `tuilibr`.
- crossterm reads an answer of the terminal as key presses. The reader thread of
  `terminal::spawn_filtered_reader` sends each event through the filter of the late answers,
  and the event loop gets the filtered events. A key that can start an answer (Alt+`_`)
  reaches the app up to 50 ms later. The reader lets a resize and a focus change pass at once,
  and it keeps the held keys of an answer.

## Workflow for agents

- Read `docs/PLAN.md` before a change. When a change alters a decision or closes open work,
  update `docs/PLAN.md`. The git log holds the history.
- Run `just check` before you report. The shared pre-commit hook of the dotfiles
  (`core.hooksPath`) runs `just check` on every commit. `SKIP_CHECK=1 git commit` or
  `git commit -n` skips it once.
- Workers of the herdr-worktrees skill follow `.claude/worker-rules.md`. They run no git and
  change no shared file.
- The maintainer does all git work. Report the changed files and a Conventional Commits
  message (`type(scope): description`).
