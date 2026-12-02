# Continuation — iPad Xorg restoration and Aurora v0.6.4

On 2026-12-02, restored original Xorg 1.21.1.26 as the physical/default
server after reported XLibre freeze. Greetd uses its original
/usr/libexec/aurora-x11-session; iPad-specific manual launcher now
defaults to /usr/bin/Xorg as well. XLibre remains installed but inactive.
Latest public Aurora release v0.6.4 (source 281f82b3d3b62f4eda816ddf0002850837030e96)
ARM64 archive SHA256 verified, installed, and WM reloaded in the same PID
1112 without changing restored Xorg PID 1109. Native panel 1536x2048 at
60 Hz, touchscreen enabled, screenshot inspected, Xorg GLX llvmpipe
baseline. New Files binary passed isolated Xvfb :11 launch with latest WM;
the already open physical Files viewer was preserved and can be reopened
to pick up the new version. Saved old kernel/XLibre logs do not establish
the freeze cause. No new XLibre activation or kernel changes.
Backups and diagnostics: /root/aurora-xorg-restore-20261202 on the iPad.
See agent/reports/gpt-6.2-main-agent-wtruby-ipad-xorg-v064.md.
