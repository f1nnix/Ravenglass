#!/bin/sh
# Runs the app through macos/Scripts/*.txt, each on a fresh repository of
# invented content, and says what went wrong:
#   macos/check.sh             all of them, side by side
#   macos/check.sh still       one
# Pictures go to macos/build/shots.
set -eu
cd "$(dirname "$0")"
app=${APP:-build/Ravenglass.app/Contents/MacOS/Ravenglass}
shots=$PWD/build/shots
work=$(cd "$(mktemp -d)" && pwd -P)
trap 'rm -rf "$work"' EXIT
mkdir -p "$shots"
python3 Resources/texts.py
[ $# -gt 0 ] || set -- $(cd Scripts && ls *.txt | sed 's/\.txt$//')
for name in "$@"; do
  (
    Scripts/shop.sh "$work/$name/shop" > /dev/null
    sed "s|\$SHOP|$work/$name/shop|" "Scripts/$name.txt" > "$work/$name/script"
    RAVENGLASS_SCRIPT="$work/$name/script" RAVENGLASS_SUPPORT="$work/$name/support" RAVENGLASS_SHOTS="$shots" "$app" ${ARGS:-} > "$work/$name/out" 2>&1 && ok=0 || ok=$?
    { echo "$name:"; cat "$work/$name/out"; } > "$work/$name.said"
    exit $ok
  ) &
  eval "pid_$name=$!"
done
bad=0
for name in "$@"; do
  eval "wait \$pid_$name" || bad=1
  cat "$work/$name.said"
done
exit $bad
