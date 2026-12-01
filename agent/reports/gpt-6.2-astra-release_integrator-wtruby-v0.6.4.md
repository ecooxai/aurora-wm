# Aurora v0.6.4 verification

## Source and test scope

This pre-release record is dated 2026-12-02 in Asia/Shanghai. The branch started from `3ab7fda6cd10574f44fbf2270d6f494667bc4f90`. Native runtime observations below were made on x86-64. AArch64 hardware testing is outside the recorded coverage.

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

The first combined scrub run failed while capturing the next test window after the measured paused case. The touch sweep completed its functional checks before its observer missed the final raw touch-end flush. In the endpoint fixture a one-second video track and three-second audio track retained the final image and displayed the paused play-triangle. The initial harness used the opposite icon reference for that assertion. The corrected endpoint harness passed in 14.999 s. A subsequent live touch regression preserved its functional frame, audio, resume and cancellation checks. The raw-event observer barrier for the last held contact and final regression receipts remain under review.

## Settings and session

The host exposed Intel UHD 620 with DRM nodes and a proprietary NVIDIA GeForce MX110 with no DRM node. A desktop-user read observed 14 Intel clients with 0% on the busiest visible engine. An NVIDIA driver query returned 50% in 0.021 s with its runtime state active throughout. This machine exposed one online mains supply and no battery. Charging and discharging wattage were covered with deterministic inputs. The panel reported an actual brightness of 7500 out of 7500.

A desktop-user inventory attributed 41 of 44 listening rows to visible services, covering two user units and twelve system units. Three rows had no visible match. A deterministic GUI test independently verified User and System scopes, protocol search, and an unattributed UDP listener in the Other view with its port drawn at the right.

The private menu test opened File Manager, opened About, and ran Restart WM with an existing Files client. Xvfb PID 5, WM PID 9, Files PID 44 and client window `0x800000` survived. A new frame was visible after re-exec. A separate short-display run reached and cancelled all six logout actions. The physical host reported XLibre 25.1.11 and its launch path `/opt/aurora-xlibre/25.1.11/bin/Xorg`. The host's local Pacific date remained 2026-12-01 when the Asia/Shanghai project date reached 2026-12-02.

## Release handoff

The final source SHA, exact-source locked tests and two architecture builds, ELF requirements, archive digests, live installation receipts, and public release verification will be recorded after completion. The release uses an existing, independently hashed XLibre 25.1.11 bundle with SHA-256 `7b269d933ffbe5534292821c26e4bb6911849f61d0e96fb1274d16da546f81e5`. The live installation captures current clients, backs up canonical binaries and verifies same-PID WM reloads on `:11` and `:0`.
