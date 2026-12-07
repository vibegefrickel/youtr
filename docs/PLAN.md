# youtr plan

## Handoff

- Date: 2026-12-07
- Commit: 5830e59
- Done: youtr follows the uncommitted tuilibr audit fixes. With the self check on, a transfer
  asks for the errors (`q=1`). `src/thumbs/tests/self_check.rs` and this plan say so.
- Done: `just check` passes against the uncommitted tuilibr tree. tuilibr-b0 has the result.
- Open (agent): none.
- Open (user): commit tuilibr first, then youtr (blocks nothing else). Without the tuilibr
  commit, the youtr test fails on the committed crate.
- Open (user): make sure that YouTube lists a collaboration video on both channels. If it
  does not, the fix for the double count does nothing.
- Done: the help and the downloads window cover the pictures (`cover()`) and hide them no
  more. youtr draws no coloured ground over a picture, and it has no own `Clear` popup.
- Open (user): test the help box and the downloads window in Ghostty.
- Health: `just check` passes with 337 tests and 3 skipped on 2026-12-07. The review found
  no finding to fix. No live worker.

youtr is a terminal browser for the YouTube channels that you follow. It lists the full-length
videos of each channel with yt-dlp, shows them as a thumbnail grid, downloads the recent
unwatched videos with yt-dlp and plays a file in mpv. yt-dlp is required, because youtr has no
other source for the videos. youtr never calls the YouTube API, and it never needs a login.

## Facts that the plan rests on

These facts come from measurements against live YouTube pages from 2026-10-30 to 2026-11-08:

- Until 2026-11-07, youtr read the public Atom feeds (`feeds/videos.xml`): the `UULF` playlist
  feed of the full-length uploads, and the channel feed with shorts and live streams. Since
  2026-11-07, both answer 404 or 500 for most channels. The channel feed of 5 of 7 channels from
  the list of the maintainer failed 4 of 4 requests, and one channel got no feed in 15 requests.
  The tab `https://www.youtube.com/channel/<id>/videos` answered 200 every time, with 1.3 MB in
  0.5 s. youtr does not read the feeds.
- `yt-dlp --flat-playlist` on the `/videos` tab lists the full-length uploads, newest first,
  without shorts and without live streams. It names the id, the title and the duration in
  0.8 s per channel, but no date. On the `/streams` tab, it names the `live_status`. One
  `yt-dlp --skip-download --print "%(timestamp)s"` call per video gives the exact date in 2 to
  3 s (yt-dlp 2026.10.26).
- On 2026-11-08, `--extractor-args "youtube:player_skip=js,configs;skip=dash,hls"` cut the date
  call to 1.5 s, with the same `timestamp` and `live_status`. The flat list marks a members-only
  video as `subscriber_only` in `%(availability)s`. With `youtubetab:approximate_date`, the
  flat list also names a date, computed from texts such as "5 days ago". It was 1 day off for a
  video of 5 days and up to 9 days off for older ones.
- yt-dlp starts ffmpeg as a child for a merge. A SIGKILL to yt-dlp alone leaves that child
  running, so it writes its `.temp.mp4` after a cancel. A test with a fake yt-dlp showed the
  same for any child of yt-dlp.
- A handle with characters outside ASCII comes percent-encoded in `vanityChannelUrl`, as in
  `@%E3%81%B2%E3%81%8B%E3%81%8D%E3%82%93`. youtr decodes it.
- `https://i.ytimg.com/vi/<id>/mqdefault.jpg` is the 320x180 thumbnail without letterbox
  bars, about 7 KB. `hqdefault.jpg` is 480x360 with black bars.
- The yt-dlp list names no channel avatar. The channel page `https://www.youtube.com/channel/<id>`
  names it in `<meta property="og:image">`. The page is 1.3 to 2.4 MB and loads in 0.5 to
  0.9 s without a consent page. The avatar URL ends in `=s900-...`. With `=s88-...` the JPEG is
  2 to 5 KB.
- The channel page holds the JSON object `"channelMetadataRenderer"` of the channel itself. Its
  key `description` is the description as JSON text. If the channel has no description, the
  value is `""`. The key `vanityChannelUrl` ends in the handle, as in
  `http://www.youtube.com/@veritasium`. A recommended channel on the page has no such object.
  The `og:description` holds the same text with HTML entities (measured on 2026-11-07 with 3
  channels).
- Google Takeout exports the subscriptions as `subscriptions.csv`. The header is
  `Channel Id,Channel Url,Channel Title` or `Channel ID,Channel URL,Channel title`. YouTube
  removed the OPML export.
- ratatui-image draws a Kitty picture with Unicode placeholders and a virtual placement (`U=1`).
  herdr 0.9.5 turns these placeholders into placements of its own, one per row of cells. In youtr
  under herdr, all pictures vanished after some scrolling. The bytes that youtr sent were correct
  (measured on 2026-11-03 with a recording of the terminal output). Pictures that a program
  places directly with `a=p`, `c=` and `r=` stay in the same herdr.
- Ghostty evicts stored pictures at 320 MB, and herdr stores each picture twice.
- `ESC [ 2 J` deletes the visible placements and then every picture without a placement. kitty,
  Ghostty and the libghostty in herdr do this (`ImageStorage.clearScreen`). ratatui sends this
  clear on each size change. A zoom or a pane switch in herdr changes the size. A picture that
  youtr then places again by id only does not come back (measured on 2026-11-04 with a script
  that repeats the sequence of youtr). youtr sends every picture again after a resize to a new
  size.
- yt-dlp with `--print` is quiet and writes no progress lines without `--progress`.
- mpv 0.41 cannot stream a YouTube URL itself: its yt-dlp hook gets the stream URLs, and
  googlevideo.com answers the follow-up requests of ffmpeg with 403. A pipe from yt-dlp on
  stdout into mpv plays merged 1080p (measured on 2026-11-03).
- When the match filter rejects a video, yt-dlp writes nothing and exits with 0.
  `--print "pre_process:..."` runs before the filter and names `%(live_status)s`. An old
  announced stream fails with "This live event will begin in a few moments".
- A video for the members first is only in the `UUMO` playlist (measured on 2026-11-03 at
  Amazonian with 2 such videos). The `/videos` tab lists it with the availability
  `subscriber_only`. yt-dlp fails on it with "Join this channel to get access to members-only
  content". When the video turns public, the tab lists it as a normal upload.

## Decisions

- **Rust binary crate**: ratatui 0.30, crossterm 0.29, tokio, reqwest with rustls (aws-lc-rs), clap,
  serde, toml, tracing. The repository sets the lint table, the formatter,
  `just check`, cargo-deny and the pre-commit hook.
- **No release**: youtr has no release, and none comes before Q1 2027. youtr has no Homebrew
  formula and no installer. A user clones the repository and runs `just install`.
- **Videos** come from the `/videos` tab of each channel. `yt-dlp --flat-playlist` lists the 15
  newest full-length uploads with the id, the title and the duration, so no live stream and no
  short reaches the store. The list leaves out a video for the members first
  (`subscriber_only`), a paid or login-only video (`premium_only`, `needs_auth`), an announced
  premiere and a running stream.
- **Dates**: the list names an approximate date (`youtubetab:approximate_date`). For an id that
  the store does not know, one yt-dlp run per channel prints the exact `timestamp` of all new
  videos of the last 30 days. An older video keeps the approximate date, because the ages and
  the automatic downloads look at the recent videos. A video without a date stays out until a
  later round. When its list and its dates are complete, a channel goes to the grid, so the
  order and the ages never jump. The date lines come one by one, so a timeout keeps the dates
  that came before it. If the date run gives no date at all, the listed videos still merge, and
  the message row shows the last line of yt-dlp, for example a bot check of YouTube.
- **yt-dlp is required.** youtr has no feed fallback. If yt-dlp is missing, each channel fails
  with a hint to install it, and the message row shows that hint. If yt-dlp is too old for the
  current YouTube pages, each channel fails too, and `brew upgrade yt-dlp` helps.
- **Refresh rounds** handle 8 channels at a time (`parallel_fetches`, 1 to 16), on start and
  on `r`. youtr has no refresh timer. With a known store, a round over 25 channels took 6 s.
  With an empty store, the date runs for 3 channels and 38 videos took 37 s at first, then 23 s
  with the faster date call, and 7 s with the approximate dates for old videos (measured on
  2026-11-08).
- **Store**: a refresh merges into `feeds-long-form.json` in the cache directory. The file keeps its
  name from the time of the feeds. Old videos stay, at most 100 per channel, newest first. The
  watched list is `watched.json` in the state directory. A save writes `watched.json` first.
  A found channel page or a dead avatar writes only the feeds file, and a `w` or `W` writes only
  `watched.json`. A store without feeds writes no feeds file, so an empty or missing
  `channels.toml` does not erase the stored videos. A merge removes the marks of the videos that
  the cap of 100 cuts off. youtr never prunes the marks against the whole store, so a missing
  feeds file keeps every mark. `view.json` goes to the disk without a flush, because a broken
  file loads as the defaults.
  `youtr refresh` writes the feeds file, then reads `watched.json` fresh and removes only the
  marks of the cut videos, so a TUI that runs at the same time keeps its marks.
  `channels.toml` names each channel by its `UC...` id. A load stops on another id and drops a
  second entry of the same channel.
- **Channel order**: the channel with the newest full-length video is at the top.
- **Channel pages** give the avatar, the handle and the description. The avatar is the `og:image` at
  176 px, so the header picture of up to 4 rows stays sharp. The handle and the description come
  from `"channelMetadataRenderer"`. At the start and at each manual `r` that starts a new round,
  youtr fetches the pages of the channels without an avatar or without these facts, 4 pages at a
  time. A page is 1.3 to 2.4 MB, so youtr does not fetch a stored page again. An `r` without a
  new round fetches no page. Only one
  pass runs at a time. The store keeps the URL, the handle and the description (`about` in
  `feeds-long-form.json`). The cache key of the picture holds a hash of the URL, so a new avatar
  gets a new file. A channel without an avatar shows its newest thumbnail. If the avatar URL
  answers 404 or 410, the store forgets it, so the next start or `r` fetches the page again. The
  avatar of the page is `page_avatar_url` in the store. An avatar of `channels.toml` wins over it,
  and when the user removes that avatar, the avatar of the page shows again. A feeds file from
  before this field moves its stored avatar into the field once, so no page loads again.
- **Quit on signals**: SIGTERM and SIGHUP end the loop through the quit path. youtr saves the
  store, restores the terminal, and the runtime drop stops the download process groups. A read
  error of the terminal also saves before youtr exits.
- **Stand-ins**: until a thumbnail or an avatar is ready, its box shows a grey Phosphor icon
  from the picture store of the crate: the user icon for a channel, the video icon for a
  pinned entry. Without the Kitty protocol, the box shows the matching Nerd Font glyph.
- **Pictures** go out as Kitty direct placements through the Kitty layer of the picture module
  of `tuilibr`. The query of the module asks the terminal for the cell size and
  for the Kitty protocol in one write, in raw mode and before the reader of the keys starts.
  The thumbnail cache keeps 256 decoded pictures with their Kitty ids. At the start, it erases
  the cache files that are older than 90 days. The draw computes
  the centered cells of each picture. After `terminal.draw`, the cache sends the frame as one
  synchronized update:
  - a new picture one time (`a=t`), as RGB, or as RGBA for a picture with transparent pixels,
    for example a box copy or a dimmed copy. One update sends at most 4 MB of new pixels. The
    rest waits, and the loop draws again at once until no picture waits. With the self check
    on, a transfer asks for the errors too (`q=1`), so the terminal reports a refused transfer.
  - a new or a moved placement (`a=p,c=,r=,C=1,q=1`). The terminal keeps a placement until a
    delete. With `q=1`, the terminal answers an error for a picture that it does not hold.
    The next frame then sends that picture again (the self check). A picture in several
    places, for example the newest video in `All` and in `Unwatched`, gets one placement id
    per place.
  - a removed placement (`d=i`)
  - a picture that left the cache (`d=I`), and after a clear, a resize or a lost picture,
    each old id before the next transfer (`a=d,d=I`)
  - above 128 MB of stored pixels, the oldest pictures that are not on screen (`d=I`)

  The help and the downloads window put each picture under the cells (`cover()`). The box has
  the ground of the terminal from OSC 11, so it covers the pictures under it, and the other
  pictures stay. Without an OSC 11 answer, the windows hide every picture.

  The terminal scales a picture to its cells. A resize places every picture again. When youtr gets
  the focus back, each picture goes out again at its next placement. The terminal or herdr can
  drop stored pictures while another app has the focus. Nothing clears the screen: the
  pictures still count for the budget, and a placement that the next frame does not use still
  gets its delete. At the end, youtr deletes all of them. The decode of the module applies the
  EXIF orientation of a file, and the pictures of YouTube have none. The key `<id>:watched` is
  the grey, dimmed variant.
  A key `<id>:box-<width>x<height>` is a copy for a box of cells, with the box size in pixels. The
  copy is cut from the middle of the picture to the exact shape of the box, so the scale to the
  cells does not squish it. All of them share the file of `<id>`. While one copy loads, the
  other copies of the same file wait, so a cold cache downloads each file once. A failed
  picture loads again after one minute, so a start without a network recovers.
  When the terminal does not answer the Kitty probe, youtr shows no pictures. The channel
  entries and the header then have no picture box, and the header has one row. During the
  first refresh round, the status row says that the terminal has no Kitty graphics protocol.

  Only the channel pane and the header use box keys, so a box copy is always a channel picture.
  The shapes of the picture module make it (`shape::copies::boxed` with `Kind::Chat`). It is
  cut to the shape of the box less one pixel on each side, and it gets exactly that size, so a
  small source grows too. Then it gets rounded corners: an
  alpha mask with a radius of 10 % of the shorter side and a soft edge of one pixel. It sits in
  the middle of a transparent box of the full size, so two pictures in the channel pane have 2
  pixels between them. A box of 4 pixels or less gets no inset. The terminal shows the copy
  without a scale, because a scale in the terminal can make the soft edge jagged. A box copy
  goes out as RGBA. The grid thumbnails keep hard corners and no inset.

  A key `<key>:dim` is the dimmed copy for a pane without the focus, for example
  `<id>:dim:box-32x32`, `<id>:dim` or `<id>:watched:dim`. A box copy takes the corner mask
  first, so its corners stay transparent. The grid copies keep their hard corners. Then the
  dimmed copy has the alpha of each pixel at 50 %, so it blends into the background of the
  terminal in a dark and in a light theme. The DIM text of Ghostty has the same 0.5
  (`faint-opacity`). A dimmed key loads no file. It loads its bright key, and the cache makes the
  dimmed copy from the decoded bitmap. So a focus change decodes no file. Until the wanted copy
  is ready, the other copy fills the box. Each copy keeps the number of the last frame that
  placed it. At each flush, a picture that the frame did not place keeps only the form that
  showed last, and the terminal deletes the other form (`ThumbCache::trim_hidden_copies`). So
  only the pictures on screen keep both forms. A picture under an overlay keeps both forms.
- **Downloads** run through `yt-dlp`, `parallel_downloads` at a time (default 4, at most 8),
  into `~/Downloads/youtube`. The output template is `%(title)s [%(id)s].%(ext)s`, so youtr
  finds a file by its id. A file counts only with a media container extension, video or audio.
  Each run gets `--match-filter "!is_live & live_status!=is_upcoming"`, so a live stream or a
  premiere writes no file. youtr adds `--part` after the user arguments, so a `--no-part` in the
  yt-dlp config cannot make a cut file look complete.
- **Not out yet**: the player reports a premiere, a live stream or a video for the members
  first as `NotOutYet`. It reads the live status that yt-dlp prints before the filter, and the
  error texts of an announced or members-only video. The TUI hides such a video from the grid,
  the counts and the queue until the next start. A video that turns public shows up again.
  A hidden video does not count for the channel order, the age or the picture of an entry.
- **Automatic downloads**: on start and after each refresh round, youtr queues every unwatched
  full-length video of the last `auto_download_days` days, newest first. The default is 7, and 0
  turns the automatic downloads off. Enter on a video without a file moves it to the front of the
  queue. Only the video of Enter starts mpv after its download. `d` queues a video without a play
  afterwards, behind the video of Enter and the earlier videos of `d`, but before the automatic
  ones. When a refresh round fills the queue again, the videos of `d` keep their place. When
  its run ends, when `w` or `W` marks it, or when it is not out yet, a video of `d` leaves this
  list. So a `w` that erases its file does not start a new download in the next round.
- **Downloads window**: `z` `d` opens a window with the size of the help. It lists the running
  downloads with a progress bar, then the queue. `j` and `k` select an entry, `x` cancels it,
  and `Esc`, `q` or `z` `d` close it. The selection follows its video, because the entries move up
  at the end of a download. A cancel stops yt-dlp and its children, for example the ffmpeg of
  a merge: yt-dlp runs in its own process group, and youtr kills the whole group. Then youtr
  erases the partial files of the video. The
  erase matches the last `[<id>]` of a file name only, because a title can hold another id. A
  cancelled video stays out of the automatic queue until the next start, an Enter or a `d`.
  It does not download again before its erase ends, so the erase cannot hit a new run. An end
  message of the cancelled run that comes after the cancel changes nothing. The message row
  shows the title and the percent of one download, or the count of several. yt-dlp loads the
  video and then the audio, each from 0 to 100 %, so the percent never goes back: it stays at
  100 % during the audio and the merge.
- **Playback** runs through `mpv` in its own window. Playback marks nothing. `p` streams the
  video without a download: yt-dlp writes `bv*[height<=1080]+ba/b` to its stdout, and mpv
  reads it from its stdin. A format in `yt_dlp_args` wins. When mpv ends, youtr kills the
  process group of yt-dlp, so the ffmpeg of a merge ends too.
- **Watched**: `w` toggles the mark of one video, and `W` marks every unwatched video of the
  selected entry after a `y`. A new mark erases the downloaded file. A watched video shows a
  grey, dimmed thumbnail.
- **Grid size**: `+` and `-` change the grid columns between 1 and 6, as zoom keys. `0` goes back to
  `grid_columns`, and youtr clamps that value to 1 to 6. youtr keeps the size in `view.json` in the
  state directory. The terminal scales the pictures to their new cells, so no picture goes out
  again.
- **Video URL**: `o` `b`, `y`, the downloads and the streams use
  `https://www.youtube-nocookie.com/embed/<id>`. The browser gets no tracking cookies from
  it, and yt-dlp reads it as a normal video. The channel page has no nocookie form, so `o` `b` on
  a channel opens `youtube.com`.
- **Viewer only**: the TUI adds and edits no channel. `:delete` cuts the `[[channel]]` table of
  the selected channel out of the text of `channels.toml`. The table ends at the next line that
  starts with `[`. The comment lines directly above the table go with it, except a
  comment block at the top of the file: that is the heading of the file. The blank and comment
  lines at its end stay, so a heading or a commented-out channel stays. A parse of the result
  must give the old channels without that one, else the file stays. The
  feed and the queued downloads of the channel go, and its files and watched marks stay.
  `youtr import` writes `channels.toml` from a Takeout CSV. If it adds no channel, it does not
  write the file, so the comments of the user stay. The user edits `channels.toml` by hand for
  the rest.
- **Files** follow XDG also on macOS: `~/.config/youtr/`, `~/.cache/youtr/` and
  `~/.local/state/youtr/`. `YOUTR_HOME` moves all three for tests and for a second profile.
  A relative `XDG_*_HOME` counts as unset. The writes go through `tuilibr::files::write_atomic`,
  and the start deletes the temp files that are older than one hour.
- **Logs** go to `~/.local/state/youtr/youtr.log`, because the TUI owns the terminal.
  `YOUTR_LOG` sets the filter. At 10 MiB, `tuilibr::log_file::CappedLog` moves the log to
  `youtr.log.1`.

## Layout

```
src/main.rs        clap: `youtr`, `youtr import <csv>`, `youtr refresh`, `youtr paths`, logging,
                   the TLS provider, tokio
src/paths.rs       the XDG directories (`tuilibr::dirs::AppDirs`) and the file names
src/config.rs      config.toml (Config, Layout) and channels.toml (Channels)
src/model.rs       ChannelId, VideoId, Channel, Video, ChannelFeed, the URLs and the avatar key
src/msg.rs         Msg: what the background tasks send to the TUI loop
src/http.rs        the HTTP client of avatars and thumbnails, and its test server (http/server.rs)
src/feed/          the yt-dlp list (listing.rs), the refresh round (refresh.rs), the channel
                   pages (avatar.rs), the Takeout import (import.rs)
src/store/         the store and the channel order (mod.rs), the merge (merge.rs), view.json
                   (view.rs), the JSON files (files.rs)
src/thumbs/        the cache on `PictureStore` (mod.rs), the download and the decode (load.rs)
src/player/        the yt-dlp run (download.rs), its result (outcome.rs), the video files (files.rs), mpv (mpv.rs)
src/tui/           terminal setup (mod.rs), session/ (event loop, commands, messages, downloads,
                   the helper programs), app/ (state, lists, navigation, marks, filter, queue, downloads
                   window), mouse/ (handler, layout), draw/ (layout and pane boxes, channels,
                   header, grid, pictures and the frame adapter, downloads window, status bar),
                   keys, format, help
../tuilibr/        the shared screen frame and the picture module, a sibling crate (path
                   dependency)
```

## The screen

```
[pc] All        26 │ [picture]  Veritasium  @veritasium
[pc] 2 days ago    │ [picture]  2 days ago, about 1 video a week
[pc] Unwatched  26 │ [picture]  3 unwatched, 2 downloaded, checked 1 hour ago
[pc] 2 days ago    │ [picture]  An element of truth - videos about science, …
───────────────────│──────────────────────────────────────────
[pc] Veritasium  3 │ ┌──────────────────┐ ┌──────────────────┐
[pc] 2 days ago    │ │    thumbnail     │ │    thumbnail     │
 NORMAL                         Veritasium  3 unwatched  Sat 7 Nov 23:10
 Downloading "Title" 42% · 5 queued
```

- youtr has two layouts, `frame::Layout` of the shared crate. The config key `layout` sets the
  start value (`maximal` by default, or `minimal`). `B` toggles the layout for the run, and the
  config file keeps its value.
- The layout `minimal` has no pane frames and no pane titles. One line divides the channel pane
  from the grid and ends at the status bar. Every line is plain dark grey and has no joints.
- The layout `maximal` puts the channel pane and the video pane in rounded boxes
  (`frame::split_boxed`, `frame::pane_box`). The title sits in the top border: "Channels" and
  "Videos". The draw code gives the titles. The box with the focus takes the accent of the frame,
  and the other box and its title are `DarkGray`. The content of the box without the focus stays dimmed. The line
  under the pinned entries and the rule under the header join the sides of their box with T
  pieces (`frame::join_rule`, `├────┤`) in the color of the box. `draw::draw` draws them after
  the dim. The boxes touch, with no divider column. The channel box keeps the width of
  `frame::list_width`. Below 60 columns, the boxes stack. The status bar and the message row have
  no border. The header, the grid, the channel entries, the pictures, the mouse areas and the
  scroll use the areas inside the boxes (`draw::draw_panes`).
- The pane without the focus is dim: youtr sets the DIM modifier on its cells. The DIM modifier
  cannot reach a Kitty picture, so the pane without the focus places dimmed copies with half
  alpha: the channel entries, or the header picture (`frame::draw_dimmed_header`) and the grid
  thumbnails. In the focused pane, the selected channel entry and the selected
  title of the downloads window get the accent ground, as the active herdr tab. The accent of the
  frame (`frame::accent()`) colours everything active: the selected row, the focused pane box
  and the cursor frame of the grid. It is the bright white of the palette, `Color::White`
  (slot 15), with `Color::Black` (slot 0) as the text on it. youtr uses the palette slots, not an
  RGB value, so every terminal theme keeps its own colours. A highlight of the active state goes
  through `frame::selection()`, `unfocused_selection()`, `pill()`, `selected_pill()` or
  `accent()`, never through an own colour literal. The help headings stay yellow: they are no
  highlight. In the other pane, the entry keeps a dark grey ground, so the entry of the grid stays
  visible. The accent frame of the selected video shows only in the focused grid.
- `All` and `Unwatched` stay at the top of the channel pane, with a line under them. Only the
  channels under that line scroll. If the pane has fewer than 7 rows, the pinned entries
  scroll with the channels and the line goes away. `All` shows the newest 200 full-length
  videos of every channel. `Unwatched` shows the unwatched ones. A video that `w` marks leaves
  that grid at once.
- A channel entry is two rows high. A picture of 2 rows sits at the left, and the text starts one
  column after it. The pane has no padding. The picture takes the columns that come closest to a
  square for the font: 4 for a cell of 1:2 to 1:2.2, more for a taller cell.
- The first row shows the name and the count of unwatched videos as a pill at the right edge: bold
  black on the normal green of the palette (slot 2), on every row (`frame::pill`). A count is a
  mark, not the active state, so it takes no accent. While the count is above zero, the name is bold. The name of the selected entry
  is always bold. youtr cuts a long name with `…`, but never the pill. The second row shows the age
  of the newest video.
- The picture is the avatar. Until the channel page names it, and for the pinned entries, the
  newest thumbnail stands in. The channel pane and the header each get a copy with the shape
  of their box (keys `:box-<width>x<height>`). Each channel picture is a square with rounded
  corners. The terminal shows its background through the corners.
- A header sits above the grid. It shows the entry of the grid with a picture of 4 rows. Its width
  comes from the font, at most 12 columns, so a square picture fills the 4 rows. For a channel, the
  4 rows beside the picture are:
  1. The name and the handle.
  2. The age of the newest video and the upload rhythm, for example `about 3 videos a week`.
     youtr computes the rhythm from the stored full-length videos of the channel.
  3. The unwatched count (`all watched` at zero), the downloaded count and the last refresh.
  4. The first line of the description.

  `All` and `Unwatched` show the name, the age and the count of the videos in the grid. A
  rule sits under the header. Under a header of 4 rows, the rule is on the same row as the line
  under the pinned entries. If the grid is narrower than 24 columns, the header has one row
  without a picture. If the grid area has fewer than 13 rows, the header has one row too, so
  the grid keeps one whole cell of 8 rows.
- From 60 columns, the channel pane sits left of the grid. It takes 3/10 of the width and at least
  36 columns, but never more than half. From 60 to 71 columns, half the width is less than 36
  columns. Below 60 columns, the channel pane sits above the grid with a third of the height.
- The grid has 2 columns by default (`grid_columns`). One frame holds the thumbnail, one title
  line and one line with the state markers, the age and the duration, as in `✓ 2 days ago ·
  22:45`. If the cell is too narrow, the line drops the duration. youtr shows no view count.
  A long title, a header row and a download title are cut inside a word with `…`, so the line
  stays full. Line breaks and runs of spaces in a title become one space.
- The markers are `●` watched, `✓` downloaded, `↓` downloads now and `…` queued.
- The picture is 16:9 in pixels. It scales up or down to fill its area and sits in the middle
  in whole cells.
- The first of the two bottom rows is the status bar on a black ground. At the left, it holds the
  mode block: bold reverse video in the mode color, one letter below 60 columns. The modes are
  `NORMAL` red, `FILTER` blue, `CONFIRM` light red, `HELP` and `DOWNLOADS` light cyan. In the
  center, it shows the hint of the mode, for example `j k select  x cancels  esc closes`. At the
  right, it shows the entry of the grid, the unwatched total and the local date and time. If the
  hint does not fit whole, the right edge removes its groups from the left, and the time stays. The
  loop redraws at each full minute, so the clock stays current. `tuilibr::time::MinuteClock`
  compares the wall clock, so a Mac wake, a wall clock that goes back or a draw across a minute
  also gives a new draw. The wake timer of the loop pauses while the Mac sleeps, so an idle screen
  can show the old minute for up to one minute after a wake. A key, a message or the focus change
  of the wake draws at once. The maintainer decided on 2026-11-20 to keep it so: no short timer.
- The second row is the message row, the shared omnibox of the crate (`frame::draw_omnibox`), one
  cell in: the question, the filter input, or the status text. The question shows only its text,
  because the hint of the bar names the keys (`y marks all`, `other key cancels`). The filter
  shows `/` and a text field with a cursor. The status text is the download progress with the last
  error in the alert red, or with the status text in the note gray. The automatic queue downloads
  most of the time, so a notice such as `cancelled` shows beside the progress.
- `?` opens a help box with every key, in two columns. When two columns do not fit the width
  and one column fits the height, the help shows one column. The whole help fits the box on an
  80x26 terminal: 76x24 cells, because the box keeps a margin of 4 columns and 2 rows and one
  cell of padding on every side. The bottom border of the help says `any key closes`. The
  downloads window has the box of the help and no hint of its own, because the bar shows it.
  Both have rounded corners, and the title sits after one line cell like a pane title. While one
  of them is open, youtr places no picture, because Kitty draws pictures above the text.
- The shared frame of the crate `tuilibr` draws the split, the lines, the dim, the channel entry,
  the header box, the status bar and the help box. youtr fills its view structs and places the
  pictures through an adapter (`EntryPicture` in `src/tui/draw/pictures.rs`).

## Mouse

The wheel moves the selection in the pane under the pointer, without a focus change. A click
selects a channel or a video and moves the focus. A double-click on a channel shows its videos.
A double-click on a video plays it. A right click streams the video, and a middle click toggles
its watched mark. A click closes the help and the downloads window, cancels a `W` question and
ends the filter input, but keeps the filter. The double-click compares the channel or the
video, not the list position, so a refresh between the two clicks cannot hit another video. The
loop draws only after an event that can change the screen. A burst of messages, such as many
finished thumbnails, costs one draw. A pointer move, a key release and the loss of the focus
cause no draw. When youtr gets the focus back, it draws and sends every picture again, because
the terminal or herdr can drop stored pictures while another app has the focus.

## Keys

The keys follow the shared keymap rule of tuilibr (`../tuilibr/docs/plan.md`, decision 14). A
single key is a frequent action, and `x` removes. The prefix `g` goes, `o` opens outside the app,
and `z` switches a view. After a prefix key, the bar names the second keys
(`frame::prefix_hint` over `keys::PREFIX_KEYS`). `B` stays the layout key. `:` opens the command
line in the message row: Tab completes, Enter runs and Esc closes. `:delete` asks in the question
row, and `:delete!` asks nothing. `:help` shows the commands with the `about` texts of
`app::COMMANDS`.

| Key | Channel pane | Video pane |
|-----|--------------|------------|
| `j` / `k`, `Down` / `Up` | next / previous entry | next / previous row |
| `h` / `l`, `Left` / `Right` | `l` enters the videos of the entry | `h` / `l` move in the row, `h` in column 0 returns to the channels |
| `g` `g` / `G`, `Home` / `End` | first / last entry | first / last video |
| `Ctrl-d` / `Ctrl-u`, `PageDown` / `PageUp` | half a page | half a page |
| `Enter` | enters the videos of the entry | plays the file. Without a file, downloads first, then plays. |
| `p` | nothing | streams the video in mpv, without a download |
| `r` | refreshes all channels and the missing avatars | refreshes all channels and the missing avatars |
| `w` | nothing | toggles the watched mark. A new mark erases the downloaded file. |
| `d` | nothing | downloads the video without a play afterwards |
| `z` `d` | opens the downloads window | opens the downloads window |
| `x` | in the downloads window: cancels the selected download | the same |
| `W` | marks every unwatched video of the entry, after a `y` | the same for the entry of the grid |
| `o` `b` | opens the channel page in the browser | opens the video in the browser |
| `y` | copies the URL of the channel. During a question, answers it with yes. | copies the URL of the video. During a question, answers it with yes. |
| `/` | filters the channel list by name | moves to the channel pane and filters |
| `+` / `-`, `0` | one grid column fewer / more, the columns of the config | the same |
| `B` | toggles the minimal and the maximal layout for this run | the same |
| `Ctrl-B` | hides the channel list in the minimal layout and focuses the videos. The next `Ctrl-B` shows the list in the layout from before. | the same |
| `?` | opens the help screen | opens the help screen |
| `:` | opens the command line | the same |
| `:delete`, `:delete!` | deletes the selected channel, after a `y` or without a question | deletes the channel of the grid in the same way |
| `:help` | lists the commands | the same |
| `q`, `Esc`, `Ctrl-c` | quits. With a filter, `Esc` clears it. | `Esc` returns to the channels, `q` quits |

During a question, every key other than `y` cancels it. During the filter input, the letters
go into the filter, Enter keeps it and Esc clears it. The filter is a text field of the crate
with the readline edits: Left, Right, Home, End, Alt-B, Alt-F, Backspace, Delete, Ctrl-W,
Ctrl-U and Ctrl-K. An Alt letter without an edit types the letter. A question also takes `?`, `+`, `-` and
`0` as an answer and cancels. `Ctrl-c` quits in every mode: in the filter input, a question,
the help and the downloads window too.

## Milestones

- **M0, scaffold** (2026-10-30): the repository setup, the shared types, the module stubs and
  this plan.
- **M1, four parallel workers** (2026-10-30): `player`, `thumbs`, `feed` and `tui`, each with
  an AI pre-review and an automatic fix round.
- **M2, integration** (2026-10-30 to 2026-10-31): one TLS provider in `main.rs`, one rule for
  the video files, one store save per refresh round, the yt-dlp match filter, the first real
  run with the channel list of the maintainer.
- **M3, polish** (2026-11-03): the full-length playlist feeds, the pinned `Unwatched` entry, the new
  screen layout, 16:9 thumbnails, the Kitty picture cleanup, the avatars, `W`, `o`, `y` and `/`, no
  refresh timer, `p` for streams, the hidden videos that are not out yet.
- **M4, quality** (2026-11-03): mouse support, two reviews that split the modules and rewrote the
  comments, and line coverage from 82 % to 93 % (199 tests). A local HTTP server on
  `127.0.0.1` stands in for youtube.com in the tests. The terminal setup and the event loop
  need a real terminal and stay untested.
- **M5, the new screen** (2026-11-04 to 2026-11-07): the pictures come back after a resize, the
  channel pane above the grid below 60 columns, the header above the grid, the downloads window, the
  status bar and the message row, and the accent ground of herdr for the selection. The header of a
  channel shows its handle, its upload rhythm and its description. A third review fixed 7 bugs in
  the downloads, the cancel and `Ctrl-c`. A feed request gets more attempts, because YouTube answers
  404 at random. A refactor moved the download state into the `Downloads` type and the windows into
  the `Overlay` enum, and it split the two largest test files by topic. youtr has 242 tests, and the
  line coverage is 94 %.
- **M6, the yt-dlp list** (2026-11-08): the feeds failed for most channels, so youtr lists
  the `/videos` tab with yt-dlp and gets the dates of new videos from yt-dlp. The feeds stayed
  as the fallback. The grid shows the duration. The header shows non-ASCII handles, and an avatar
  of `channels.toml` wins over the channel page. The feed fallback keeps out streams and
  premieres, a cancel also stops the ffmpeg of a merge, and a short grid keeps the one-row
  header. The date call got twice as fast, and a video older than 30 days keeps the
  approximate date of the list, so a first start takes 7 s instead of 37 s for 3 channels.
  Each channel picture is cut to the shape of its cell box, so no avatar gets squished, and the
  header picture takes its width from the font. Avatars load at 176 px. youtr has 258 tests.
- **M7, yt-dlp only** (2026-11-08): the maintainer dropped the feed fallback. yt-dlp is
  required. The Atom parse, the feed fetch with its retries, the live status check of the
  fallback and feed-rs are gone. A missing yt-dlp fails each channel with a hint to install it.
  youtr has 245 tests.
- **M8, a fourth review** (2026-11-08): three reviews read the feed, the player and the draw
  code. The fixes: a video of `d` no longer downloads again after `w` erases its file, `All` and
  `Unwatched` both show their picture, a failed date run names its reason, and a late end
  message after a cancel keeps a new Enter. The percent never goes back, the stream stops the
  ffmpeg of a merge, and a download gets no terminal on stdin. A burst of messages costs one
  draw, a failed picture loads again after one minute, and `parallel_fetches` is limited to 16.
  The texts of the feed time are gone. The channel pane without the focus shows its pictures
  with half alpha, and every channel picture has rounded corners. youtr has 258 tests, and the
  line coverage is 95 %.
- **M9, the shared frame** (2026-11-08): youtr draws the split, the lines, the dim, the
  channel entry, the header box, the status bar and the help box with `src/tui/frame/`, a copy
  of a master module. `just frame-check` compares the copy with `SOURCE`. The help box and the
  downloads window lost the yellow border, and the help fits the 76x22 box on 80x24. Channel
  names are cut inside a word. youtr has 291 tests.
- **M10, the picture engine of the frame** (2026-11-09): youtr places its pictures with
  `src/tui/frame/kitty.rs` and lost `src/thumbs/kitty.rs`. Each write of the pictures is one
  synchronized update. Above 128 MB of stored pixels, the engine deletes the oldest pictures
  that are not on screen. The help and the downloads window hide the pictures with
  `Placements::hide()`. When a picture that the terminal kept after a focus change leaves the
  cache, or when youtr quits, that picture still gets its delete. youtr has 289 tests.
- **M11, the picture module** (2026-11-11): youtr took `src/pictures/`, a copy of a master
  module, with its test fixtures in `tests/fixtures/`. The module holds the decode, the resize,
  the shapes (the box copy, the corners, the dim), the jobs and the Kitty layer. youtr builds it
  with the native decoders off (`heic`, `jxl`, `turbo`, `sips`), so it links no native library.
  The decoders and the Kitty layer of the module have 224 tests. Then youtr moved its own
  shapes and its placement to the module. The thumbnail cache decodes the cache file with the
  module and builds the box copy and the dimmed copy with its shapes. The Kitty layer of the
  module places every picture on each frame. A focus gain sends the pictures again without a
  clear. One update sends at most 4 MB of new pixels, and the loop draws again while pictures
  wait. `src/thumbs/corners.rs` and the own copies in `load.rs` are gone. The self check of
  the placements stays off. Then the frame sync removed the old engine `src/tui/frame/kitty.rs`
  from the copy. youtr has 498 tests, and the line coverage is 94 %.
- **M12, the self check** (2026-11-11): the placements of youtr ask the terminal for its
  errors (`q=1`). The loop reads the answers from the key events with the answer reader of
  the module and hands them to the thumbnail cache. An `ENOENT` marks a picture lost, and the
  next draw sends it again. A key that can start an answer waits at most 50 ms. A resize or a
  focus change skips the reader, so it cannot end an answer. The log warns once per picture
  and error for an error other than `ENOENT`. `YOUTR_KITTY_SELF_CHECK=0` turns the self check
  off. A review found two suggestions and three notes. The fixes: the warning once per
  picture, a test of the hold branch, the skip of the reader for a resize, and a test name.
  The maintainer then scrolled ten times in a herdr pane, and no picture went missing. So
  youtr sends only a new or a moved placement now, as the module does by default, and the
  feature `kitty-placing` is off. A cleanup then gave the thumbnail keys one parser, kept the
  id of a dimmed copy whose own load ends late, and let a box copy fill its box without a
  centered cut. youtr has 514 tests.
- **M13, the terminal answers** (2026-11-11): youtr asks the terminal for the cell size and
  the Kitty protocol with the query of the picture module, in one write at the start. The
  frame master replaced `FontSize` of ratatui-image with its own `CellSize`, and a sync
  brought it here. So ratatui-image is gone, and with it the duplicate `thiserror` that
  `cargo deny` reported. `cargo update` took 12 patch versions. youtr has 516 tests.
- **M14, the test matrix** (2026-11-12 to 2026-11-16): the comments and the docs follow STE.
  A pictures sync let `AnswerKeys` pass a resize and a focus event itself, so youtr dropped
  its own skip. youtr also uses `ScreenImage::into_dynamic` and `From<&Bitmap> for Pixels`
  of the module instead of its own copies. The maintainer ran the test matrix of the picture
  plan in Ghostty and in Ghostty inside herdr: a first start, ten scrolls, a resize, a focus
  change, the help box, the `All` entry to its end and the quit. Every scenario passed in
  both terminals. Kitty and WezTerm stay untested (decision of 2026-11-16). Then two notes of
  the reviews closed. A terminal without the Kitty protocol gets no picture box, and the
  status row tells why. The copies of one picture wait for each other, so a cold cache
  downloads an avatar once. youtr has 522 tests.
- **M15, the maximal layout** (2026-11-18): youtr matches the layout of its sibling app. The
  config key `layout` and the key `B` select the minimal or the maximal layout. The maximal
  layout puts both panes in rounded boxes with a title, a green box for the focus and joined
  rules. The pictures of a pane without the focus are dimmed in both layouts, also the header
  picture and the grid thumbnails, and only the pictures on screen keep both forms. youtr now
  uses every item of the shared frame. `deny.toml` ignores RUSTSEC-2026-0543 (chrono is
  unmaintained) until the move to jiff. youtr has 555 tests.
- **M16, jiff** (2026-11-18): jiff 1 replaces chrono (RUSTSEC-2026-0543). `Timestamp` holds
  the publish dates, `SignedDuration` the day counts, and `ZonedDateTime` the clock of the
  status bar. The store keeps RFC 3339 strings in UTC with `Z`. jiff writes the shortest
  fraction of a second (`.5Z`), and a store from the chrono time (`.500Z`, `+00:00`) loads
  without a change (`store::tests::a_store_from_before_jiff_loads`). The download queue
  subtracts its day count with saturation, so a huge `auto_download_days` takes every video
  instead of a panic. `deny.toml` ignores no advisory. youtr has 557 tests.
- **M17, the shared crate** (2026-11-19): the frame comes from `tuilibr`, a library crate in the
  sibling checkout `../tuilibr` (path dependency, phase 1 of `../tuilibr/docs/plan.md`).
  `src/tui/frame/`, its `SOURCE`, `just frame-check` and `unicode-segmentation` are gone. No
  call site changed, because `pub(crate) use tuilibr::frame;` keeps the path. The 31 frame
  tests run in the crate. youtr has 526 tests. Phase 4a renamed the box of the help and the
  downloads window to `dialog_box`. Phase 3 (2026-11-19, tuilibr `1840c09`): the picture module
  comes from the crate too. `src/pictures/`, `tests/fixtures/`, `just pictures-check`, the
  `kitty-*` and `sips` features, the `unexpected_cfgs` entry and the picture dependencies are
  gone. `lru` stays for the thumbnail cache, `image` as a dev-dependency for the test images.
  `pub(crate) use tuilibr::pictures;` keeps every path, and `ThumbCache::new` sets the app name,
  so the thumbnail cache key stays `youtr-thumbnail-v22`, also in the tests. The dev-dependency turns on
  `test-support` for `Screen::self_checks`. youtr has 288 tests. Phase 4c (2026-11-19): one
  accent for everything active, the bright white of the palette. The selected row and the
  focused box take `frame::accent()` instead of `Gray` and `Green`, and the cursor frame of the
  grid lost its yellow literal. Later that day the unread pill became black on the normal green. The colour tests assert
  `frame::accent()`. Phase 4b (2026-11-19): `Section` carries a lifetime and `BarText` the field
  `keep_end`, two call sites in youtr. Phase 4, step 1 (2026-11-19): the terminal session, the
  start queries and the filter of the late answers come from the crate. `src/thumbs/terminal.rs`
  is gone. The start holds the cell size, the Kitty answer, the transfer medium that the probe
  found and the owed answers. youtr takes the detected transfer (a temp file in a local
  terminal) instead of its constant direct data; the maintainer decided this on 2026-11-19. The
  filter closes a gap: a late OSC 10 answer of the start no longer reaches the keys. The panic
  hook is `install_panic_hook_with` of the crate: the UI thread gives the terminal back, and a
  panic of a background task goes to the log instead of a print on the screen. youtr has 286
  tests. The checks of the crate plan (2026-11-19): Rust 1.100, the lint union with the
  restriction lints, `CARGO_BUILD_WARNINGS=deny`, the skip list of cargo deny, and the shared
  `audit` (taplo, the justfile format, typos, cargo-shear) at the end of `just check`. The
  shared pre-commit hook of the dotfiles replaces the local hook. Phase 4, step 3 (2026-11-19,
  `da7afeb`, tuilibr `31cbd7b`): the `W` question uses the shared question row, and every key
  other than `y` cancels it, an unmapped key too. `frame::Layout` replaces `config::Layout`,
  and the default is maximal in every app with a split view. youtr has 289 tests. The message
  row is the shared omnibox, and the filter a `TextField` of the crate (`fcdbb8a`, tuilibr
  `80054da`). youtr has 291 tests. The age, the video length, the bar time and the minute clock
  come from `tuilibr::time` (`3ad0212`, tuilibr `fd9b703`). youtr has 293 tests.
- **M18, a repository audit** (2026-11-28): four reviewers read the whole repository and found
  27 problems. Two herdr workers with auto review fixed the store and feed part (`b4d433e`) and
  the TUI part (`c4a35f0`). The orchestrator fixed the shared files.
  - The watched marks survive a failed feeds write, a parallel `youtr refresh` and a quit after
    a failed save.
  - If every channel fails, `youtr refresh` fails.
  - Esc clears the filter note. When the grid gets taller, it scrolls back. Any key
    closes the help.
  - A manual `r` fetches only the missing channel pages.
  - The thumbnail cache erases files older than 90 days.
  - `channels.toml` and the import accept only `UC...` ids.
  - The erase of the old `feeds.json`, the dead `Ctrl-c` arm and the direct `unicode-width`
    dependency are gone.
  - All test programs come from one `fake_program`.

## Open work

The maintainer tests youtr until the end of 2026.

- **The crate plan.** Phase 4 is done in youtr. The maintainer dropped phase 5 on 2026-11-20:
  tuilibr stays a private repository, and youtr keeps the path dependency on `../tuilibr`. A
  new shared part comes as a request of the crate session.
- **Worker worktrees and the path dependency.** A herdr worker builds in
  `~/.herdr/worktrees/youtr/<branch>`, where `../tuilibr` does not resolve. Before the first
  worker, the orchestrator makes one symlink `~/.herdr/worktrees/youtr/tuilibr` to
  `~/Projects/dev/tuilibr`.

The maintainer keeps the cap of 4 MB of new pixels per update (decision of 2026-11-11). With
the self check off, a transfer stays silent (`q=2`). A placement that the terminal drops
without an answer stays gone until the picture moves. The picture module of the crate owns that case.
