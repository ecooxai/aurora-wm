# Aurora desktop release

Ruby’s only X display, `:0`, runs the Aurora WM built from `2fa5d7c3487edd582d4fa0c6f17cacbdb4add8a1` after an in-place reload. Ruby also has the updated Files executable installed for future launches. The existing Files window and its shell jobs continued running on their original process images. All 18 original X windows with WM_CLASS and all 50 processes in the existing Files tree retained their identities, including jobs on six TTYs.

## What changed

- **Aurora Files** opens directly in the browser. The terminal button cycles through an expanded terminal, a resizable split and hidden mode. Existing shells continue running when hidden. The separate **Aurora Terminal** launcher starts in expanded mode.
- Files can follow directory changes in the selected shell. Directory and sidebar menus let users add or hide places persistently. The terminal handles wrapped text selection, bounded clipboard operations and background shell output using the project's existing dependencies.
- Every Settings tab has a Search control. Startup distinguishes user and system services, shows runtime state and visible listeners, and updates open details as services change. Wi-Fi details follow the selected network adapter, including its precise SSID.

## Quality scores and verification

| Iteration | Assessed scope | Score |
| --- | --- | --- |
| 1 · `c3a4c2c` | First native Files, terminal and Settings candidate | 86/100 |
| 2 · `d6389a0` | Combined native candidate, with two Settings issues open | 93/100 |
| 2 · Files and terminal | Isolated native Files and terminal interaction | 96/100 |
| 3 · `2fa5d7c` | Final verified native candidate | 97/100 |
| Installed Ruby desktop | Handoff, existing clients and jobs, binary hashes and launcher resolution | 97/100 |

The final native release passed 90 unit tests. GUI verification covered 40 Files assertions and 14 Settings assertions. The native build took 110.353 seconds and the AArch64 build took 100.916 seconds. Both Ruby desktop entries and the WM’s configured terminal shortcut resolve to the newly installed Files executable.

The physical Ruby desktop did not meet the 30-second idle and awake condition during the post-install check. The independent tester checked for 120 seconds and launched no new window. The interactive tests used the byte-identical Files executable on an isolated X display. The AArch64 binaries passed the build and checksum checks. The existing iPad device lock stayed occupied throughout both bounded attempts, so the tablet has no new runtime score or installation from this release.

[Read the technical handoff for hashes, rollback copies, timings, resource samples and coverage limits.](../continue.md)
