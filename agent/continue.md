# Aurora WM and Files v0.6.3

Published 2026-12-01. The [public latest release](https://github.com/ecooxai/aurora-wm/releases/tag/v0.6.3) and immutable tag `v0.6.3` point to `f2377b88ac915a1c7e83d608d78b4023143cff84`. Source work was merged into `main` and pushed with the task branch `gpt-6.2-astra-files_intake_plan-files-media-integration`. This publication record is a documentation-only follow-up.

## Current behavior

Files starts 500 logical pixels tall when there is room and appears with other running applications in the top bar. WM and Files show their versions centered for three seconds at startup. Image and video viewers provide their own upper-right controls and whole 10-percentage-point zoom steps, including two-finger input. The video timeline remains available below the picture when controls are hidden.

Embedded video uses the system `ffmpeg` and `ffprobe` programs. Video continues silently with a status message when audio output is unavailable. At most one owned decoder is active, including during quality upgrades and external-player handoff. Failure to launch an external player preserves the embedded viewer and prior playback state.

## Installed desktop and release

Both WMs reloaded without a PID change on `:11` (411394) and `:0` (479947). All 12 class-bearing windows present immediately before installation on `:0` retained their identities. XLibre (479502), Xvfb (411386), Hiddify (480015) and existing Files (480321) remained in place. Intel UHD 620 and NVIDIA GeForce MX110 direct rendering passed on `:0`. Ordinary future WM updates use the verified package and the same-PID `--restart-wm` path.

All 102 locked tests passed. Native x86-64 and AArch64 release builds took 43.226 and 79.583 seconds. Final incremental builds preserved every binary hash. Seven GitHub asset digests were verified before and after publication, including an anonymous public latest-release request. The native glibc floors are 2.43 for x86-64 and 2.30 for AArch64. The separate, byte-identical XLibre 25.1.11 package is x86-64-v3 with glibc 2.42. AArch64 was cross-built and inspected. Playback, GPU and desktop runtime checks were performed on x86-64.

See [the detailed verification report](reports/gpt-6.2-astra-files_intake_plan-wtruby-v0.6.3.md) for archive hashes, resource samples, real touch and PCM tests, optimized Full-HD output, iteration assessments and coverage. See [the v0.6.3 release notes](../dist/RELEASE_NOTES_v0.6.3.md) for user-facing requirements and [the archived v0.6.2 handoff](archive/continue-2026-12-01-files-media-integration.md) for earlier state.
