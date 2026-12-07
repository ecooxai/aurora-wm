# Continuation — XLibre default on iPad ARM64

Physical display :0 is now running XLibre 25.1.11 ARM64, with Aurora WM
v0.6.3 as tablet. Default greetd launcher /usr/libexec/aurora-x11-session
calls /usr/local/bin/startxaurora-ipad. The original distribution Xorg
21.1.26 remains installed. No reboot was required.
Initial physical startup exposed a cross-sysroot DRI path and missing
xf86NumDrivers export; the first transaction also had a faulty timeout
wrapper. It rolled back to Xorg successfully. Isolated source worktree
commit 1c00095 fixes the two graphics issues. Patched source and build:
.git/ipad-xlibre-default-20261201/xserver and build-server.
Patch saved at agent/patches/xlibre-25.1.11-ipad-arm64-compat.patch.
Second transaction passed real display, touchscreen enumeration, GLX,
custom DRI3 render node, five-second stability and screenshot checks.
Native panel 1536x2048 @ 60Hz. GLX remains llvmpipe, as before; hardware
OpenGL acceleration is not established. Touch input device enabled and
calibration unchanged; physical touch gesture not independently exercised.
Original launcher backup:
/root/aurora-ipad-upgrade-20261201/xlibre-default-retry/session.xorg
Original unpatched XLibre runtime:
/root/aurora-ipad-upgrade-20261201/xlibre-unpatched
Restore Xorg if needed using original launcher and restart greetd.
See reports/gpt-6.2-main-agent-wtruby-ipad-xlibre-default.md.
