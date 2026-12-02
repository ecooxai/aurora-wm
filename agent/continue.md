# Aurora WM and Files v0.6.5 development

This branch starts at `49899f2` after the [v0.6.4 release](archive/continue-2026-12-02-v0.6.4.md). Work includes touchpad tap to click, Files viewer controls, and Power settings. The published v0.6.4 source remains tagged at `281f82b`.

## Keyboard input

Settings → Keyboard → Tap to click defaults to on. The preference is written to `touchpad_tap_to_click` in Aurora’s existing settings file. The WM applies it at startup and on XInput hierarchy/device changes to active slave pointers advertising the libinput tapping property. Pointer and scroll speeds retain their session defaults. Search for “Tap to click” in the Keyboard tab to reveal the switch.

On December 2, a read-only check of the physical CUST0001:00 04F3:30B7 Touchpad on `:0` found tapping enabled, a driver default of off, identity button mapping, the default one-finger button mapping, and tapping drag lock off. A local Xorg rule enables tapping on this host. No physical finger tap was observed in this inspection.

## Integration and verification

Feature integration and release verification are in progress. Before installing, use a fresh disposable X server, private HOME/XDG runtime and isolated D-Bus/user-manager access. Keep the existing `:11` preview and user clients untouched. Record timed tests, one-second resource samples, release hashes and any runtime verification here or in the linked final report.
