# Aurora v0.6.4 verification

Published 2026-12-01T17:46:04Z from `281f82b3d3b62f4eda816ddf0002850837030e96`. The tag and all seven downloads were verified anonymously. [Public release](https://github.com/ecooxai/aurora-wm/releases/tag/v0.6.4)

## Source and test scope

The pre-release verification record is dated 2026-12-02 in Asia/Shanghai. The branch started from `3ab7fda6cd10574f44fbf2270d6f494667bc4f90`. Native runtime observations below were made on x86-64. AArch64 hardware testing is outside the recorded coverage.

| Candidate operation | Result | Elapsed | Peak sampled RSS |
| --- | --- | ---: | ---: |
| Cold locked all-target suite | 115 tests passed | 36.499 s | 1743.8 MiB |
| Later all-target suites | 116 and 117 passed | 3.399 s and 2.008 s | 993.5 MiB for the 116-test run |
| Expanded all-target suite | 121 passed | 3.198 s | — |
| Native builds | Clean build, later incremental build, expanded candidate | 118.017 s, 36.901 s, 66.2 s | — |
| Private XInput2 image/video movement and pinch | Passed | 17.711 s | 145.51 MiB |
| Pointer/viewer checks | Passed | 25.008 s | — |
| High-DPI footer harness | Passed. Visual inspection identified a separator requiring a supported glyph. | 12.852 s | — |
| Startup scopes and unattributed listener | Passed | 22.499 s | — |
| Physical-pixel image/video rulers | Passed | 24.017 s | 171.3 MiB |
| Short visual track with longer audio | Correct first and final frames and playback state, paused and playing inputs | 14.999 s | — |
| Start menu, About and live WM re-exec on the private display | Passed | 9.798 s | — |
| Short logout menu | All six actions reachable, dismissible | 7.647 s | — |

The cold test run left at least 30.36 GiB of host RAM available. The private movement suite had 18 one-second namespace samples, median RSS 81.45 MiB and peak observed CPU load of 9.98% of one core. Its longest sample interval was 1.002 s. Peak observed CPU for the pixel and paused-scrub jobs was 26.1% and 19.7% of one core. The paused-scrub job reached 209.4 MiB. These jobs include their private X server, WM, Files, decoder and test harness. Sampled CPU can miss short-lived work between reads.

## Files

The media fixtures included a PNG with a JPEG suffix, a rotated MPEG-4 stream with non-square pixels and AAC, a silent Matroska stream with unavailable stream bitrate, and a color-coded seek fixture. The isolated touch test observed 19 raw starts, 72 updates, 19 ends and two simultaneous contacts. While held, the image moved 43 pixels left and 31 down, and the video moved 43 pixels right and 31 down. Both retained their geometry on release. Pinching changed zoom. A paused 24-second clip showed seconds 16 and 8 at the measured seek positions.

At 100%, a 100-pixel image ruler measured 100 physical pixels and a 40-pixel video ruler measured 40. At 110% they measured 110 and 44 pixels. At GDK scales 1 and 3 the close button had the same 74 × 74 filled pixels within its nominal 76 × 76 control.

With the video paused, the mouse test recorded 18 distinct held preview changes in 1.856 s. Median step latency was 89.5 ms and the maximum was 90.0 ms. A playing-video touch test recorded 18 changes over 1.860 s, with median latency 87.3 ms and maximum 111.4 ms. Neither sweep showed a stale rollback. Audio was muted while held and the video resumed in the correct sections after release. Twenty-one of 25 sampled PCM windows matched the visible section exactly and the rest were within one half-second fixture section. Focus cancellation restored playback state and the owned decoder exited.

The first combined scrub run failed while capturing the next test window after the measured paused case. The touch sweep completed its functional checks before its observer missed the final raw touch-end flush. In the endpoint fixture a one-second video track and three-second audio track retained the final image and displayed the paused play-triangle. The initial harness used the opposite icon reference for that assertion. The corrected endpoint harness passed in 14.999 s. A subsequent live touch regression preserved its functional frame, audio, resume and cancellation checks. A separate fresh-window test verified window ownership and focus, showed fixture sections 6 and 18 during the held contact and observed the viewer exit and its decoder close before release. Raw telemetry recorded the same contact's begin, update and end. The close test passed in 5.9 s.

## Settings and session

The host exposed Intel UHD 620 with DRM nodes and a proprietary NVIDIA GeForce MX110 with no DRM node. A desktop-user read observed 14 Intel clients with 0% on the busiest visible engine. An NVIDIA driver query returned 50% in 0.021 s with its runtime state active throughout. This machine exposed one online mains supply and no battery. Charging and discharging wattage were covered with deterministic inputs. The panel reported an actual brightness of 7500 out of 7500.

A desktop-user inventory attributed 41 of 44 listening rows to visible services, covering two user units and twelve system units. Three rows had no visible match. A deterministic GUI test independently verified User and System scopes, protocol search, and an unattributed UDP listener in the Other view with its port drawn at the right.

The private menu test opened File Manager, opened About, and ran Restart WM with an existing Files client. Xvfb PID 5, WM PID 9, Files PID 44 and client window `0x800000` survived. A new frame was visible after re-exec. A separate short-display run reached and cancelled all six logout actions. The physical host reported XLibre 25.1.11 and its launch path `/opt/aurora-xlibre/25.1.11/bin/Xorg`. The host's local Pacific date remained 2026-12-01 when the Asia/Shanghai project date reached 2026-12-02.



## Final candidate regressions

The original XInput2 movement and pinch suite passed in 17.648 s with 19 contact starts, 72 updates, 19 ends and two simultaneous contacts. The normal pointer/viewer suite passed in 24.747 s and the compact-footer regression passed in 12.2 s. The endpoint regression had 15 one-second private-namespace measurements and reached 187.68 MiB RSS with a sampled CPU lower bound of 19.82% of one core.

An exact-source 1920 × 1080 H.264 Main, 24 fps fixture used two-second keyframe intervals and two B-frames. The bounded run took 10.449 s. A 1.714 s sweep produced 12 visible changes (7.0/s), with the final requested position visible in 140.1 ms and no late stale sections. The three isolated seeks measured 139.2–163.2 ms. At most one owned decoder was sampled and it exited after the viewer closed. The exact-source private About/menu run passed in 9.749 s. About showed Aurora WM 0.6.4 and X.Org 21.1.23 in the fixture. Files showed its v0.6.4 startup badge. The physical server identified as XLibre 25.1.11.

**Final QA assessment: 96/100.** Native viewer input, media details, telemetry, menus, desktop continuity and the release downloads were verified. No physical battery or AArch64 target was available for runtime checks. Scrub latency was measured from software input to observed X11 pixels. Physical touch-to-photon latency was unmeasured.

## Published release

All 121 locked tests passed on the tagged source. Both architectures preserved all three executable hashes on the final incremental build. AArch64 compatibility was checked from the ELF architecture, loader and symbol versions. Native runtime tests ran on x86-64.

The physical WM on `:0` reloaded in place at PID 479947. The retained `:11` WM stayed at PID 411394 with its previous executable mapping. The sessions share a user service manager, so the preview remained on its existing version. All 0 class-bearing clients on `:11` and 14 on `:0` present immediately before installation retained their window identities. Xvfb PID 411386, XLibre PID 479502 and the VPN process PID 480015 retained their start times. Both Intel and NVIDIA passed direct-rendering checks on `:0`. A separate Files process opened its own window on a fresh private Xvfb with the new binary. XRes verified ownership before it closed normally. The existing physical Files process (PID 1021432) and its descendants stayed open. Reopen Files when convenient to use the v0.6.4 viewer in a new process.

| Exact-source operation | Elapsed | Samples | Peak job RSS | Peak job CPU |
| --- | ---: | ---: | ---: | ---: |
| Locked all-target tests | 33.828 s | 35 | 1057.9 MiB | 181.1% |
| Native x86-64 release build | 104.551 s | 106 | 1516.9 MiB | 182.6% |
| AArch64 cross-build | 107.151 s | 109 | 1630.1 MiB | 182.1% |
| x86-64 incremental verification | 0.097 s | 2 | 15.1 MiB | 0.0% |
| AArch64 incremental verification | 0.398 s | 2 | 15.0 MiB | 0.0% |

## Public downloads

| Asset | Bytes | SHA-256 |
| --- | ---: | --- |
| `SHA256SUMS` | 328 | `b63871eb7bcdd62f8e96c5962174ac92e11511a3c18e63939eee1f8671f79995` |
| `aurora-wm-v0.6.4-linux-aarch64.tar.gz` | 11,068,325 | `83ae4dffbea7535753d63d10f6d500bc15362dec21c9ea997f93fffb295f2c77` |
| `aurora-wm-v0.6.4-linux-aarch64.tar.gz.sha256` | 104 | `df45711fcaae4b74414935858f24575fbb00410deee4256e94f5d32a17f452c0` |
| `aurora-wm-v0.6.4-linux-x86_64.tar.gz` | 11,255,584 | `0458f3d7688c2da5afb652f81bce94983309927f007b4be7ffa9f6f0387db168` |
| `aurora-wm-v0.6.4-linux-x86_64.tar.gz.sha256` | 103 | `0fa41a97488df944ad381c101998a4f7563146c580437ea0a25dbf94181ec3d5` |
| `aurora-xlibre-25.1.11-linux-x86_64-v3-glibc2.42.tar.gz` | 5,362,210 | `7b269d933ffbe5534292821c26e4bb6911849f61d0e96fb1274d16da546f81e5` |
| `aurora-xlibre-25.1.11-linux-x86_64-v3-glibc2.42.tar.gz.sha256` | 121 | `b3c999d302b71458f59bbf50bb6b092f1c6487505ae1f7b563dfdc4ab20c2a01` |
