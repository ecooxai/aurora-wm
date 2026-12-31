# Aurora WM v0.6.9

## Changes

- Alt+Tab shows every app in the same order as the top bar. The chosen app is large and in colour, the others are small and dark; only the mark moves. The icons shrink so that more apps fit on narrow screens.
- A right click on a workspace or running-app icon, in the top bar or the dock, opens its menu at once. Holding the icon still works.
- The running-app menu can close one window and leave the app's other windows open. Choosing Close window again on a window that did not close removes it by force.
- The running-app menu can move a window to another workspace, or to a new one, while the workspace in view stays.
- "Force close" is now called "Close app".
- Icons of unfocused windows are a darker grey.
- The launcher shows app names in larger text, without the second line.

## Fixes

- A short touch on a top bar or dock icon could end before Aurora saw it, and presses then stopped reaching any window. Aurora now notices this and treats it as a tap.
- The pointer is given back sooner after a press on the desktop whose release was missed.

## Known limits

- The terminal does not draw italic text.
