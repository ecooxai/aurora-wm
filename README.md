# Aurora WM

Aurora WM is an X11 window manager and desktop shell for Linux, written in Rust. It comes with its own top bar, dock, settings, touch keyboard and file manager, and talks to the X server directly instead of using GTK or Qt.

![Aurora desktop with Aurora Files and the Display settings open](docs/screenshot.png)

## Features

**Desktop**
- Workspaces, sticky windows and an Alt+Tab switcher
- Dock in the top bar or along the bottom of the screen
- App menu with typo-tolerant search and categories
- Clipboard history, screenshots, and screen recording with system and microphone audio
- 1×, 2× and 3× scaling, screen rotation, and settings kept separately for each X display
- Touch support: on-screen keyboard, press-and-hold menus and touch scrolling
- Reload in place after an update, with your windows left open

**Settings**
- Display, power, wallpaper, audio, network, Bluetooth, default apps, keyboard and pointer, multitasking, startup services and system information
- Search within each tab

**Aurora Files**
- Folder tabs, pinned places, recoverable Trash, and drag and drop with other apps
- Built-in terminal, text editor, image viewer and video player
- File picker for other programs, with an optional xdg-desktop-portal backend

## Install

Download the archive for your CPU from the [releases page](https://github.com/ecooxai/aurora-wm/releases).

| Archive (v0.6.7) | Requires |
| --- | --- |
| `linux-x86_64` | glibc 2.35 or newer |
| `linux-aarch64` | glibc 2.30 or newer |

With the archive and its `.sha256` file in the same directory:

```sh
sha256sum -c aurora-wm-v0.6.7-linux-x86_64.tar.gz.sha256
tar -xzf aurora-wm-v0.6.7-linux-x86_64.tar.gz
cd v0.6.7-linux-x86_64
NO_RESTART=1 ./install.sh
```

The installer uses `sudo` to install to `/usr/local`, adds an Aurora session for your display manager, and makes Aurora Files your default file manager.

Without `NO_RESTART=1`, it also reloads or starts Aurora on display `:11`. Set `RESTART_DISPLAY=:0` to choose another display.

### Optional programs

Aurora runs without these, but the matching feature needs them.

| Feature | Programs |
| --- | --- |
| Screen recording | `ffmpeg`, `ffprobe`, `pactl` |
| Video in Aurora Files | `ffmpeg`, `ffprobe` |
| Wi-Fi | `nmcli` (NetworkManager) |
| Bluetooth | `bluetoothctl` |
| Power profiles | `powerprofilesctl` |

## Start

Choose **Aurora WM** on your login screen, or start it from a text console:

```sh
startxaurora --xorg
```

Without `--xorg`, `startxaurora` uses the optional [XLibre server](docs/xlibre.md), which is installed separately.

After installing an update, reload Aurora from a terminal inside its session:

```sh
aurora-wm --restart-wm
```

Reopen Aurora Files to use its new version.

## Keyboard shortcuts

| Keys | Action |
| --- | --- |
| Ctrl+Alt+O | Open the file manager |
| Ctrl+Alt+T | Open a terminal |
| Ctrl+Alt+V | Clipboard history |
| Ctrl+Alt+S | Take a screenshot |
| Alt+Tab, Alt+Shift+Tab | Switch apps |
| Super+Left, Super+Right | Switch workspace |
| Super+V | Paste into the focused app |

You can change the Ctrl+Alt shortcuts in Settings → Keyboard.

## Configuration

Use Settings for normal changes. They are saved in `~/.config/aurora-wm/`, with one file per display, such as `settings-display-0.conf` for `:0`.

## Build from source

You need a Rust toolchain that supports the 2024 edition (1.85 or newer).

```sh
git clone https://github.com/ecooxai/aurora-wm.git
cd aurora-wm
cargo build --release --locked
cargo test --locked --all-targets
```

Running `./install.sh` in the checkout builds and installs Aurora. To try it in a window first, use Xephyr:

```sh
Xephyr :5 -screen 1280x800 &
DISPLAY=:5 ./target/release/aurora-wm
```

`scripts/build-linuxonweb.sh` builds Aurora for linuxonweb, a Linux guest that runs in the browser. It needs that project's toolchain; see the notes in [AGENTS.md](AGENTS.md).

## Project layout

| Path | Contents |
| --- | --- |
| `src/` | Window manager and desktop shell |
| `src/bin/aurora-files/` | Aurora Files |
| `src/bin/aurora-renice.rs` | Helper that sets app priority |
| `portal/` | File-chooser portal backend, installed manually |
| `scripts/` | Session launcher, packaging and guest build |
| `dist/` | Release notes and older builds |

More documentation: [file picker protocol](PICKER_PROTOCOL.md), [XLibre server](docs/xlibre.md), [v0.6.7 release notes](dist/RELEASE_NOTES_v0.6.7.md).

## Known limits

- Aurora is an X11 window manager and does not run as a Wayland compositor.
- The built-in terminal does not draw italic text.
- Aurora Files cannot move items to Trash across filesystems. It shows an error and leaves the item in place.

## License

This repository does not include a license file yet. The bundled Noto Sans JP font has its own [license](fonts/NotoSansJP-OFL.txt).
