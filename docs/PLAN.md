# youtr plan

youtr is a terminal browser for the YouTube channels that you follow. It is a YouTube RSS
downloader on demand. It reads the public Atom feed of each channel, shows the full-length
videos as a thumbnail grid, downloads a selected video with yt-dlp and plays the file in mpv.
It never calls the YouTube API, and it never needs a login.

## Facts that the plan rests on

Measured on 2026-10-30 against a live channel feed:

- `https://www.youtube.com/feeds/videos.xml?channel_id=<UC...>` answers with Atom XML and the
  15 newest entries. The feed carries the title, the publish date, a thumbnail URL, the
  description and the view count. It carries no duration.
- The feed marks a short itself. The `<link rel="alternate">` of a short points to
  `https://www.youtube.com/shorts/<id>`. A full-length video points to
  `https://www.youtube.com/watch?v=<id>`. youtr hides every entry with a `/shorts/` link.
- A second signal agrees. A request to `https://www.youtube.com/shorts/<id>` answers 200 for a
  short and 303 to `/watch?v=<id>` for a full-length video. youtr does not need this request.
- `https://i.ytimg.com/vi/<id>/mqdefault.jpg` is the 320x180 thumbnail without letterbox
  bars, about 7 KB. The feed names `hqdefault.jpg`, which is 480x360 with black bars.
- The feed carries no channel avatar. The channel page HTML carries it, but the page is 1 MB
  and its layout changes. Milestone 1 shows the thumbnail of the newest video as the channel
  picture. Milestone 3 decides about the avatar.
- Google Takeout exports the subscriptions as `subscriptions.csv` with the columns
  `Channel Id`, `Channel Url` and `Channel Title`. YouTube removed the OPML export.
- The feed `id` is `yt:channel:X6OQ...` without the `UC` prefix. `parse` adds the prefix. The
  entry `id` is `yt:video:<id>` with the full video id.
- feed-rs 3 fails on an empty `<media:description></media:description>` with "missing text".
  YouTube writes this element for a video without a description. `parse` removes the element
  before it parses the feed.

## Decisions

- **Rust binary crate** with the setup of viewr and schnattr: ratatui 0.30, crossterm 0.29,
  tokio, clap, serde, toml, tracing. The lint table, the formatter, `just check`, cargo-deny,
  the pre-commit hook and the release recipes are copies of viewr.
- **Feeds** through reqwest with rustls and feed-rs 3. One fetch per channel, 8 at a time,
  on start, on `r` and every 30 minutes. A fetch merges into the store. Old videos stay, so the
  grid holds more than the 15 entries of one fetch.
- **Channel order** follows schnattr: the channel with the newest full-length video is at the
  top. The feed cache keeps shorts, and the filter runs at display time.
- **Pictures** through ratatui-image 11 and the Kitty graphics protocol, as in schnattr. The
  terminal is Ghostty. Thumbnails cache on disk as files named by the video id.
- **Download** through the `yt-dlp` program, one video at a time, into `~/Downloads/youtube`
  as the `yt` script of the dotfiles does. The output template is
  `%(title)s [%(id)s].%(ext)s`, so youtr finds a downloaded file by its id. If the file exists,
  Enter plays it at once.
- **Automatic downloads** (decided 2026-10-30). On start and after each refresh round, youtr
  queues every unwatched full-length video of the last `auto_download_days` days (default 7,
  0 turns it off), newest first. One yt-dlp runs at a time. Enter on a video without a file
  moves it to the front of the queue. The grid marks a downloaded file with `✓`, the running
  download with `↓` and a queued video with `…`.
- **Playback** through the `mpv` program in its own window. Playback marks nothing.
- **Watched** (decided 2026-10-30). The key `w` toggles the watched mark of the video under
  the cursor. When `w` marks a video as watched, youtr erases its downloaded file. A watched
  video shows a grey, dimmed static thumbnail. An unwatched video shows the color thumbnail.
  The thumbs module serves the grey variant under the key `<id>:watched`.
- **Viewer only.** The TUI adds, removes and edits nothing. `youtr import` writes
  `channels.toml` from a Takeout CSV. The user edits `channels.toml` by hand for the rest.
- **Files** follow XDG also on macOS: `~/.config/youtr/`, `~/.cache/youtr/` and
  `~/.local/state/youtr/`. `YOUTR_HOME` moves all three for tests and for a second profile.
- **Logs** go to `~/.local/state/youtr/youtr.log`, because the TUI owns the terminal.
  `YOUTR_LOG` sets the filter.

## Layout

```
Cargo.toml, justfile, deny.toml, clippy.toml, rustfmt.toml   the shared setup (orchestrator)
src/main.rs        clap: `youtr`, `youtr import <csv>`, `youtr refresh`, `youtr paths`, logging, tokio
src/paths.rs       the XDG directories and the file names
src/config.rs      config.toml (Config) and channels.toml (Channels)
src/model.rs       ChannelId, VideoId, Channel, Video, ChannelFeed
src/msg.rs         Msg: what the background tasks send to the TUI loop
src/feed/          fetch and parse the Atom feeds, refresh round, Takeout import   worker feed
src/store.rs       feeds.json and watched.json, merge, channel order               worker feed
src/thumbs/        thumbnail download, decode, Kitty drawing, LRU                   worker thumbs
src/player/        yt-dlp with progress, downloaded-file lookup, mpv                worker player
src/tui/           app state, layout, keys, draw, event loop                        worker tui
```

The shared files are `main.rs`, `model.rs`, `msg.rs`, `config.rs` and `paths.rs`. Workers do
not change them. They write the needed change into their report.

## The screen

```
┌ channels ───────────┬ videos ──────────────────────────────────────────┐
│ [pic] Veritasium    │ ┌──────────────┐  ┌──────────────┐               │
│       2 days ago  3 │ │  thumbnail   │  │  thumbnail   │               │
│ [pic] Kurzgesagt    │ └──────────────┘  └──────────────┘               │
│       5 days ago    │ Title, two lines   Title, two lines              │
│ [pic] ...           │ 2 days ago · 1.1M  5 days ago · 320K  ● watched  │
│                     │ ┌──────────────┐  ┌──────────────┐               │
│                     │ ...                                              │
├─────────────────────┴──────────────────────────────────────────────────┤
│ Downloading "Title" 42% (0:51 left) · 5 queued     r refresh · w · q   │
└────────────────────────────────────────────────────────────────────────┘
```

The channel pane takes about 30 percent of the width. The grid has 2 columns by default
(`grid_columns`). A cell is the thumbnail at 16:9, two title lines and one line with the age
and the view count. The status line shows the download progress, the last error and the keys.

## Keys

| Key | Channel pane | Video pane |
|-----|--------------|------------|
| `j` / `k`, `Down` / `Up` | next / previous channel | next / previous row |
| `h` / `l`, `Left` / `Right` | `l` enters the videos of the channel | `h` / `l` move in the row, `h` in column 0 returns to the channels |
| `g` `g` / `G` | first / last channel | first / last video |
| `Ctrl-d` / `Ctrl-u` | half a page | half a page |
| `Enter` | enters the videos of the channel | downloads, then plays. If the file exists, plays. |
| `r` | refreshes all feeds | refreshes all feeds |
| `w` | nothing | toggles the watched mark. A new mark erases the downloaded file. |
| `q`, `Esc` | quits | `Esc` returns to the channels, `q` quits |

The first channel pane entry is `All`. It shows the newest full-length videos of every channel
in one grid.

## Milestones

### M0: scaffold (done 2026-10-30)

The repository setup, the shared types, the module stubs and this plan. `just check` passes.

### M1: four workers in parallel (done 2026-10-30)

| Branch | Scope | Tier | Goal |
|--------|-------|------|------|
| `feed` | `src/feed/**`, `src/store.rs` | normal | Fetch, parse and merge the feeds. Save and load the store. Import the Takeout CSV. `youtr refresh` works. |
| `tui` | `src/tui/**` | heavy | The two panes, the status line, the keys, the event loop, the refresh timer. Draws against the store and placeholder boxes for the pictures. |
| `thumbs` | `src/thumbs/**` | normal | Download, cache and decode the thumbnails. An LRU of Kitty protocols. `ThumbCache::get` returns the drawable picture or `None` while it loads. |
| `player` | `src/player/**` | cheap | Run yt-dlp with `--newline` and a progress template. Parse the progress. Find a downloaded file by id. Start mpv detached and report its exit. |

Done when, for every worker:

- `just check` passes.
- The module has unit tests with fixture data. No test calls youtube.com. A network test is
  `#[ignore]` and runs with `just test-online`.
- The report names every change that a shared file needs, with the exact lines.

The feed worker saves a real feed as a fixture under `src/feed/fixtures/`. The parse test
makes sure that the short in the fixture gets `is_short = true`.

Progress:

- `player` merged 2026-10-30 (`e10fdb7`). `download` returns the path and sends
  `Msg::DownloadProgress` only. The TUI task that awaits it sends `Msg::DownloadDone` and
  `Msg::DownloadFailed`. `find_downloaded` accepts video containers only, so a thumbnail
  file from `--write-thumbnail` does not open in mpv.
- The tui worker adds `auto_download_days` to `Config`. That is the one allowed change to a
  shared file in M1.
- `thumbs` merged 2026-10-30 (`68c19af`). `ThumbCache::get` drains the finished decodes into an
  LRU of 256 protocols. The key `<id>:watched` is the grey variant and shares the cache file.
  `new` must run inside the tokio runtime. The TUI draws a protocol with
  `frame.render_stateful_widget(StatefulImage::default(), area, protocol)`.
- `feed` merged 2026-10-30 (`99334e1`). `Store::merge` keeps the old videos and caps at 100 per
- `tui` merged 2026-10-30 (`524ceb1`). The files are `mod.rs`, `session.rs`, `app.rs`,
  `downloads.rs`, `keys.rs`, `draw.rs`, `grid.rs` and `format.rs`. A thread reads the crossterm
  events, because youtr has no `futures` crate for `EventStream`. Only the video of `Enter`
  plays after its download. A failed automatic download waits until the next start. `Enter`
  retries it. The channel pane asks for the key `<id>:small`.

### M2: integration (orchestrator or one worker)

- Done 2026-10-30 in the main checkout: the ring TLS provider installs once in
  `main.rs`, the two module installs are gone, the `dead_code` expectation is gone, the thumbs
  module knows the `:small` key, and the unused `ChannelId::url` and `Store::mark_watched` are
  gone.
- Run youtr against the real channel list of the maintainer. This needs the Takeout
  `subscriptions.csv`.
- Fix what the first real session shows.
- Move `tui::downloads::video_files` next to `player::find_downloaded`, so one rule names the
  video containers.
- Save the store once at `RefreshDone`, not after each feed.
- Remove the unused `event-stream` feature of crossterm, or add `futures-util` and use
  `EventStream`.
- Premieres and live streams: the feed has no live flag. Add
  `--match-filter "!is_live & live_status!=is_upcoming"` to the yt-dlp arguments of an
  automatic download, so yt-dlp writes no file and the id goes into the failed set.

### M3: polish

- The channel avatar from the channel page, with the newest thumbnail as the fallback.
- `o` opens the video in the browser. `y` copies the URL.
- `/` filters the channel list by name.
- A download queue with more than one video.
- The first release: `just release`, Homebrew tap, installer.

## Open questions

- Avatar: scrape the channel page, or keep the thumbnail of the newest video? The plan keeps
  the thumbnail until M3.
- Stream instead of download: mpv plays a YouTube URL through yt-dlp itself. The plan downloads
  first, as the task says. A `p` key for direct streaming is cheap to add later.
