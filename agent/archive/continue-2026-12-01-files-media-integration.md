# Aurora v0.6.2: pointer controls and XLibre session

Completed 2026-12-01 on branch `gpt-6.2-astra-project_intake-keyboard-pointer-xlibre`, based on v0.6.1 `7c707df`. Release source and immutable tag `v0.6.2`: `18ecd997b52d133498425b59e750065098101276`. The task branch and `main` were pushed without rewriting upstream history. This handoff is a documentation-only follow-up; do not move the release tag or rebuild its assets for this note.

## Published release

[https://github.com/ecooxai/aurora-wm/releases/tag/v0.6.2](https://github.com/ecooxai/aurora-wm/releases/tag/v0.6.2) is public, non-prerelease and GitHub's latest release. It contains three archives, their individual SHA-256 files and `SHA256SUMS`. All seven GitHub SHA-256 digest fields matched the local verified files before publication; independent post-publication QA reconfirmed the public/latest state, tag and every asset name, size and digest. See [the complete receipt](reports/gpt-6.2-astra-project_intake-wtruby-v0.6.2.md) for hashes, timings and limits.

| Archive | Architecture | Minimum glibc |
|---|---|---|
| Aurora applications | Native x86-64 host build | 2.43 |
| Aurora applications | AArch64 cross-build | 2.30 |
| XLibre server and modules | x86-64-v3 | 2.42 |

The native Aurora archive is the exact verified host build, whose ELF notes record Linux ABI 6.1.0; it is not intended for older glibc systems. The AArch64 package was not installed on a physical ARM device in this task. The XLibre package is not an ARM server and excludes proprietary NVIDIA drivers.

## Keyboard and pointer behavior

- Settings → Keyboard includes the mini pointer inside its icon, pointer/scroll sliders, supported-device status and Reset speeds.
- Each Aurora start, including same-PID `--restart-wm`, resets acceleration to `+0.25` (63% UI) and scrolling factor to `0.60`. Reopening Settings preserves session values; hotplug inherits the current session values.
- Native XInput reads back supported properties. XLibre's matching input driver scales physical-wheel and continuous scrolling. The legacy Xorg fallback reports its continuous-scroll scope and effective clamped speed. Absolute tablet/touchscreen mappings and non-speed properties are preserved.
- Immediate drag/release, canceled drag context, shortcut capture/search and narrow-window scrolling passed independent GUI checks. The native input implementation is in `src/input_settings.rs`.

## Main host and launchers

- Display `:0` runs XLibre 25.1.11 with xf86-input-libinput 25.0.1. Aurora v0.6.2 runs as ordinary user `a`; its installed WM SHA-256 is `dd9d32dd3246117489b8a1df1594bf7d2991961356b5673314c6d361e65aefe4`.
- The release installation replaced executables atomically and reloaded the WM in the same process. The X server and all six original application windows survived. Existing Files clients kept their original executable mappings; the new canonical Files and renice binaries match the package.
- Intel UHD620 and NVIDIA GeForce MX110 PRIME direct rendering passed, including a bounded real NVIDIA render client. The independent display/network services remained healthy after the cutover supervisor exited.
- The first cutover rolled back after exposing a missing default log directory. The prefix now creates that directory; the complete installed default-log launch passed on isolated `:12` before the successful second cutover.
- The durable command is `startxaurora`, based on the distribution `startx`/`xinit`. The server display argument is first. Real local consoles infer `vtN` and add `-keeptty`; explicit VT arguments remain authoritative. A bounded real PAM/login session verified the default server at UID1000 with both GPUs, without a server override, then restored the original VT and session environment.
- XLibre's compiled prefix is `/opt/aurora-xlibre/25.1.11`, selected through `/opt/aurora-xlibre/current`. The original distribution Xorg/startx remain available; `startxaurora --xorg` is the explicit recovery choice. See [docs/xlibre.md](../docs/xlibre.md) for fixed-prefix installation and runtime requirements.
- Further live WM updates use atomic replacement and `--restart-wm` as the session owner. Do not kill the xinit lifetime client. Private host recovery/session/network state stays outside Git and release packages.

## Validation and resource records

All 94 locked all-target tests passed (40 Files, 54 WM). The native and AArch64 full release builds took 63.466s and 80.811s. Exact-release-source incremental checks passed in 1.035s each with unchanged binaries. Independent normal/480×800 GUI, hotplug/reset/fallback, real-wheel factor, final live client/GPU and complete package/provenance checks passed. The isolated `:11` preview was also reloaded in the same PID to the final v0.6.2 WM hash, and its synthetic input properties were removed. Build/test process-tree CPU and RSS were sampled every second; the private-display WM used approximately 32 MiB RSS with low CPU.

Local detailed receipts remain under `.git/aurora-release-v0.6.2/` and `.git/gpt-6.2-astra-fresh_input_gpu_qa-20261201/`; release archives contain durable build/runtime manifests. The previous full handoff is preserved at [agent/archive/continue-2026-12-01-keyboard-pointer-xlibre.md](archive/continue-2026-12-01-keyboard-pointer-xlibre.md).
