# Power clocks and media zoom verification

## Source and platform

Branch `gpt-6.2-astra-power_impl-frequency-zoom-audit` started at clean commit `0089a987b3536f58b3c3e1c484b32fb2fbfd0fc2`. Commit `d169f1d0d195014eb3ab44ab5dbc40d6a70f6d3a` implements the changes. Commit `351ea6b262c8994ad0a30779c840b21f90aca767` updates the selected-rate legend for systems reporting only a CPU clock. Both code paths received independent source review. The [function matrix](gpt-6.2-astra-audit_plan_high-wtruby-function-matrix.md) distinguishes proposed checks from completed verification.

The device's settings renderer already had a dedicated, right-aligned clock column. Collection omitted both iPad clocks. As the ordinary `tablet` user, the Apple CPU policy exposed `756000` kHz through `scaling_cur_freq`, while `cpuinfo_cur_freq` was restricted to root. The `powervr` DRM device with compatible string `apple,t8010-gpu` exposed `378000000` Hz from its own devfreq `cur_freq` node. These values are preflight samples and can change with load.

The kernel CPU policy can report its selected operating point. This GPU's devfreq profile provides a target and status callback, with no direct clock read-back callback. Its `cur_freq` therefore reports the last selected rate and can persist when the GPU enters runtime suspend. Aurora prefixes these readings with `Set`, retains direct observed readings where available, and leaves GPU usage or power state independent. The implementation does not read a maximum clock, elevate privileges, or wake a suspended GPU to sample its clocks. Clock readings remain to the left of utilization or state, and battery wattage retains its existing alignment. GPU load is shown only when the driver or a supported measurement reports it.

The image and video viewers now clamp continuous zoom at each whole positive source-pixel magnification crossed in either direction. The three-second monotonic pause begins on arrival. Further same-direction input holds the view and refreshes the one-second percentage display. Expiry alone leaves the view in place. Fit, original size and deliberate direction reversal have explicit behavior. Tests cover the exact time boundary, consumed pinch movement, source-scale geometry and unchanged content during held-input feedback.

## Initial frozen-source gates at `351ea6b`

| Gate | Elapsed | Outcome |
|---|---:|---|
| Locked all-target Rust tests | 3.026 s | 138 passed |
| Native release build | 94.575 s | Passed |
| ARM64 release build | 93.034 s | Passed |
| Frozen-source ARM64 recheck | 0.665 s | Passed |

The physical and private-display results for this stage are recorded in the linked reports below.

## Filesystem boundary

Same-filesystem Trash cancellation and confirmation passed with disposable files. The confirmed move preserved the exact contents and created the matching recoverable `.trashinfo` entry. A cross-filesystem move into the configured Trash is **unsupported**. The forced cross-volume fixture displayed `Could not move to Trash: Invalid cross-device link (os error 18)`, left the original file intact and left no orphaned Trash contents or metadata. The error and preservation checks passed. The cross-volume move did not complete.

## Alt+Tab defect found during the audit

On the private X display, the active X window ID failed to change from xterm to Files with an unmerged dock in both switching directions. A merged dock switched correctly. The help text promises that Alt+Tab switches running apps. The separate dock has a pinned Files launcher and intentionally omits duplicate Files task icons. Keyboard switching had inherited that presentation filter.

Peer-reviewed commit `1413545f37395e30910ad7ac273a9a272b7b506e` uses the sorted active-workspace client list for keyboard switching. The dock applies its existing duplicate-icon rule to that list. The change preserves workspace membership, focus-history traversal, ordering, and minimized-window handling. The corrected binary passed the private switching checks in both dock layouts.

## Alt+Tab correction gates at `1413545`

| Verification | Elapsed | One-second monitor samples | Peak process-group RSS | Result |
|---|---:|---:|---:|---|
| Locked all-target Rust tests | 4.271 s | 6 | 565.18 MiB | 138 passed |
| Native release build | 101.856 s | 103 | 690.52 MiB | Passed |
| ARM64 release build | 88.261 s | 90 | 936.34 MiB | Passed |
| Private mixed-client switching, merged dock | 2.397 s | 4 | 5.92 MiB | Passed |
| Private mixed-client switching, separate dock | 2.977 s | 4 | 5.92 MiB | Passed |

The build monitor includes a final boundary sample. Its process-group RSS measures the build or harness process group; the WM itself is measured separately in the runtime checks.

| Binary | SHA-256 |
|---|---|
| Native WM | `ef8d4f39f48b355de6eb90e7fc97cddb8d22aff8b75df6872d921b9ae9908362` |
| Native Files | `a55aacdaf21db2cb0ede08a79e7afd51a74b409b1705474b0e5b9a6a57805087` |
| ARM64 WM | `b903b7d190872c9d1da8bcca3b45c41f672e828827b66bda4c54e48cd4858a81` |
| ARM64 Files | `ba21c3ab9cc0d2daf96518652df1e97e33b2eb31562193d532af7f74cad5285d` |

## Files drag-and-drop defect found during the audit

The independent GTK drop target received an unescaped space. GIO recovered that name, but interpreted the `#` in `Ocean#Blue.txt` as a fragment and interpreted the literal `%20` in `Ocean%20Blue.txt` as a space. Both cases selected the wrong destination path. The [original drop and picker evidence](gpt-6.2-astra-ui_function_high-wtruby-picker-xdnd.md) preserves those observations.

Peer-reviewed source `0a7e67b234abad5d2a14fc2c1eb6d033e6733648` shares a local-file URI implementation between the WM and Files. Each producer preserves Unix path bytes, escapes filename characters and emits the CRLF required by the list format. The receiver decodes once, supports both local URI spellings and localhost, and skips malformed records independently. Symlink names are preserved. The tests cover spaces, `#`, `?`, literal `%20`, UTF-8, arbitrary Unix bytes and unusable URI records. The URI scheme and percent-encoding rules are documented in [RFC 8089](https://www.rfc-editor.org/rfc/rfc8089#section-2) and [RFC 3986](https://www.rfc-editor.org/rfc/rfc3986#section-2).

## Final URI-correction gates at `0a7e67b`

| Gate | Elapsed | Result |
|---|---:|---|
| Locked all-target tests | 6.281 s | 142 passed |
| Native release, WM and Files | 127.921 s | Passed |
| AArch64 release, WM and Files | 143.495 s | Passed |
| Seven Files-to-GTK drags | 21.700 s | All passed, including exact wire bytes, receiver path, file contents and inode |
| Three grouped GTK-to-WM checks | 10.389 s | All passed, including exact received paths and local authority validation |

The [final external transfer report](gpt-6.2-astra-ui_function_high-wtruby-xdnd-correction.md) records the seven filenames and the incoming cases. The [Settings, Files, terminal and clipboard audit](gpt-6.2-astra-ui_function_high-wtruby-audit.md) records the earlier broad checks, including intercepted hardware or session commands and the Trash limitation. The [physical desktop and window-management report](gpt-6.2-astra-wm_audit_high-wtruby-frequency-zoom-verification.md) records the Power, zoom and Alt+Tab iterations before the URI correction.

## Delivered state and assessment

The [final physical delivery receipt](gpt-6.2-astra-wm_audit_high-wtruby-uri-final-verification.md) verifies the running WM and the fresh Files process against the ARM64 build, the retained clients, the rollback location and the final one-second resource observations. On the final 2× panel, CPU `Set 425 MHz` preceded `12%`, and GPU `Set 378 MHz` preceded `Sleeping`. The CPU rate varied between independent samples. In a previous accepted capture the CPU's `2244 MHz` reading matched its bracketing driver samples.

Iteration 1 scored **90/100** when the WM audit exposed Files exclusion from Alt+Tab. Iteration 2 scored **96/100 for the verified WM/Power/zoom scope** after keyboard switching passed on the tablet and both dock layouts. The wider external drag audit then exposed separate filename failures. Iteration 3 scored **96/100 overall** after the shared URI correction, 142 locked tests, all ten final native transfer cases, and the final guarded iPad installation.

Current end-to-end XI2 pinch and manual finger gestures were not exercised. The deterministic gesture tests passed. Session-ending and disruptive network commands were intercepted privately. Actual external display combinations, all third-party applications and long-duration device performance were outside the measured coverage. No accepted individual build or test gate exceeded five minutes. Historical failed cases and their successful replacements are linked to the appropriate binary versions.
