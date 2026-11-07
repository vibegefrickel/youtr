# youtr plan

youtr is a terminal browser for the YouTube channels that you follow. It reads the public
Atom feed of each channel, shows the full-length videos as a thumbnail grid, downloads the
recent unwatched videos with yt-dlp and plays a file in mpv. It never calls the YouTube API,
and it never needs a login.

## Facts that the plan rests on

Measured on 2026-10-30 and 2026-11-03 against live feeds:

- `https://www.youtube.com/feeds/videos.xml?channel_id=<UC...>` is the channel feed. It
  answers with Atom XML and the 15 newest uploads, shorts and live streams included. An entry
  carries the title, the publish date, a thumbnail URL, the description and the view count. It
  carries no duration. youtr reads the id, the title, the date and the links only.
- Each channel has the playlist `UULF<id without UC>` with its full-length uploads.
  `feeds/videos.xml?playlist_id=UULF...` answers with the 15 newest of them, without shorts and
  without live streams. In 4 channels with streams, this feed held 0 live streams and every
  full-length video of the channel feed. A channel without full-length videos answers 404.
  `UULV` is the playlist of the live streams.
- The feed `id` omits the `UC` of the channel id: `yt:channel:X6OQ...` in the channel feed,
  `yt:playlist:UULFX6OQ...` in the playlist feed. The playlist feed has the title `Videos`.
  The author is the channel in both feeds. The entry `id` is `yt:video:<id>`.
- The channel feed marks a short with a `<link rel="alternate">` to
  `https://www.youtube.com/shorts/<id>`.
- feed-rs 3 fails on an empty `<media:description></media:description>` with "missing text".
  YouTube writes this element for a video without a description. `parse` removes the element
  before it parses the feed.
- `https://i.ytimg.com/vi/<id>/mqdefault.jpg` is the 320x180 thumbnail without letterbox
  bars, about 7 KB. The feed names `hqdefault.jpg`, which is 480x360 with black bars.
- The feed carries no channel avatar. The channel page `https://www.youtube.com/channel/<id>`
  names it in `<meta property="og:image">`. The page is 1.3 to 2.4 MB and loads in 0.5 to
  0.9 s without a consent page. The avatar URL ends in `=s900-...`. With `=s88-...` the JPEG is
  2 to 5 KB.
- Google Takeout exports the subscriptions as `subscriptions.csv`. The header is
  `Channel Id,Channel Url,Channel Title` or `Channel ID,Channel URL,Channel title`. YouTube
  removed the OPML export.
- ratatui-image draws a Kitty picture with Unicode placeholders and a virtual placement
  (`U=1`). herdr 0.9.5 turns these placeholders into placements of its own, one per row of
  cells. In youtr under herdr, all pictures vanished after some scrolling, while the bytes
  that youtr sent were correct (measured on 2026-11-03 with a recording of the terminal
  output). viewr places its pictures directly with `a=p`, `c=` and `r=` and keeps them in the
  same herdr.
- Ghostty evicts stored pictures at 320 MB, and herdr stores each picture twice.
- `ESC [ 2 J` deletes the visible placements and then every picture without a placement. kitty,
  Ghostty and the libghostty in herdr do this (`ImageStorage.clearScreen`). ratatui sends this
  clear on each size change. A zoom or a pane switch in herdr changes the size. A picture that
  youtr then places again by id only does not come back (measured on 2026-11-04 with a script
  that repeats the sequence of youtr). youtr sends every picture again after a resize to a new
  size. phewr does the same.
- yt-dlp with `--print` is quiet and writes no progress lines without `--progress`.
- mpv 0.41 cannot stream a YouTube URL itself: its yt-dlp hook gets the stream URLs, and
  googlevideo.com answers the follow-up requests of ffmpeg with 403. yt-dlp to stdout, piped
  into mpv, plays merged 1080p (measured on 2026-11-03).
- When the match filter rejects a video, yt-dlp writes nothing and exits with 0.
  `--print "pre_process:..."` runs before the filter and names `%(live_status)s`. An old
  announced stream fails with "This live event will begin in a few moments".
- A video for the members first is in the `UUMO` playlist only, not in the `UULF` feed and not
  in the channel feed. Measured on 2026-11-03 at Amazonian with 2 such videos. yt-dlp fails on
  it with "Join this channel to get access to members-only content". When the video turns
  public, it is in the `UULF` feed.

## Decisions

- **Rust binary crate** with the setup of viewr and schnattr: ratatui 0.30, crossterm 0.29,
  ratatui-image 11, tokio, reqwest with rustls (ring), feed-rs 3, clap, serde, toml, tracing.
  The lint table, the formatter, `just check`, cargo-deny, the pre-commit hook and the release
  recipes are copies of viewr.
- **Feeds** come from the `UULF` playlist feed of each channel, so no live stream and no short
  reaches the store. On a 404, youtr fetches the channel feed and hides its `/shorts/` links.
  It fetches 8 feeds at a time, on start and on `r`. youtr has no refresh timer.
- **Store**: a fetch merges into `feeds-long-form.json` in the cache directory. Old videos
  stay, at most 100 per channel, newest first. The watched list is `watched.json` in the
  state directory. youtr erases the older `feeds.json`, because its videos came from the
  channel feeds with the live streams.
- **Channel order** follows schnattr: the channel with the newest full-length video is at the
  top.
- **Avatars** come from the `og:image` of the channel page, at 88 px. The start fetches the
  missing ones, 4 pages at a time. A manual `r` fetches all of them again in the background.
  It does so only when it starts a new round, and only one avatar pass runs at a time.
  The store keeps the URL. The cache key of the picture holds a hash of the URL, so a new
  avatar gets a new file. A channel without an avatar shows its newest thumbnail.
- **Pictures** go out as Kitty direct placements, as in viewr (`src/thumbs/kitty.rs`).
  ratatui-image only answers the terminal query for the cell size. The thumbnail cache keeps
  256 decoded pictures with their Kitty ids. The draw computes the centered cells of each
  picture, and after `terminal.draw` the cache sends what changed: a new picture one time
  (`a=t`, RGB), a new or moved placement (`a=p,c=,r=,C=1`), a removed placement (`d=i`), and
  a picture that left the cache (`d=I`). The terminal scales a picture to its cells. A
  resize places every picture again. At the end, youtr deletes all of them. The key
  `<id>:watched` is the grey, dimmed variant. The keys `<id>:small` and `<id>:header` are the
  square copies of the channel pane and the header. All of them share the file of `<id>`.
- **Downloads** run through `yt-dlp`, `parallel_downloads` at a time (default 4, at most 8),
  into `~/Downloads/youtube`. The output
  template is `%(title)s [%(id)s].%(ext)s`, so youtr finds a file by its id. A file counts
  only with a video container extension. Each run gets
  `--match-filter "!is_live & live_status!=is_upcoming"`, so a live stream or a premiere writes
  no file.
- **Not out yet**: the player reports a premiere, a live stream or a video for the members
  first as `NotOutYet`. It reads the live status that yt-dlp prints before the filter, and the
  error texts of an announced or members-only video. The TUI hides such a video from the grid,
  the counts and the queue until the next start. A video that turns public shows up again.
  A hidden video does not count for the channel order, the age or the picture of an entry.
- **Automatic downloads**: on start and after each refresh round, youtr queues every unwatched
  full-length video of the last `auto_download_days` days (default 7, 0 turns it off), newest
  first. Enter on a video without a file moves it to the front of the queue. Only the video of
  Enter starts mpv after its download. `d` queues a video without a play afterwards, behind the
  video of Enter and the earlier videos of `d`, but before the automatic ones. The videos of `d`
  keep their place when a refresh round fills the queue again.
- **Downloads window**: `s` opens a window with the size of the help. It lists the running
  downloads with a progress bar, then the queue. `j` and `k` select an entry, `c` cancels it,
  and `Esc`, `q` or `s` close it. A cancel stops yt-dlp and erases the partial files of the
  video. A cancelled video stays out of the automatic queue until the next start or an Enter.
  The status line shows the title and the percent of one download, or the count of several.
- **Playback** runs through `mpv` in its own window. Playback marks nothing. `p` streams the
  video without a download: yt-dlp writes `bv*[height<=1080]+ba/b` to its stdout, and mpv
  reads it from its stdin. A format in `yt_dlp_args` wins. When mpv ends, youtr ends the
  yt-dlp process.
- **Watched**: `w` toggles the mark of one video, and `W` marks every unwatched video of the
  selected entry after a `y`. A new mark erases the downloaded file. A watched video shows a
  grey, dimmed thumbnail.
- **Grid size**: `+` and `-` change the grid columns between 1 and 6, `0` goes back to
  `grid_columns` (clamped to 1 to 6), as the zoom keys of viewr. youtr keeps the size in `view.json` in the state
  directory. The terminal scales the pictures to their new cells, so no picture goes out
  again.
- **Video URL**: `o`, `y`, the downloads and the streams use
  `https://www.youtube-nocookie.com/embed/<id>`. The browser gets no tracking cookies from
  it, and yt-dlp reads it as a normal video. The channel page has no nocookie form, so `o` on
  a channel opens `youtube.com`.
- **Viewer only**: the TUI adds, removes and edits no channel. `youtr import` writes
  `channels.toml` from a Takeout CSV. It writes the file only when it adds a channel, so the
  comments of the user stay. The user edits `channels.toml` by hand for the rest.
- **Files** follow XDG also on macOS: `~/.config/youtr/`, `~/.cache/youtr/` and
  `~/.local/state/youtr/`. `YOUTR_HOME` moves all three for tests and for a second profile.
- **Logs** go to `~/.local/state/youtr/youtr.log`, because the TUI owns the terminal.
  `YOUTR_LOG` sets the filter.

## Layout

```
src/main.rs        clap: `youtr`, `youtr import <csv>`, `youtr refresh`, `youtr paths`, logging,
                   the TLS provider, tokio
src/paths.rs       the XDG directories and the file names
src/config.rs      config.toml (Config) and channels.toml (Channels)
src/model.rs       ChannelId, VideoId, Channel, Video, ChannelFeed, the URLs and the avatar key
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
```

## The screen

```
[pc] All        26 │ [picture]  Veritasium
[pc] 2 days ago    │ [picture]  2 days ago
[pc] Unwatched  26 │ [picture]  15 videos, 3 unwatched
[pc] 2 days ago    │ [picture]
───────────────────│──────────────────────────────────────────
[pc] Veritasium  3 │ ┌──────────────────┐ ┌──────────────────┐
[pc] 2 days ago    │ │    thumbnail     │ │    thumbnail     │
 NORMAL                         Veritasium  3 unwatched  Sat 7 Nov 23:10
 Downloading "Title" 42% · 5 queued
```

- The screen has no pane frames and no pane titles, as in schnattr. One line divides the
  channel pane from the grid and ends at the status bar. Every line is plain dark grey and
  has no joints.
- The focus follows schnattr. The pane without the focus is dim (the DIM modifier on its
  cells, the pictures stay bright). The selected channel entry is marked in the focused pane,
  and it keeps a dark grey ground in the other pane, so the entry of the grid stays visible.
  The yellow frame of the selected video shows only while the grid has the focus.
- `All` and `Unwatched` stay at the top of the channel pane, with a line under them. Only the
  channels under that line scroll. If the pane has fewer than 7 rows, the pinned entries
  scroll with the channels and the line goes away. `All` shows the newest 200 full-length
  videos of every channel. `Unwatched` shows the unwatched ones. A video that `w` marks leaves
  that grid at once.
- A channel entry is two rows high, as a chat in the schnattr list. A square picture of 4
  columns sits at the left, and the text starts one column after it. The pane has no padding.
- The first row shows the name and the count of unwatched videos as a pill at the right edge:
  bold black on yellow, as the unread count in schnattr. The name is bold while the count is
  above zero. A long name gets cut with `…`, the pill never. The second row shows the age of
  the newest video.
- The picture is the avatar. Until the channel page names it, and for the pinned entries, the
  newest thumbnail stands in. The channel pane and the header get a square copy from the
  middle of the picture (keys `:small` and `:header`).
- A header sits above the grid, as the chat header of schnattr. It shows the entry of the
  grid: a square picture of 4 rows, the name, the age of the newest video and the counts. A
  rule sits under it, on the same row as the line under the pinned entries. If the grid is
  narrower than 24 columns, the header has one row without a picture.
- The split follows schnattr. From 60 columns, the channel pane sits left of the grid. It
  takes 3/10 of the width, at least 36 columns and at most half. Below 60 columns, the
  channel pane sits above the grid with a third of the height.
- The grid has 2 columns by default
  (`grid_columns`). One frame holds the thumbnail, one title line and one line with the state
  markers and the age. youtr shows no view count.
- The markers are `●` watched, `✓` downloaded, `↓` downloads now and `…` queued.
- The picture is 16:9 in pixels. It scales up or down to fill its area and sits in the middle
  in whole cells, as in viewr.
- The two bottom rows follow schnattr. The first row is the status bar on a black ground. At
  the left, it holds the mode block: bold reverse video in the mode color, one letter below 60
  columns. The modes are `NORMAL` red, `FILTER` blue, `CONFIRM` light red, `HELP` and
  `DOWNLOADS` light cyan. In the center, it shows the hint of the mode, for example
  `j k select  c cancels  esc closes`. At the right, it shows the entry of the grid, the
  unwatched total and the local date and time. The right groups give way from the left, and
  the time stays. The loop redraws at each full minute, so the clock stays current.
- The second row is the message row: the filter input, a question, else the download
  progress, the last error in red or the status text.
- `?` opens a help screen with every key, in two columns as in schnattr, or in one column on
  a narrow screen. The help and the downloads window show no hint of their own, because the
  bar shows it. While one of them is open, youtr places no picture, because Kitty draws
  pictures above the text.

## Mouse

The wheel scrolls the pane under the pointer, without a focus change. A click selects a channel
or a video and moves the focus. A double-click on a channel shows its videos. A double-click on
a video plays it. A right click streams the video, and a middle click toggles its watched mark.
A click closes the help and the downloads window, cancels a `W` question and ends the filter input with the filter kept.
The double-click compares the channel or the video, not the list position, so a refresh between
the two clicks cannot hit another video. The loop draws only after an event that can change the screen. A
pointer move, a key release and a focus event get no draw.

## Keys

| Key | Channel pane | Video pane |
|-----|--------------|------------|
| `j` / `k`, `Down` / `Up` | next / previous entry | next / previous row |
| `h` / `l`, `Left` / `Right` | `l` enters the videos of the entry | `h` / `l` move in the row, `h` in column 0 returns to the channels |
| `g` `g` / `G`, `Home` / `End` | first / last entry | first / last video |
| `Ctrl-d` / `Ctrl-u`, `PageDown` / `PageUp` | half a page | half a page |
| `Enter` | enters the videos of the entry | plays the file. Without a file, downloads first, then plays. |
| `p` | nothing | streams the video in mpv, without a download |
| `r` | refreshes all feeds and the avatars | refreshes all feeds and the avatars |
| `w` | nothing | toggles the watched mark. A new mark erases the downloaded file. |
| `d` | nothing | downloads the video without a play afterwards |
| `s` | opens the downloads window | opens the downloads window |
| `c` | in the downloads window: cancels the selected download | the same |
| `W` | marks every unwatched video of the entry, after a `y` | the same for the entry of the grid |
| `o` | opens the channel page in the browser | opens the video in the browser |
| `y` | copies the URL of the channel. During a question, confirms it. | copies the URL of the video. During a question, confirms it. |
| `/` | filters the channel list by name | moves to the channel pane and filters |
| `+` / `-`, `0` | one grid column fewer / more, the columns of the config | the same |
| `?` | opens the help screen | opens the help screen |
| `q`, `Esc`, `Ctrl-c` | quit. With a filter, `Esc` clears it. | `Esc` returns to the channels, `q` quits |

During a question, every key other than `y` cancels it. During the filter input, the letters
go into the filter, Enter keeps it and Esc clears it. `Ctrl-c` still quits. A question
also takes `?`, `+`, `-` and `0` as an answer and cancels.

## Milestones

- **M0, scaffold** (2026-10-30): the repository setup, the shared types, the module stubs and
  this plan.
- **M1, four parallel workers** (2026-10-30): `player`, `thumbs`, `feed` and `tui`, each with
  an AI pre-review and an automatic fix round.
- **M2, integration** (2026-10-30 to 2026-10-31): one TLS provider in `main.rs`, one rule for
  the video files, one store save per refresh round, the yt-dlp match filter, the first real
  run with the channel list of the maintainer.
- **M3, polish** (2026-11-03): the full-length playlist feeds, the pinned `Unwatched` entry,
  the layout of schnattr, 16:9 thumbnails, the Kitty picture cleanup, the avatars, `W`, `o`,
  `y` and `/`, no refresh timer, `p` for streams, the hidden videos that are not out yet.
- **M4, quality** (2026-11-03): mouse support, two reviews that split the modules and rewrote the
  comments, and line coverage from 82 % to 93 % (199 tests). A local HTTP server on
  `127.0.0.1` stands in for youtube.com in the tests. The terminal setup and the event loop
  need a real terminal and stay untested.

## Open work

- The first release: `just release`, the Homebrew tap and the installer. The maintainer runs
  it. The release is postponed to Q1 2027 at the earliest. Until then, the maintainer tests
  youtr and only pushes the source to Codeberg for the dotfiles install.
- A video that is not out yet shows in the grid until its first download attempt. The queue
  tries the newest videos first, so this time is short after the start.
