# Aurora XDND correction and final iPad handoff

Iteration 3 addressed a filename-identity defect discovered by the external GTK drop audit after the Power, zoom and Alt-Tab verification. Files previously put raw reserved characters into a file URI. GTK resolved `Ocean#Blue.txt` as `Ocean` and treated the literal `%20` in `Ocean%20Blue.txt` as a space. The WM's previous receiver decoded UTF-8 byte sequences into separate characters.

Both binaries use the same local-file URI implementation in frozen source `0a7e67b234abad5d2a14fc2c1eb6d033e6733648`. It encodes pathname bytes exactly once, keeps path separators and the symlink spelling, and terminates each URI-list entry with CRLF. The receiver recognizes local absolute file URIs and decodes individual records to Unix pathname bytes. It skips invalid or remote records without changing a valid neighboring record. No dependency was added.

The two shared test cases run in each executable. They cover literal percent and hash, Unicode, non-UTF-8 bytes, controls in filenames, relative pathname expansion, symlink spelling, localhost, per-record CRLF parsing, malformed encodings and authority restrictions. The independent GTK interoperability report contains the actual external-client results. The earlier WM/Power/zoom report retains the measurements for those features. The new source changes only local file-URI handling and its selection handlers.

| Frozen-source gate | Elapsed | Peak sampled group RSS | Result |
|---|---:|---:|---|
| Locked all-target test suite | 6.281 s | 1010.21 MiB | 68 Files and 74 WM, 142 executions passed |
| Native release, both binaries | 127.921 s | 1058.64 MiB | x86-64 verified |
| Cross release, both binaries | 143.495 s | 1181.20 MiB | AArch64 verified |
| Actual Files drag to native GTK | 21.700 s | See private GTK report | Seven cases passed, exact URI bytes, decoded identity, content and inode |
| Actual GTK drag to WM | 10.389 s | See private GTK report | Exact destination names and content for all seven records, local-host acceptance and remote-host rejection |

| Component | Native x86-64 SHA-256 | iPad AArch64 SHA-256 |
|---|---|---|
| WM | ca32559e14f0d92d3b59ddb183220ce034573699780b83563f723e755a7120d5 | b7769035e9734fed9214f3b6ed3d86f82be674370ca01bd801958a6dd7a50a96 |
| Files | b5c3176e5438fb1ac0d0c38798067c06e2c896f71bfb8c113036f2eb57302967 | 878d9d8cb54a45a134165893f94ba29f1997234323765fe7bbb89ce102214f9c |

One-second samples cover each build, each test and the physical transactions. No individual gate exceeded five minutes.

## Final physical iPad receipt

The two-binary transaction took 8.526 seconds, including the six-second preflight. It used the shared device test lock, continuous physical-input detection, fresh process/window inventory, independent backups, verified atomic replacement and a WM-only restart. No physical input was observed. Chromium had appeared earlier in the broader user-active interval. Its earlier window was absent from the actual preinstallation inventory. The four windows present in that inventory, their mapped process identities and any existing Files descendants were preserved.

| Component | Final state |
|---|---|
| Xorg | Same PID 1109, start tick 8861 |
| WM | Same PID 1112, start tick 8888, final ARM digest above |
| Frontmost ordinary Files | PID 61895, start tick 5091842, XID 0x1200000, final ARM digest above |
| User-facing folder | /home/tablet/Desktop/testgpu |
| Preserved older Files | PIDs 55697 and 56184 retained their 788f6dd6… mappings; PID 59621 retained ba21c3ab… |
| Preserved original XIDs | 0x1000000, 0xc00000, 0x600000, 0x800001 |
| Independent rollback | /root/gpt-6.2-astra-wm_audit_high-wtruby-uri-rollback-20261202T171251981053Z |
| Final receipt | /root/gpt-6.2-astra-wm_audit_high-wtruby-frequency-zoom-staging/uri-delivery-20261202T171321060767Z/receipt.json |

On the final 2× Power panel, CPU “Set 425 MHz” appeared to the left of “12%”, and GPU “Set 378 MHz” appeared to the left of “Sleeping”. GPU reads around every capture were 378000000 Hz with a suspended runtime state. The CPU sample is asynchronous. The shell reads surrounding these particular captures were 2244000 kHz, while an independent ordinary-user four-second sampler recorded 425000 kHz on 72 of 81 reads, along with seven other operating points. The earlier accepted panel screenshot directly matched its simultaneous 2244000 kHz brackets.

A final ordinary-image smoke test took 7.704 seconds. The calibrated ruler paused at 100%, resumed at 110% on continued input, and responded to explicit 100% and a keyboard zoom. Full current-feature landmark acceptance for image and video is in the previous report. The final ordinary Files window was frontmost when its maps, original clients and cleanup were verified. There were no remaining tester-owned real-display viewers, decoders, monitors or test locks, and the temporary readable media fixture was removed.

Over nine full one-second intervals, final WM CPU averaged 0.00% of one core with 25.03 MiB RSS. The new ordinary Files averaged 0.67% with 8.09 MiB RSS. The four Files processes combined averaged 1.11% with 31.22 MiB RSS. System CPU averaged 4.46%, and MemAvailable remained at or above 1220.30 MiB. These are short settled observations on a user-active tablet. They do not establish long-run memory behavior or prove a performance improvement over the historical baseline.

**Iteration 3 assessment: 96/100.** Exact filenames and payloads now survive actual native GTK drops in both directions, all 142 locked test executions passed, and the corrected binaries are mapped on the real iPad. The earlier report's limitations remain, including current end-to-end XI2 and human-finger verification, full hardware transitions, external-app coverage and long-duration measurements.
