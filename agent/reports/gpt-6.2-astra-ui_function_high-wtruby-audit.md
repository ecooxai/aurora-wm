# Aurora private Settings, Files, terminal and clipboard audit

Ruby x86-64 candidate from source `351ea6b262c8994ad0a30779c840b21f90aca767`. The fixed native binaries used by this audit are identified below. The separate dock and application-switching follow-up has its own test gate.

**64 accepted action cases** across the private scenario groups: 58 passed, 1 unsupported, 5 intercepted. Each case groups steps that share one concrete assertion or outcome. These counts exclude the superseded assertions recorded below.

The Files and terminal actions ran as uid 1000 on an authenticated 1280×900 virtual X server at 1×. The Settings and clipboard actions ran with the candidate WM on that private display. The login HOME path remained /home/a, bound to a disposable fixture. The external site, iPad Xorg and production desktop were outside the private mount and network setup.

The private evidence directory contains process measurements, raw action receipts, fake command arguments, generated data and screenshots. The report names only synthetic wireless and service fixtures. The X server, clients, helper processes and jobs were confined to disposable mount, network, IPC and PID namespaces.

| Native binary | SHA-256 |
|---|---|
| WM | `60005784cdb654a0600677e526271517b6282b99c5922aead45f438e53bb82b6` |
| Files | `a55aacdaf21db2cb0ede08a79e7afd51a74b409b1705474b0e5b9a6a57805087` |

## Action matrix

Case numbers index the zero-based entry in each ignored scenario’s results.json. Settings tabs each received an actual user search. Intercepted rows prove the displayed action and its exact private backend call. Other rows using synthetic data report only observed UI behavior.

| User action | Status | Seconds | Observed evidence | Scenario |
|---|---|---:|---|---|
| Files start and idle shell presence | Passed | 0.198 | 640×500 ordinary window. No shell child before opening terminal. Header icons and default places visually inspected. | files02 #0 |
| New Folder | Passed | 0.236 | Aqua directory created | files02 #1 |
| Rename | Passed | 0.211 | Aqua renamed to Marine | files02 #2 |
| Context Copy and Paste into folder | Passed | 0.981 | context Copy and keyboard Paste retained exact payload | files02 #3 |
| Cut and Paste collision | Passed | 0.931 | collision retained original and moved numbered copy | files02 #4 |
| Pin folder using context menu | Passed | 0.650 | Folder context menu created an exact durable pin record. | files02 #6 |
| Text window edit save and dismiss | Passed | 1.119 | saved exact edited prefix and closed separate viewer | files02 #8 |
| Open expanded PTY, change directory and create a background job | Passed | 0.784 | First toolbar click expanded the terminal. CWD, shell PID and background job recorded through the real PTY. | files02 #9 |
| Split, hide and reopen while preserving PTY | Passed | 1.183 | The next clicks selected split, hidden and expanded modes. The original shell PID, job PID and working directory survived. | files02 #10 |
| Terminal configure and PTY resize | Passed | 0.916 | ['23 66', '33 108'] | files02 #11 |
| Terminal paste from X clipboard | Passed | 0.424 | selection became intended PTY command | files02 #12 |
| Independent terminal tab | Passed | 0.275 | ['original and second shell', 82, 109] | files02 #13 |
| Standalone terminal entry | Passed | 0.281 | ['separate terminal entry PID', 114] | files02 #14 |
| Picker open | Passed | 0.415 | [0, ['~/Test/pick/alpha.txt']] | files02 #15 |
| Picker cancel | Passed | 0.211 | [1, []] | files02 #16 |
| Picker multiple | Passed | 0.336 | [0, ['~/Test/pick/alpha.txt', '~/Test/pick/blue.txt']] | files02 #17 |
| Picker save | Passed | 0.210 | Save returned the requested path. A save picker selects a filename. It does not itself write a file. | files02 #18 |
| Picker directory | Passed | 0.223 | [0, ['~/Test/pick']] | files02 #19 |
| Cross-mount Trash refusal and source preservation | Unsupported | 0.821 | Independent mounts under the fixture. Visible Invalid cross-device link (os error 18). Original bytes intact, no orphan metadata or payload. Existing single-filesystem implementation. | extras01 #0 |
| Same-mount cancel and confirm Trash | Passed | 0.619 | Escape retained original, confirm saved exact payload and metadata | extras01 #1 |
| Create missing default sidebar folder | Passed | 0.600 | fresh sidebar created Documents and navigated there | extras01 #2 |
| Pin durability and hide in reopened Files | Passed | 3.468 | pin opened after process restart and hide was saved | extras01 #3 |
| Two-page PDF forward and reverse | Passed | 1.671 | Original samples hit the transient version label. Pixel (410,205) in the same three original snapshots measured RGB (204,0,0), (0,0,204), (204,0,0). Both page directions changed the document content. | extras01 #4 |
| OBJ drag rotation in Files | Passed | 1.773 | An asymmetric tetrahedron loaded. The wireframe-only crop changed from 5a83e4a8ed4b to 814092066ce3 on drag. | extras01 #5 |
| Wide wrapped selection and ANSI color | Passed | 2.024 | Exact 53-character UTF-8 clipboard across a soft wrap, including a double-width ideograph. ANSI red background measured RGB (190,58,66). | extras01 #6 |
| Tab search Display | Passed | 3.667 | Matching and empty queries produced different rendered results. Query Brightness. | settings01 #1 |
| Tab search Power | Passed | 3.704 | Matching and empty queries produced different rendered results. Query RAM. | settings01 #2 |
| Tab search Wallpaper | Passed | 3.642 | Matching and empty queries produced different rendered results. Query Wall. | settings01 #3 |
| Tab search Audio | Passed | 3.635 | Matching and empty queries produced different rendered results. Query Volume. | settings01 #4 |
| Tab search Bluetooth | Passed | 3.681 | Matching and empty queries produced different rendered results. Query headset. | settings01 #6 |
| Tab search Startup | Passed | 3.708 | Matching and empty queries produced different rendered results. Query audit-twin. | settings01 #7 |
| Tab search Apps | Passed | 3.753 | Matching and empty queries produced different rendered results. Query Terminal. | settings01 #8 |
| Tab search Shortcuts | Passed | 3.691 | Matching and empty queries produced different rendered results. Query Pointer. | settings01 #9 |
| Tab search Multitask | Passed | 3.556 | Matching and empty queries produced different rendered results. Query Merge dock. | settings01 #10 |
| Tab search About | Passed | 3.672 | Matching and empty queries produced different rendered results. Query Window manager version. | settings01 #11 |
| Multitask reversible switches | Passed | 4.172 | Dock placement plus keyboard, clipboard, screenshot, recording, display, audio and Wi-Fi visibility switches each changed the saved preference and were toggled back. | settings01 #12 |
| Wallpaper change and restore | Passed | 1.649 | Desktop wallpaper pixels changed and were byte-identical on restoration. | settings01 #13 |
| Bluetooth pairing helper interception | Intercepted | 0.649 | Private bluetoothctl discovery returned the synthetic headset. The add-device button launched the intercepted helper. | settings01 #14 |
| Isolated Network and Startup provider selection | Intercepted | 0.000 | Read-only command fixtures recorded second Wi-Fi adapter, IPv4 query, both systemd service scopes and socket inventory. No hardware or host service changed. | settings01 #15 |
| Display sleep interval plus and minus | Passed | 0.883 | ['sleep_after_secs=660', 'sleep_after_secs=600'] | controls01 #0 |
| Keyboard pointer and scroll sliders, reset, tap preference | Passed | 1.785 | Pointer and scroll slider positions both moved. Reset restored the initial content pixels. Tap-to-click preference changed and was restored on a virtual pointer. | controls01 #2 |
| Mock PulseAudio volume, outputs and inputs | Intercepted | 4.649 | Slider dispatched speaker-a 50%. Output switched to speaker-b then speaker-a. Input switched to mic-b then mic-a. Every backend command captured. | controls01 #3 |
| Four default-app category selectors | Passed | 6.830 | All four default-app category controls produced distinct app lists. | controls01 #4 |
| About version detail and back | Passed | 3.458 | Selected version detail showed Aurora WM 0.6.6 and returned to search. | controls01 #5 |
| Network settled search and selected connected interface | Passed | 6.500 | Settled Network search displayed Test Lab, selected second interface audit1, and 192.0.2.14/24. An absent query removed the rows. See exact spaces in the connect-command receipt. | controls01 #6 |
| Startup scope, duplicate units, details and changed port | Passed | 24.314 | Distinct User and System searches returned audit-twin.service. Opened detail. After the documented cache interval, active/running became inactive/dead and Other listener 127.0.0.1:48321 disappeared. | controls01 #7 |
| Open and Escape resolution, scale and rotation | Passed | 7.999 | Resolution, scale and rotation choices opened separately. Escape removed each dropdown and restored pixels under it. | morectrl01 #0 |
| Compositor preference toggle and restore | Passed | 1.486 | ['compositor_enabled=1', 'compositor_enabled=0'] | morectrl01 #1 |
| Wi-Fi refresh, disconnect confirmation and radio toggles | Intercepted | 10.945 | Cancel issued no command. Confirm requested nmcli dev disconnect audit1. Explicit rescan requested --rescan yes. Radio off and on both dispatched. | morectrl01 #2 |
| Connect through exact padded network row | Intercepted | 6.895 | Captured nmcli dev wifi connect with a single SSID argument containing two leading and two trailing spaces. | morectrl01 #3 |
| Clipboard menu Select All | Passed | 1.363 | Ctrl+A selected exact editor text | clipboard03 #0 |
| Clipboard menu Copy | Passed | 0.300 | Ctrl+C set exact X CLIPBOARD selection | clipboard03 #1 |
| Clipboard menu Undo | Passed | 1.347 | Ctrl+Z removed the inserted exclamation | clipboard03 #2 |
| Clipboard menu Redo | Passed | 0.298 | Ctrl+Shift+Z restored exact text | clipboard03 #3 |
| Clipboard topbar long-press Paste | Passed | 1.508 | Text long-press delivered Ctrl+Shift+V and pasted exact bytes once. Also reproduced the documented compatibility limit in a Ctrl+V-only reference editor. | clipboard03 #4 |
| Clipboard history fixture entries | Passed | 25.258 | Waited for both synthetic X11 owners to reach durable history. Selecting the newest item delivered Ctrl+V and the exact second value to the ordinary editor. | clipboard03 #5 |
| Files More visibility, path copy, parent copy and sort menus | Passed | 3.686 | Show/Hide restored original rows. Copy path and Copy parent path exported exact X clipboard text. Name, Date and Size choices were activated. Sort-order permutations were not asserted. | fileterm01 #0 |
| Scrollback up and down, inactive tab output, split divider resize | Passed | 6.041 | Page-up changed terminal content and page-down restored it. An inactive tab completed a job. Reopening it returned to the same shell. Dragging the splitter resized the PTY from 12×75 to 16×75. | fileterm01 #2 |
| Terminal exact 16 KiB paste and refusal above 4 MiB | Passed | 8.524 | A raw PTY reader received all 16,384 intended bytes. The 4,194,305-byte selection delivered zero bytes. Separate receiver and X clipboard owner. | fileterm01 #3 |
| Default Browser, Photo, Video settings and actual Terminal launch | Passed | 3.034 | Browser, photo and video defaults each changed twice on disk. The Terminal choice launched an actual XTerm in the namespace. | final01 #0 |
| Keyboard shortcut cancel, rebind and restore | Passed | 1.476 | Ctrl+Alt+O remained on cancel, became Ctrl+Alt+J then restored | final01 #1 |
| Create folder tab and switch in both directions | Passed | 2.246 | both tab directories received the intended child | final01 #2 |
| Clipboard history into native embedded terminal | Passed | 10.259 | Selected clipboard history into the actual Aurora terminal. Executing the pasted command wrote the verified fixture payload. | clipmedia01 #0 |
| Clipboard image long-press to ordinary client | Passed | 10.909 | The cached image owner received Ctrl+V at an ordinary client on long press. The receiver wrote exactly the original 12×8 PNG bytes. | clipmedia02 #0 |

## Measured resources

Each test monitor sampled once per second by monotonic deadlines. Records contain process name, PID, parent, kernel start ticks, resident memory and CPU deltas for every visible process in the namespace. CPU percentages use one logical core as 100%. System totals include unrelated concurrent jobs. Screenshot capture, fixture backends and UI rendering contributed to the interactive peaks. Use the separate matched native/iPad performance gate for steady-state comparisons.

| Scenario | Wall seconds¹ | Samples | Largest sample gap, s | WM peak RSS, MiB | Files peak RSS, MiB | Peak WM / Files CPU, % |
|---|---:|---:|---:|---:|---:|---:|
| files02 | 15.202 | 16 | 1.001 | — | 7.2 | — / 6.0 |
| extras01 | 11.423 | 12 | 1.000 | — | 27.1 | — / 3.0 |
| settings01 | 56.309 | 57 | 1.001 | 27.5 | — | 29.0 / — |
| controls01 | 53.162 | 54 | 1.001 | 15.8 | — | 34.0 / — |
| morectrl01 | 31.910 | 32 | 1.000 | 15.4 | — | 8.0 / — |
| clipboard03 | 32.125 | 33 | 1.001 | 14.9 | — | 3.0 / — |
| fileterm01 | 19.447 | 20 | 1.001 | — | 8.3 | — / 7.0 |
| final01 | 9.409 | 10 | 1.001 | 15.9 | 5.6 | 12.0 / 2.0 |
| clipmedia01 | 22.099 | 23 | 1.000 | 14.8 | 7.2 | 2.0 / 2.0 |
| clipmedia02 | 12.052 | 12 | 1.001 | 14.8 | — | 1.0 / — |

¹ Wall time spans fixture creation through final result flush and teardown. Action timings in the matrix use monotonic timestamps. Largest accepted case was 25.258 s. Longest accepted scenario was 56.309 s. No build ran in this audit harness.

## Exclusions, corrections and limits

- The first Files harness selected rows during a preview and assumed the title of a picker. The accepted run uses keyboard selection or picker class and checks the resulting filesystem, window or selected output. The initial sidebar navigation assumed an unscrolled sidebar immediately after pinning. The corrected fixture uses a fresh process and verifies creation plus navigation.
- The first Trash setup used separate bind mounts. This exposed the existing unsupported cross-filesystem move and its visible recoverable error. A second fixture put data and source on the same mount to verify normal Trash. The original PDF sample landed on the temporary version badge. Corrected colors come from the same original snapshots at a document-content coordinate.
- The Settings capture initially called an unavailable geometry utility. Later snapshots show the actual private Settings and all eleven search views. Early Network queries happened before the asynchronous update. The accepted Network checks wait for populated association data. Startup inspections use the correct User, System and Other scopes and the 10-second refresh cache. The first Display assertion sampled a focus outline along with the menu. The replacement measures the dropdown content independently.
- F9 is outside the printable-key capture range. The accepted binding test uses Ctrl+Alt+J and restores Ctrl+Alt+O. The first clipboard run assumed all text paste uses Ctrl+V. The documented text hold emits Ctrl+Shift+V, while history selection in an ordinary editor emits Ctrl+V. The first history run changed owners faster than the five-second idle poll. The accepted run waits for both acknowledged values. A Tcl text conversion altered bytes in the first image-test receiver. The accepted receiver writes binary selection output directly.
- Not exercised here: physical brightness and modesetting, physical pointer/touch recognition, real speaker or microphone signal, Bluetooth pairing with hardware, live network changes, actual services, or destructive session commands. Folder drag-and-drop to a separate application, picker-service protocol over IPC, picker overwrite confirmation, PDF zoom/rotation and a physical multitouch gesture have no pass in this matrix. The inspected PDF supports page changes, and the OBJ supports drag rotation.
- The dock switcher, workspace controls, Power-frequency truth, zoom holds and actual iPad performance belong to the separate integration evidence. Available Settings actions left without a dedicated assertion here include a newly applied scale or rotation, brightness or refresh-rate changes, customized terminal-command text, every individual installed app and shortcut mapping, and network-restart confirmation. No public artifact or new product code was produced by the tester.

The action scripts, all raw attempts, screenshots and per-PID samples remain under `target/gpt-6.2-astra-ui_function_high-wtruby-audit/` on Ruby. Interval coverage, behavior under isolated backends and the excluded conditions above define the scope of this report.
