# youtr plan

## Handoff

- Date: 2026-12-07
- Commit: e61566a
- Done: the fixes of the repo audit. `channels.toml`: `youtr import` appends text, and
  `:delete` keeps a commented-out channel directly above the table. Downloads: a byte limit on
  the title, the 1080p format, a break filter for live videos, and a whole-percent progress.
  `w` and `W` stop a running download and erase the partial files. A middle click asks before
  it erases a file. Store: parked feeds for 90 days, the kept duration and no save per
  channel page. Lists: a note on a list gap and an error on an unreadable list.
- Done: the TUI keeps the selection after the filter clear and the grid top after a delete.
  A draw error saves the store, and a round that dies blocks no `r`. The frame counts the
  unwatched videos one time.
- Done: the adaptation to the second and third audit of `tuilibr` (fb75ff7). The loss test
  moves the picture before each `ENOENT`.
- Done: a mouse test makes sure that the middle click asks before it erases a file.
- Open (agent): a `just check` after the next `tuilibr` audit.
- Open (user): make sure that YouTube lists a collaboration video on both channels. If it
  does not, the fix for the double count does nothing.
- Open (user): make sure in Ghostty that a middle click on a downloaded video asks first.
- Health: `just check` passes with 347 tests and 3 skipped on 2026-12-07, against `tuilibr`
  fb75ff7. The review found no open finding. No live worker.

youtr is a terminal browser for the YouTube channels that you follow. It lists the full-length
videos of each channel with yt-dlp and shows them as a thumbnail grid. It downloads the recent
unwatched videos with yt-dlp and plays a file in mpv. yt-dlp is required, because youtr has no
other source for the videos. youtr never calls the YouTube API, and it never needs a login.

## Facts that the plan rests on

These facts come from measurements against live YouTube pages from 2026-10-30 to 2026-11-08:

- Since 2026-11-07, the public Atom feeds (`feeds/videos.xml`) answer 404 or 500 for most
  channels. This holds for the `UULF` playlist feed of the full-length uploads and for the
  channel feed with shorts and live streams. For 5 of 7 channels of the maintainer, the
  channel feed failed 4 of 4 requests. One channel got no feed in 15 requests.
  The tab `https://www.youtube.com/channel/<id>/videos` answered 200 every time, with 1.3 MB in
  0.5 s. youtr does not read the feeds.
- `yt-dlp --flat-playlist` on the `/videos` tab lists the full-length uploads, newest first,
  without shorts and without live streams. It names the id, the title and the duration in
  0.8 s per channel, but no date. On the `/streams` tab, it names the `live_status`. One
  `yt-dlp --skip-download --print "%(timestamp)s"` call per video gives the exact date in 2 to
  3 s (yt-dlp 2026.10.26).
- On 2026-11-08, `--extractor-args "youtube:player_skip=js,configs;skip=dash,hls"` cut the date
  call to 1.5 s, with the same `timestamp` and `live_status`. On 2026-12-08, yt-dlp 2026.12.06
  failed each video with `configs` ("cannot access local variable 'new_player_ytcfg'"). youtr
  now skips only `js`, and the call takes 1.9 s. The flat list marks a members-only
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
- mpv 0.41 cannot stream a YouTube URL itself. Its yt-dlp hook gets the stream URLs, and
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
- **Shared crate**: tuilibr stays a private repository, and youtr keeps the path dependency on
  `../tuilibr` (decision of 2026-11-20). A new shared part comes as a request of the crate
  session.
- **No release**: youtr has no release, and none comes before Q1 2027. youtr has no Homebrew
  formula and no installer. A user clones the repository and runs `just install`.
- **Videos** come from the `/videos` tab of each channel. `yt-dlp --flat-playlist` lists the 15
  newest full-length uploads with the id, the title and the duration, so no live stream and no
  short reaches the store. The list leaves out a video for the members first
  (`subscriber_only`), a paid or login-only video (`premium_only`, `needs_auth`), an announced
  premiere and a running stream. Sometimes a channel uploads more videos between two rounds
  than one list holds. Then the full list holds no stored video, and the message row names the
  gap: the videos between the two lists stay missing. A premiere or another entry that stays out
  also fills a place of the list. If no line of a list output has the format of the `--print`
  template, the list is an error. A change of yt-dlp or YouTube then does not show an empty
  channel as fresh.
- **Dates**: the list names an approximate date (`youtubetab:approximate_date`). One yt-dlp run per
  channel prints the exact `timestamp` of each new video of the last 30 days. A new video has an
  id that the store does not know. An older video keeps the approximate date, because the ages and
  the automatic downloads look at the recent videos. A video without a date stays out until a
  later round. When its list and its dates are complete, a channel goes to the grid, so the
  order and the ages never jump. The date lines come one by one, so a timeout keeps the dates
  that came before it. If the date run gives no date at all, the listed videos still merge. The
  message row then shows the last line of yt-dlp, for example a bot check of YouTube.
- **yt-dlp is required.** youtr has no feed fallback. If yt-dlp is missing, each channel fails
  with a hint to install it, and the message row shows that hint. If yt-dlp is too old for the
  current YouTube pages, each channel fails too, and `brew upgrade yt-dlp` helps.
- **Refresh rounds** handle 8 channels at a time (`parallel_fetches`, 1 to 16), on start and
  on `r`. youtr has no refresh timer. With a known store, a round over 25 channels took 6 s.
  With an empty store, the date runs for 3 channels and 38 videos took 37 s at first (measured
  on 2026-11-08). The faster date call cut this to 23 s, and the approximate dates for old
  videos cut it to 7 s.
- **Store**: a refresh merges into `feeds-long-form.json` in the cache directory. The file keeps its
  name from the time of the feeds. Old videos stay, at most 100 per channel, newest first. The
  watched list is `watched.json` in the state directory. A save writes `watched.json` first.
  A found channel page or a dead avatar writes no file. `RefreshDone` and the quit save them.
  After a crash, the next round loads the page again. A `w` or `W` writes only
  `watched.json`. A draw error saves the store before the loop ends. A list line with the
  duration `NA` keeps the stored duration. A store without feeds writes no feeds file, so an empty or missing
  `channels.toml` does not erase the stored videos. A merge removes the marks of the videos that
  the cap of 100 cuts off. youtr never prunes the marks against the whole store, so a missing
  feeds file keeps every mark. `view.json` goes to the disk without a flush, because a broken
  file loads as the defaults.
  `youtr refresh` writes the feeds file. Then it reads `watched.json` again and removes only the
  marks of the cut videos. A TUI that runs at the same time thus keeps its marks.
  The feed of a channel that leaves `channels.toml` parks at the end of the feeds file for 90
  days after its last list. A channel that comes back in that time gets its older videos back,
  because a list holds only 15.
  `channels.toml` names each channel by its `UC...` id. A load stops on another id and drops a
  second entry of the same channel.
- **Channel order**: the channel with the newest full-length video is at the top.
- **Channel pages** give the avatar, the handle and the description. The avatar is the `og:image` at
  176 px, so the header picture of up to 4 rows stays sharp. The handle and the description come
  from `"channelMetadataRenderer"`. youtr fetches the pages of the
  channels without an avatar or without these facts, 4 pages at a time. It does this at the start
  and at each `r` that starts a new round. A page is 1.3 to 2.4 MB, so youtr does not fetch a
  stored page again. An `r` without a new round fetches no page. Only one pass runs at a time.
  The store keeps the URL, the handle and the description (`about` in `feeds-long-form.json`). The cache key of the picture holds a hash of the URL, so a new avatar
  gets a new file. A channel without an avatar shows its newest thumbnail. If the avatar URL
  answers 404 or 410, the store forgets it, so the next start or `r` fetches the page again. The
  avatar of the page is `page_avatar_url` in the store. An avatar of `channels.toml` wins over it.
  When the user removes that avatar, the avatar of the page shows again.
- **Quit on signals**: SIGTERM and SIGHUP end the loop through the quit path. youtr saves the
  store, restores the terminal, and the runtime drop stops the download process groups. A read
  error of the terminal also saves before youtr exits.
- **Stand-ins**: until a thumbnail or an avatar is ready, its box shows a grey Phosphor icon
  from the picture store of the crate. A channel gets the user icon, and a pinned entry gets the
  video icon. Without the Kitty protocol, the box shows the matching Nerd Font glyph.
- **Pictures** go out as Kitty direct placements through the Kitty layer of the picture module
  of `tuilibr`. The query of the module asks the terminal for the cell size and
  for the Kitty protocol in one write. The query runs in raw mode, before the reader of the keys
  starts.
  The thumbnail cache keeps 256 decoded pictures with their Kitty ids. At the start, it erases
  the cache files that are older than 90 days. The draw computes
  the centered cells of each picture. After `terminal.draw`, the cache sends the frame as one
  synchronized update:
  - a new picture one time (`a=t`), as RGB. A picture with transparent pixels goes as RGBA,
    for example a box copy or a dimmed copy. One update sends at most 4 MB of new pixels. The
    rest waits, and the loop draws again at once until no picture waits. With the self check
    on, a transfer asks for the errors too (`q=1`), so the terminal reports a refused transfer.
    With the self check off, a transfer stays silent (`q=2`).
  - a new or a moved placement (`a=p,c=,r=,C=1,q=1`). The terminal keeps a placement until a
    delete. With `q=1`, the terminal answers an error for a picture that it does not hold.
    The next frame then sends that picture again (the self check). A picture in several
    places, for example the newest video in `All` and in `Unwatched`, gets one placement id
    per place.
  - a removed placement (`d=i`)
  - a picture that left the cache (`d=I`). After a clear, a resize or a lost picture, also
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
  cache cuts the copy from the middle of the picture to the exact shape of the box. The scale to
  the cells then does not squish it. All of them share the file of `<id>`. While one copy loads, the
  other copies of the same file wait, so a cold cache downloads each file once. A failed
  picture loads again after one minute, so a start without a network recovers.
  When the terminal does not answer the Kitty probe, youtr shows no pictures. The channel
  entries and the header then have no picture box, and the header has one row. During the
  first refresh round, the status row says that the terminal has no Kitty graphics protocol.

  Only the channel pane and the header use box keys, so a box copy is always a channel picture.
  The shapes of the picture module make it (`shape::copies::boxed` with `Kind::Chat`). The cut
  takes the shape of the box less one pixel on each side, and the copy gets that size. A small
  source thus grows too. Then it gets rounded corners: an
  alpha mask with a radius of 10 % of the shorter side and a soft edge of one pixel. It sits in
  the middle of a transparent box of the full size, so two pictures in the channel pane have 2
  pixels between them. A box of 4 pixels or less gets no inset. The terminal shows the copy
  without a scale, because a scale in the terminal can make the soft edge jagged. A box copy
  goes out as RGBA. The grid thumbnails keep hard corners and no inset.

  A key `<key>:dim` is the dimmed copy for a pane without the focus, for example
  `<id>:dim:box-32x32`, `<id>:dim` or `<id>:watched:dim`. A box copy takes the corner mask
  first, so its corners stay transparent. The grid copies keep their hard corners. Then the
  dimmed copy gets 50 % of the alpha of each pixel. It blends into the background of the
  terminal in a dark and in a light theme. The DIM text of Ghostty has the same 0.5
  (`faint-opacity`). A dimmed key loads no file. It loads its bright key, and the cache makes the
  dimmed copy from the decoded bitmap. So a focus change decodes no file. Until the wanted copy
  is ready, the other copy fills the box. Each copy keeps the number of the last frame that
  placed it. At each flush, a picture that the frame did not place keeps only the form that
  showed last. The terminal deletes the other form (`ThumbCache::trim_hidden_copies`). So
  only the pictures on screen keep both forms. A picture under an overlay keeps both forms.
- **Downloads** run through `yt-dlp`, `parallel_downloads` at a time (default 4, at most 8),
  into `~/Downloads/youtube`. The output template is `%(title).200B [%(id)s].%(ext)s`, so youtr
  finds a file by its id. APFS takes 255 bytes per name, so the title stops after 200 bytes at
  a UTF-8 boundary. A download without a format in `yt_dlp_args` gets the format of the stream,
  `bv*[height<=1080]+ba/b`, so yt-dlp loads no 4K or 8K file. A file counts only with a media
  container extension, video or audio. Each run gets
  `--break-match-filters "!is_live & live_status!=is_upcoming"`, so a live stream or a premiere
  writes no file. yt-dlp joins several `--match-filter` with OR, so the guard is a break filter.
  A match filter of the user then cannot open it. youtr adds `--part` after the user arguments,
  so a `--no-part` in the yt-dlp config cannot make a cut file look complete. yt-dlp prints the
  file path after the prefix `youtr-file`, so a `--print` of the user cannot pass for the path.
- **Not out yet**: the player reports a premiere, a live stream or a video for the members
  first as `NotOutYet`. It reads the live status that yt-dlp prints before the filter, and the
  error texts of an announced or members-only video. The TUI hides such a video from the grid,
  the counts and the queue until the next start. A video that turns public shows up again.
  A hidden video does not count for the channel order, the age or the picture of an entry.
- **Automatic downloads**: on start and after each refresh round, youtr queues every unwatched
  full-length video of the last `auto_download_days` days, newest first. The default is 7, and 0
  turns the automatic downloads off. Enter on a video without a file moves it to the front of the
  queue. Only the video of Enter starts mpv after its download. A second Enter takes over the
  play. If the earlier video still waits, it stays in the queue as a `d`. `d` queues a video
  without a play afterwards, behind the video of Enter and the earlier videos of `d`, but before the automatic
  ones. When a refresh round fills the queue again, the videos of `d` keep their place. When
  its run ends, when `w` or `W` marks it, or when it is not out yet, a video of `d` leaves this
  list. So a `w` that erases its file does not start a new download in the next round. A `w` or
  `W` also stops the running download of the video. It erases the partial files that a quit or
  a failed run left behind.
- **Downloads window**: `z` `d` opens a window with the size of the help. It lists the running
  downloads with a progress bar, then the queue. `j` and `k` select an entry, `x` cancels it,
  and `Esc`, `q` or `z` `d` close it. The selection follows its video, because the entries move up
  at the end of a download. A cancel stops yt-dlp and its children, for example the ffmpeg of
  a merge. yt-dlp runs in its own process group, and youtr kills the whole group. Then youtr
  erases the partial files of the video: `.part`, `.ytdl`, `.temp.` and the single `.f<format>.`
  streams. A thumbnail and the finished file stay. The erase matches the last `[<id>]` of a file
  name only, because a title can hold another id. A
  cancelled video stays out of the automatic queue until the next start, an Enter or a `d`.
  It does not download again before its erase ends, so the erase cannot hit a new run. An end
  message of the cancelled run that comes after the cancel changes nothing. The message row
  shows the title and the percent of one download, or the count of several. A progress message
  goes out only at a change of the whole percent. yt-dlp loads the
  video and then the audio, each from 0 to 100 %. The percent never goes back, so it stays at
  100 % during the audio and the merge.
- **Playback** runs through `mpv` in its own window. Playback marks nothing. `p` streams the
  video without a download: yt-dlp writes `bv*[height<=1080]+ba/b` to its stdout, and mpv
  reads it from its stdin. A format in `yt_dlp_args` wins. When mpv ends, youtr kills the
  process group of yt-dlp, so the ffmpeg of a merge ends too. When mpv fails, the log gets the
  last stderr lines of yt-dlp.
- **Watched**: `w` toggles the mark of one video, and `W` marks every unwatched video of the
  selected entry after a `y`. A new mark erases the downloaded file. A middle click on an
  unwatched video with a file asks first, as `W` does. A watched video shows a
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
  the selected channel out of the text of `channels.toml`. A header can have a comment and
  blanks, as in `[[ channel ]] # music`. The table ends at the next line that starts with `[`.
  The comment lines directly above the table go with it. A comment block at the top of the file
  stays, because it is the heading of the file. The walk up stops at a comment that holds a
  table header or a key, because that is a commented-out channel. The blank and comment lines at
  its end stay, so a heading or a commented-out channel stays. A parse of the result
  must give the old channels without that one, else the file stays. The feed parks, the queued
  downloads of the channel go, and its files and watched marks stay. The grid cursor goes to the
  top of the new entry.
  `youtr import` appends the new channels as `[[channel]]` tables to the text of
  `channels.toml`, so the comments and the other tables of the user stay. A parse of the result
  must give the old channels and the new ones, else the file stays. `youtr refresh` counts the
  failed lists apart from the failed date runs. The user edits `channels.toml` by hand for
  the rest.
- **Files** follow XDG also on macOS: `~/.config/youtr/`, `~/.cache/youtr/` and
  `~/.local/state/youtr/`. `YOUTR_HOME` moves all three for tests and for a second profile.
  A relative `XDG_*_HOME` counts as unset. The writes go through `tuilibr::files::write_atomic`,
  and the start deletes the temp files that are older than one hour.
- **Logs** go to `~/.local/state/youtr/youtr.log`, because the TUI owns the terminal.
  `YOUTR_LOG` sets the filter. At 10 MiB, `tuilibr::log_file::CappedLog` moves the log to
  `youtr.log.1`.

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
  pieces (`frame::join_rule`, `├────┤`). The T pieces have the color of the box. `draw::draw` draws them after
  the dim. The boxes touch, with no divider column. The channel box keeps the width of
  `frame::list_width`. Below 60 columns, the boxes stack. The status bar and the message row have
  no border. The header, the grid, the channel entries, the pictures, the mouse areas and the
  scroll use the areas inside the boxes (`draw::draw_panes`).
- The pane without the focus is dim: youtr sets the DIM modifier on its cells. The DIM modifier
  cannot reach a Kitty picture. The pane without the focus thus places dimmed copies with half
  alpha: the channel entries, or the header picture (`frame::draw_dimmed_header`) and the grid
  thumbnails. In the focused pane, the selected channel entry and the selected
  title of the downloads window get the accent ground, as the active herdr tab. The accent of the
  frame (`frame::accent()`) colors everything active: the selected row, the focused pane box
  and the cursor frame of the grid. It is the bright white of the palette, `Color::White`
  (slot 15), with `Color::Black` (slot 0) as the text on it. youtr uses the palette slots, not an
  RGB value, so every terminal theme keeps its own colors. A highlight of the active state goes
  through `frame::selection()`, `unfocused_selection()`, `pill()`, `selected_pill()` or
  `accent()`, never through an own color literal. The help headings stay yellow: they are no
  highlight. In the other pane, the entry keeps a dark grey ground, so the entry of the grid stays
  visible. The accent frame of the selected video shows only in the focused grid.
- `All` and `Unwatched` stay at the top of the channel pane, with a line under them. Only the
  channels under that line scroll. If the pane has fewer than 7 rows, the pinned entries
  scroll with the channels and the line goes away. `All` shows the newest 200 full-length
  videos of every channel. `Unwatched` shows the unwatched ones. A video that `w` marks leaves
  that grid at once.
- A channel entry is two rows high. A picture of 2 rows sits at the left, and the text starts one
  column after it. The pane has no padding. The picture takes the columns that come closest to a
  square for the font. A cell of 1:2 to 1:2.2 gives 4 columns, and a taller cell gives more.
- The first row shows the name and the count of unwatched videos as a pill at the right edge.
  The pill is bold black on the normal green of the palette (slot 2), on every row
  (`frame::pill`). A count is a mark, not the active state, so it takes no accent. While the
  count is above zero, the name is bold. The name of the selected entry is always bold. youtr cuts a long name with `…`, but never the pill. The second row shows the age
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
  youtr cuts a long title, a header row and a download title inside a word with `…`, so the line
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
  compares the wall clock. A Mac wake, a wall clock that goes back or a draw across a minute thus
  also gives a new draw. The wake timer of the loop pauses while the Mac sleeps. After a wake, an
  idle screen can show the old minute for up to one minute. A key, a message or the focus change
  of the wake draws at once. The maintainer decided on 2026-11-20 to keep it so: no short timer.
- The second row is the message row, the shared omnibox of the crate (`frame::draw_omnibox`), one
  cell in. It shows the question, the filter input or the status text. The question shows only its text,
  because the hint of the bar names the keys (`y marks all`, `other key cancels`). The filter
  shows `/` and a text field with a cursor. The status text is the download progress with the last
  error in the alert red, or with the status text in the note gray. The automatic queue downloads
  most of the time, so a notice such as `cancelled` shows beside the progress.
- `?` opens a help box with every key, in two columns. When two columns do not fit the width
  and one column fits the height, the help shows one column. The whole help fits the box on an
  80x26 terminal. The box has 76x24 cells, because it keeps a margin of 4 columns and 2 rows and
  one cell of padding on every side. The bottom border of the help says `any key closes`. The
  downloads window has the box of the help and no hint of its own, because the bar shows it.
  Both have rounded corners, and the title sits after one line cell like a pane title. The
  pictures go under both boxes, as the decision **Pictures** says.
- The shared frame of the crate `tuilibr` draws the split, the lines, the dim, the channel entry,
  the header box, the status bar and the help box. youtr fills its view structs and places the
  pictures through an adapter (`EntryPicture` in `src/tui/draw/pictures.rs`).

## Mouse

The wheel moves the selection in the pane under the pointer, without a focus change. A click
selects a channel or a video and moves the focus. A double-click on a channel shows its videos.
A double-click on a video plays it. A right click streams the video, and a middle click toggles
its watched mark. When the mark erases a file, the middle click asks first. A click
closes the help and the downloads window, cancels a `W` question and ends the filter input, but
keeps the filter. The double-click compares the channel or the
video, not the list position, so a refresh between the two clicks cannot hit another video. The
loop draws only after an event that can change the screen. A burst of messages, such as many
finished thumbnails, costs one draw. A pointer move, a key release and the loss of the focus
cause no draw. When youtr gets the focus back, it draws and sends every picture again. The
terminal or herdr can drop stored pictures while another app has the focus.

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
go into the filter, Enter keeps it and Esc clears it. A clear keeps the selected channel and
video. The filter is a text field of the crate with the readline edits: Left, Right, Home, End,
Alt-B, Alt-F, Backspace, Delete, Ctrl-W, Ctrl-U and Ctrl-K. An Alt letter without an edit types
the letter. `Ctrl-c` quits in every mode: in the filter input, a question, the help and the
downloads window too.

## Open work

The maintainer tests youtr until the end of 2026.

- If the terminal drops a placement without an answer, the placement stays gone until the
  picture moves. The picture module of the crate owns that case.
- A herdr worker builds in `~/.herdr/worktrees/youtr/<branch>`, where `../tuilibr` does not
  resolve. Before the first worker, the orchestrator makes one symlink
  `~/.herdr/worktrees/youtr/tuilibr` to `~/Projects/dev/tuilibr`.
