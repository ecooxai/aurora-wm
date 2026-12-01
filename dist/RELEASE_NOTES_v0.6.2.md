## Aurora WM v0.6.2

### Keyboard, pointer and scrolling

- Settings → Keyboard now includes pointer-speed and scroll-speed sliders, a Reset speeds button and a small pointer inside the keyboard icon.
- Every Aurora start resets pointer acceleration to +0.25 (63% on the UI scale) and scrolling to 0.60×. Changes remain active for the current session, including newly connected relative pointers.
- With the matching XLibre input driver, the scroll factor applies to both wheel and continuous/touchpad scrolling. Legacy Xorg reports its more limited touchpad-only adjustment and the effective driver-clamped speed.
- Fast drag-and-release commits the final slider position. Keyboard shortcuts, tab search and narrow-window scrolling remain available.

### X11 sessions

- `startxaurora` starts Aurora through the system startx/xinit lifecycle. The default server is the isolated XLibre installation; `--xorg` explicitly selects the distribution Xorg for recovery.
- The selected display is passed first, keeping server, client and Xauthority on the same display. Existing displays are not replaced automatically.
- The installer replaces executables atomically and reloads a running Aurora WM in the same process, preserving the X server and existing client sessions.
- Launch a new X session from a local text console after exiting the old session. `startxaurora --check` inspects the configuration and `startxaurora --dry-run -- :1 vt3` shows the command.

### Downloads

- Native Aurora archives for Linux x86-64 and AArch64 include `aurora-wm`, `aurora-files`, `aurora-renice`, the installer, desktop/portal files and both new session-launcher scripts.
- The separate Linux x86-64 XLibre bundle contains X server 25.1.11, matching xf86-input-libinput 25.0.1 and the tested open-source server modules/configuration. Install it at its compiled prefix `/opt/aurora-xlibre/25.1.11`, following its included instructions.
- The XLibre server bundle is x86-64 only. The AArch64 download contains Aurora applications for an existing compatible X server.
- NVIDIA's proprietary driver is a host dependency and is not redistributed. Consult each bundle's runtime/dependency information and SHA-256 files.
