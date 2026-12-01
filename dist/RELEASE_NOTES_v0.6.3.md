# Aurora WM v0.6.3

## Files on the desktop

- New Files windows open 500 logical pixels tall when the display has room. On a shorter display, the window height shrinks to fit.
- Files appears in the top bar with the other running applications. Aurora WM and Aurora Files each show their version in the center for three seconds at startup.

## Image and video controls

- Click or tap the image or video to show or hide the upper-right menu, maximize and close controls. The viewer supplies its own controls.
- Change zoom in whole 10-percentage-point steps. Two-finger pinch uses the same steps. Use Fit to return to the available viewing area.
- The video timeline stays below the picture. Press or drag it with a pointer or touch to seek, including while paused. The timeline remains visible when the upper-right controls are hidden.

## Video playback requirements

Aurora Files reuses the FFmpeg programs used by Aurora screen recording. Install `ffmpeg` and `ffprobe` for the target CPU with the needed media codecs, the fps and scale filters, and rawvideo output. Both application packages use the same system-tool interface. Playback was tested with FFmpeg 8.1.2. Files can browse folders, open its terminal and display images independently of FFmpeg.

Embedded audio uses an available PulseAudio-compatible server, including PipeWire's Pulse server, or ALSA when the installed FFmpeg build provides that output. Files continues showing the video with a status message if audio output is unavailable. The upper-right menu includes **Open in external player**.

Video starts at up to 30 frames per second, 0.92 megapixels per frame and 1280 pixels on the long edge. Maximizing or zooming into a sufficiently large source can raise the limit to 2.07 megapixels and 1920 pixels on the long edge for that viewer. For a 16:9 video, these limits correspond to 1280×720 and 1920×1080. Zoom percentages refer to the original display-oriented source size. Very large sources and extreme zoom use the retained decoded image.

## Downloads

| Archive | CPU | Minimum glibc |
|---|---|---|
| Aurora applications | x86-64 | 2.43 |
| Aurora applications | AArch64 | 2.30 |
| XLibre 25.1.11 and its open-source modules | x86-64-v3 | 2.42 |

The Aurora archives include the applications, installer, desktop and portal files, and session launchers. The separate XLibre 25.1.11 archive is the same verified download published with v0.6.2. The AArch64 applications run against a compatible X server on the destination system. Each archive has an adjacent SHA-256 file.
