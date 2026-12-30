#!/bin/sh
# Builds macos/build/Ravenglass.app:
#   macos/build.sh               for this Mac, fast code
#   macos/build.sh --debug       quicker to build, slower to run
#   macos/build.sh --universal   for both processors
#
# No Xcode project: SwiftPM compiles, and the bundle is put together here.
# With MACOS_IDENTITY set (a "Developer ID Application" certificate) the app
# is signed for others too; otherwise for this Mac only.
set -eu
cd "$(dirname "$0")"

config=release
core=--release
arch=
for arg in "$@"; do
  case "$arg" in
    --debug) config=debug; core= ;;
    --universal) core="$core --universal"; arch="--arch arm64 --arch x86_64" ;;
    *) echo "unknown option: $arg (--debug, --universal)" >&2; exit 2 ;;
  esac
done

# shellcheck disable=SC2086
../core/build-apple.sh $core
# shellcheck disable=SC2086
swift build -c $config --product Ravenglass $arch --quiet
# shellcheck disable=SC2086
bin=$(swift build -c $config $arch --show-bin-path)

version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' ../core/Cargo.toml)
app=build/Ravenglass.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$app/Contents/Helpers"
# Not beside the program: on most disks both have the same name.
cp "../core/target/apple/$config/ravenglass" "$app/Contents/Helpers/ravenglass"
cp "$bin/Ravenglass" "$app/Contents/MacOS/Ravenglass"
sed "s/@VERSION@/$version/; s/@BUILD@/${BUILD_NUMBER:-1}/" Resources/Info.plist > "$app/Contents/Info.plist"
[ ! -f Resources/Ravenglass.icns ] || cp Resources/Ravenglass.icns "$app/Contents/Resources/"
xcrun xcstringstool compile Resources/Localizable.xcstrings --output-directory "$app/Contents/Resources"
if [ -n "${MACOS_IDENTITY:-}" ]; then
  codesign --force --timestamp --options runtime --identifier com.ravenglass.command --sign "$MACOS_IDENTITY" "$app/Contents/Helpers/ravenglass"
  codesign --force --timestamp --options runtime --sign "$MACOS_IDENTITY" "$app"
else
  codesign --force --sign - "$app/Contents/Helpers/ravenglass"
  codesign --force --sign - "$app"
fi
echo "macos/$app"
