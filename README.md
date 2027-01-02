# Aurora WM

Aurora WM is a lightweight X11 window manager and desktop shell for Linux, written in Rust. It talks directly to the X server via `x11rb` without GTK or Qt, and bundles its own top bar, dock, app launcher, Settings panel, touch keyboard, clipboard history, screenshot/screen-recording tools, and the **Aurora Files** file manager.

![Aurora WM desktop at 1200x900 with Aurora Files and Settings About open](docs/screenshot.png)

## Features

- **Desktop & Window Manager**: Workspaces, sticky windows, Alt+Tab switcher, top-bar or bottom dock, typo-tolerant app launcher, clipboard history, screenshots, screen recording (system and microphone audio), `1×`/`2×`/`3×` HiDPI scaling, screen rotation, per-display settings, on-screen touch keyboard, press-and-hold menus, and same-PID reload in place after updates.
- **Settings**: Display, Power, Wallpaper, Audio, Network, Bluetooth, Startup services, Default Apps, Keyboard & Pointer, Multitask, and About (with live software/process info and built-in GitHub updates), plus global Search across all tabs.
- **Aurora Files**: Tabbed file manager with pinned places, recoverable Trash, XDND drag and drop, built-in PTY terminal, text editor, image viewer, video player, and file picker (with an optional `xdg-desktop-portal` backend).

## Basic Usage

### Top Bar, Launcher & Windows

- **App launcher & session menu**: Click the **Aurora** icon at the top-left of the top bar to open the launcher, type to search installed apps, or open the **Log out** menu at the top-right of the launcher for *Log out*, *Restart WM*, *Soft reboot*, *Reboot*, *Suspend*, and *Shut down*.
- **Workspaces & running apps**: Workspace pills and running-app icons sit in the top bar (or in a separate bottom dock when *Merge dock into topbar* is off in **Settings → Multitask**). Click to switch focus; right-click or press-and-hold an icon to close one window, close the app, move a window to another workspace, or change app CPU priority.
- **Moving & resizing windows**: Drag a window's titlebar to move it. Drag window edges or corners to resize (on touchscreens, hold either bottom corner for 2 seconds and then drag).
- **Fullscreen top bar**: While an app is fullscreen, move or swipe down 100 px from the top edge to show the top bar for 10 seconds.
- **Top-bar utilities**: Toggle the on-screen keyboard, clipboard history, screenshot capture, screen recording, audio, Wi-Fi, and Display/Settings from the right side of the top bar. Choose which icons appear in **Settings → Multitask**.
- **Screenshots & recording**: Press `Ctrl+Alt+S` and drag to select an area, or hold the top-bar camera icon for 2 seconds (or press `Ctrl+Alt+S` again before dragging) to capture the whole screen. Tap the top-bar record button to start or stop recording.

### Keyboard Shortcuts

| Keys | Action |
| --- | --- |
| `Ctrl+Alt+O` | Open Aurora Files |
| `Ctrl+Alt+T` | Open terminal |
| `Ctrl+Alt+V` | Open clipboard history |
| `Ctrl+Alt+S` | Take a screenshot |
| `Alt+Tab`, `Alt+Shift+Tab` | Switch running apps |
| `Super+Left`, `Super+Right` | Switch workspace |
| `Super+V` | Paste clipboard into focused app (uses `Ctrl+Shift+V` in terminals) |

Customize the `Ctrl+Alt` shortcuts and pointer/scroll speed in **Settings → Keyboard**.

### Updating in Place

Open **Settings → About** and click **Update**. Aurora checks the latest GitHub release, shows the target release and path for confirmation, verifies the SHA-256 checksum and binary architecture, atomically replaces the installed binaries, and reloads Aurora WM in place with your open windows kept running.

## Install Latest Build from GitHub

Prebuilt Linux archives are published on the [GitHub Releases](https://github.com/ecooxai/aurora-wm/releases/latest) page.

| Archive | Architecture | Runtime requirement |
| --- | --- | --- |
| `aurora-wm-<tag>-linux-x86_64.tar.gz` | x86-64 | glibc 2.35 or newer |
| `aurora-wm-<tag>-linux-aarch64.tar.gz` | ARM64 (AArch64) | glibc 2.30 or newer |
| `aurora-wm-<tag>-linuxonweb-wasm32.tar.gz` | linuxonweb guest | linuxonweb browser Linux guest |

### Download, Verify & Install Latest Release

Run the following in a shell to fetch the latest release for your CPU architecture (`x86_64` or `aarch64`), verify its SHA-256 checksum, and install it:

```sh
ARCH="$(uname -m)"
TAG="$(curl -fsSLI -o /dev/null -w '%{url_effective}' https://github.com/ecooxai/aurora-wm/releases/latest | sed 's#.*/tag/##')"
ARCHIVE="aurora-wm-${TAG}-linux-${ARCH}.tar.gz"
BASE="https://github.com/ecooxai/aurora-wm/releases/download/${TAG}"

curl -fSLO "${BASE}/${ARCHIVE}"
curl -fSLO "${BASE}/${ARCHIVE}.sha256"
sha256sum -c "${ARCHIVE}.sha256"
tar -xzf "${ARCHIVE}"
cd "${TAG}-linux-${ARCH}"
NO_RESTART=1 ./install.sh
```

What `./install.sh` does:
- Atomically installs `aurora-wm`, `aurora-files`, `aurora-renice`, `startxaurora`, bundled Noto Sans JP fonts, and desktop entries under `/usr/local` (using `sudo` when run as a non-root user).
- Registers the **Aurora WM** display manager session (`/usr/share/xsessions/aurora-wm.desktop`) and sets Aurora Files as the default file manager.
- Without `NO_RESTART=1`, it also reloads or starts Aurora on display `:11` (override with `RESTART_DISPLAY=:0 ./install.sh`).

### Starting or Reloading Aurora WM

Choose **Aurora WM** on your display manager login screen, or launch from a local text console:

```sh
startxaurora --xorg
```

Without `--xorg`, `startxaurora` launches the optional [XLibre server](docs/xlibre.md) if installed.

After installing an update from the command line, reload a running Aurora session in place without closing open applications:

```sh
aurora-wm --restart-wm
```

Reopen Aurora Files windows to pick up a newly installed `aurora-files` binary.

### Optional Runtime Programs

Aurora WM runs without these, but the corresponding features use them when installed:

| Feature | Programs |
| --- | --- |
| Screen recording | `ffmpeg`, `ffprobe`, `pactl` |
| Embedded video in Aurora Files | `ffmpeg`, `ffprobe` |
| Wi-Fi management | `nmcli` (NetworkManager) |
| Bluetooth management | `bluetoothctl` |
| Power profiles | `powerprofilesctl` |

## Configuration

Settings are saved in `~/.config/aurora-wm/`, with per-display files such as `settings-display-0.conf` for `:0`.

## Build from Source

Requires a Rust toolchain supporting the 2024 edition (Rust 1.85 or newer):

```sh
git clone https://github.com/ecooxai/aurora-wm.git
cd aurora-wm
cargo test --locked --all-targets
cargo build --release --locked
```

Run `NO_RESTART=1 ./install.sh` from the repository root to build and install from source. To try Aurora WM inside a nested window first, use `Xephyr`:

```sh
Xephyr :5 -screen 1200x900 &
DISPLAY=:5 ./target/release/aurora-wm
```

`scripts/build-linuxonweb.sh` builds Aurora WM and Aurora Files for the `wasm32-unknown-linux-musl` linuxonweb guest (see [AGENTS.md](AGENTS.md) for toolchain notes).

## Project Layout

| Path | Contents |
| --- | --- |
| `src/` | Aurora WM window manager, shell, Settings, and self-updater |
| `src/bin/aurora-files/` | Aurora Files standalone file manager, terminal, and media viewers |
| `src/bin/aurora-renice.rs` | Priority helper for the app hold/right-click menu |
| `portal/` | Optional `xdg-desktop-portal` file-chooser backend |
| `scripts/` | `startxaurora`, release packaging, and linuxonweb guest build |
| `dist/` | Release notes and archived packages |

Additional documentation: [file picker protocol](PICKER_PROTOCOL.md), [XLibre server](docs/xlibre.md), [v0.6.9 release notes](dist/RELEASE_NOTES_v0.6.9.md).

## Known Limits

- Aurora is an X11 window manager and does not run as a Wayland compositor.
- The built-in terminal does not render italic text.
- Aurora Files cannot move items to Trash across filesystems; it shows an error and leaves the item untouched.

## License

This repository does not include a top-level license file yet. The bundled Noto Sans JP font is licensed under the SIL Open Font License ([fonts/NotoSansJP-OFL.txt](fonts/NotoSansJP-OFL.txt)).
