# Aurora WM v0.6.3 release verification

Published 2026-12-01 from [`f2377b88ac915a1c7e83d608d78b4023143cff84`](https://github.com/ecooxai/aurora-wm/tree/f2377b88ac915a1c7e83d608d78b4023143cff84). The [public release](https://github.com/ecooxai/aurora-wm/releases/tag/v0.6.3) is GitHub's latest release. An unauthenticated request independently verified its status and the sizes and SHA-256 values for all seven assets.

## Downloads

| Archive | Bytes | SHA-256 |
|---|---:|---|
| `aurora-wm-v0.6.3-linux-aarch64.tar.gz` | 11,031,973 | `710c56daff49d5b2ccdfeb33ce1115290c9719abf0cb2bb2261b0943e1057bf2` |
| `aurora-wm-v0.6.3-linux-x86_64.tar.gz` | 11,224,637 | `f41d29520127fc009001ee6d75c0a48417529515d1522f00f288e59a7643e633` |
| `aurora-xlibre-25.1.11-linux-x86_64-v3-glibc2.42.tar.gz` | 5,362,210 | `7b269d933ffbe5534292821c26e4bb6911849f61d0e96fb1274d16da546f81e5` |

The native x86-64 applications require glibc 2.43. The AArch64 applications require glibc 2.30. The separate XLibre 25.1.11 archive requires x86-64-v3 and glibc 2.42 and matches the public v0.6.2 archive byte for byte. Each Aurora archive contains its source revision, per-binary ELF and dependency data, build receipts, an extracted-file manifest, the installer and session launchers.

## User-visible checks

- The earlier Files branch was already an ancestor of main. The new feature branch started at `d73c0df` and reached the release source through two commits. Main integrated it by fast-forward.
- Files opens at 500 logical pixels when space permits. The Files and WM startup versions disappear after three seconds. Independent tests covered normal and narrow layouts, Files in the running-app UI, and viewer menu, maximize and close controls.
- In the private Xorg touchscreen test, a separate raw-only XI2 client counted 10 contact starts, 52 updates and 10 contact ends. Independent image grid measurements showed 50 and 40 pixels for a 100-pixel ruler. A 40-pixel video ruler measured 72 pixels at 180%. With the corner overlay hidden and the video paused, a tap at 70% and drag to 35% showed seconds 16 and 8 in a 24-second color-coded clip.
- A clocked private PipeWire/Pulse monitor captured 200 Hz from the first test section (RMS 2953), zero RMS during pause and a paused seek, and 340 Hz from the sought eighth second (RMS 2950). The sandbox had no access to a physical sound device or a host audio socket.
- At the standard decode tier, a 1080p/30 source produced 59 frames in two seconds. A paused Full-HD upgrade preserved 1250 ms media time and returned a frame in 145 ms. Ten repeated upgrade hints kept that frame. After resuming, 42 Full-HD frames arrived over 1.5 seconds with at most one owned decoder. An additional optimized native viewer smoke test observed FFmpeg switch from 1280×720 to 1920×1080. Actual X11 pixels remained stable during pause and changed after resuming with no X rendering error.
- Ten external-player scenarios exercised browser-launched and direct viewers in playing and paused states. Missing or broken players left the embedded viewer available with actionable guidance. Both successful test players independently enumerated the owner process's children and found zero old FFmpeg decoders when they started.
- FFmpeg 8.1.2 supplied ffprobe, video decoding and optional PulseAudio/ALSA output in the native runtime tests. The public packages contain Aurora's binaries and metadata. AArch64 verification consisted of a cross-build, ELF and dependency inspection and archive validation. Physical touch hardware, ARM execution and a physical speaker were outside these particular tests.

## Build, installation and publication

All 102 locked tests passed (48 Files, 54 WM). Exact-source incremental release builds preserved all six x86-64 and AArch64 binary hashes.

| Gate | Elapsed | Peak sampled CPU | Peak tree RSS |
|---|---:|---:|---:|
| Locked all-target tests | 2.089 s | 2.9% | 39.9 MiB |
| Native optimized build | 43.226 s | 99.3% | 521.0 MiB |
| AArch64 optimized cross-build | 79.583 s | 184.4% | 1276.2 MiB |
| Native exact-source incremental build | 1.061 s | 6.8% | 20.7 MiB |
| ARM exact-source incremental build | 1.094 s | 0.9% | 4.7 MiB |
| Optimized native Full-HD GUI | 7.344 s | 34.0% | 308.5 MiB |
| Package and archive audits | 6.354 s | 94.2% | 58.0 MiB |
| Atomic install and live verification | 4.230 s | 33.5% | 25.2 MiB |
| GitHub draft and upload | 33.390 s | 9.4% | 52.5 MiB |
| Remote draft audit | 7.290 s | 1.0% | 68.0 MiB |
| Publication and public audit | 9.374 s | 1.9% | 69.8 MiB |

CPU percentages can exceed 100% for a multithreaded process tree. RSS sums sampled resident memory across the tree and can count shared pages more than once. The resource monitor sampled once per second. No recorded build or test took five minutes.

The ordinary desktop account installed the verified native archive with atomic executable replacement and independent rollback copies. The existing WMs re-executed in the same processes on `:11` (PID 411394) and `:0` (PID 479947). The fresh `:0` baseline contained 12 class-bearing X window IDs. Each survived with its original identity. XLibre PID 479502, Xvfb PID 411386, Hiddify PID 480015, and existing Files PID 480321 were preserved. Existing Files descendants and TTY identities were checked, as were the active display and VPN services. A disposable Files instance from the new executable mapped on `:11`. Intel UHD 620 and NVIDIA GeForce MX110 each reported direct rendering on `:0`.

## Iteration assessments

| Checkpoint | Score | Evidence and correction |
|---|---:|---|
| Lightweight decoder transition | 83/100 | Replaced the initial media-library experiment with the system FFmpeg tools already used by Aurora. |
| Native input, rendering and compatibility | 95/100 | Verified the source-based zoom scale, real XI2 path, clocked audio, paced decoding and the adaptive Full-HD tier. Independent review then found a missing-player handoff failure. |
| External handoff and published release | 97/100 | Preserved the viewer and playback state on failed external launch, verified owned-decoder cleanup, built both architectures and installed and published the audited source. |

These are engineering assessments. The package compatibility and hardware coverage above define what was measured.

## Local validation records

The final build, live-install and publication records are under `.git/aurora-release-v0.6.3/`. Original per-second samples for development and GUI runs are under `.git/aurora-files-touch-qa/`, `.git/aurora-ffmpeg-backend-qa/`, `.git/gpt-6.2-astra-wm_chrome-v0.6.3/` and `.git/gpt-6.2-astra-media_input-v0.6.3/`. The release archive manifests preserve the exact-source build receipts and SHA-256 hashes.

<details>
<summary>Development test and build timings, including recoverable failures</summary>

| Scope | Recorded run | Exit | Elapsed |
|---|---|---:|---:|
| WM | `ewmh-gui` | 0 | 3.079 s |
| WM | `ewmh-probe-build` | 0 | 1.038 s |
| WM | `fixture-xterm-gui` | 1 | 9.154 s |
| WM | `gui` | 0 | 6.112 s |
| WM | `probe-build` | 0 | 1.033 s |
| WM | `wm-ewmh-release` | 0 | 55.016 s |
| WM | `wm-release` | 0 | 54.845 s |
| WM | `wm-tests` | 0 | 4.074 s |
| Files | `compile1` | 0 | 2.047 s |
| Files | `direct-final` | 0 | 72.516 s |
| Files | `direct-tiered` | 1 | 4.119 s |
| Files | `external-handoff` | 0 | 51.384 s |
| Files | `ffmpeg-build1` | 0 | 3.105 s |
| Files | `ffmpeg-final-build` | 0 | 2.064 s |
| Files | `ffmpeg-gui-normal` | 0 | 17.345 s |
| Files | `ffmpeg-test1` | 0 | 2.059 s |
| Files | `final-quick-close` | 0 | 8.194 s |
| Files | `fixture2` | 0 | 1.032 s |
| Files | `fixtures` | 1 | 1.032 s |
| Files | `gui-build1` | 0 | 4.102 s |
| Files | `gui-final-normal` | 0 | 17.342 s |
| Files | `gui1` | 1 | 4.085 s |
| Files | `gui2` | 0 | 17.310 s |
| Files | `handoff-build-final` | 0 | 3.110 s |
| Files | `handoff-build` | 0 | 4.254 s |
| Files | `handoff-test` | 0 | 2.152 s |
| Files | `narrow-managed` | 0 | 21.473 s |
| Files | `narrow-tiered` | 1 | 7.194 s |
| Files | `preview11-final` | 0 | 5.127 s |
| Files | `tiered-files-build` | 0 | 2.092 s |
| Files | `tiered-files-test` | 0 | 2.065 s |
| Files | `v063-files-build` | 0 | 4.098 s |
| Files | `v063-files-test` | 0 | 3.078 s |
| Input | `namespace-server` | 1 | 1.041 s |
| Input | `namespace-software` | 0 | 1.040 s |
| Input | `real-xi2-1` | 0 | 11.229 s |
| Input | `real-xi2-ffmpeg-paced` | 1 | 6.148 s |
| Input | `real-xi2-ffmpeg-paced-final` | 0 | 11.257 s |
| Input | `real-xi2-final` | 0 | 11.237 s |
| Input | `real-xi2-v063-freeze` | 0 | 11.257 s |
| Input | `trace-build` | 0 | 1.039 s |
| FFmpeg | `audio-compile` | 0 | 1.045 s |
| FFmpeg | `audio-compile-long` | 0 | 1.044 s |
| FFmpeg | `coded-seeks` | 0 | 3.082 s |
| FFmpeg | `coded-seeks-paced` | 0 | 5.129 s |
| FFmpeg | `compile` | 0 | 1.043 s |
| FFmpeg | `compile-paced` | 0 | 1.043 s |
| FFmpeg | `decode-native1080` | 0 | 3.087 s |
| FFmpeg | `decode1080` | 0 | 3.083 s |
| FFmpeg | `final-probe-build` | 0 | 1.045 s |
| FFmpeg | `fixture-audio` | 0 | 1.043 s |
| FFmpeg | `fixture1080` | 0 | 1.043 s |
| FFmpeg | `invalid` | 0 | 1.042 s |
| FFmpeg | `isolated-audio` | 101 | 2.065 s |
| FFmpeg | `isolated-audio-long` | 101 | 5.127 s |
| FFmpeg | `isolated-pulse` | 1 | 1.045 s |
| FFmpeg | `isolated-pulse-final` | 0 | 4.114 s |
| FFmpeg | `isolated-pulse-sink` | 0 | 4.111 s |
| FFmpeg | `missing-tools` | 0 | 0.021 s |
| FFmpeg | `native1080-compile` | 0 | 1.047 s |
| FFmpeg | `pulse-compile` | 0 | 1.046 s |
| FFmpeg | `pulse-final-build` | 0 | 1.045 s |
| FFmpeg | `tier-transition` | 0 | 3.096 s |
| Intermediate build | `native` | 0 | 34.784 s |
| Intermediate build | `tests` | 0 | 6.163 s |

</details>
