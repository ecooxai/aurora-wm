# iPad A10 Aurora WM and XLibre ARM64 installation

Verified 2026-12-01. Latest published Aurora v0.6.3, release source
f2377b88ac915a1c7e83d608d78b4023143cff84. ARM64 archive and internal
checksums verified. Installed Aurora WM, Files, renice and launchers.
WM re-executed in same PID 483; installed/running binary SHA256:
a2bbca2f4c6d2676ebda93acc207b172bcb9830cd189c45b3be09f45543c5a58.
Existing terminal and ipadpowerman clients preserved.

XLibre latest stable 25.1.11, server ec1f2d37daa1450d8452abb547de4546321d7bb9,
input driver 25.0.1, 4eb6691efeef4969a05b1d6b77d980943fb9760e.
Cross-built with Zig 0.16.0 for aarch64-linux-gnu.2.43 against iPad
headers and target libraries. Fixed build sysroot libbsd linker script,
D-Bus architecture header and missing XCB shape library. Server and SDK
built, matching input driver and existing iPad auroradri3 source compiled
against the new SDK. Versioned installation:
  /opt/aurora-xlibre/25.1.11-arm64
  /opt/aurora-xlibre/current
ARM64 archive sha256:
8c6d7fef4281c0798708dcdbbc950e03bb205b56b6aaeb3ec86acd2e2b62e758

Actual target runtime: XLibre Xvfb :11 and Aurora WM v0.6.3 ran as tablet,
no Xvfb errors; 900x1200 framebuffer, WM support window present.
Approximate end-of-test RSS: Xvfb 22416 KiB, WM 13600 KiB; one-second
process resource samples in private build log. ARM64 ELF checks, ldd,
Xorg version and launcher checks passed. Existing PowerVR GLX baseline
used llvmpipe; no claim of hardware acceleration on XLibre. Physical
XLibre :0 handoff not performed: would close existing X clients.
Original distribution Xorg and automatic session startup are retained.
New local console launcher startxaurora-ipad preserves /etc/aurora/xinitrc;
explicit --xorg selects original Xorg. Exit the active graphical session
before starting a replacement. Original files backed up in
/root/aurora-ipad-upgrade-20261201/backup on iPad.
Build artifacts and one-second build resource logs:
.git/ipad-xlibre-arm64-20261201/
No new public release asset was published; existing immutable v0.6.3
release was used. Diagnostic/installation scope 93/100; physical scanout,
touch and DRI3 runtime verification on XLibre remain outstanding.
