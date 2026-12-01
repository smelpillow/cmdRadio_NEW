# cmdRadio

Terminal-based online radio player in Rust with M3U playlist support.

## Project Evolution

**cmdRadio** started as a PowerShell script (see [original repo](https://github.com/smelpillow/cmdRadio)) and later evolved into a Python implementation (see [Python repo](https://github.com/smelpillow/cmdRadioPy)), both relying on **mpv** as the audio backend. This **Rust version** marks a significant architectural shift: it replaces the external mpv dependency with a **custom-built audio player engine** using `rodio`, eliminating all system-level media player dependencies while improving performance and portability. No external tools required—just pure Rust.

## Features

- Main menu and terminal UI navigation.
- Playlist browser for `.m3u`, `.m3u8`, and `.pls` files.
- Safe recursive playlist scanning with protection against directory cycles.
- Full random mode from main menu (random M3U + random station).
- Online station discovery via Radio Browser (main menu > Online search). Filters: `tag:jazz country:Spain lang:spanish`; press `a` on a result to save it to `radio-browser.m3u`.
- Station search by name and URL.
- Favorites support with optional favorites-only filter; the Favorites screen loads directly from persisted favorites.
- Player screen with playback state (`Connecting` / `Playing` / `Paused` / `Stopped`).
- Background connection and decoder preparation with live progress in Player.
- Cooperative cancellation when leaving Player, changing station, or exiting the application.
- Remote PLS/Shoutcast playlist resolution with bounded playlist size and nesting depth.
- Single stream opening for initial playback, avoiding a duplicate HTTP connection.
- Better diagnostics for non-audio HTML responses, empty streams, and unsupported content types.
- Player screen with visible random mode indicator (`ON` / `OFF`).
- Volume controls from keyboard with live percentage display.
- ICY metadata display (`artist` and `title`) when provided by the stream.
- Two real-time audio visualizers in the player: classic Peak/Energy bars and a logarithmic FFT frequency spectrum.
- Player controls for Play/Pause/Next actions.
- Shuffle mode for station selection.
- Runtime files always stored in user directories (safe permissions model).
- No external system dependencies required.

## Recent reliability improvements

- Connection and decoder work move off the TUI thread so slow or unsupported stations no longer freeze the interface.
- Failover tracking records every failed candidate in a retry chain and clears stale failures after a successful recovery.
- The app detects PLS/Shoutcast playlist responses and resolves them recursively up to a safe depth limit.
- ICY metadata parsing strips interleaved metadata from audio before decoding, preserving the first audio bytes correctly.
- Output device changes trigger a safe reconnect flow without blocking keyboard input.

## Runtime File Policy

cmdRadio never writes mutable data in the repository folder or next to the executable.

### Windows

- Config: `%APPDATA%\\cmdradio\\config.toml`
- Data: `%LOCALAPPDATA%\\cmdradio\\`
- Playlists: `%LOCALAPPDATA%\\cmdradio\\playlists\\`
- Cache: `%LOCALAPPDATA%\\cmdradio\\cache\\`

Persistent data files are stored under the Data directory, including `favorites.json`, `history.json`, and `unplayable_stations.json`. Playlist cache data is stored under the Cache directory.

### Linux

- Config: `~/.config/cmdradio/config.toml`
- Data: `~/.local/share/cmdradio/`
- Playlists: `~/.local/share/cmdradio/playlists/`
- Cache: `~/.cache/cmdradio/`

Persistent data files are stored under the Data directory, including `favorites.json`, `history.json`, and `unplayable_stations.json`. Playlist cache data is stored under the Cache directory.

### Overriding default directories

If the default per-user folder is blocked by antivirus/EDR policy or leftover permissions from another account (`Access denied` / `os error 5`), set one or more of these environment variables to a writable location before launching:

- `CMDRADIO_CONFIG_DIR`: overrides the config directory (`config.toml` location).
- `CMDRADIO_DATA_DIR`: overrides the data directory (favorites, history, playlists subfolder).
- `CMDRADIO_CACHE_DIR`: overrides the cache directory.

## Quick Start

```bash
cargo run
```

Then open Configuration and press `b` once to copy the sample playlist into your user playlist folder.

## Keyboard Controls

All alphabetic shortcuts are case-insensitive (`n`/`N`, `q`/`Q`, etc.).

- `j` / `k` or arrow keys: navigate
- `Enter`: select
- `/`: search in station list (name/url)
- `s`: toggle playlist sort (alphabetical / by station count) in Playlist Browser
- `f`: toggle favorites-only filter in stations/player
- `*`: toggle favorite station
- `Space`: play/pause
- `c`: copy the current artist and title to the system clipboard
- `n` or right arrow: next station (in Full Random mode: next random M3U + station)
- `r`: toggle shuffle
- `+` / `=`: volume up (+5%, max 100%)
- `-` / `_`: volume down (-5%, min 0%)
- `v`: switch between Bars and Spectrum visualizer (the choice is saved)
- `PageUp` / `PageDown`: move one page in playlist, station, and search browsers
- `Home` / `End`: jump to the first or last item in playlist, station, and search browsers
- `q` / `Esc`: back/exit

## Development

```bash
cargo fmt
cargo clippy --all-targets --all-features -- -D warnings
cargo test
```

## Releases

Releases are created from a version tag on `Main`. A normal push only runs CI; it does not publish downloadable release files.

The release sequence is:

1. Make the changes on a feature branch and update the version in `Cargo.toml`, `src/app.rs`, and `CHANGELOG.md`.
2. Run the local release checks:

	```bash
	cargo fmt --all -- --check
	cargo check
	cargo test --all-targets --all-features
	cargo clippy --all-targets --all-features -- -D warnings
	cargo build --release
	```

3. Commit the changes and merge the branch into `Main`.
4. Create a new, unused tag matching the package version and push it:

	```bash
	git tag vX.Y.Z
	git push origin Main --tags
	```

5. GitHub Actions runs the release workflow and attaches these files to the GitHub Release:
	- `cmdradio-vX.Y.Z-x86_64-pc-windows-msvc.zip`
	- `cmdradio-vX.Y.Z-x86_64-unknown-linux-gnu.tar.gz`

See [docs/RELEASING.md](docs/RELEASING.md) for the complete checklist and smoke-test guidance.
