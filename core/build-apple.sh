#!/bin/sh
# Builds the core for the Mac app:
#   core/build-apple.sh                debug, this Mac's processor
#   core/build-apple.sh --release      release
#   core/build-apple.sh --universal    also for the other processor
#
# Makes core/target/apple/<profile>/ravenglass, the command, and
# macos/Frameworks/RavenglassRustFFI.xcframework, the binary target
# that macos/Package.swift links, and macos/Sources/RavenglassRust, the Swift
# side, written by uniffi's own generator from the same library. Both are
# made, not kept: run this before `swift build`. macos/build.sh does.
set -eu
cd "$(dirname "$0")"

profile=debug
release=
universal=
for arg in "$@"; do
  case "$arg" in
    --release) profile=release; release=--release ;;
    --universal) universal=1 ;;
    *) echo "unknown option: $arg (--release, --universal)" >&2; exit 2 ;;
  esac
done
export MACOSX_DEPLOYMENT_TARGET=26.0

# "host" is built where the tests are, so nothing is compiled twice.
targets=host
if [ -n "$universal" ]; then
  # Homebrew's rust, which may come first on PATH, has only its host's
  # standard library.
  bin=$(dirname "$(rustup which --toolchain stable cargo)")
  PATH="$bin:$PATH"
  export PATH
  targets="aarch64-apple-darwin x86_64-apple-darwin"
fi

out=target/apple/$profile
mkdir -p "$out/include"
libs=
commands=
for t in $targets; do
  if [ "$t" = host ]; then
    cargo build -q -p ravenglass-ffi -p ravenglass-command --lib --bin ravenglass $release
    libs=target/$profile/libravenglass_ffi.a
    commands=target/$profile/ravenglass
  else
    cargo build -q -p ravenglass-ffi -p ravenglass-command --lib --bin ravenglass $release --target "$t"
    libs="$libs target/$t/$profile/libravenglass_ffi.a"
    commands="$commands target/$t/$profile/ravenglass"
  fi
done
# shellcheck disable=SC2086
lipo -create -output "$out/ravenglass" $commands
# Unchanged: nothing for Swift to link again.
stamp=$(cat $libs | shasum | cut -d' ' -f1)
xcf=../macos/Frameworks/RavenglassRustFFI.xcframework
swift=../macos/Sources/RavenglassRust/RavenglassRust.swift
if [ -d "$xcf" ] && [ -f "$swift" ] && [ "$(cat "$xcf/stamp" 2>/dev/null)" = "$stamp" ]; then
  exit 0
fi

# The interface is read from our own objects: the whole archive, with every
# dependency in it, takes the generator much longer.
meta=$PWD/$out/meta
rm -rf "$meta"
mkdir -p "$meta"
first=$PWD/$(echo $libs | cut -d' ' -f1)
(cd "$meta" && ar t "$first" | grep '^ravenglass_ffi-' | xargs ar x "$first" && ar rcs libmeta.a ./*.o)
cargo run -q -p ravenglass-ffi --features cli --bin uniffi-bindgen-swift -- \
  "$meta/libmeta.a" "$out/bindings" --swift-sources --headers --modulemap \
  --module-name RavenglassRustFFI --modulemap-filename module.modulemap
rm -rf "$meta"
cp "$out/bindings/RavenglassRustFFI.h" "$out/bindings/module.modulemap" "$out/include/"

lipo -create -output "$out/libravenglass_ffi.a" $libs
rm -rf "$xcf"
mkdir -p ../macos/Frameworks "$(dirname "$swift")"
xcodebuild -create-xcframework -library "$out/libravenglass_ffi.a" -headers "$out/include" -output "$xcf" > /dev/null
echo "$stamp" > "$xcf/stamp"
cmp -s "$out/bindings/RavenglassRust.swift" "$swift" || cp "$out/bindings/RavenglassRust.swift" "$swift"
echo "RavenglassRustFFI.xcframework ($profile: $targets)"
