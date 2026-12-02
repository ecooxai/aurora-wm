# Aurora WM v0.6.6 verification

Published 2026-12-02T04:46:37Z. The [v0.6.6 release](https://github.com/ecooxai/aurora-wm/releases/tag/v0.6.6) is public and latest. The tag points to `445018ba6c044553617e6e0e149b3f7c834f7959`. All 131 locked tests passed. The source produced verified x86-64 and AArch64 packages. AArch64 verification covered the ELF architecture, loader and glibc symbol requirements. The application runtime checks ran on x86-64. All seven anonymous downloads matched their release manifests.

The physical WM reloaded in place at PID 6085. Its 10 class-bearing clients kept their window identities. The physical X server retained PID 708. The running server was X.Org 21.1.23 at `/usr/lib/Xorg`. Intel UHD Graphics 620 and NVIDIA GeForce MX110 retained direct rendering. The earlier :11 preview was already absent at preflight. Its display remained absent throughout installation. Existing Files processes and their descendants stayed open. A separate disposable Files process opened the verified executable on a fresh authenticated private display.

## CPU clocks and Power layout

Power shows the rounded mean of observed current frequencies for the sampled online logical CPUs. The sampler reads `cpuinfo_avg_freq` or `cpuinfo_cur_freq` and weights each usable policy by its listed affected CPUs. An unreadable CPU list contributes a weight of one. Active `intel_pstate` also supports `scaling_cur_freq`. If the policies provide no usable measurement, the sampler averages the kernel-reported `cpu MHz` entries in `/proc/cpuinfo`. Numeric CPU and GPU clock readouts use MHz.

The Intel Core i5-8250U had eight one-CPU policies. Three samples without added load reported a mean of 3400 MHz. With one bounded low-priority CPU thread the means were 3401, 3400 and 3401 MHz. Existing system load continued in both cases. In the controlled test, equally weighted 400 and 3400 MHz policies produced 1900 MHz at 1%, 10% and 100% utilization.

The native panel at 600 and 432 logical pixels wide rendered identical clock pixels at all three loads. The final painted pixels of the load and both watt readings stayed at x=584 and x=416 respectively. The numeric anchor is 14 logical pixels inside the panel. The active scrollbar hit area begins 13 pixels from the panel’s right edge.

This host had no system battery. A private read-only fixture supplied a 55% discharging pack at 7.2 W and an 80% charging pack at 12.4 W. One used the signed power attribute and one used current times voltage. The UI rendered their magnitudes on separate rows. Both measured zero cases rendered 0.0 W. Missing wattage produced no numeric readout.

At 2× scale the entire Settings panel fit a 640×960 screen at pixel bounds (0, 80, 640, 880). Both watt rows remained visible. Clicking a number preserved the scroll position and clicking the rail scrolled the list. The battery tooltip was ellipsized inside a 624×60 rectangle at (8, 88). The private test exercised the same packaged native executable as the desktop.

## Additional runtime checks

The native tap-to-click suite checked default enablement, user toggling and the saved off choice across a same-PID WM restart and an XInput hierarchy update. It used an INTEGER/8 property and a synthetic click fixture. The x86-64 Files executable was byte-identical across the final WM-only fixes. Its XRender and software-renderer pixel and video seek checks were bound to the released Files digest.

## Installation and recovery

The first guarded installation fully restored the preceding executables before any restart request. A short-lived Chromium worker in the Files process tree exited between snapshots. Linux kept the old WM executable inode mapped after atomic restoration of its original bytes. The recovery accepted only this recorded rollback, verified the original process start time, inode, executable hash, owner, mode and xattrs, and checked the original clients against the new transaction snapshot. Nine negative cases rejected unrelated source, process, receipt, binary, metadata and display changes.

The successful transaction reloaded only the existing WM on display `:0`. It retained the ten recorded window identities, the existing Files PID 7180 and all 31 entries present in its process-tree snapshot, including the VPN process. X.Org 21.1.23 kept PID 708. Intel UHD Graphics 620 and NVIDIA GeForce MX110 both continued to report direct rendering. All three installed executables retained root ownership and mode 0755. The renice helper retained `cap_sys_nice=ep`. A disposable installed Files process used its own authenticated display and closed normally.

## Iteration review

The layout checks exposed an overlapping scrollbar hit region, an oversized battery tooltip and a panel extending past the shortest test screen. The final source corrects all three. The zero-watt check was refined to compare interior glyph pixels because the translucent panel background affected three antialiased pixels. The geometry assertions stayed unchanged. Retrospective engineering scores were 88/100 for the first integrated layout, 93/100 after the scrollbar fix while the shortest screen still exposed two defects, and **97/100** after the geometry fixes, independent review and release verification. The AArch64 checks covered the cross-build, ELF loader and glibc requirements. The battery scenarios were controlled fixtures.

## Timings

| Operation | Elapsed | Resource samples | Peak process-group RSS | Peak sampled CPU |
| --- | ---: | ---: | ---: | ---: |
| tests | 4.444 s | 6 | 387.1 MiB | 111.5% |
| native | 68.363 s | 70 | 674.9 MiB | 104.4% |
| aarch64 | 68.209 s | 70 | 976.1 MiB | 103.8% |
| native-final | 0.203 s | 2 | 15.0 MiB | 0.0% |
| aarch64-final | 0.456 s | 2 | 14.8 MiB | 0.0% |
| package-x86_64 | 2.143 s | 4 | 30.8 MiB | 92.3% |
| package-aarch64 | 1.550 s | 3 | 30.3 MiB | 85.0% |
| fresh-files-smoke | 0.294 s | 2 | 11.2 MiB | 0.0% |
| GUI tap | 6.499 s | 8 | 104.2 MiB | 34.7% |
| GUI power | 4.493 s | 6 | 114.3 MiB | 39.1% |
| GUI viewer | 14.056 s | 16 | 168.9 MiB | 20.9% |
| GUI viewer-sw | 11.592 s | 13 | 165.8 MiB | 28.2% |
| Private Power, 600 px | 60.704 s | 62 | 138.8 MiB | 40.8% |
| Private Power, 432 px | 60.507 s | 62 | 130.9 MiB | 48.4% |
| Private Power, short 2× | 15.263 s | 17 | 144.9 MiB | 41.8% |
| Bounded tooltip capture | 7.445 s | 9 | 144.3 MiB | 45.5% |
| Physical CPU baseline and bounded load | 6.538 s | 8 | 28.6 MiB | 100.0% |
| Recovery validation | 2.499 s | 4 | 26.7 MiB | 37.1% |
| Live installation | 4.064 s | 6 | 83.2 MiB | 36.0% |
| Publisher preflight | 6.245 s | 8 | 70.1 MiB | 15.0% |
| GitHub publication | 89.096 s | 91 | 93.3 MiB | 20.2% |
| Anonymous download verification | 19.908 s | 21 | 28.1 MiB | 5.0% |

## Public downloads

| Asset | Bytes | SHA-256 |
| --- | ---: | --- |
| `SHA256SUMS` | 328 | `ac7816046b203175e1be04eb1663589d001979a09631514b2300a86de236f1d6` |
| `aurora-wm-v0.6.6-linux-aarch64.tar.gz` | 11,072,544 | `27ec79b4e53cc9d8d62adac810b5aa042499f4f97c50c15e87f16ef916d7a922` |
| `aurora-wm-v0.6.6-linux-aarch64.tar.gz.sha256` | 104 | `139499b3023f15c7ec0a23765643abe37a097d448060928e61c3182db7957013` |
| `aurora-wm-v0.6.6-linux-x86_64.tar.gz` | 11,267,124 | `80d4eaeea16512028807af914fb632ec721c26b05bac33560e67d95fbbf88ddf` |
| `aurora-wm-v0.6.6-linux-x86_64.tar.gz.sha256` | 103 | `f0dc7a24d40513cc264bf34e7c353195c06aa522839e8c1fd3492a6b84c7420c` |
| `aurora-xlibre-25.1.11-linux-x86_64-v3-glibc2.42.tar.gz` | 5,362,210 | `7b269d933ffbe5534292821c26e4bb6911849f61d0e96fb1274d16da546f81e5` |
| `aurora-xlibre-25.1.11-linux-x86_64-v3-glibc2.42.tar.gz.sha256` | 121 | `b3c999d302b71458f59bbf50bb6b092f1c6487505ae1f7b563dfdc4ab20c2a01` |
