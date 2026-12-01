# Aurora WM and Files v0.6.4 candidate

Handoff date is 2026-12-02 in Asia/Shanghai. Work started from `3ab7fda6cd10574f44fbf2270d6f494667bc4f90` on `gpt-6.2-astra-aurora_intake_drag-gestures-media-settings`. The latest verified published release at the time of this source handoff was [v0.6.3](archive/continue-2026-12-01-v0.6.3.md).

## Files

A quick click or tap followed by a held second press moves an image or video window. Dragging the video timeline previews the selected frame before release. The picture uses physical pixels independently of GDK scale. Press `1` for 100% and `0` for Fit. The controls and text use a fixed 2× scale. The footers show source and displayed sizes, actual fitted zoom and available media details.

## Desktop and Settings

File Manager appears directly below Terminal in the Start menu. About Aurora opens the About tab from the bottom of the menu. About shows the running WM and X server versions and paths, display, system uptime and local date. Power retains the RAM and swap figures. Restart WM in the logout menu reloads the current WM in place.

Settings lists individual GPUs, including PCI-only adapters. GPU estimates derived from visible clients carry a label. Battery data can show charging or discharging watts. Startup provides User, System and Other views with searchable listening ports. Display places brightness first.

Read the [candidate verification report](reports/gpt-6.2-astra-release_integrator-wtruby-v0.6.4.md) for observed behavior and coverage. The exact-source builds, live desktop installation and public release still need their own receipts. The [release notes](../dist/RELEASE_NOTES_v0.6.4.md) describe the controls and packages.
