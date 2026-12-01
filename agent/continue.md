# Aurora WM and Files v0.6.4

Published 2026-12-01T17:46:04Z. The [v0.6.4 release](https://github.com/ecooxai/aurora-wm/releases/tag/v0.6.4) is public and latest. The tag points to `281f82b3d3b62f4eda816ddf0002850837030e96`. The previous handoff is [archived here](archive/continue-2026-12-01-v0.6.3.md).

## Files

A quick click or tap followed by a held second press moves an image or video window. Dragging the video timeline previews the selected frame before release. The picture uses physical pixels independently of GDK scale. Press `1` for 100% and `0` for Fit. The controls and text use a fixed 2× scale. The footers show source and displayed sizes, actual fitted zoom and available media details.

## Desktop and Settings

File Manager appears directly below Terminal in the Start menu. About Aurora opens the About tab from the bottom of the menu. About shows the running WM and X server versions and paths, display, system uptime and local date. Power retains the RAM and swap figures. Restart WM in the logout menu reloads the current WM in place.

Settings lists individual GPUs, including PCI-only adapters. GPU estimates derived from visible clients carry a label. Battery data can show charging or discharging watts. Startup provides User, System and Other views with searchable listening ports. Display places brightness first.

## Installation and release

All 121 locked tests passed on the tagged source. Both architectures preserved all three executable hashes on the final incremental build. AArch64 compatibility was checked from the ELF architecture, loader and symbol versions. Native runtime tests ran on x86-64.

The physical WM on `:0` reloaded in place at PID 479947. The retained `:11` WM stayed at PID 411394 with its previous executable mapping. The sessions share a user service manager, so the preview remained on its existing version. All 0 class-bearing clients on `:11` and 14 on `:0` present immediately before installation retained their window identities. Xvfb PID 411386, XLibre PID 479502 and the VPN process PID 480015 retained their start times. Both Intel and NVIDIA passed direct-rendering checks on `:0`. A separate Files process opened its own window on a fresh private Xvfb with the new binary. XRes verified ownership before it closed normally. The existing physical Files process (PID 1021432) and its descendants stayed open. Reopen Files when convenient to use the v0.6.4 viewer in a new process.

The [verification report](reports/gpt-6.2-astra-release_integrator-wtruby-v0.6.4.md) records final timings and all seven downloaded asset hashes. See the [release notes](../dist/RELEASE_NOTES_v0.6.4.md) for the package requirements.
