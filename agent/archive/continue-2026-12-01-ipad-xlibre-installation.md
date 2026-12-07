# Continuation — iPad ARM64 XLibre installation

Installed latest Aurora WM/Files v0.6.3 on iPad 192.168.1.7; actual
WM PID 483 re-executed into verified new binary, existing X clients retained.
Cross-built latest stable XLibre 25.1.11 for AArch64 with matching
libinput 25.0.1 and rebuilt existing iPad DRI3 extension. Native server
installed at /opt/aurora-xlibre/25.1.11-arm64, current symlink selected.
Actual isolated XLibre Xvfb :11 and latest WM test passed on tablet.
Physical :0 still runs distribution Xorg, since replacing it would close
existing applications. Original boot-session launcher is unchanged.
Use startxaurora-ipad --check, or --xorg --check for recovery. Physical
GPU/DRI3/touch tests remain necessary before changing default login server.
Backups /root/aurora-ipad-upgrade-20261201/backup on device.
See reports/gpt-6.2-main-agent-wtruby-ipad-xlibre-arm64.md.
Prior native desktop/release notes archived at
archive/continue-2026-12-01-ipad-xlibre-arm64.md.
