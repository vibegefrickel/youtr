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
- The feed carries no channel avatar. The channel page `https://www.youtube.com/channel/<id>`
  names it in `<meta property="og:image">`. Measured on 2026-11-03: the page is 1.3 to 2.4 MB
  and loads in 0.5 to 0.9 s without a consent page. The avatar URL ends in `=s900-...`. With
  `=s88-...` the JPEG is 2 to 5 KB.
- Google Takeout exports the subscriptions as `subscriptions.csv` with the columns
  `Channel Id`, `Channel Url` and `Channel Title`. YouTube removed the OPML export.
- The feed `id` is `yt:channel:X6OQ...` without the `UC` prefix. `parse` adds the prefix. The
  entry `id` is `yt:video:<id>` with the full video id.
- feed-rs 3 fails on an empty `<media:description></media:description>` with "missing text".
  YouTube writes this element for a video without a description. `parse` removes the element
  before it parses the feed.
- Measured on 2026-11-03: each channel has the playlist `UULF<id without UC>` with its
  full-length uploads. `feeds/videos.xml?playlist_id=UULF...` answers with the 15 newest of
  them, without shorts and without live streams. In 4 channels with streams, the playlist
  feed held 0 live streams and every full-length video of the channel feed. Its feed `id` is
  `yt:playlist:UULF...`, its title is `Videos`, and its author is the channel. A channel
  without full-length videos answers 404. `UULV` is the playlist of the live streams.
- Takeout writes the header `Channel ID,Channel URL,Channel title` too. The import matches
  the column names in any case.
- ratatui-image sends a Kitty picture one time and draws placeholders after that. Ghostty
  evicts stored pictures at 320 MB, and herdr stores each picture twice. A picture that the
  terminal evicts does not come back.

## Decisions

- **Rust binary crate** with the setup of viewr and schnattr: ratatui 0.30, crossterm 0.29,
  tokio, clap, serde, toml, tracing. The lint table, the formatter, `just check`, cargo-deny,
  the pre-commit hook and the release recipes are copies of viewr.
- **Feeds** through reqwest with rustls and feed-rs 3. One fetch per channel, 8 at a time,
  on start and on `r`. youtr has no refresh timer (decided 2026-11-03). A fetch merges into the store. Old videos stay, so the
  grid holds more than the 15 entries of one fetch.
- **Full-length playlist feeds** (decided 2026-11-03). youtr fetches the `UULF` playlist feed
  of each channel, so no live stream and no short reaches the store. On a 404 it fetches the
  channel feed. The store file is `feeds-long-form.json`. youtr erases the old `feeds.json`,
  because its videos came from the channel feeds with the live streams.
- **Channel order** follows schnattr: the channel with the newest full-length video is at the
  top. The `/shorts/` filter stays for the channel feed of the fallback.
- **Pictures** through ratatui-image 11 and the Kitty graphics protocol, as in schnattr. The
  terminal is Ghostty. Thumbnails cache on disk as files named by the video id. The thumbnail
  cache picks the Kitty id of each picture and keeps 96 pictures. When a picture leaves the
  cache, the TUI deletes it in the terminal with `a=d,d=I`. At the end, it deletes all of
  them. So the store of the terminal stays near 100 MB and no visible picture gets evicted.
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
 [pic] All           │ ┌──────────────────┐ ┌──────────────────┐
       2 days ago 26 │ │    thumbnail     │ │    thumbnail     │
 [pic] Unwatched     │ │                  │ │                  │
       2 days ago 26 │ │ A title, one li… │ │ Another title…   │
─────────────────────┤ │ ● 2 days ago     │ │ ✓ 5 days ago     │
 [pic] Veritasium    │ └──────────────────┘ └──────────────────┘
       2 days ago  3 │ ┌──────────────────┐ ┌──────────────────┐
─────────────────────┴──────────────────────────────────────────
Downloading "Title" 42% (0:51 left) · 5 queued   r refresh · w · q
```

The screen has no pane frames and no pane titles, as in schnattr. One vertical line divides
the channel pane from the grid. One rule sits above the status line. The rule is yellow under
the focused pane. `All` and `Unwatched` stay at the top of the channel pane, with a line under
them. Only the channels under that line scroll. `Unwatched` shows the unwatched full-length
videos of every channel. A video that `w` marks leaves that grid at once. The channel pane
takes about 30 percent of the width. The grid has 2 columns by default (`grid_columns`). One
frame holds the thumbnail, one title line and one line with the state markers and the age.
The frame of the selected video is yellow. youtr shows no view count. The picture is 16:9 in
pixels. It scales up or down to fill its area and sits in the middle in whole cells, as in
viewr. The status line shows the download progress, the last error and the keys.

## Keys

| Key | Channel pane | Video pane |
|-----|--------------|------------|
| `j` / `k`, `Down` / `Up` | next / previous channel | next / previous row |
| `h` / `l`, `Left` / `Right` | `l` enters the videos of the channel | `h` / `l` move in the row, `h` in column 0 returns to the channels |
| `g` `g` / `G` | first / last channel | first / last video |
| `Ctrl-d` / `Ctrl-u` | half a page | half a page |
| `Enter` | enters the videos of the channel | downloads, then plays. If the file exists, plays. |
| `r` | refreshes all feeds and the avatars | refreshes all feeds and the avatars |
| `w` | nothing | toggles the watched mark. A new mark erases the downloaded file. |
| `W` | marks every unwatched video of the entry, after a `y` | marks every unwatched video of the grid, after a `y` |
| `o` | opens the channel page in the browser | opens the video in the browser |
| `y` | copies the URL of the channel | copies the URL of the video |
| `/` | filters the channel list by name | moves to the channel pane and filters |
| `q`, `Esc` | quits. With a filter, `Esc` clears it. | `Esc` returns to the channels, `q` quits |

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
- Done 2026-10-31 in the main checkout:
  - `player::video_files` holds the one rule for the video containers. `find_downloaded`,
    `downloaded_ids` and the TUI use it.
  - The TUI saves the store once at `RefreshDone`, not after each feed.
  - crossterm has no `event-stream` feature. A thread reads the terminal events.
  - Every yt-dlp run gets `--match-filter "!is_live & live_status!=is_upcoming"`. The feed has
    no live flag. yt-dlp then writes no file for a live stream or a premiere, and the id goes
    into the failed set.

### M3: polish

- Done 2026-11-03 in the main checkout:
  - `W` marks every unwatched video of the selected entry as watched: `All`, `Unwatched` or
    one channel, in both panes. The status line asks first, because the marks erase the
    downloaded files: `mark 35 videos as watched and erase 4 files? y/n`. `y` confirms, any
    other key cancels.
  - The channel avatar from the `og:image` of the channel page, at 88 px. The start fetches
    the missing avatars, 4 pages at a time. A manual `r` fetches all of them again in the
    background. The store keeps the URL. The cache key of the picture holds a hash of the
    URL, so a new avatar gets a new file. The pinned entries and a channel without an avatar
    show the newest thumbnail.
  - `o` opens the video or the channel page with `open`. `y` copies the URL with `pbcopy`.
  - `/` filters the channel list by name, without case. The status line shows the input.
    Enter keeps the filter, Esc clears it.
  - youtr has no refresh timer. It refreshes on start and on `r`. `refresh_minutes` is gone
    from `config.toml`.
- The first release: `just release`, Homebrew tap, installer. The maintainer runs it.

## Open questions

- Stream instead of download: mpv plays a YouTube URL through yt-dlp itself. The plan downloads
  first, as the task says. A `p` key for direct streaming is cheap to add later.
