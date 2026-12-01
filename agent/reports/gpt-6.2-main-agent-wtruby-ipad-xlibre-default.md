# iPad XLibre physical default handoff — 2026-12-01

- Iteration 1, 72/100: real XLibre launched with eDP-1 and touchscreen.
  The readiness loop incorrectly used timeout on a shell function; GLX
  also failed due to embedded host sysroot path and the custom DRI3
  module had unresolved xf86NumDrivers. Transaction rolled back to Xorg.
  First transaction wall time 46.230s; service peak memory 8.3 MiB.
- Iteration 2, 95/100 for requested default-server switch: rebuilt pinned
  source ec1f2d37daa1450d8452abb547de4546321d7bb9 in isolated worktree,
  compatibility commit 1c00095. Export existing xf86NumDrivers and use
  target /usr/lib/dri for GLX. ARM64 cross-build 68s; per-second process
  CPU/RSS samples saved in private build logs. Verified runtime archive
  SHA256 ece3f840aae7d987647fcc81808a20db2a7b45e1792e95f48ed028281826e50c.
  Second transaction succeeded in 8.967s, service peak memory 11.9 MiB.
  Five one-second stability samples; XLibre PID 10632, WM PID 10635.
  At final inspection XLibre RSS 84192 KiB, WM RSS 25728 KiB.
  eDP-1 native 1536x2048 at 60Hz, touchscreen enabled, identity
  calibration, DRI3 registered /dev/dri/renderD128, GLX software
  renderer initialized. Screenshot visually inspected. All installed
  checksums passed. Original Xorg remains available. greetd enabled
  and active; its persistent session launcher uses startxaurora-ipad.
  OpenGL hardware acceleration not working, same llvmpipe baseline.
  No physical touch gesture or reboot test performed.
  User explicitly requested restarting the physical X server; old
  X clients were closed during the restart.

Recovery (root on the iPad):
```sh
install -m755 /root/aurora-ipad-upgrade-20261201/xlibre-default-retry/session.xorg /usr/libexec/aurora-x11-session
systemctl restart greetd
```

Private logs: .git/ipad-xlibre-default-20261201/logs/
