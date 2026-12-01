# Keyboard input controls and XLibre session

Branch: `gpt-6.2-astra-project_intake-keyboard-pointer-xlibre`, based on v0.6.1 `7c707df`.

## Verified implementation

- Input code: `2e2cede09eb8920fbc64c2747ebf40e52a2e15d3`; session defaults pointer +0.25 (63% UI), scrolling 0.60×. Native XInput writes and reads back supported properties, preserves absolute-device calibration, reapplies current values on hotplug and resets only when Aurora starts.
- Independent wide/narrow GUI checks passed, including immediate drag release, canceled drag context, shortcut search/capture and startup reset. The locked all-target suite passed 94 tests. Measured runtime was low CPU and approximately 32 MiB RSS on the isolated display.
- Launcher/installer commits: `e69649d`, `fbf9cfb`. Keep the display argument first after the server passed to startx. Distribution xinit hooks require permissive shell options. A live WM update uses atomic binary replacement plus `--restart-wm` (same PID), never killing the xinit session client.

## Live host

- Main display `:0` now runs XLibre 25.1.11 with xf86-input-libinput 25.0.1; Aurora runs as ordinary user `a`.
- Persistent post-supervisor checks passed for Intel rendering and NVIDIA GeForce MX110 PRIME rendering, native input defaults on real devices and restored network connectivity.
- The first server cutover rolled back cleanly after exposing a missing default log directory. The installed prefix now contains its runtime log directory, and the complete startxaurora/default-log path passed on isolated `:12` before the successful second cutover.
- XLibre prefix: `/opt/aurora-xlibre/25.1.11`. The original distribution Xorg remains available for explicit recovery.
- Private cutover state stays outside version control. Do not include host session state, VPN data or live Xorg logs in release packages.

## Release in progress

Preparing v0.6.2 after the live gate. Native x86-64 and AArch64 builds and the separate x86-64 XLibre bundle must be verified before tagging and publishing. Native archives must include `scripts/startxaurora` and `scripts/aurora-xinitrc` because the installer uses them. Final binary/package identities and release URL will be added after publication.

Previous handoff: `agent/archive/continue-2026-12-01-keyboard-pointer-xlibre.md`.
