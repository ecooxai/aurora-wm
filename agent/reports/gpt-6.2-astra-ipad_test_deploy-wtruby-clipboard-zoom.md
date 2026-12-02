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
| `cargo test --locked --all-targets` | 2fac6b5 | 2.747 s | 4 | 319.11 MiB | 75.04% | Passed |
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

All accepted individual builds and test batches finished in under five minutes. Two short second-iteration private-smoke harness attempts corrected the X11 class selector and the private display width before the accepted 750×500 run. They did not operate the physical desktop.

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
| Preserved original mapped Files | `9df8d05065a6e29210c7ab71d70f4868a39203754d32cb841401cd856c984e27` |

## Protected device handoff

Tests used the real iPad Xorg `:0` session, 1536×2048, normal `tablet` account, real `/home/tablet` HOME. Disposable tests used only isolated supported XDG config/cache/state paths. Device access held `/run/lock/meakmcp-ipad-gpu-test.lock`; a one-second monitor owned each bounded test lease.

The first handoff backed up both binaries, verified staging hashes/architecture, copied to same-filesystem temporary names, atomically replaced the canonical binaries, and invoked only the supported `aurora-wm --restart-wm`. It completed in **1.537 s**. WM PID **1112**, Xorg PID **1109**, their process start identities, original Files PID **1562**, and original class-bearing client windows **0x600000** and **0x800001** remained present. Original Files had no descendant terminal jobs at the fresh handoff snapshot. The original Files process retained its older mapped binary and in-process viewer state.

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

`physical/video-v2/` passed target guards in **12.474 s** at the actual tablet geometry **[60, 80, 750, 500]**, using the final installed Files hash. Independently accepted frames are `paused-footer-on/off.png`, `100-percent-footer-on/off.png`, `hidden-info-on/off.png`, and `pointer-through-badge.png` / `pointer-expired.png`: both formerly rectangular corner cutouts are gone; the footer remains continuous outside the pill and restores cleanly after expiry. The late `playing-on/off.png` and `paused-after-playback.png` are **excluded** because a Power Settings panel overlapped the viewer. A subsequent read-only XI2 observation confirmed physical touch activity in a newly opened original Files image window; that user-owned window was preserved. This establishes current activity, not the cause of every earlier invalid capture.

### Measurement limits

Timed captures record actual monotonic capture times and injected-command start/finish. XTest button completion, X11 presentation, and the existing event-loop poll add sampling latency, so the screenshot bounds demonstrate an approximately one-second visible lifetime rather than exact presentation at 1.000 s. Deterministic unit coverage verifies the 1000 ms deadline and latest-change reset. Physical acceptance used injected keyboard/pointer input; no claim is made that a human performed pinch gestures during the tests.

Two earlier physical attempts were invalidated and excluded: one lost its target windows/foreground for an unestablished reason; another exceeded the existing production direct-image screenshot mode's intentional 60-second lifetime. Normal browser-opened images have no such timer. The orchestration was corrected to fresh launch, exact owned-window checks, a bounded capture batch, and post-checks in one transaction. No production lifetime behavior was changed.

## Resources and long-session interpretation

The first physical monitoring lease lasted **1419.039 s** with **1419 one-second samples** across setup, image/video batches, screenshots, visual review, and discarded captures. It was a multi-case interactive session, not a 23-minute UI operation. Its elapsed duration exceeded five minutes because of remote orchestration and evidence review, including the discovered transient-mode timeout; no accepted individual test or build exceeded five minutes.

Across that mixed physical session: system CPU maximum **78.5%**, available RAM minimum **1166.58 MiB**, and WM RSS maximum **52.31 MiB**. The system peak coincided with an ffmpeg process and test Files activity. These maxima include capture/decoding and are not an idle comparison. A pre-install capture-free eight-sample interval had system CPU mean **33.07%**, maximum **39.51%**, WM CPU maximum **13%**, WM RSS **19.11 MiB**, and minimum available RAM **997.06 MiB**; ambient applications changed during the session, so it is not a controlled benchmark.

## Final delivery receipt

Pending the final unobscured playback pair, frontmost normal Files launch from the final binary, capture-free settled resource interval, and final protected-session/lease-release receipt. The original older Files process and its subsequently opened user image must remain intact. The user should use the new normal Files window for the updated in-process viewer.

Iteration 1 was held at 90/100 after the corner defect was found. Iteration 2 remains under acceptance review until the final delivery receipt is complete; builds alone do not justify a final score.
