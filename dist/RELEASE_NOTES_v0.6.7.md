# Aurora WM v0.6.7

## Desktop

- Each X display keeps its own settings file. Existing shared settings are the starting point.
- Violet rooftop is the default wallpaper, auto power saver is off and the dock sits in the top bar by default. There are four new wallpapers.
- Settings → Display has a "sleep after" slider from 0 (never) to 1000 minutes. Displays other than `:0` start at never.
- Alt+Tab shows the chosen app with a large icon and name at the centre of the screen, and the next apps beside it.
- Icons of unfocused apps are greyscale without a background.
- Top-bar icons are redrawn as simple solid shapes, with a display icon beside the battery.
- The touch keyboard is at least 540 px wide, or as wide as a smaller screen.
- The app menu and Settings scroll by touch.
- Reloading with `--restart-wm` keeps open windows at their size and place.
- Japanese text is displayed by Aurora, and the installer adds Noto Sans JP for other apps.
- The clipboard works without xclip, xsel or wl-clipboard.

## Screen recording

- The record button shows a play icon, and a pause icon while recording. Pressing it again stops and saves.
- Recordings stopped within a few seconds are saved with picture and sound.

## Files

- The terminal has better text spacing, attributes, selection and touch scrolling.
- The text editor has undo and redo, find and replace, copy and paste, and asks before discarding changes.
- Double-clicked previews open above other windows. Images open at 100% when they fit, and smaller otherwise.

## Known limits

- The terminal does not draw italic text.
- Touch scrolling is covered by automated tests and was not tried on a touch device for this release.
- The AArch64 build was cross-compiled and was not run on a device for this release.

## Install

Verify the archive with its `.sha256` file, extract it and run `NO_RESTART=1 ./install.sh`. A running WM then reloads with `aurora-wm --restart-wm` in its own X session. Reopen Files to use the new version.
