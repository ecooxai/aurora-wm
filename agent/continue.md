# Aurora WM and Files v0.6.5

This branch starts at `49899f2` after the [v0.6.4 release](archive/continue-2026-12-02-v0.6.4.md). The release adds touchpad tap to click, Files viewer controls, and current clocks in Power settings. The published v0.6.4 source remains tagged at `281f82b`.

## Keyboard input

Settings → Keyboard → Tap to click defaults to on. The preference is written to `touchpad_tap_to_click` in Aurora’s existing settings file. The WM applies it at startup and on XInput hierarchy/device changes to active slave pointers advertising the libinput tapping property. Pointer and scroll speeds retain their session defaults. Search for “Tap to click” in the Keyboard tab to reveal the switch.

On December 2, a read-only check of the physical CUST0001:00 04F3:30B7 Touchpad on `:0` found tapping enabled, a driver default of off, identity button mapping, the default one-finger button mapping, and tapping drag lock off. A local Xorg rule enables tapping on this host. No physical finger tap was observed in this inspection.

## Files and Power

The Files image and video viewers fit media to the full viewport. The 2× controls and metadata sit over the picture on half-opacity black. More stays at the top right when controls are hidden. The first metadata line gives zoom, format, file size and name.

Settings → Power shows available current CPU and GPU clocks alongside utilization. An asterisk identifies estimates from visible GPU engines. See the [release notes](../dist/RELEASE_NOTES_v0.6.5.md) for the package requirements.

## Installation and verification

Published 2026-12-02T03:22:01Z. The [v0.6.5 release](https://github.com/ecooxai/aurora-wm/releases/tag/v0.6.5) is public and latest. The tag points to `7ef08ab2f9dac7c57873a14dee88f9d0a2a014b8`. All 126 locked tests passed. The source produced verified x86-64 and AArch64 packages. AArch64 verification covered the ELF architecture, loader and glibc symbol requirements. The application runtime checks ran on x86-64. All seven anonymous downloads matched their release manifests.

The physical WM reloaded in place at PID 6085. Its 7 class-bearing clients kept their window identities. The physical X server retained PID 708. The physical server reported X.Org 21.1.23 (The X.Org Foundation, vendor release 12101023), with executable `/usr/lib/Xorg`. Intel UHD Graphics 620 (KBL GT2) and NVIDIA GeForce MX110 both retained direct rendering. The earlier :11 preview was already absent at preflight. Its display remained absent throughout installation. Files PID 7180 and its existing descendants stayed open. A separate disposable Files process opened the verified executable on a fresh authenticated private display.

The [verification report](reports/gpt-6.2-astra-release_integrator-wtruby-v0.6.5.md) records runtime checks, timings and all seven downloaded asset hashes.
