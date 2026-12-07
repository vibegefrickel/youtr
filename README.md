# youtr

youtr is a terminal browser for the YouTube channels that you follow. It lists the full-length
videos of each channel with [yt-dlp](https://github.com/yt-dlp/yt-dlp) and shows them as a
thumbnail grid. It downloads a video with yt-dlp and plays the file in [mpv](https://mpv.io/).
youtr needs no API key and no login. It shows no shorts and no recommendations.

youtr draws pictures through the Kitty graphics protocol. The maintainer tests it in
[Ghostty](https://ghostty.org/).

**Status:** youtr is in development and has no release. No release comes before Q1 2027. To
get youtr, clone the repository and build it. `docs/PLAN.md` holds the plan.

## Install

You need macOS on Apple Silicon, Rust (through rustup), just, yt-dlp and mpv. youtr starts
`yt-dlp` and `mpv` from your `PATH`:

```sh
brew install rustup just yt-dlp mpv
git clone https://github.com/vibegefrickel/youtr.git
cd youtr
just install
```

youtr builds against the library crate `tuilibr`, which must sit next to it as `../tuilibr`.
The crate is not public, so the build works only with access to it.

`just install` builds a release binary and copies it to `~/.local/bin/youtr`. Set `PREFIX` to
install into another prefix. `just uninstall` removes the binary.

## Usage

1. Export your subscriptions with [Google Takeout](https://takeout.google.com/). Select YouTube,
   then only `subscriptions`. The archive holds `subscriptions.csv`.
2. Import the file: `youtr import ~/Downloads/subscriptions.csv`.
3. Start youtr: `youtr`.

`youtr refresh` lists the videos of all channels without the TUI. `youtr paths` shows where
youtr keeps its files.

YouTube changes often, and an old yt-dlp then lists nothing. If a refresh fails for every
channel, update yt-dlp with `brew upgrade yt-dlp`.

If the terminal is narrower than 60 columns, the channel list sits above the grid. If the
terminal has 60 columns or more, the channel list sits left of the grid.

## Controls

| Key | Action |
|-----|--------|
| `j` / `k` | Move down / up |
| `h` / `l` | Left pane / right pane, or move in the row |
| `g` `g` / `G` | First / last |
| `Enter` | Play the video. If the video has no downloaded file, youtr downloads it first. |
| `p` | Stream the video in mpv, without a download |
| `r` | Refresh all channels and channel avatars |
| `w` | Mark the video as watched, or unmark it. A new mark deletes the downloaded file. |
| `d` | Download the video without playback |
| `z` `d` | Show the downloads. `j` / `k` select a download, and `x` cancels it. |
| `W` | Mark all unwatched videos of the selected entry as watched. youtr asks first. |
| `o` `b` | Open the video or the channel in the browser |
| `y` | Copy the URL of the video or the channel |
| `/` | Filter the channel list by name. `Esc` clears the filter. The readline keys edit it. |
| `+` / `-` | Larger / smaller thumbnails. youtr keeps the size. |
| `0` | Reset the thumbnail size to `grid_columns` |
| `B` | Toggle the maximal (default) and the minimal layout for this run |
| `Ctrl-B` | Hide the channel list and use the minimal layout. The next `Ctrl-B` shows the list in the layout from before. |
| `?` | Show all keys |
| `:` | Open the command line. Tab completes a name, Enter runs it, and Esc closes the line. |
| `:delete` | Delete the selected channel from `channels.toml`. youtr asks first, and `:delete!` does not ask. The comments in the file stay. |
| `:help` | Show the commands |
| `q` | Quit. `Esc` in the channel list quits too. |

| Mouse | Action |
|-------|--------|
| Wheel | Move the selection in the channels or the grid under the pointer |
| Click | Select a channel or a video |
| Double-click | Show the videos of a channel, or play a video |
| Right click | Stream the video |
| Middle click | Mark the video as watched, or unmark it. youtr asks first if the mark deletes a downloaded file. |

## Configuration

youtr reads its configuration from `~/.config/youtr/config.toml`. All keys are optional:

```toml
download_dir = "~/Downloads/youtube"
yt_dlp = "yt-dlp"
yt_dlp_args = []        # downloads and streams only, cookies go into the yt-dlp config
mpv = "mpv"
mpv_args = []
parallel_fetches = 8    # 1 to 16
parallel_downloads = 4  # 1 to 8
grid_columns = 2
layout = "maximal"      # maximal (rounded boxes, the default) or minimal (one line)
auto_download_days = 7
```

`~/.config/youtr/channels.toml` holds the channels. `youtr import` writes it, and you can edit it
by hand:

```toml
[[channel]]
id = "UCHnyfMqiRRG1u-2MsSQLbXA"
name = "Veritasium"
```

## Development

```sh
brew install cargo-nextest cargo-deny cargo-llvm-cov
just          # format check, clippy, tests, rustdoc, cargo deny and the audit
just run      # build and start the TUI
just --list   # all recipes
```

`AGENTS.md` has the code layout, the rules and the workflow for contributors.

## AI assistance

The maintainer writes youtr with the help of Claude by Anthropic, mainly with the models Claude
Opus and Claude Fable. The maintainer reviews and tests each change.

## License

youtr has the MIT license. See `LICENSE`.
