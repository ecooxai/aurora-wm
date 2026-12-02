# Aurora clipboard icons and media zoom feedback — verified iPad delivery

Completed on 2026-12-02. The updated WM is running on the physical iPad's `:0`
desktop. The corrected Files binary is installed, and a verified fresh ordinary
Files window is frontmost at `/home/tablet/Desktop/testgpu`. All final desktop
checks passed; test viewers, activity watchers and monitoring leases were cleaned
up. The final engineering assessment is **96/100**.

## Source and implementation

Task branch: `gpt-6.2-astra-inspect_aurora-clipboard-zoom-feedback`.
Final source: `2fac6b56eea134c4eb0d488bae8420d47441ec64`.
Initial implementation: `bf2cde9aead5b1e0eb7a6be722d5867f16970a7b`.
Baseline: clean v0.6.6 source at `2a23714`, in
`/mnt/p3/project/aurorawm-gpt-6.2-astra-v064`. Use this worktree rather than the
older checkout on the iPad Xorg-restoration branch. Existing touchpad, viewer
information and Power fixes are retained. Cargo version and dependencies are
unchanged. This task did not create a release tag or merge into main.

Clipboard glyphs use clear rounded outlines: clipboard, overlapping Copy pages,
Select All brackets and mirrored Undo/Redo return arrows. Existing actions and
hit areas remain consistent with their symbols. The topbar clipboard opens
history on a tap and performs its existing paste action on a long press.

Image and video viewers show the actual source-pixel zoom percentage at their
center after a changed user zoom. The latest changed scale starts a 1000 ms
monotonic deadline; the existing event/render loop removes the badge at expiry.
Fit and 100% share this feedback when they change scale. Initial fit, resize,
unchanged Fit and panning do not start it. Information controls remain
independent, idle images repaint once at expiry, and paused video restores its
retained frame. The video HUD stays below the input plane and its bounding shape
preserves the footer through transparent rounded corners.

The [verification report](reports/gpt-6.2-astra-ipad_test_deploy-wtruby-clipboard-zoom.md)
contains exact commands, digests, timings, accepted and excluded screenshots,
resource measurements and the reconciled final receipt. The preceding release
is archived in [the v0.6.6 handoff](archive/continue-2026-12-02-v0.6.6.md).

## Verification and iterations

Iteration 1 passed 132 locked tests, native and AArch64 builds, normal-scale and
physical scale-2 clipboard inspection, and guarded image/video zoom, Fit, hidden
information, repeated-zoom timing, seeking and input-through checks. It was held
at **90/100** when review identified a rectangular backing visible outside the
video badge's rounded corners over the footer.

Iteration 2 added only the 25-line HUD bounding-shape correction in
`video_ui.rs`. Independent source review and native/physical visual checks
confirmed the correction. Final unobscured playing-video captures also passed:
120% matched the displayed geometry, playback advanced, and the badge cleared
cleanly after approximately one second. No source changes followed verification.

| Final-source gate | Elapsed | Result |
|---|---:|---|
| Locked all-target tests | 2.747 s | 132 passed |
| Native Files release build | 51.027 s | Passed |
| ARM64 Files release build | 53.511 s | Passed |
| Focused private video smoke | 8.946 s | Passed |
| Guarded physical correction batch | 12.474 s | Accepted paused, hidden-info and input-through pairs passed |
| Final unobscured playing-video check | 5.392 s | Passed |
| Capture-free settled sample | 10.221 s | Ten one-second samples, no touch activity |

Earlier occluded or stale-window captures are excluded in the report. The final
playing check closed the remaining playback gate. Timestamp bounds include
injected-command and presentation latency; deterministic tests verify the
1000 ms deadline. Physical interaction checks used injected keyboard/pointer
input and do not constitute a manual finger-pinch test.

## Final desktop and binary receipt

| Component | Verified final state |
|---|---|
| Xorg | PID 1109, start identity 8861, same physical `:0` server |
| Aurora WM | PID 1112, start identity 8888, updated binary running |
| Pre-existing Files | PID 55697, final installed Files digest, preserved in the final transaction |
| Fresh ordinary Files | PID 56184, window `0xc00000`, final digest, frontmost at `/home/tablet/Desktop/testgpu` |
| Protected pre-final clients | `0x600000` and `0x800001` preserved |
| Cleanup | Test viewers, monitors and activity watchers stopped; device test lock available |

| Installed ARM64 binary | SHA-256 |
|---|---|
| WM | `bced8b2b0cee3e0cc2f7ec07c5a35453866be05bd70c060732004fd7d41a4dba` |
| Files | `788f6dd60ef559ff71cd127cf0b7862f2e41ecc0baee64ac41f76686417a5b5e` |

Both installation handoffs verified the then-original Files PID 1562 alive.
It later exited normally with exit code 0 during the broader interactive period;
the responsible action is unestablished. Window IDs were reused, so their
continuity alone does not establish process continuity. The final transaction
preserved the verified pre-existing Files PID 55697 and left PID 56184 for the
user. The report retains the stale failed assertion and its separate reconciled
receipt instead of rewriting that history.

Final receipt:
`target/gpt-6.2-astra-ipad_test_deploy-wtruby-clipboard-zoom/final-delivery/reconciled-final-receipt.json`.

## Resources and recovery

CPU and RSS were sampled once per second during builds and tests. In the final
10.221 s capture-free interval, WM CPU averaged 3.5% of one core and its RSS
stayed at 52.81 MiB. System CPU averaged 6.39% with a 14.85% maximum; available
RAM remained at least 1201.98 MiB. The two current Files processes together
averaged 0.2% of one core and used 28.31 MiB RSS; these are aggregate values.

The WM RSS is higher than the earlier pre-install observations. Those readings
span different software versions and UI/cache states, so they are not a matched
memory comparison. Existing pixel buffers and allocator retention are plausible
contributors, not a demonstrated cause. The short stable interval does not
establish long-run memory behavior. Long monitoring leases included setup,
multiple cases, screenshots, review and user-activity waits; no accepted
individual build or test batch exceeded five minutes.

The first WM-and-Files handoff took 1.537 s. The later Files-only replacement took 0.337 s
without another WM restart. Xorg and session launchers were preserved.

Initial rollback:
`/root/gpt-6.2-astra-ipad_test_deploy-wtruby-clipboard-zoom-20261202T150637Z`.
Files-only rollback:
`/root/gpt-6.2-astra-ipad_test_deploy-wtruby-files-v2-20261202T153729Z`.

A browser process can retain its old viewer code after an executable is replaced;
the delivered fresh ordinary Files window is bound to the final digest. Ordinary
Files-opened image/video viewers have no one-minute limit. Only the built-in
`--image-viewer <image>` transient screenshot mode intentionally exits after
60 seconds. Raw diagnostics stay in the ignored task artifact directory; private
desktop screenshots, environment dumps and binary artifacts are not published
in the task's source-documentation commits.
