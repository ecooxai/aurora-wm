# Aurora Files, terminal and Settings handoff

Ruby’s live WM and its installed Files executable were built from `2fa5d7c3487edd582d4fa0c6f17cacbdb4add8a1`. The existing Files process retained its original executable mapping. The branch is `gpt-6.2-astra-aurora_apps_steward-files-terminal-settings`. Its starting commit was `ea16f114739ed70ef565153bd4fff474f4af888a`. Subsequent handoff commits record documentation. Use the source revision above to reproduce the binaries.

## Using the release

Open **Aurora Files** for the file browser. Its terminal button cycles through expanded terminal, split view and hidden. Drag the split divider to adjust the terminal height. The **Aurora Terminal** desktop entry opens directly in expanded mode. Ordinary file browsing starts without a shell or PTY. Opening the terminal creates its first shell. Hiding it preserves tabs and jobs. The visible file list can follow a directory change in the active shell. Selection, keyboard input, clipboard operations and background output use Aurora’s own terminal implementation. `Cargo.toml` and `Cargo.lock` match the baseline byte for byte.

Use a directory’s context menu to add it to the sidebar, or a sidebar item’s context menu to hide it. The preferences file is `$XDG_CONFIG_HOME/aurora-files/sidebar`, or `~/.config/aurora-files/sidebar` by default. Older pins are read on first use. Sidebar saves preserve arbitrary Unix path bytes and merge concurrent visibility changes under a lock.

Each Settings tab has a Search control for its own entries. Startup shows user and system service inventories with service-file status, runtime state and visible listening endpoints. Select a service to inspect it. The open detail updates when its state or ports change. If it disappears, the list retains the search query. Wi-Fi details associate the address and exact SSID with the selected adapter. The regression suite verifies that browsing alone leaves service and network configuration intact.

## Ruby installation and rollback

At 12:05:09 UTC on 2026-11-28, Ruby had one X socket, `:0`, owned by the desktop account `a` (UID 1000). The deployment preserved the live session. Xorg PID 2859 (start tick 2798), Aurora WM PID 634791 (1443409) and the existing Files PID 1074377 (2042327) continued across replacement. All 18 X windows with WM_CLASS retained their identifiers and captured class/PID properties. All 50 members of the existing Files process tree retained their PID, start tick, process group, session and TTY. The old Files process continued through its open executable mapping. Linux appended ` (deleted)` to that process’s executable link after the atomic rename. Forty-nine descendants retained even the original executable pathname.

| Program | Installed SHA-256 | Previous SHA-256 |
| --- | --- | --- |
| `/usr/local/bin/aurora-wm` | `2607ab97972a1f4210161f11731bd029caa8e81cf9f64eddcd01d3da3a745c71` | `31e155235424538d699f4ab3df0eb25191f60898c22ad8555b4b412ec5f290c8` |
| `/usr/local/bin/aurora-files` | `fe1c4ab79cded66c2be8ba3e062733dcd4f2c3133b81647d95506baf4c60cb98` | `b02d8cf5759e4dd9ddf3d2a81cd9f832e8110afa81285f0c0bb6db8c0daebed1` |

Independent backup copies are in `/var/tmp/gpt-6.2-astra-aurora_apps_deploy-wtruby-2fa5d7c3487e-20261128/previous-aurora-{wm,files}`. Each copy has the original SHA-256, owner, mode, mtime, ACL, extended attributes and capabilities. The two installed desktop entries matched the source assets. The expected `/usr/local/libexec/aurora-renice` and `/usr/local/bin/aurora-renice` paths were absent at both snapshots.

For a rollback, verify the previous hashes in the table and take fresh session snapshots. Stage copies of the previous executables on the installation filesystem with the captured metadata. Atomically rename them over the canonical paths. Invoke the retained restart-capable release binary with `--restart-wm` as the original session owner using the live WM’s display environment. Confirm the running executable hash, WM selection, Xorg and external clients. Existing Files jobs keep running until the user closes their windows.

The handoff took 3.101 s. The supported restart request reached the new WM image in 0.044 s. Four one-second resource samples recorded peak WM RSS of 19.31 MiB and peak CPU of 18% of one core. Minimum available system RAM was 25,292.7 MiB. Raw brightness, actual brightness and panel power were 3589/3589/0 before and after. These measurements describe this handoff interval.

## Verification

| Scope | Result and cost |
| --- | --- |
| Locked native test harness | 9.097 s to compile. 90 tests passed as UID 1000, 40 Files and 50 WM. Three harnesses ran in 1.329 s total. |
| Native x86-64 release | 110.353 s. Peak sampled build RSS 1,158.7 MiB. |
| AArch64 release | 100.916 s. Peak sampled build RSS 1,264.2 MiB. |
| Files GUI | 40 assertions, 96/100 for the tested scope. Both desktop entries, sidebar persistence, arbitrary filenames, shell directory tracking, selection, clipboard bounds and jobs under background output were exercised. The tested executable is byte-identical to this native Files release. |
| Settings GUI | 14 assertions across two runs lasting 54.99 s and 34.10 s. Verified 11 Search controls, exact identity across same-named user/system services, in-place detail refresh and removal with the query retained. Two-adapter fixtures preserved the selected interface address and surrounding spaces in its SSID. Native QA score 97/100. |
| Read-only service inventory | Earlier verification of the same collection backend matched all 125 user and 455 system service entries in Ruby’s live inventory at the time of that check. Counts vary as units change. |

Normal Files browsing measured 7.38 MiB RSS and median CPU of 1% of one core. Background output measured 2% median CPU and 3% peak. The stress case reached an RSS plateau of 60.5 MiB. Settings’ open-detail refresh test had median WM CPU of 0%, peak 9% and peak RSS of 13.15 MiB. The isolated X11 tests exercised software rendering. Hardware GPU acceleration and an external monitor were outside these checks.

The native build receipt is `.git/aurora-apps-compile/2fa5d7c3487e/build-receipt.json` on Ruby (SHA-256 `1639ca9023a3ac98c36d9af0c22c2d239d90b361e6a822f4ab59a793c6417816`). It identifies all nine build artifacts. The before/after live snapshots, resource CSV and release receipt are in `.git/aurora-apps-compile/2fa5d7c3487e/ruby-rollout-gpt-6.2-astra-aurora_apps_deploy-wtruby-20261128/` in the same checkout.

## Remaining hardware and terminal coverage

Full horizontal resize reflow, complex grapheme-cluster editing and XIM composition remain outside the terminal coverage. [The previous WM hardware handoff](archive/continue-20261128T120828Z-gpt-6.2-astra-aurora_apps_deploy-wtruby.md) retains its original brightness recovery data, fullscreen gesture measurements, original backup locations, external-display limitation and six-second polling-only recovery probe. That handoff recorded independent operation of the built-in panels. A second physical HDMI sink, a live full-scale audio sweep and autonomous iPad restore without a second reset remain to be checked under the device lock.

## Installed launchers and foreground verification

Gio, running as the desktop user, selected `/usr/share/applications/aurora-files.desktop` and `/usr/share/applications/aurora-files-terminal.desktop`. Both are visible application-menu entries. Their commands are `aurora-files %f` and `aurora-files --terminal`, respectively. Both resolve to the installed Files SHA-256 in the table. The WM quick action also uses the user’s configured `terminal=aurora-files --terminal`.

Independent post-installation verification reproduced the native WM SHA from both the live process and installed file, checked its X selection, and compared all 18 class-bearing windows and 50 existing Files process identities. The foreground smoke test measured only 1,455 ms of inactivity on its initial check. Its separate 120-second passive wait ended before the 30-second idle and awake condition was met. It launched zero applications, sent zero input events and left no watcher. The functional Files and terminal interaction results above come from the isolated runs using the exact installed binary.

## Iteration scores and device gate

Independent QA assessed the first full native candidate (`c3a4c2c`) at 86/100. The next native candidate (`d6389a0`) scored 93/100 overall and 96/100 for Files and terminal. Two Settings problems remained in the combined candidate. The final native candidate (`2fa5d7c`) received 97/100 for the verified scope. The independent Ruby handoff and launcher assessment also received 97/100. Its normalized comparison covered six existing TTYs. Its comparison record, `independent-session-comparison.json`, has SHA-256 `402ee3d12aa9f76fb70bfa2cae45dea8a294930aa641f34ab2a4d6656e38487e`. The original `release-receipt.json` has SHA-256 `ae6bd665d1597dd5429fd15d8aed57c573699e8cb187c061a493ac1e261f1600`.

The staged AArch64 WM has SHA-256 `3f829aa849925f6b7335bac536b360b8a19a5422f9cfbdd5efa6572bb2f964d8`. Files has SHA-256 `29945627dd1ec04f6e4e277005e7fba67ce42f00eefd5b59d7e631e396e2391d`. The existing iPad GPU test lock stayed occupied through both bounded device checks. The first made 21 nonblocking attempts in 120.001 s, ending at 11:59:58 UTC. The second made 121 attempts in 120.001 s, ending at 12:13:31 UTC. The same external flock process held the lock at both ends of the second window (PID 285999, start tick 20188158). Both checks exited before launching any app on the tablet. The physical X display was the only display socket at the second timeout, and no watcher remained. The tablet received no install or restart. Its Files and Settings runtime and quality score remain pending a quiet lease. Ruby’s second gate receipt is `.git/aurora-apps-compile/qa3-tools/tablet-stage/lease-run2.log` (SHA-256 `114f1f03c661f266aacee3894ca1acd65fc0a842c177d0afed76fff32284f875`).
