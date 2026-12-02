# Aurora WM v0.6.5

- **Tap to click** starts enabled on supported libinput touchpads. Change it in Settings → Keyboard. Aurora saves the choice across WM restarts and applies it to newly connected touchpads.
- **Image and video viewers** use the entire viewport for Fit. Top controls, media details and the video timeline overlay the picture on 50% black backgrounds. More stays in the top-right corner when the controls are hidden. The first details line places zoom, format, file size and filename together.
- **Settings → Power** lists current CPU and GPU frequencies next to utilization when the driver reports them. Intel’s estimated utilization uses a compact marker.

## Packages

| Package | Runtime |
| --- | --- |
| Aurora WM and Files for x86-64 | glibc 2.43 or newer |
| Aurora WM and Files for AArch64 | glibc 2.30 or newer |
| XLibre 25.1.11 for x86-64-v3 | glibc 2.42 or newer |

Verify the archive against `SHA256SUMS` or its adjacent `.sha256` file. Extract the matching application archive and run `NO_RESTART=1 ./install.sh`. A running WM can then reload with `aurora-wm --restart-wm` in its own X session. Reopen Files to use the new viewer. Embedded video uses the system FFmpeg and ffprobe. The companion XLibre archive is identical to the v0.6.4 download.
