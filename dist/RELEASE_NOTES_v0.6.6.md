# Aurora WM v0.6.6

- Settings → Power shows the mean observed CPU frequency across sampled online logical CPUs. CPU and GPU clocks use MHz throughout. Each clock stays in the same column as utilization changes.
- Each system battery has its own right-aligned wattage in the CPU utilization column. The battery state identifies the direction of power flow. The reduced right margin leaves more room for device details in narrow Settings windows.

## Packages

| Package | Runtime |
| --- | --- |
| Aurora WM and Files for x86-64 | glibc 2.43 or newer |
| Aurora WM and Files for AArch64 | glibc 2.30 or newer |
| XLibre 25.1.11 for x86-64-v3 | glibc 2.42 or newer |

Verify the archive against `SHA256SUMS` or its adjacent `.sha256` file. Extract the matching application archive and run `NO_RESTART=1 ./install.sh`. A running WM can then reload with `aurora-wm --restart-wm` in its own X session. Reopen Files to use the new viewer. Embedded video uses the system FFmpeg and ffprobe. The companion XLibre archive is identical to the v0.6.5 download.
