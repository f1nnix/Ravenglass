#!/bin/sh
# Runs the app through macos/Scripts/*.txt, each on a fresh repository of
# invented content, and says what went wrong:
#   macos/check.sh             all of them, side by side
#   macos/check.sh still       one
# A script with $GITLAB in it gets a server of its own, Scripts/gitlab.py.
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
    server=
    if grep -q '\$GITLAB' "Scripts/$name.txt"; then
      python3 Scripts/gitlab.py "$work/$name" > "$work/$name/server" 2>&1 &
      server=$!
      for _ in $(seq 100); do [ -s "$work/$name/address" ] && break; sleep 0.1; done
      if [ ! -s "$work/$name/address" ]; then
        { echo "$name: the server didn't start"; cat "$work/$name/server"; } > "$work/$name.said"
        kill "$server"; exit 1
      fi
    fi
    sed "s|\$SHOP|$work/$name/shop|; s|\$GITLAB|$(cat "$work/$name/address" 2>/dev/null || true)|; s|\$SCRIPTS|$PWD/Scripts|; s|\$WORK|$work/$name|g; s|\$HOST|$(sed 's,.*//,,' "$work/$name/address" 2>/dev/null || true)|" "Scripts/$name.txt" > "$work/$name/script"
    # Not the user's own: a script may install the skill.
    CLAUDE_CONFIG_DIR="$work/$name/claude" RAVENGLASS_COMMANDS="$work/$name/commands" \
    RAVENGLASS_SCRIPT="$work/$name/script" RAVENGLASS_SUPPORT="$work/$name/support" RAVENGLASS_SHOTS="$shots" "$app" ${ARGS:-} > "$work/$name/out" 2>&1 && ok=0 || ok=$?
    [ -z "$server" ] || { kill "$server" 2> /dev/null || true; wait "$server" 2> /dev/null || true; }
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
