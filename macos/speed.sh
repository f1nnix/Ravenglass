#!/bin/sh
# Measures the app on real repositories, which it only reads:
#   macos/speed.sh ~/dev/one ~/dev/two
# One after another: side by side they would slow each other.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
app=$here/build/Ravenglass.app/Contents/MacOS/Ravenglass
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
for folder in "$@"; do
  echo "$folder"
  sed "s|\$REPO|$(cd "$folder" && pwd)|" "$here/Scripts/speed.in" > "$work/script"
  RAVENGLASS_SCRIPT="$work/script" RAVENGLASS_SUPPORT="$work/$(basename "$folder")" "$app"
done
