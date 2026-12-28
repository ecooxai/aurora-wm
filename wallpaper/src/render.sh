#!/bin/sh
# usage: render.sh <scene> <out.png>   (headless Chrome + ImageMagick)
S=$(cd "$(dirname "$0")" && pwd); T=$(mktemp -d)
printf '<!DOCTYPE html><style>*{margin:0}canvas{display:block}</style><body><script src="file://%s/lib.js"></script><script src="file://%s/%s.js"></script>' "$S" "$S" "$1" >"$T/p.html"
"${CHROME:-$HOME/.local/bin/google-chrome}" --headless --disable-gpu --hide-scrollbars --allow-file-access-from-files --enable-logging=stderr --user-data-dir="$T/prof" --force-device-scale-factor=1 --window-size=2560,1600 --screenshot="$T/o.png" "file://$T/p.html" 2>&1 | grep -E 'CONSOLE|Error' 
convert "$T/o.png" -alpha off -strip -define png:color-type=2 -define png:bit-depth=8 -define png:compression-level=9 -define png:compression-filter=5 "$2"
rm -rf "$T"; identify "$2"; stat -c %s "$2"
