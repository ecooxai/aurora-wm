# Aurora Files private picker and external drag audit

This supplement records seven additional action cases on source `351ea6b262c8994ad0a30779c840b21f90aca767`, native Files SHA-256 `a55aacdaf21db2cb0ede08a79e7afd51a74b409b1705474b0e5b9a6a57805087`. The pinned binary ran as the ordinary Ruby desktop account on a private, authenticated 1280×900 Xvfb display. Each case used disposable data. The historical [64-case private audit](gpt-6.2-astra-ui_function_high-wtruby-audit.md) remains a separate record.

## Resident and save pickers

| User action | Status | Seconds | Observable result |
|---|---|---:|---|
| Filtered resident request and a competing requester | Passed | 0.287 | The service started hidden. A second requester received a busy error. The first selected a filename containing a space and received the exact NUL-separated `accept` response. The nonmatching PNG was excluded. The service hid again. |
| Requester exit, cancellation and reuse | Passed | 0.397 | Destroying the requester dismissed its dialog. A new requester received `cancel` after Escape. The original service remained the selection owner, and ownership ended when it exited. |
| Confirm save over an existing file | Passed | 0.828 | The first Enter left the picker open. The second Enter returned the requested NUL-terminated destination and exited successfully. Original file content remained intact. |

## External drag into a native GTK3 app

The test pressed on the Files row, moved through the threshold, crossed into a separate GTK3 process, and released after the native drop target accepted the action. That target extracted `text/uri-list`. An independent GIO file object parsed the delivered URI. All four drags delivered data and left the sources intact. Three filename cases failed the complete URI-identity assertion.

| Source file | Status | Seconds | URI path suffix received | Native GIO result |
|---|---|---:|---|---|
| `Ocean.txt` | Passed | 2.850 | `Ocean.txt` | Correct path |
| `Ocean Drop.txt` | Failed URI encoding | 2.712 | `Ocean Drop.txt` | GIO accepted the raw space. The encoded suffix is `Ocean%20Drop.txt`. |
| `Ocean#Blue.txt` | Failed file identity | 2.708 | `Ocean#Blue.txt` | Resolved to `Ocean`. The intended suffix is `Ocean%23Blue.txt`. |
| `Ocean%20Blue.txt` | Failed file identity | 2.716 | `Ocean%20Blue.txt` | Resolved to `Ocean Blue.txt`. The intended suffix is `Ocean%2520Blue.txt`. |

The selection responder in `src/bin/aurora-files/main.rs`, `handle_selection_request`, interpolates `drag.path.to_string_lossy()` directly into the URI. The fixture captured the raw payload before invoking the native parser. Outcomes do not depend on whether a similarly named destination exists. The tester made no application source changes.

## Timing and resource evidence

| Scenario | Wall time | One-second samples | Maximum observed interval | Peak sampled Files RSS | Peak sampled Files CPU |
|---|---:|---:|---:|---:|---:|
| Resident picker and save confirmation | 2.079 s | 2 | 1.001 s | 6.75 MiB | No consecutive live Files identity for an informative CPU maximum |
| Four native GTK3 drops | 11.511 s | 12 | 1.001 s | 5.75 MiB | 1% of one logical core |

The scoped test runner closed its clients and the private display. The ignored audit directory retains `pickeripc01/results.json`, its confirmation screenshot, `drop02/results.json`, four `drop02/uri*.json` consumer receipts and each scenario’s `samples.json`. Staging and one initial raw-space drop are excluded from these counts. Across this supplement the original binary recorded four passes and three failures. A future fix requires a separately attributed rerun.
