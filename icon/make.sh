#!/bin/sh
# ravenglass.svg → macos/Resources/Ravenglass.icns, with a browser and iconutil.
set -eu
cd "$(dirname "$0")"
chrome="${CHROME:-/Applications/Google Chrome.app/Contents/MacOS/Google Chrome}"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
"$chrome" --headless=new --user-data-dir="$work/profile" --force-device-scale-factor=1 --default-background-color=00000000 --hide-scrollbars \
  --window-size=1024,1024 --screenshot="$work/1024.png" "file://$PWD/ravenglass.svg" 2> /dev/null
mkdir "$work/Ravenglass.iconset"
for size in 16 32 128 256 512; do
  sips -z $size $size "$work/1024.png" --out "$work/Ravenglass.iconset/icon_${size}x$size.png" > /dev/null
  sips -z $((size * 2)) $((size * 2)) "$work/1024.png" --out "$work/Ravenglass.iconset/icon_${size}x$size@2x.png" > /dev/null
done
iconutil -c icns "$work/Ravenglass.iconset" -o ../macos/Resources/Ravenglass.icns
echo macos/Resources/Ravenglass.icns
