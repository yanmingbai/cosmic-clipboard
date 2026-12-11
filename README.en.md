# cosmic-clipboard

[简体中文](README.md) | [English](README.en.md)

Clipboard history manager for **Pop!_OS**, built with [libcosmic](https://github.com/pop-os/libcosmic), the UI framework of Pop!_OS's own desktop environment, **COSMIC**. It ships its own SQLite storage and watches the clipboard natively through Wayland's `zwlr-data-control` protocol, so it does not depend on any external clipboard history tool. Bind a shortcut (for example `Super+V`) on the COSMIC desktop and you can bring the window up any time, search your history and paste with a click or with Enter.

Developed and tested on Pop!_OS 26.04 (COSMIC desktop).

## Screenshots

Demo (search → switch tabs → expand the action panel):

![Demo](docs/screenshots/demo.gif)

| List | Search | Action panel |
| --- | --- | --- |
| ![List](docs/screenshots/list.png) | ![Search](docs/screenshots/search.png) | ![Action panel](docs/screenshots/action-panel.png) |

| Images | Files | Favorites |
| --- | --- | --- |
| ![Images](docs/screenshots/images.png) | ![Files](docs/screenshots/files.png) | ![Favorites](docs/screenshots/favorites.png) |

| Multi-select | Settings | Clear history | Recycle bin |
| --- | --- | --- | --- |
| ![Multi-select](docs/screenshots/multi-select.png) | ![Settings](docs/screenshots/settings.png) | ![Clear history](docs/screenshots/clear-history.png) | ![Recycle bin](docs/screenshots/recycle-bin.png) |

The screenshots use the English interface with demo data; they contain no real clipboard history.

## Features

- History list with live search filtering (shows up to 400 entries)
- Category tabs: Text / Images / Files / Favorites (Text by default), below the search bar; the search keyword filters within the current tab; `Ctrl+1` … `Ctrl+4` switch tabs and return focus to the search box
- Long text is truncated with an ellipsis so it never covers the chevron or the scrollbar; the scrollbar takes up its own space instead of floating over the content
- Image entries show a thumbnail on the left
- File entries: when you copy files, both the file name and the path are recorded; the list shows the file name and the full path on hover; clicking puts the files back on the clipboard as `text/uri-list`, so pasting in a file manager copies the files into the current folder; entries whose original file was deleted or moved are marked with ⚠
- Favorites: expand an entry's action panel and use the Favorite button to star or unstar it; starred entries show a star icon in the list and pinned entries a pin icon; the Favorites tab only shows starred entries
- Entry action panel: expanding an entry shows six buttons — search (search the entry's text with the default browser), favorite, edit (saving rewrites the entry), pin (pinning only changes the order; pinned entries are still cleaned up), delete, and multi-select
- Multi-select: tick several entries to delete them in bulk, merge them into a single entry, or favorite them in bulk
- Clean up history: wipe everything / keep the last 30 days / keep the last 7 days; favorites and file entries are never removed
- Recycle bin: enabled by default; deleted entries go to the recycle bin (kept for 30 days by default) and can be restored, permanently deleted or emptied; the settings page can turn the recycle bin off (deletes then become permanent) or change the retention (7 / 30 / 90 days)
- Settings page: open it with the gear icon in the top-left corner (same row as the minimize / maximize buttons); privacy mode, history size limit (Unlimited / 100 / 200 / 500 / 1000), auto-cleanup age (Never / 7 / 30 / 90 days), recycle bin toggle and retention; all numeric options are dropdowns — focus one and press Enter to open it, Up / Down to move, Enter to confirm, `Esc` / `Tab` to close it; changes take effect immediately and are written to `~/.config/cosmic-clipboard/settings.conf`; the "Back to list" button sits in the bottom-right corner
- Interface language: switch it on the settings page under "Interface → Language"; Simplified Chinese, English, 日本語, 한국어, Deutsch, Français and Español are bundled; the change applies immediately and is written to the config (`lang = en-US` and so on)
- Keyboard navigation: `↑` / `↓` move between entries (scrolling automatically when the selection leaves the visible area), Enter pastes the selected entry, clicking pastes too; `Tab` / `Shift+Tab` only move between focus levels (header buttons → search box → entries → chevron → action panel → cleanup), while `←` / `→` cycle inside a level (they switch tabs at the entry level and move between the six panel buttons); in multi-select mode, Space ticks the current entry
- Paste with Enter or a click: text and images are written to the clipboard with `wl-copy`; file entries use the built-in `--serve` to offer every MIME type (`text/uri-list`, `x-special/gnome-copied-files`, …) over the data-control protocol, then ydotool injects `Ctrl+V`; entries that were originally "cut" are always re-offered as "copy"
- Native watching: the full MIME list is enumerated and binary content such as images is stored in its original format; clipboard content flagged as containing a password is never stored
- Privacy mode: turn it on from the settings page or with `clipctl private on` to stop recording new content
- Single instance: bringing it up again focuses the existing window (DBus activation)
- `Esc` closes the window, and it exits automatically when it loses focus
- One-shot import of cliphist history (`--import-cliphist`)

## How it works

```
cosmic-clipboard --daemon (systemd user service, always running)
        │  watches the clipboard over zwlr_data_control (full MIME list)
        ▼
SQLite database ~/.local/share/cosmic-clipboard/history.db
        │
        ▼
cosmic-clipboard window (Super+V) reads and shows it
        │ Enter / click
        ▼
Read the content from the database → wl-copy or --serve (multi-MIME) → ydotool injects Ctrl+V
```

The same executable is both the GUI and the daemon; subcommands tell them apart:

| Subcommand | Purpose |
| --- | --- |
| (no arguments) | Open the GUI window |
| `--daemon` | Watch the clipboard and store entries (run by the systemd service) |
| `--count` | Print the number of history entries |
| `--clear` | Wipe the history (favorites and file entries are kept) |
| `--retain DAYS` | Keep only the last N days (favorites and file entries are kept) |
| `--serve ID` | Offer every MIME type of one entry on the clipboard again (exits after 60 seconds); used when the GUI pastes a file entry |
| `--import-cliphist [ID...]` | Import history from cliphist (for migration; cliphist can be removed afterwards); you can list entry IDs to skip |

## Layout

| Path | Description |
| --- | --- |
| `src/app.rs` | GUI (libcosmic / iced): search, tabs, list, thumbnails, favorites, file path hints, missing-file marks, paste, cleanup and settings pages |
| `src/config.rs` | Settings read/write (`~/.config/cosmic-clipboard/settings.conf`, including the interface language) and the privacy-mode flag |
| `src/i18n.rs` | Interface strings: 7 bundled languages |
| `src/db.rs` | SQLite storage layer: dedupe on insert, listing, favorites, file-entry detection and path resolution, content retrieval, wipe, retention policy, size limit, cliphist import |
| `src/watcher.rs` | data-control daemon: watching, MIME normalization, sensitive-content filtering, storing and automatic cleanup per settings |
| `src/serve.rs` | data-control data source: offers every MIME type of one entry on the clipboard |
| `src/main.rs` | Entry point and subcommand dispatch |
| `scripts/cosmic-clipboard-watch.service` | systemd user service that runs `--daemon` |
| `scripts/clipctl` | Management command: `status / enable / disable / start / stop / restart / clear / retain DAYS / private on/off / shortcut / uninstall` |
| `scripts/install.sh` | One-shot install script: build, install, enable the service, bind `Super+V` |
| `scripts/build-deb.sh` | Packaging script: produces `dist/cosmic-clipboard_<version>_<arch>.deb` |
| `packaging/debian/` | deb metadata: `control`, `postinst`, `prerm`, `copyright` |
| `desktop/` | Desktop entry (shows up in the app list and the Dock, can be pinned to the Dock) |
| `data/icons/` | Bundled app icon (SVG); installed to `~/.local/share/icons/hicolor/scalable/apps/` from source and to `/usr/share/icons/hicolor/scalable/apps/` by the deb |
| `LICENSE` / `CHANGELOG.md` | MIT license and changelog |
| `.github/workflows/ci.yml` | GitHub Actions: build and run unit tests on push / PR |
| `.github/workflows/release.yml` | GitHub Actions: build the deb and publish a Release on `v*` tags |
| `docs/screenshots/` | UI screenshots and the demo GIF (English interface, demo data) |

## Requirements

- Runtime: `wl-clipboard` (write to the clipboard), `ydotool` (key injection for auto-paste; needs uinput access, usually provided by `ydotool.service`)
- Migration: `cliphist` is optional and only needed for `--import-cliphist`
- Build: the Rust toolchain (edition 2024); building on a COSMIC desktop satisfies libcosmic's system libraries automatically
- Packaging: `dpkg-deb` (ships with `dpkg`); neither fakeroot nor cargo-deb is needed

## Build

```sh
cargo build --release
```

Output: `target/release/cosmic-clipboard`

## Tests

```sh
cargo test
```

`src/db.rs` contains unit tests that use a temporary database to cover dedupe on insert, ignoring empty content, the exemptions for favorites and file entries in wipe / retention / size limit, no trimming when the size limit is "Unlimited", list categorization, MIME retrieval, favorite toggling, preview truncation and file URI parsing. They never touch your real history.

## Packaging

```sh
sh scripts/build-deb.sh             # cargo build --release, then package
sh scripts/build-deb.sh --no-build  # reuse the existing binary
```

Output: `dist/cosmic-clipboard_<version>_<arch>.deb`. The version comes from `Cargo.toml`, the architecture from `dpkg --print-architecture`, and every file in the package is owned by root (`dpkg-deb --root-owner-group`). Inspect it with `dpkg-deb -I` and `dpkg-deb -c`.

## Install

### deb package (recommended)

Download the `.deb` from [Releases](https://github.com/yanmingbai/cosmic-clipboard/releases) and install it:

```sh
sudo apt install ./cosmic-clipboard_0.2.1_amd64.deb
```

You can also double-click the downloaded file and let COSMIC Store install it.

It works out of the box:

- The executable is `/usr/bin/cosmic-clipboard` and the management command is `/usr/bin/clipctl`
- The desktop entry and the icon go to `/usr/share`, so the app shows up in the COSMIC app list right away
- The watcher service is installed to `/usr/lib/systemd/user` with a `default.target.wants` link, so it starts automatically at the next login; run `clipctl enable` to start it right away
- `wl-clipboard` and `ydotool` are Recommends, so apt installs them together with the package
- Optional: `clipctl shortcut` binds `Super+V` (this modifies your COSMIC custom shortcuts)

Do not keep a source install alongside the package: a file of the same name in `~/.local/bin` shadows `/usr/bin`, and a unit of the same name in `~/.config/systemd/user` shadows the packaged one. Run `clipctl uninstall` first; it deletes your history, so back up `~/.local/share/cosmic-clipboard` if you want to keep it.

### From source

```sh
sh scripts/install.sh
```

The script builds the release binary, then installs the executable, `clipctl`, the systemd service, the desktop entry and the icon into `~/.local/`, enables `ydotool.service` and `cosmic-clipboard-watch.service`, and writes `Super+V` into the COSMIC custom shortcuts (it skips this when the shortcut is already bound or an entry with the same name exists, leaving the file untouched).

Options:

| Option | Effect |
| --- | --- |
| `--no-build` | Skip the build and use the existing `target/release/cosmic-clipboard` |
| `--no-shortcut` | Do not touch the shortcut configuration |
| `--system` | Additionally install the desktop entry and the icon into `/usr/share` with `sudo` |
| `-h` / `--help` | Show help |

Override the install prefix with an environment variable: `PREFIX=/usr/local sh scripts/install.sh`.

Migrating old history from cliphist:

```sh
cosmic-clipboard --import-cliphist
```

## Usage

- Press `Super+V` to open the window, type to filter, `↑` / `↓` to select, Enter or a click to paste, `Esc` to close; clicking another window closes it too
- Switch categories with the Text / Images / Files / Favorites tabs under the search bar, or with `Ctrl+1` … `Ctrl+4`; select an entry and click the chevron on its right to expand the action panel, where you can search, favorite, edit, pin, delete or start multi-select
- Entries in the Files tab show the file name and the full path on hover; click one, switch to a file manager and press `Ctrl+V` to copy the file or folder into the current directory (if the focus is in a text editor, the path is pasted as text); ⚠ means the original file no longer exists
- Click the gear icon in the top-left corner for the settings page: privacy mode, history size limit, auto-cleanup age, recycle bin and the interface language; press `Esc` or click "Back to list" in the bottom-right corner to return
- Command line: `clipctl status`, `clipctl clear`, `clipctl retain 7`, `clipctl private on`, …

## FAQ

- **Nothing is pasted automatically after copying**: check that `ydotool.service` is running and that your user has uinput access; the content is still on the clipboard, so `Ctrl+V` works manually.
- **The service fails to start and mentions zwlr_data_control_manager_v1**: it needs a COSMIC / wlroots compositor; stock GNOME Mutter does not implement the protocol.
- **The window is slow to start or has no icon**: make sure the desktop entry is installed and `StartupWMClass=io.github.bym.CosmicClipboard` has not been changed.
- **The Dock still shows the old generic clipboard icon**: the COSMIC panel caches desktop entries; log out and back in (or restart the panel) to pick up the bundled icon.

## Uninstall

deb install:

```sh
clipctl disable              # stop the watcher service (optional)
sudo apt remove cosmic-clipboard
```

The history in `~/.local/share/cosmic-clipboard` and the settings in `~/.config/cosmic-clipboard` are not managed by apt; delete them by hand if you no longer need them.

Source install:

```sh
clipctl uninstall
```

This stops and removes the service, the executable, the desktop entry, the icon, the database directory and the `Super+V` shortcut; desktop entries and icons installed into `/usr/share` with `--system` are removed too (needs `sudo`); you can remove the dependencies with `apt remove` as the script suggests.

## Releasing

1. Bump `version` in `Cargo.toml` and write the release notes in `CHANGELOG.md`
2. Commit and push, then tag and push: `git tag v0.2.1 && git push origin v0.2.1`
3. `.github/workflows/release.yml` runs the tests, builds the deb, generates `SHA256SUMS` and creates the GitHub Release (title = tag name, notes generated by `gh release create --generate-notes`)

The tag must match the `Cargo.toml` version (`v` + version); the workflow fails otherwise.

## License

MIT — see [LICENSE](LICENSE).
