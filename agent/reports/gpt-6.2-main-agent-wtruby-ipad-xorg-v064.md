# Xorg rollback and latest Aurora installation

- Iteration 1 (40/100): SSH connected after a fresh device boot; XLibre
  was still default. Saved existing X server logs and previous kernel
  journal. Restored exact original Xorg session launcher and restarted
  greetd. Actual Xorg /usr/lib/Xorg PID 1109, eDP-1 1536x2048 at 60Hz.
- Iteration 2 (85/100): verified public latest v0.6.4, published
  2026-12-01T17:46:04Z. Download/check/extract 3s; archive digest
  83ae4dffbea7535753d63d10f6d500bc15362dec21c9ea997f93fffb295f2c77.
  Internal checksums, ARM64 ELF and target ldd passed. Installed WM,
  Files, renice and launchers with original binaries backed up.
  Same-PID WM reload verified hash:
  302dd21b2e5a3f18d85aadc6a87c781d9bf58d595b18889daa35fa91d29ba600.
  Files installed hash:
  9df8d05065a6e29210c7ab71d70f4868a39203754d32cb841401cd856c984e27.
- Iteration 3 (95/100 installation scope): physical screenshot inspected,
  touchscreen enumeration and properties checked, GLX baseline confirmed,
  five one-second CPU/RSS/GPU samples. Fresh v0.6.4 Files and WM on
  isolated Xorg Xvfb :11 verified, with five one-second resource samples.
  Physical desktop stayed active. Existing Files viewer still has old
  executable mapped; it was not terminated. New launches use v0.6.4.
  iPad-specific manual launcher defaults to Xorg.
- Freeze diagnosis: prior boot log ends at PowerVR firmware initialization;
  no definitive panic, lockup, timeout or OOM signature found in captured
  log slice. Do not assign causality to GPU initialization. XLibre left
  inactive, not removed. Touch enumeration verified, no physical gesture
  or subsequent reboot endurance test performed.
- No code rebuild or public release needed: installed verified immutable
  published artifacts. Private logs: .git/ipad-xorg-v064-20261202/logs.
