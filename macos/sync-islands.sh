#!/bin/sh
# Takes the look's numbers and colours anew from ../../islands. Only these
# three files: the rest of that package draws with SwiftUI.
set -eu
cd "$(dirname "$0")"
from=${1:-../../islands}/swift/Sources/Islands
for f in Island Theme Tokens; do cp "$from/$f.swift" "Sources/Islands/$f.swift"; done
