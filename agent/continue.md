# Aurora clipboard icons and media zoom feedback — final desktop checks pending

Status on 2026-12-02: the updated WM and second-iteration Files binary are
installed on the physical iPad. Source, required builds, icon checks and the
listed image/video checks passed. Final desktop input is paused because real
user touch is active in an original Files image window. This handoff records
verified work and the remaining gates; it does not declare validation complete.

## Source and current installation

Task branch: `gpt-6.2-astra-inspect_aurora-clipboard-zoom-feedback`.
Final source: `2fac6b56eea134c4eb0d488bae8420d47441ec64`.
Initial implementation: `bf2cde9aead5b1e0eb7a6be722d5867f16970a7b`.
Baseline: clean v0.6.6 worktree at `2a23714` in
`/mnt/p3/project/aurorawm-gpt-6.2-astra-v064`. The older Aurora checkout was on
an iPad Xorg-restoration branch. Keep the existing touchpad, viewer-information
and Power fixes from the newer baseline. Cargo version and dependencies are
unchanged; this task has not created a new release tag or merged into main.

The [verification report](reports/gpt-6.2-astra-ipad_test_deploy-wtruby-clipboard-zoom.md)
contains the exact commands, digests, measured costs, accepted screenshots and
excluded captures. The [v0.6.6 handoff](archive/continue-2026-12-02-v0.6.6.md)
preserves the preceding release and Ruby desktop history.

| Installed ARM64 binary | SHA-256 |
|---|---|
| WM | `bced8b2b0cee3e0cc2f7ec07c5a35453866be05bd70c060732004fd7d41a4dba` |
| Files | `788f6dd60ef559ff71cd127cf0b7862f2e41ecc0baee64ac41f76686417a5b5e` |

## Resulting behavior

Clipboard glyphs now use clear rounded outlines: clipboard, overlapping Copy
pages, Select All brackets and mirrored Undo/Redo return arrows. The existing
shortcut actions and hit areas are unchanged. The topbar clipboard still opens
history on a tap and performs its existing paste action on a long press.

Image and video viewers show the actual source-pixel zoom percentage at the
center after a changed user zoom. A monotonic deadline is set to 1000 ms after
the latest changed scale; the existing render loop clears the badge at expiry.
Explicit Fit and 100% use the same feedback when they change scale. Initial fit,
resize, unchanged Fit and panning do not start it. Information controls remain
independent. Idle images repaint once at expiry, and paused video restores its
retained frame. The small video HUD stays below the input plane and its rounded
bounding shape preserves underlying footer pixels through transparent corners.

## Verified checks

The first source passed all 132 locked tests, native and AArch64 release builds,
and authenticated private `:11` GUI checks. Clipboard symbols were independently
inspected at normal scale and on the physical iPad at scale 2.

Guarded physical image checks passed in 10.606 s: zoom, latest-change timeout
reset, source-pixel 100%, Fit 24.4%, unchanged Fit, hidden information and panning.
An ordinary normal-profile Files browser also passed an image HUD/expiry check.
The first guarded physical video batch passed in 21.068 s, including playing
and paused feedback, keyboard/pointer zoom, Fit, seeking and input through the
badge. Captured visibility bounds were approximately one second; deterministic
unit coverage verifies the 1000 ms deadline. Screenshot timestamps include
injected-command and presentation latency.

Iteration 1 was held at 90/100 when review found bright rectangular video-HUD
corner cutouts over the footer in a small window. Iteration 2 added only the
25-line bounding-shape correction in `video_ui.rs`. Peer review, rebuilt binaries,
private tests and physical paused/100%/hidden-information/input-through pairs
confirm that defect is corrected. No other source changes followed.

| Final-source gate | Elapsed | Result |
|---|---:|---|
| Locked all-target tests | 2.747 s | Passed |
| Native Files release build | 51.027 s | Passed |
| ARM64 Files release build | 53.511 s | Passed |
| Focused private video smoke | 8.946 s | Passed |
| Guarded physical video correction batch | 12.474 s | Accepted pairs passed; late playing frames excluded |

CPU and RSS were sampled once per second. Long physical leases include setup,
multiple cases, screenshots, review and activity waits, and are not single slow
application operations. Their mixed-session samples do not establish an idle
performance comparison. The report records the measured peaks and limitations.

## Remaining desktop gates

- Capture an unobscured post-fix playing-video HUD/expiry pair. Late second-
  iteration playing frames were covered by Power Settings and are excluded.
- Take a short capture-free settled resource sample without user interaction.
- Leave a new, frontmost ordinary Files window from the final installed digest.
- Verify all protected process/window identities and release the final test lease.

Current touch activity was directly observed in the original Files image child
`0x600003`. Preserve it together with the original browser and other clients.
It does not establish the causes of earlier invalid captures. Wait for a quiet
interaction interval before the remaining desktop inputs, then append the final
receipt and final acceptance score to the report and this handoff.

## Session preservation and recovery

The WM-only handoff completed in 1.537 s. WM PID 1112, Xorg PID 1109, original
Files PID 1562 and original clients `0x600000` / `0x800001` retained their
identities. The subsequent Files-only replacement completed in 0.337 s without
another WM restart. Original processes and newly opened user-owned windows must
remain intact. The existing Xorg server and session launchers were preserved.

Initial rollback:
`/root/gpt-6.2-astra-ipad_test_deploy-wtruby-clipboard-zoom-20261202T150637Z`.
Files-only rollback:
`/root/gpt-6.2-astra-ipad_test_deploy-wtruby-files-v2-20261202T153729Z`.

A preserved old Files browser constructs new image/video viewers in its own
process, so media opened from it still uses its old code. The final user-facing
window must be a fresh ordinary Files process from the canonical binary. Normal
Files-opened images and videos have no one-minute limit. Only the built-in
`--image-viewer <image>` transient screenshot mode intentionally exits after
60 seconds; keep any test of that mode inside one bounded guarded transaction.

Raw diagnostics remain in the ignored task artifact directory named in the
report. No private desktop screenshots, environment dumps or binary artifacts
are included in the task's source-documentation commits.
