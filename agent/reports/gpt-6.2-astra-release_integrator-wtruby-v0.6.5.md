# Aurora WM v0.6.5 verification

Published 2026-12-02T03:22:01Z. The [v0.6.5 release](https://github.com/ecooxai/aurora-wm/releases/tag/v0.6.5) is public and latest. The tag points to `7ef08ab2f9dac7c57873a14dee88f9d0a2a014b8`. All 126 locked tests passed. The source produced verified x86-64 and AArch64 packages. AArch64 verification covered the ELF architecture, loader and glibc symbol requirements. The application runtime checks ran on x86-64. All seven anonymous downloads matched their release manifests.

The physical WM reloaded in place at PID 6085. Its 7 class-bearing clients kept their window identities. The physical X server retained PID 708. The physical server reported X.Org 21.1.23 (The X.Org Foundation, vendor release 12101023), with executable `/usr/lib/Xorg`. Intel UHD Graphics 620 (KBL GT2) and NVIDIA GeForce MX110 both retained direct rendering. The earlier :11 preview was already absent at preflight. Its display remained absent throughout installation. Files PID 7180 and its existing descendants stayed open. A separate disposable Files process opened the verified executable on a fresh authenticated private display.

## Runtime checks

An XInput fixture exposed an INTEGER/8 tapping property. The missing configuration enabled tapping, the UI wrote both the off and on choices, and the saved off choice survived same-PID restart and an XInput hierarchy update. An ordinary mouse retained its original property list. The test client received a quick button press and release. On the physical CUST0001 touchpad, the driver reported tapping enabled before and after the reload, a default of off, and button mapping 1–7. Physical finger recognition remains unverified.

PNG and FFV1 fixtures used known colors and a 16-source-pixel ruler. The suites checked XRender and the renderer used when XRender is unavailable, full-window Fit, 100% zoom, half-opacity backgrounds, controls hidden after a second body click, single-click More restoration, short windows and stable paused exposures. Held video seeks produced the latest preview without PCM output. Releasing the seek respected the previous playback state.

The Power panel was checked in a 432-pixel-wide window using actual CPU policy readings and awake GPU telemetry. The final screenshot showed Intel at 300 MHz and 0% with a legible GPU* estimate label, NVIDIA at 1.01 GHz and 72%, and CPU at 3.40 GHz and 28%. An ordinary-user read-only Intel render handle supplied an idle engine counter. An earlier capture with no visible client counter displayed the available Intel clock and an unavailable load. The right-aligned values remained inside the window.

## Iterations

These retrospective engineering scores reflect implementation and verification coverage. Test counts and measured timings are listed separately.

| Iteration | Score | Change and verification |
| --- | ---: | --- |
| 1 | 80/100 | A 26.873 s cold build found that the X11 Rectangle type lacks PartialEq. Comparing the four geometry fields explicitly fixed compilation. The local 126-test rerun took 3.520 s and the native build took 62.065 s. |
| 2 | 92/100 | Measured video scanlines distinguished the 30/32-pixel Fit stripe from the one-pixel dark edges. A saturated fixture stripe preserved the original Fit bounds and added a 100% position check. A physical-host screenshot then exposed a missing estimate glyph in the bundled proportional font. |
| 3 | 96/100 | The ASCII asterisk rendered in both the Power label and legend. Both architecture builds, all 126 tests, all four private GUI cases, the physical reload and the seven anonymous release downloads passed. |

## Timings

| Operation | Elapsed | Resource samples | Peak process-group RSS | Peak sampled CPU |
| --- | ---: | ---: | ---: | ---: |
| tests | 1.949 s | 3 | 471.5 MiB | 104.0% |
| native | 56.846 s | 58 | 725.8 MiB | 103.0% |
| aarch64 | 71.705 s | 73 | 996.8 MiB | 103.0% |
| native-final | 0.099 s | 2 | 14.9 MiB | 0.0% |
| aarch64-final | 0.396 s | 2 | 14.8 MiB | 0.0% |
| package-x86_64 | 1.993 s | 3 | 30.7 MiB | 83.6% |
| package-aarch64 | 1.553 s | 3 | 30.5 MiB | 86.9% |
| fresh-files-smoke | 0.295 s | 2 | 11.5 MiB | 0.0% |
| GUI tap | 5.894 s | 7 | 112.6 MiB | 42.2% |
| GUI power | 8.200 s | 10 | 100.1 MiB | 39.3% |
| GUI viewer | 14.296 s | 16 | 167.2 MiB | 28.0% |
| GUI viewer-sw | 11.150 s | 13 | 165.5 MiB | 22.0% |
| Native installation and physical WM reload | 3.843 s | 5 | 36.1 MiB | 29.0% |
| GitHub publication | 97.193 s | 99 | 91.8 MiB | 12.0% |
| Anonymous public download verification | 22.392 s | 24 | 28.1 MiB | 6.0% |

## Public downloads

| Asset | Bytes | SHA-256 |
| --- | ---: | --- |
| `SHA256SUMS` | 328 | `36c8530af768fda3be15f01ad2064dc9e4a45e5e9178332644c0eacb59791bde` |
| `aurora-wm-v0.6.5-linux-aarch64.tar.gz` | 11,066,903 | `51502f26166007d25e804f51d83f22830ccfdfbb6f27502f2a79ff38dcff9b5b` |
| `aurora-wm-v0.6.5-linux-aarch64.tar.gz.sha256` | 104 | `ebbff4b36df707592536cce3676b3c0343e9146b1727018ec9d77ef02d20e41f` |
| `aurora-wm-v0.6.5-linux-x86_64.tar.gz` | 11,266,012 | `f79feac789692cadc9c934d15926e0df388410d45f74ed175e6be88766081eb9` |
| `aurora-wm-v0.6.5-linux-x86_64.tar.gz.sha256` | 103 | `31164acf46c233f900536aad62a5473e45f30a8edbb2946a32f64ada49228125` |
| `aurora-xlibre-25.1.11-linux-x86_64-v3-glibc2.42.tar.gz` | 5,362,210 | `7b269d933ffbe5534292821c26e4bb6911849f61d0e96fb1274d16da546f81e5` |
| `aurora-xlibre-25.1.11-linux-x86_64-v3-glibc2.42.tar.gz.sha256` | 121 | `b3c999d302b71458f59bbf50bb6b092f1c6487505ae1f7b563dfdc4ab20c2a01` |
