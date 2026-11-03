# youtr

youtr is a terminal browser for the YouTube channels that you follow. It reads the public RSS
feed of each channel, shows the full-length videos as a thumbnail grid, downloads a selected
video with [yt-dlp](https://github.com/yt-dlp/yt-dlp) and plays the file in
[mpv](https://mpv.io/). No API key, no login, no shorts, no recommendations.

youtr draws pictures through the Kitty graphics protocol. It is tested in
[Ghostty](https://ghostty.org/).

**Status:** in development. The TUI is not usable yet. `docs/PLAN.md` holds the plan.

## Install

There is no release yet. Build youtr from source (see below). The maintainer tests youtr until
the end of 2026. The first release, with a Homebrew tap, comes in Q1 2027 at the earliest.

youtr is for macOS on Apple Silicon. It starts `yt-dlp` and `mpv` from PATH:

```bash
brew install yt-dlp mpv
```

### From source

```bash
git clone https://codeberg.org/webgefrickel/youtr.git
cd youtr
just install          # ~/.local/bin/youtr
```

## Usage

1. Export your subscriptions with [Google Takeout](https://takeout.google.com/): select
   YouTube, then only `subscriptions`. The archive holds `subscriptions.csv`.
2. Import the file: `youtr import ~/Downloads/subscriptions.csv`.
3. Start youtr: `youtr`.

`youtr paths` shows where youtr keeps its files. `youtr refresh` fetches the feeds without
the TUI.

## Controls

| Key | Action |
|-----|--------|
| `j` / `k` | move down / up |
| `h` / `l` | left pane / right pane, or move in the row |
| `g` `g` / `G` | first / last |
| `Enter` | play the video. If the file is not downloaded yet, download it first. |
| `p` | stream the video in mpv, without a download |
| `r` | refresh all feeds and the channel avatars |
| `w` | mark the video as watched, or unmark it. A new mark erases the downloaded file. |
| `W` | mark every unwatched video of the selected entry as watched. youtr asks first. |
| `o` | open the video or the channel in the browser |
| `y` | copy the URL of the video or the channel |
| `/` | filter the channel list by name. `Esc` clears the filter. |
| `+` / `-` | larger / smaller thumbnails, one grid column fewer / more. youtr keeps the size. |
| `0` | the thumbnail size of `grid_columns` |
| `?` | show every key. Any key closes the help. |
| `q` | quit |

| Mouse | Action |
|-------|--------|
| wheel | scroll the channels or the grid under the pointer |
| click | select a channel or a video |
| double-click | show the videos of a channel, play a video |
| right click | stream the video |
| middle click | mark the video as watched, or unmark it |

## Configuration

`~/.config/youtr/config.toml`, all keys optional:

```toml
download_dir = "~/Downloads/youtube"
yt_dlp = "yt-dlp"
yt_dlp_args = []
mpv = "mpv"
mpv_args = []
parallel_fetches = 8
grid_columns = 2
auto_download_days = 7
```

`~/.config/youtr/channels.toml` holds the channels. `youtr import` writes it:

```toml
[[channel]]
id = "UCHnyfMqiRRG1u-2MsSQLbXA"
name = "Veritasium"
```

## Development

```bash
just            # fmt --check, clippy, tests, rustdoc, cargo deny
just run        # build and start
```

`AGENTS.md` holds the rules for people and agents.

## License

MIT, see `LICENSE`.
