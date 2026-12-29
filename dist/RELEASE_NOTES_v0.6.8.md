# Aurora WM v0.6.8

## Fixes

- The desktop no longer stops for a second or more while the system's power profile service is slow to answer. Aurora asked it every few seconds and waited for the reply. It now asks in the background, every 30 seconds, or every 5 seconds while Settings → Power is open.
- Display information is read from what the X server already knows. A full probe of every monitor connector, which can stall the screen on some monitors, now runs only when no usable display is reported.
- Changing the brightness in software no longer probes the monitor connectors.
- The built-in folder window is reread only while it is shown, so a sleeping disk or a stalled mount cannot hold up the desktop when it is closed.
- Opening Settings → Wallpaper no longer leaves about 27 MiB of extra memory held afterwards.
- Previews of images that left the clipboard history are released from memory.

## Included since v0.6.7

- The touch keyboard accepts several fingers, has compact layouts and can be dragged past the screen edges.
- Apps stay in the top bar, search works in place, text and pointer can be larger, and typing keeps its target.
- Screen recording works on pipe sinks. Adreno GPUs and ARM CPU names are shown.

## Known limits

- The terminal does not draw italic text.
