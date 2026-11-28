# Aurora WM continuation, 2026-11-28

The iPad and Ruby both run the reviewed Aurora WM built from `25b49247fbc59f4471e2ec8b49f13a5e82ea54ef`. The Ruby repository is `/mnt/p3/project/aurorawm`, on `gpt-6.2-astra-wm_features-chromewebgpufix`. The baseline was `c51d0ac`. This is the first tracked continuation in the WM repository.

## Implementation

- Display settings list connected RandR outputs and their reported modes. Extend places the selected display beside the primary. Mirror requires matching timing information. Settings refreshes and external audio helpers run outside the X event loop.
- A screen-saver operation can affect a physical backlight only after identifying the local Xorg seat, foreground VT, active internal RandR output and its DRM/backlight association. The iPad 6 Wi-Fi has a board-specific mapping for its separate display-controller and DWI backlight firmware nodes. A screen with read-only power control can blank through brightness and restore the exact saved level. Power read failures and lost bindings preserve pending restores.
- The controls discover hardware brightness and audio endpoint ranges at startup. Brightness at 100% selects the device maximum. Volume writes retain the selected endpoint and mute state. The startup help shows configured screenshot, recording and resize actions. The physical 100-pixel fullscreen gesture reveals the top bar for ten seconds while preserving fullscreen state and geometry.

## Installed systems

| System | Installed executable SHA-256 | Final hot reload and startup |
| --- | --- | --- |
| Ruby x86-64, Xorg `:0` | `31e155235424538d699f4ab3df0eb25191f60898c22ad8555b4b412ec5f290c8` | 0.579 s. Xorg 2859 and WM 634791 retained their process lifetimes and five external windows survived. Raw/actual brightness 3589 of 7500, power 0. Audio 36% and unmuted. |
| iPad A10 AArch64, Xorg `:0` as `tablet` | `7b8e8a3358fe2405caed026c6f48eb5be0a1ce384ec6bc58737d6ec940454700` | 1.746 s. Xorg 124572 and WM 124575 retained their process lifetimes and three external windows survived. Raw/actual brightness 1149 of 2047, power 0. Audio 97% and unmuted. |

Both canonical executables are `/usr/local/bin/aurora-wm`. On each host, `/var/tmp/gpt-6.2-astra-task_breakdown-wtruby-aurora-96d6c915/previous-aurora-wm` is the previous deployed build. The original pre-task binary is under `/var/tmp/gpt-6.2-astra-task_breakdown-wtruby-aurora-7399c9ad/old-aurora-wm`. The original Ruby binary SHA-256 is `837cc6e795b2752ad181271e4dafd5f2f813e1fecd4458241bef570bab3f8cfc`, and the original iPad binary SHA-256 is `16c260b9dd06a02485e93b21d0b0680d1d21b985363129f28edb5c15643e16f7`.

The iPad launcher remains `/usr/bin/aurora-wm-session`. Its WM is the primary xinit client, so replace its on-disk executable atomically and request `--restart-wm` from the existing awake session. The original Ruby WM handed over cooperatively through `--replace`. A rehearsal preserved a sentinel process and window before the first real replacement. The final Ruby WM supports in-place restart and runs in the user unit `aurora-wm-gpt-6-2-astra-7399c9ad.service`. The host's last inventory contained only the real X display `:0` after cleaning the nested test display.

For rollback, verify the host-specific backup hash and currently awake level. Stage the backup beside the installed binary, replace it atomically, and send the restart request **using a copy of the current restart-capable executable** in the same user's display environment. Verify the resulting process image, WM selection, Xorg lifetime, preexisting client identities and hardware readback.

## Verification

| Candidate | Locked unit tests | Native release | AArch64 release | Finding |
| --- | --- | --- | --- | --- |
| 1, `0a84d2b7` | 22/23 in 11.684 s | — | — | ALSA misread the playback limits line as a live channel. |
| 2, `617d23a8` | 31/31 in 3.944 s | 64.030 s | 88.328 s | Nested desktop tests passed. Review found blocking audio/device work and an incomplete helper timeout. |
| 3, `7399c9ad` | 35/35 in 4.680 s | 52.838 s | 51.439 s | Installed on both hosts. The iPad restored exact raw brightness. Ruby exposed a writable brightness attribute and a read-only power attribute. |
| 4a, `56855bc0` | 38/38 in 2.922 s | 58.647 s | 52.296 s | Host-only. Independent review caught an external-wake signal derived from raw brightness while power could remain off. |
| 4b, `96d6c915` | 40/40 in 1.893 s | 53.521 s | 53.944 s | Both installed executables match this source tree. The locked check took 0.744 s. The test body took 0.46 s. |

- On `:11`, the fullscreen client stayed at 1024 × 768 with its fullscreen atom throughout. A gesture that started outside the edge and a gesture that reached only 75 pixels left the bar hidden. An edge-to-100-pixel gesture showed the bar at 0.404, 1.004, 9.003 and 9.903 seconds and hid it by 10.405 seconds.
- Candidate 2's virtual sleep cycle preserved Ruby's raw 7355 of 7500, actual 0 and power 4 across 177 one-second samples. Its 221-second desktop run had median WM CPU 1.0%, p95 6.0% and median RSS 13.2 MiB. The final installed Ruby binary repeated the virtual negative test with raw and actual 3589 of 7500 and power 0 throughout.
- On the third installed iPad candidate, independent sysfs samples recorded raw/actual/power 1149/1149/0, then 0/0/4, then 1149/1149/0 within 1.476 seconds. A separate wake guard confirmed the WM restored the panel without a manual write. An external operator's slider sweep reached 2047 of 2047 and ended at 74%, raw 1149.
- Ruby's `intel_backlight/bl_power` was read-only for the WM account. The iPad's `20e200080.backlight/bl_power` was writable by `tablet`. A physical external HDMI monitor was unavailable. The nested display exposed one output and one active 1024 × 768 mode.

The [numeric verification record](verification/gpt-6.2-astra-task_breakdown-wtruby-20261128.json) contains per-revision identities and test receipts. The [one-second build/test samples](verification/gpt-6.2-astra-task_breakdown-wtruby-20261128-build-samples.csv) contain aggregate process-group CPU and RSS and system resource context. Raw screenshots, timing, hardware samples and helper logs remain under `.git/gpt-6.2-astra-task_breakdown-wtruby-build/` on Ruby.

## Remaining device checks

The final iPad physical blank/wake and real fullscreen interaction require a quiet interval. An independent Chromium Aquarium session was active during the final rollout. Its GPU process mapped the separate private R62 driver. Preserve that process and the operator's current brightness. The final Ruby physical brightness-only cycle is queued for a quiet interval. Check the verification record for subsequent measured observations.

At 09:42 UTC on 2026-11-28, a separate media/WSI test held the device's existing `/run/lock/meakmcp-ipad-gpu-test.lock`. Its lock-holder PID was 274228, its measured browser PID was 274242 and its private R62 GPU process was 274278. Process identities change between experiments. Inspect the current holder and acquire this existing lock nonblocking before a new physical acceptance pass, then release it after cleanup.
