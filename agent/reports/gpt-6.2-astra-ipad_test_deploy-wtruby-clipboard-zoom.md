# Aurora clipboard icons and media zoom feedback — device verification

Agent: GPT-6.2 Astra, `ipad_test_deploy`, wtruby. Date: 2026-12-02 UTC.

## Scope and provenance

This report covers the native Rust/X11 Aurora WM and Files update, built on the existing v0.6.6 source. No website, driver, Xorg, or operating-system changes were required. Task branch: `gpt-6.2-astra-inspect_aurora-clipboard-zoom-feedback`.

- First integrated source: `bf2cde9aead5b1e0eb7a6be722d5867f16970a7b` (clipboard drawing and image/video feedback).
- Final source: `2fac6b56eea134c4eb0d488bae8420d47441ec64` (25-line video HUD X Shape bounding-mask correction, independently reviewed).
- WM source and installed binary are unchanged between those commits. The second replacement updates Files only.
- Cargo.lock and dependencies were preserved. Build inputs were checked against each exact committed source before compilation; the only concurrent edits were documentation.

The accepted icon row retains its existing **Copy, Select All, Undo, Redo** actions. The topbar clipboard/paste control was also redrawn. No action was silently reassigned to match a misleading icon label.

## Required build gates and measured costs

Every listed run recorded CPU and RSS at one-second intervals. CPU percentages for a process group are summed across cores; system percentages describe the entire Ruby build host and include other work.

| Gate | Source | Elapsed | Samples | Peak process-group RSS | Peak group CPU | Result |
|---|---|---:|---:|---:|---:|---|
| `cargo test --locked --all-targets` | bf2cde9 | 5.346 s | 7 | 739.92 MiB | 173.01% | 132 passed, zero failed |
| Native WM + Files release | bf2cde9 | 75.648 s | 77 | 1127.27 MiB | 183.00% | Passed |
| Authenticated private `:11` smoke | bf2cde9 | 154.260 s | 156 | 233.48 MiB | 21.01% | Passed |
| ARM64 WM + Files release | bf2cde9 | 82.944 s | 84 | 1176.20 MiB | 189.00% | Passed |
| `cargo test --locked --all-targets` | 2fac6b5 | 2.747 s | 4 | 319.11 MiB | 75.04% | 132 passed, zero failed |
| Native Files release | 2fac6b5 | 51.027 s | 52 | 559.05 MiB | 102.00% | Passed |
| Focused authenticated private `:11` video smoke | 2fac6b5 | 8.946 s | 10 | 242.36 MiB | 62.04% | Passed |
| ARM64 Files release | 2fac6b5 | 53.511 s | 55 | 754.26 MiB | 95.10% | Passed |

Exact release commands:

```sh
cargo build --release --locked --bin aurora-wm --bin aurora-files
cargo zigbuild --release --locked --target aarch64-unknown-linux-gnu.2.30 --bin aurora-wm --bin aurora-files
# Second iteration rebuilds only the changed Files binary:
cargo build --release --locked --bin aurora-files
cargo zigbuild --release --locked --target aarch64-unknown-linux-gnu.2.30 --bin aurora-files
```

All accepted individual builds and test batches finished in under five minutes. Two second-iteration private-smoke harness attempts were retained as failures: the class-selector attempt took **3.754 s / 5 samples**, and the geometry-guard attempt took **3.756 s / 5 samples**. The first used the WM_CLASS instance string where the class string was required; the second correctly found the viewer but the 1280-pixel private screen produced a 640×500 window. Correcting the class and using the tablet-sized private screen produced the accepted 750×500 run. Neither attempt operated the physical desktop or demonstrated an application failure.

## Verified binary digests

All ARM outputs were verified as ELF64 AArch64 with `/lib/ld-linux-aarch64.so.1` interpreter. Installed and mapped process bytes were checked directly; unsupported `--version` flags were not used as provenance evidence.

| Binary | SHA-256 |
|---|---|
| Final installed ARM64 WM | `bced8b2b0cee3e0cc2f7ec07c5a35453866be05bd70c060732004fd7d41a4dba` |
| First-iteration ARM64 Files | `cdc5d11b1093319920e16abdf5f5803736b5e6aa4c9aa415d0c0bc7420a90215` |
| Final installed ARM64 Files | `788f6dd60ef559ff71cd127cf0b7862f2e41ecc0baee64ac41f76686417a5b5e` |
| Final native Files | `e1897cbb0528cca4241801c2c9789326c9d1662680783311c396da3095b39320` |
| First-iteration native WM | `058e435c48be3f221ee4200d0a9d064a532422063d1acad13d83c5ca6dc5ac93` |
| First-iteration native Files | `6c96286990bb9f87b30792c3dc515a2c38cf52a01a22a9192564961bc80ab83b` |
| Original Files at the installation handoffs (historical) | `9df8d05065a6e29210c7ab71d70f4868a39203754d32cb841401cd856c984e27` |

## Protected device handoff

Tests used the real iPad Xorg `:0` session, 1536×2048, normal `tablet` account, real `/home/tablet` HOME. Disposable tests used only isolated supported XDG config/cache/state paths. Device access held `/run/lock/meakmcp-ipad-gpu-test.lock`; a one-second monitor owned each bounded test lease.

The first handoff backed up both binaries, verified staging hashes/architecture, copied to same-filesystem temporary names, atomically replaced the canonical binaries, and invoked only the supported `aurora-wm --restart-wm`. It completed in **1.537 s**. WM PID **1112**, Xorg PID **1109**, their process start identities, original Files PID **1562**, and original class-bearing client windows **0x600000** and **0x800001** remained present. Original Files had no descendant terminal jobs at the fresh handoff snapshot. At this handoff, the original Files process retained its older mapped binary and in-process viewer state. This is a handoff-specific observation, not a claim that its PID survived subsequent user activity; see the final receipt.

Backup: `/root/gpt-6.2-astra-ipad_test_deploy-wtruby-clipboard-zoom-20261202T150637Z`.

The second handoff atomically replaced **Files only**, preserving modes/ownership and making an independent backup of the first candidate. It completed in **0.337 s**, with the same WM/Xorg/original Files identities and original windows preserved. No second WM restart occurred.

Second backup: `/root/gpt-6.2-astra-ipad_test_deploy-wtruby-files-v2-20261202T153729Z`.

## Accepted visual and interaction evidence

Evidence paths below are relative to the ignored artifact root:

`target/gpt-6.2-astra-ipad_test_deploy-wtruby-clipboard-zoom/`

Raw desktop screenshots, process/environment snapshots, copied local fixtures, CSVs, timing scripts, and logs remain under that ignored directory. They are not bundled into published source documentation.

### Clipboard

`private/clipboard.png` (scale 1) and `physical/clipboard-ipad-2x.png` (real tablet scale 2) show distinct, consistent Copy, Select All, Undo, Redo, and topbar clipboard symbols. Independent visual review passed both sizes. Action dispatch semantics were independently checked against source.

### Image

`physical/image-valid-1/` passed process, canonical-binary hash, exact geometry, and foreground guards in **10.606 s**. Its own direct-viewer process was closed afterward.

- `zoom-on-full.png`: centered **30%**, matching footer.
- `zoom-102.png` / `zoom-108.png`: zoom badge visible at 1.021 s and gone at 1.081 s relative to the injected command start, with no intervening input. A separate pre-existing startup version toast appears in the latter frame.
- `rapid-refreshed.png`, `rapid-093.png`, `rapid-expired.png`: two actual zooms result in **50%**; badge remains 0.931 s after the latest command and is absent 1.101 s afterward.
- `100-percent.png` and `fit-change.png`: correct **100%** and **Fit 24.4%**, matching dimensions/footer.
- `fit-unchanged.png`: repeating unchanged fit does not rearm feedback.
- `hidden-info-hud.png`, `hidden-098.png`, `hidden-expired.png`: feedback still appears and expires while the information overlay stays hidden.
- `pan-no-hud.png`: panning changes content position without showing feedback.

`physical/ordinary-files/ordinary-image-hud-on.png` and `ordinary-image-hud-off.png` separately verify the normal Files browser path: **50%** matches the footer and then disappears. This was an ordinary normal-profile Files launch with a file path, no `--image-viewer`, real HOME, and no XDG overrides. Its browser and child viewer were separate X windows in the same owned process; closing the child left the browser alive. The bounded verification took **1.938 s**; only these owned test windows were then closed.

### Video and second-iteration correction

`physical/video-valid-1/` passed exact target guards in **21.068 s**. Independent visual review confirmed playing and paused feedback/expiry, repeated zoom extending the latest deadline, 100%, Fit, unchanged Fit, hidden information, wheel input through the visible center badge, menu zoom in/out/fit, seek, and Space play/pause. Initial feedback was visible about 1.021 s and gone about 1.105 s after command start; rapid feedback remained about 0.932 s after the latest command and was absent about 1.105 s afterward.

That review found a real small-window cosmetic defect: the video HUD's rectangular backing interrupted the information strip outside the pill's lower rounded corners. The second iteration clips only that HUD child's bounding shape to the rendered alpha mask. Its timer, input plane, and existing media composition remain unchanged.

`private-v2/` passed the focused 750×500 native check, including clean footer corners, paused expiry, hidden information, and pointer-through input. Independent reviewers accepted all six captured frames.

`physical/video-v2/` passed target guards in **12.474 s** at the actual tablet geometry **[60, 80, 750, 500]**, using the final installed Files hash. Independently accepted frames are `paused-footer-on/off.png`, `100-percent-footer-on/off.png`, `hidden-info-on/off.png`, and `pointer-through-badge.png` / `pointer-expired.png`: both formerly rectangular corner cutouts are gone; the footer remains continuous outside the pill and restores cleanly after expiry. The late `playing-on/off.png` and `paused-after-playback.png` are **excluded** because a Power Settings panel overlapped the viewer. A subsequent read-only XI2 observation confirmed physical touch activity targeting window **0x600003**. Its ownership was initially inferred from an older XID association; later process checks showed that this client ID range had been reused, so it does not establish that PID1562 owned that image at the time. No close or input action was sent to that user-owned image after activity was detected. The observation establishes current activity, not the cause of every earlier invalid capture.

A subsequent **45-second read-only observation recorded zero input events**. The final short transaction then continuously watched for non-XTEST physical input and would abort on it. `physical/playing-final/` passed its owned-process, hash, geometry, and foreground guards in **5.392 s**, using the final installed binary at 750×500. `playing-hud-on.png` shows **120%** matching the footer, `playing-098.png` remains visible at **0.9811 s**, and `playing-hud-off.png` is clear at **1.1114 s**. The video frame/progress advances from **0:02 to 0:03 to 0:04** in the paired and follow-up screenshots; the badge corners remain clean. Independent final visual review passed. No physical input was recorded during this final transaction.

### Measurement limits

Timed captures record actual monotonic capture times and injected-command start/finish. XTest button completion, X11 presentation, and the existing event-loop poll add sampling latency, so the screenshot bounds demonstrate an approximately one-second visible lifetime rather than exact presentation at 1.000 s. Deterministic unit coverage verifies the 1000 ms deadline and latest-change reset. Physical acceptance used injected keyboard/pointer input; no claim is made that a human performed pinch gestures during the tests.

Two earlier physical attempts were invalidated and excluded: one lost its target windows/foreground for an unestablished reason; another exceeded the existing production direct-image screenshot mode's intentional 60-second lifetime. Normal browser-opened images have no such timer. The orchestration was corrected to fresh launch, exact owned-window checks, a bounded capture batch, and post-checks in one transaction. No production lifetime behavior was changed.

## Resources and long-session interpretation

The first physical monitoring lease lasted **1419.039 s** with **1419 one-second samples** across setup, image/video batches, screenshots, visual review, and discarded captures. It was a multi-case interactive session, not a 23-minute UI operation. Its elapsed duration exceeded five minutes because of remote orchestration and evidence review, including the discovered transient-mode timeout; no accepted individual test or build exceeded five minutes.

Across that mixed physical session: system CPU maximum **78.5%**, available RAM minimum **1166.58 MiB**, and WM RSS maximum **52.31 MiB**. The system peak coincided with an ffmpeg process and test Files activity. These maxima include capture/decoding and are not an idle comparison. A pre-install capture-free eight-sample interval had system CPU mean **33.07%**, maximum **39.51%**, WM CPU maximum **13%**, WM RSS **19.11 MiB**, and minimum available RAM **997.06 MiB**; ambient applications changed during the session, so it is not a controlled benchmark.

The second physical lease recorded **347 samples over 347.034 s**, including the confirmed user-active period; it was released while waiting for a quiet desktop. Its maximum system CPU was 57.35%, minimum available RAM 1164.92 MiB, and maximum WM RSS 52.81 MiB. Its duration over five minutes includes review and coordination, not one slow software operation. The final short lease recorded **23 samples over 23.040 s**, including launch, playback and screenshot work; its maximum system CPU was 66.01% and minimum available RAM 1143.66 MiB. All three leases were stopped and released.

### Final capture-free interval

The final ordinary Files window was open and frontmost during **10.221 s / 10 samples** with no screenshot, test input, or media test process active. Exact interval: epoch 1796226489.548–1796226499.770. The process monitor samples by executable name, so **Files statistics aggregate the existing PID55697 and new PID56184**; they are not an isolated benchmark of the newly opened process. Defunct Files processes contribute zero CPU/RSS.

| Measurement | Mean | Maximum / range |
|---|---:|---:|
| Whole-system CPU | 6.39% | 14.85% maximum |
| WM PID1112 CPU | 3.50% | 19.00% maximum |
| WM PID1112 RSS | 52.81 MiB | 52.81–52.81 MiB |
| Both live Files processes CPU | 0.20% | 1.00% maximum |
| Both live Files processes RSS | 28.31 MiB | 28.31–28.31 MiB |
| Xorg PID1109 CPU | 0.70% | 2.00% maximum |
| Xorg PID1109 RSS | 101.86 MiB | 101.86–101.86 MiB |
| Available RAM | 1212.07 MiB | 1201.98–1220.78 MiB |

A separate timestamped final snapshot measured **8.14 MiB RSS** for the newly delivered Files PID56184 and **20.17 MiB RSS** for existing Files PID55697. These are current per-process snapshots, not retroactively separated CPU samples.

WM RSS is **33.70 MiB above** the pre-install 19.11 MiB reading. This is an unresolved cross-version/session-state difference; the 10.221-second stable interval neither proves a leak nor proves a memory reduction. Source review found that the icon edit adds no persistent fields or heap caches. Existing `wallpaper_pixels`, `wallpaper_cache`, and physical RGBA canvas allocations can account for large resident buffers (one 1536×2048 RGBA surface is 12 MiB), and allocator retention is a plausible contributor; those renderer/cache implementations were not changed by this task. The measured increase is not attributed to them without a controlled comparison.

## Final delivery receipt

**Current-state verification passed**, with all final visual gates accepted. The new normal-profile Files process is **PID56184**, window **0xc00000**, title **Aurora Files**, open at **`/home/tablet/Desktop/testgpu`** and verified frontmost. It uses real `/home/tablet` HOME and no XDG config/cache/state overrides. Its `/proc/56184/exe` hash and inode match the final canonical installed Files binary. The pre-existing current Files process **PID55697** also maps that same final binary and remains intact. WM **PID1112 / start tick8888** and Xorg **PID1109 / start tick8861** retain their initial process identities. The fresh pretransaction client set **0x600000 and 0x800001** remains present alongside the delivered window.

The final transaction's original script result is retained unaltered as `final-delivery/result.json`: it reports a failed **stale assertion about PID1562** after successfully completing the playback pair, normal Files launch, and settled sampling. This failure is not rewritten as a clean script pass. Read-only reconciliation found that PID1562 is defunct with **normal exit status0** (`wait_status=0`, `exit_signal=17`). A bounded kernel-journal check for 15:37–15:49 UTC returned no matching segfault, OOM, killed-process or Aurora crash records. Existing WM-child Files PID55697 started at **15:38:32**, before the final transaction. The exact cause of the older process's exit/relaunch is not established; no test targeted PID1562 for termination. XID reuse is explicitly not treated as proof of process continuity. Both installation handoffs had separately verified PID1562 alive, and the final transaction preserved its actual fresh starting clients.

The reconciled authoritative state is recorded in `final-delivery/reconciled-final-receipt.json`, supported by `verified-state.json`, `exit-and-cleanup.json`, the unchanged original script result, the fresh before/after window snapshots, and `settled-resource-summary.json`. The timing/monitor helpers are retained in the ignored artifact directory for audit. Final verification found no remaining test viewer, XI2 watcher, or device resource monitor, confirmed the lease release receipt, and successfully acquired/released the shared lock non-blockingly. No Xorg restart, reboot, or driver changes occurred.

The original older Files mapping is a historical handoff fact; the two live Files processes at delivery both use the final binary. Use the newly opened frontmost window for the updated viewer.

## Iteration score and remaining limits

- **Iteration1:90/100.** Functional image/video behavior passed, but the small-window video corner artifact required correction.
- **Iteration2:96/100.** Clipboard25/25; zoom feedback39/40; compatibility/stability/resources22/25; provenance/notes10/10. The corrected physical corners, stationary and paused expiry, playing expiry, latest-change reset, hidden-information independence, normal browser path, pointer routing, final installed provenance, and current-session preservation all have evidence.

The remaining points reflect scope limits: physical finger/pinch behavior was source-reviewed rather than systematically exercised by a human; screenshot timing is bounded by event/presentation latency; and short, changing-session CPU/RSS observations are not a controlled long-duration performance benchmark. No 100/100 or broad resource-improvement claim is made.
