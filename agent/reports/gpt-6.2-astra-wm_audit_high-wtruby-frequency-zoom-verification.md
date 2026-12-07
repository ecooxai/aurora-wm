# Aurora WM Power clocks, media zoom stops and desktop regression verification

The iPad is running final WM source `1413545f37395e30910ad7ac273a9a272b7b506e` on display `:0`. Files is byte-identical to the accepted build from `351ea6b262c8994ad0a30779c840b21f90aca767`. The change from that commit fixed an independently reproduced Alt-Tab defect. The final ordinary Files window is PID 59621, start tick 4893446, XID `0x1000000`, frontmost at `/home/tablet/Desktop/testgpu` at final receipt.

## Functional evidence

| Scope | Result and observation |
|---|---|
| Physical Power, scale 2 | Three captures bracketed the same ordinary-user sysfs readings of 2244000 kHz CPU and 378000000 Hz GPU. The panel showed “Set 2244 MHz” left of “2%” and “Set 378 MHz” left of “Sleeping”. GPU runtime was suspended throughout. Earlier preflight observed a 756000 kHz CPU OPP. |
| Physical image and video | A 40-source-pixel ruler measured 100%, 200% and 300% stops. Continued wheel input held each boundary. Waiting past expiry without input caused no movement. A fresh input produced 110%, 210% or 310%. The reverse 300% stop held before proceeding to 290%. Paused video also passed. |
| Ordinary Files media windows | With uninterrupted approximately 20 Hz wheel input, ordinary image/video still showed 100% at 2.945/2.941 s and progressed to 120% by 3.092/3.093 s. Keyboard zoom shared the hold, and explicit 100% followed by keyboard zoom reached 110%. The compact transient image test ran within its intentional one-minute lifetime. |
| WM focus, geometry and client state | Private real clients passed focus publication, titlebar drag, held-corner resize, minimize/restore, titlebar maximize/restore, EWMH fullscreen plus restore, sticky windows, workspace switching and close. A normal physical Files window maximized from 1080×1000 to 1504×1776 and restored to its exact original geometry. |
| Alt-Tab | Initially two ordinary xterms cycled, but separate-dock mode skipped Files. With exactly one Files and one xterm, both shortcuts remained on the xterm. The same pair cycled in merged mode. Final build passed forward/reverse, minimized Files restoration, workspace exclusion after clearing the app's default sticky flag, and sticky inclusion on the other workspace in both modes. The separate pinned Files launcher retained its 194-pixel, four-slot dock with one ordinary task and reused the existing Files window. Physical mixed-client forward/reverse went `0x1200001 → 0x1000000 → 0x1200001`. |
| Workspace and task menus | A genuine long press added and removed an empty workspace, with EWMH count 2 → 3 → 2. A disposable xterm's Low priority changed its nice value to +10, Restart replaced its PID, and Force close removed its window. |
| Keyboard, screenshot and recording | Private keyboard toggled on and off. A real rectangle drag produced the expected PNG dimensions. A 2.750 s screen recording produced H.264 1280×900 and AAC streams, and FFmpeg decoded a frame. Audio devices were a private PipeWire sink/monitor and remapped microphone. |
| Session and network | All six session confirmations opened and cancelled. Confirmed private Restart WM re-executed the same process and preserved clients. Test shims intercepted the exact commands for logout, soft reboot, reboot, suspend, shutdown and network restart. No real power-state or network-link transition was invoked. |

The current locked suite passed `pinch_consumes_motion_at_a_stop_and_reverses_from_current_span`, `pinch_is_stepped_and_never_becomes_a_tap`, and `secondary_contact_does_not_take_over_a_seek`. Historical releases exercised the XI2 input transport on a virtual touchscreen, but its prior bounded runner was absent from the present worktrees and temporary directories. There was no current end-to-end XI2 or manual finger test.

The full Settings, folder, picker, clipboard and embedded-terminal audit is reported separately by `ui_function_high`. This table labels real operations and intercepted operations separately. The work does not establish measured frame-to-photon latency, long-duration battery impact, or behavior on all GPUs and output combinations.

## Resource measurements and gates

All builds and runtime checks recorded timings and CPU/RAM samples at one-second intervals. CPU percentages use one core as 100%. The native matched pair used the same immutable executables per variant, fixture directory with 90 files, 1280×900 private X display, one ordinary Files window and the same 128 scroll events and eight open-close cycles. CPU sample counts were four full intervals for scroll and nine to ten for idle and settled observations.

| Case | Baseline | Candidate |
|---|---:|---:|
| Matched native workload | 29.358 s | 29.198 s |
| Native Files scroll CPU | 15.75% | 14.75% |
| Native WM settled RSS | 14.81 MiB | 14.73 MiB |
| Native Files settled RSS | 5.70 MiB | 5.79 MiB |
| Physical WM CPU with the same two original Files processes | 6.33% | 0.00% |
| Physical WM RSS with the same two original Files processes | 52.31 MiB | 30.91 MiB |

The native matched pair measured the source before the small keyboard-list correction. Physical same-window-count observations spanned a WM restart and differences in cache state. They do not isolate a memory reduction attributable to code. The final physical receipt used ten settled one-second intervals with the original two Files windows and the new ordinary window. Final WM averaged 0.00% with 25.17 MiB RSS, the three Files processes combined averaged 0.50% and used 46.36 MiB RSS, system CPU averaged 4.11%, and available memory stayed at or above 1200.09 MiB. The observation window is short.

| Gate | Duration | Result |
|---|---:|---|
| Power/zoom frozen source locked all-target tests | 3.026 s | 138 passed |
| Power/zoom frozen source native WM and Files releases | 94.575 s | x86-64 verified |
| Power/zoom frozen source ARM WM and Files compile | 93.034 s | AArch64 verified, cached recheck 0.665 s |
| Final corrected source locked all-target tests | 4.271 s | 66 Files and 72 WM tests passed |
| Final native WM release | 101.856 s | SHA-256 ef8d4f39f48b355de6eb90e7fc97cddb8d22aff8b75df6872d921b9ae9908362 |
| Final ARM WM release | 88.261 s | SHA-256 b903b7d190872c9d1da8bcca3b45c41f672e828827b66bda4c54e48cd4858a81 |
| Corrected separate/merged dock acceptance | 2.977 / 2.397 s | Both passed |
| First physical install, including quiet preflight | 5.543 s | WM and Files installed |
| Final WM-only physical install, including quiet preflight | 5.449 s | Same Xorg/WM process identities |
| Final physical mixed-client and settled receipt | 13.123 s | Forward/reverse, restored frontmost Files and cleanup passed |

No individual build or test exceeded five minutes. A build monitor's process-group RSS understates the group after Bubblewrap creates a new session, so the runtime comparison above uses its independent per-PID sampler inside each namespace. System, build and per-case records remain in the ignored `target/gpt-6.2-astra-wm_audit_high-wtruby-frequency-zoom` directory.

## Desktop references and recovery

| Component | Final verified identity |
|---|---|
| Xorg | PID 1109, start 8861 |
| WM | PID 1112, start 8888, final ARM hash b903b7d190872c9d1da8bcca3b45c41f672e828827b66bda4c54e48cd4858a81 |
| New Files | PID 59621, XID 0x1000000, ARM hash ba21c3ab9cc0d2daf96518652df1e97e33b2eb31562193d532af7f74cad5285d |
| Previous Files | PIDs 55697 and 56184 retained their previous 788f6dd6… executable mappings |
| Other protected windows | 0xc00000, 0x600000 and 0x800001 preserved |
| First WM and Files rollback | /root/gpt-6.2-astra-wm_audit_high-wtruby-power-zoom-rollback-20261202T163147892927Z |
| Final WM-only rollback | /root/gpt-6.2-astra-wm_audit_high-wtruby-power-zoom-rollback-20261202T164920314661Z |

For each physical transaction, an exclusive test lock, continuous non-XTEST input detection and a fresh identity snapshot protected concurrent use. The screenshots were inspected or checked against a repeated on-screen ruler. All disposable physical media windows and decoders exited, temporary readable fixtures were removed, the user-facing Files window remained, and the device lock was available at final verification.

The first transient image runner recorded passing ruler measurements and then hit an absent active-window property while restoring focus. A later ordinary-video fixture initially treated 97.5% fit as 100% due to an overly broad pixel tolerance. The error records were retained and the normal-entry checks repeated with exact-boundary discrimination. A WM test initially attempted an unsupported external EWMH close request and was replaced by the actual titlebar close action. The first recording fixture lacked the isolated system-audio monitor, and the successful run checked its availability before starting. The first nonsticky workspace case incorrectly assumed Files was unpinned and was repeated with explicit unpinning and re-pinning.

## Iteration assessments

1. **90/100.** Power and zoom acceptance passed, but the broader audit demonstrated that the separate dock excluded Files from keyboard switching.
2. **96/100.** The corrected WM passed targeted regressions in both dock layouts, all 138 locked tests, native and ARM release builds, real tablet Alt-Tab, and preservation checks. This assessment applies to the audited WM/Power/zoom scope. Manual finger gestures, long-duration performance, full hardware transitions and arbitrary third-party applications remain outside the observed evidence.
