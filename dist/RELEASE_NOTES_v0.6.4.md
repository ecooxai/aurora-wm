# Aurora WM v0.6.4

## Files viewers

- **Preview while seeking.** Hold the video timeline and drag with a mouse or finger. The picture follows the selected time while the timeline is held. Audio pauses during the drag. Release to resume the previous playing or paused state at the selected time.
- **Use source-pixel zoom.** Press `1` for 100% or `0` for Fit in either viewer. At 100%, one presentation pixel maps to one physical screen pixel. Zoom changes in 10-percentage-point steps. The fixed 2× controls and text keep their size across GDK scale settings.
- **Move a viewer.** Click or tap the picture, then press a second time, hold and drag. This moves the frameless window. Use a two-finger pinch to zoom and the video timeline to seek.
- **Read media details.** The image footer shows the detected file format, file size, source and displayed dimensions, and zoom. The video footer shows encoded and displayed dimensions, zoom, and the selected video and audio codecs and stream bitrates when available. Silent video has an explicit audio indicator. Fit displays the zoom percentage for the current viewing area.

## Start menu and session

File Manager appears directly below Terminal in the Start menu. About Aurora, at the bottom, opens Settings → About. This tab shows the versions and executable paths of the running WM and X server, the display identifier, system uptime and local date. A locally launched server can show its launch path when access to the executable link is restricted. RAM and swap usage appear in Power.

Choose **Restart WM** in the logout menu to reload Aurora on the current X display while keeping running applications open.

## Settings

- **Power and About** list GPUs individually, including PCI graphics adapters that expose no DRM node. Load from visible DRM clients carries an estimate label. In Power, a battery with suitable data shows charging or discharging watts. AC-only systems show their power source.
- **Startup** provides User, System and Other views. Services with visible listeners appear first, with ports on the right. Search by port number or TCP/UDP protocol. Other includes listening endpoints without a visible service owner.
- **Display** places brightness first. Drop-down controls select the output and available display options.

## Downloads

| Package | CPU | Minimum glibc |
| --- | --- | --- |
| Aurora WM and Files | x86-64 | 2.43 |
| Aurora WM and Files | AArch64 | 2.30 |
| XLibre 25.1.11 | x86-64-v3 | 2.42 |

Aurora Files uses system `ffmpeg` and `ffprobe` for embedded video. Both Aurora archives include the applications, installer and session launchers. The separate XLibre archive is the verified companion published with v0.6.3. Verify the downloaded archive with its adjacent SHA-256 file before installing.
