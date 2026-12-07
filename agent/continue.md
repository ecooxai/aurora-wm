# Aurora Power clocks, media zoom and WM function audit

**Completed 2026-12-02. Final engineering assessment 96/100.** The physical iPad runs the final Aurora WM on display `:0`. A new ordinary Files window is frontmost at `/home/tablet/Desktop/testgpu`.

## Source

Use worktree `/mnt/p3/project/aurorawm-gpt-6.2-astra-v064` and branch `gpt-6.2-astra-power_impl-frequency-zoom-audit`. Its final compiled source is `0a7e67b234abad5d2a14fc2c1eb6d033e6733648`. Later handoff commits contain documentation only. The baseline was `0089a987b3536f58b3c3e1c484b32fb2fbfd0fc2`. Cargo version remains 0.6.6.

| Change | Source commit | Verification |
|---|---|---|
| Power CPU/GPU clocks and three-second media zoom stops | `d169f1d` and legend clarification `351ea6b` | Actual driver sources, scale-2 Power layout and independent image/video rulers |
| Alt+Tab includes Files with either dock layout | `1413545` | Forward/reverse switching, minimized restoration, workspace/sticky windows, pinned dock behavior and physical mixed clients |
| Files and WM preserve exact local paths during XDND | `0a7e67b` | Seven Files-to-GTK drags and three grouped GTK-to-WM cases covering both wire bytes and destination contents |

Power uses the existing fixed load column and puts MHz on its left. A reported driver-selected clock carries the prefix `Set`, including the last selected GPU operating point while the GPU sleeps. Current utilization, sleep state and battery wattage retain their own meanings. In image and video viewers, continued zoom stops at each crossed positive multiple of 100% for three seconds. Continued input can resume it after the deadline. No further input leaves the scale unchanged. Direct Fit and original size remain available.

## Verification and scope

All **142 locked tests** passed in **6.281 s**. The native release build for both binaries took **127.921 s** and the AArch64 build took **143.495 s**. Earlier qualifying image/video tests held 100% at 2.94 seconds under continuous input and advanced by 3.09 seconds; they also verified 200%, 300% and reverse travel. The final ordinary-image check reconfirmed 100% and the following 110% on the installed pair.

The source-identical URI module passed round-trip and rejection tests in both executables. The final real GTK cases resolved the earlier space, hash and literal percent failures. The broad private audit also covered all eleven Settings searches, application and picker entry points, terminal jobs and text handling, clipboard delivery, media controls and safe disposition of disposable files. Five backend operations were intercepted in the private audit. Cross-filesystem Trash remains unsupported and visibly returns a safe error; same-filesystem recoverable Trash passed. Current physical finger pinch and end-to-end XI2 injection were not verified. Nine final idle intervals do not establish long-run performance.

| Final iPad component | Verified state |
|---|---|
| Xorg and WM | Xorg PID 1109/start 8861 and WM PID 1112/start 8888 retained |
| New ordinary Files | PID 61895/start 5091842, XID `0x1200000`, final binary |
| Existing clients | Preinstallation XIDs `0x1000000`, `0xc00000`, `0x600000`, `0x800001` preserved. Files PIDs 55697, 56184 and 59621 retain their earlier mappings. |
| ARM64 WM | `b7769035e9734fed9214f3b6ed3d86f82be674370ca01bd801958a6dd7a50a96` |
| ARM64 Files | `878d9d8cb54a45a134165893f94ba29f1997234323765fe7bbb89ce102214f9c` |
| Recovery directory on the iPad | `/root/gpt-6.2-astra-wm_audit_high-wtruby-uri-rollback-20261202T171251981053Z` |

The final transaction took 8.526 s including its input-quiet preflight. The physical test lock was released. Over nine full one-second intervals, WM CPU averaged 0.00% of one core and WM RSS was 25.03 MiB. Fresh Files averaged 0.67% at 8.09 MiB RSS. Four Files processes together averaged 1.11% at 31.22 MiB RSS. Available memory remained at least 1220.30 MiB.

The [engineering report](reports/gpt-6.2-astra-power_impl-wtruby-frequency-zoom-audit.md) links the original failures, independent function coverage, corrected results and build costs. The [final deployment receipt](reports/gpt-6.2-astra-wm_audit_high-wtruby-uri-final-verification.md) records the last physical check and backup. The [previous handoff](archive/continue-2026-12-02-clipboard-zoom-feedback.md) records the pre-task desktop and binaries.

## Root-grab press release (`bd94118`)

Root-grab presses are now released or replayed with CurrentTime, and a guard
replays any press a handler leaves frozen, so touch-emulated taps keep reaching
core-input windows such as the touch keyboard and Files. Create
`/tmp/aurora-input-debug` to trace presses and AllowEvents calls.

## iPad AArch64 Xorg restoration (2026-12-02)

On 2026-12-02, restored original Xorg 1.21.1.26 as the physical/default
server after reported XLibre freeze. Greetd uses its original
/usr/libexec/aurora-x11-session; iPad-specific manual launcher now
defaults to /usr/bin/Xorg as well. XLibre remains installed but inactive.
Aurora v0.6.4 ARM64 was installed with the WM reloaded in place. Backups and
diagnostics: /root/aurora-xorg-restore-20261202 on the iPad. See
[the report](reports/gpt-6.2-main-agent-wtruby-ipad-xorg-v064.md). The
[v0.6.6 handoff](archive/continue-2026-12-02-v0.6.6.md) records the x86-64 release.
