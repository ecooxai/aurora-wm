# Aurora WM function audit plan

**Status — Proposed.** This matrix identifies the checks proposed for the Power and Files zoom update. The verification report records which checks actually ran, on which display, and their outcomes. Source baseline `0089a987` and initial implementation `d169f1d`.

| Area and source | Proposed checks and evidence |
|---|---|
| Window management — clients, workspaces, events, keys | Enumerate bound actions and exercise two disposable clients. Record focus, geometry, mapping, workspace and X properties for moving, resizing, minimizing, maximizing, fullscreen and workspace switching. Check client identities after the WM handoff. |
| Panel, dock, folder and hold menus | Exercise each visible menu entry against a disposable target. Check activation, dismissal, hit areas and focus restoration. |
| Clipboard — clipboard_ui | Set known text and history values. Verify exact Copy, Paste, Select All, Undo and Redo results in a disposable editor. Isolate history-clearing checks. |
| Screenshot, recording, session controls and touch keyboard | Check capture dimensions and decode a short recording. Type using the on-screen keyboard. Intercept session-ending commands in an isolated environment and record what was intercepted. |
| Settings — model, settings_catalog, settings_events | Inspect Display, Multitask, Power, Wallpaper, Audio, Network, Bluetooth, Startup, Apps, Shortcuts and About. Enumerate actionable rows, exercise search and scrolling, verify reversible edits and restore previous state. Record unavailable hardware or backends. |
| Power, network and system telemetry | Compare displayed clocks and source labels with the active or selected-rate interface. Check MHz placement, fixed load alignment, battery readings and unsupported states. Inspect services and ports. Exercise multiple adapters and padded SSIDs with fixtures while preserving the device connection. |
| Files — places, picker, fsmodel, main | Use a disposable tree and supported XDG isolation. Preserve the physical tablet user's login HOME. Exercise navigation, pins, missing-directory creation, picker completion and cancellation, and the actual context menu operations. Verify paths, file contents and persistence. |
| Terminal — term, terminal_ui | Check split, fullscreen, hide and reopen with an identifiable shell job. Exercise working directory changes, keyboard input, ANSI, wide and wrapped output, resizing, scrolling and copying. |
| Viewers — viewer, imgwin, media_controls, video_ui, video_surface, video_backend | Check the available text, PDF, OBJ, image and video controls. Exercise Fit, pan, play, seek, exact zoom stops and one-second feedback. Inspect hidden information, paused expiry, input routing and rounded video badge corners. |
| Performance and resources | Match baseline and candidate workloads, media, display geometry and client counts. Record one-second CPU and RSS observations by PID and start identity during idle, active, repeated open/close and settled states. Time individual cases. Explain steps over five minutes. Record latency and frame timing only with a direct measurement. |

## Zoom acceptance criteria

The first positive whole multiple of source-pixel magnification crossed in either direction holds for three seconds measured with a monotonic clock. Forward input during the hold refreshes the one-second percentage display and consumes cumulative pinch motion. A held input leaves the original three-second deadline in place. At expiry, further input can advance. Ending input leaves the view at its current scale. A deliberate reversal may move away immediately. Fit and original size position explicitly, and panning remains available independently.

Deterministic cases should cover the boundary at 2999 and 3000 milliseconds, successive milestones, both directions, reversal, explicit positioning, resize and a new file. Rendering checks should distinguish visible feedback, held-value renewal and the work needed to present a previously hidden badge.

## Recording results

Use **Passed**, **Failed**, **Intercepted**, **Unavailable** or **Untested** for individual operations. Record test fixtures, inputs, visible or programmatic evidence and any cleanup. Flag the particular case affected by an interruption and retain completed independent evidence. Keep session-ending operations and network changes inside a verified recovery or interception setup.
