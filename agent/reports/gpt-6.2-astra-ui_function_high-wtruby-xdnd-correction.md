# Aurora local-file drag correction

Frozen source `0a7e67b234abad5d2a14fc2c1eb6d033e6733648` passed all ten private native action cases below on Ruby x86-64. The [original picker and drag report](gpt-6.2-astra-ui_function_high-wtruby-picker-xdnd.md) retains the previous binary’s raw-space URI and wrong-file results for hash and literal percent names.

| Candidate binary | SHA-256 |
|---|---|
| WM | `ca32559e14f0d92d3b59ddb183220ce034573699780b83563f723e755a7120d5` |
| Files | `b5c3176e5438fb1ac0d0c38798067c06e2c896f71bfb8c113036f2eb57302967` |

## Files to a separate native GTK3 receiver

Every row was dragged by pointer from a fresh ordinary Files window into a separate native GTK3 application. Its callback captured the complete `text/uri-list` selection including the CRLF terminator. GIO then resolved the selected URI to an existing file. Each result matched the original Unix filename bytes, inode and content. Every source remained intact.

| Source name | Encoded final URI component | Result | Seconds |
|---|---|---|---:|
| Ocean.txt | `Ocean.txt` | Passed | 3.084 |
| Ocean Drop.txt | `Ocean%20Drop.txt` | Passed | 3.024 |
| Ocean#Blue.txt | `Ocean%23Blue.txt` | Passed | 2.952 |
| Ocean%20Blue.txt | `Ocean%2520Blue.txt` | Passed | 2.965 |
| Ocean?Blue.txt | `Ocean%3FBlue.txt` | Passed | 2.946 |
| Café 界.txt | `Caf%C3%A9%20%E7%95%8C.txt` | Passed | 2.959 |
| Ocean- followed by byte 0xFF, then .txt | `Ocean-%FF.txt` | Passed | 2.941 |

## Native GTK3 source to the WM folder

A separate GTK3 app advertised native URI-list drag data. Pointer input dragged the supplied selection into the WM’s displayed folder window. The positive-case receipts contain the original URI, saved filename bytes and payload digest for each item. The destination copy had a distinct inode and matched the source content.

| Input | Result | Seconds |
|---|---|---:|
| Seven encoded local paths covering the same seven names | All seven files were copied with exact filenames and distinct per-file payloads. Literal `%20` survived as those three characters. | 2.124 |
| Localhost authority and encoded space | Correct local path and content copied. | 2.050 |
| Non-local authority | Source delivered the URI to the WM. No file appeared in the local destination. | 2.436 |

The shared codec also has unit coverage for embedded CR/LF, non-UTF-8 path bytes, malformed escapes, absolute-local-only parsing, comment records, and the distinction between a literal percent escape and a decoded byte. This report’s native checks directly exercise a real Unix filename containing byte 0xFF in both directions.

## Resource and cleanup receipt

Each scenario used disposable credentials and fixture files on an isolated X server, with a real login HOME path and a private mounted home directory. The complete process namespace, CPU deltas by process identity, RSS, host CPU and available memory were sampled at one-second deadlines. Wall time includes setup and cleanup.

| Scenario | Wall seconds | Samples | Max interval | Peak sampled RSS, MiB | Peak sampled CPU, one-core % |
|---|---:|---:|---:|---:|---:|
| drop-final01 (aurora-files) | 21.700 | 22 | 1.005 s | 5.75 | 1.0 |
| wmreceive-final01 (aurora-wm) | 10.389 | 11 | 1.001 s | 14.61 | 10.0 |

The fixture closed both native applications and the isolated X server after each run. Raw measurements and per-file receipts remain in the ignored UI audit directory. These are targeted functional samples. The separate performance and physical-device reports cover those environments.
