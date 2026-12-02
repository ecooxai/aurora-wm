# Aurora WM and Files v0.6.6

Aurora WM v0.6.6 fixes current CPU clock sampling, uses MHz for CPU and GPU clocks, reserves a stable utilization column and right-aligns each battery’s watts in the reduced Settings margin. The [v0.6.5 handoff](archive/continue-2026-12-02-v0.6.5.md) records the previous release.

## Installation and verification

Published 2026-12-02T04:46:37Z. The [v0.6.6 release](https://github.com/ecooxai/aurora-wm/releases/tag/v0.6.6) is public and latest. The tag points to `445018ba6c044553617e6e0e149b3f7c834f7959`. All 131 locked tests passed. The source produced verified x86-64 and AArch64 packages. AArch64 verification covered the ELF architecture, loader and glibc symbol requirements. The application runtime checks ran on x86-64. All seven anonymous downloads matched their release manifests.

The physical WM reloaded in place at PID 6085. Its 10 class-bearing clients kept their window identities. The physical X server retained PID 708. The running server was X.Org 21.1.23 at `/usr/lib/Xorg`. Intel UHD Graphics 620 and NVIDIA GeForce MX110 retained direct rendering. The earlier :11 preview was already absent at preflight. Its display remained absent throughout installation. Existing Files processes and their descendants stayed open. A separate disposable Files process opened the verified executable on a fresh authenticated private display.

The [verification report](reports/gpt-6.2-astra-tap_input-wtruby-v0.6.6-verification.md) records runtime checks, timings and all seven downloaded asset hashes.

The final x86-64 WM stayed at PID 6085 and the X.Org 21.1.23 server stayed at PID 708. A guard restored the preceding binaries before the first attempt could request a restart. The successful retry validated that specific restored inode, preserved every current client and reloaded only the physical WM. The verification report records the independent negative tests and the actual successful release checks.
