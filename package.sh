#!/bin/sh
# Build in isolation so Developer ID signing cannot change the local app's grants.
set -eu
cd "$(dirname "$0")"
export MACOSX_DEPLOYMENT_TARGET=14.4
export CARGO_TARGET_DIR="$PWD/target"
case "${1:-}" in
    "") kind="Apple Development"; mode=local ;;
    --notarize) kind="Developer ID Application"; mode=notarized ;;
    *) echo "Usage: sh package.sh [--notarize]" >&2; exit 2 ;;
esac
ids=$(security find-identity -v -p codesigning |
    awk -v kind="$kind:" 'index($0, kind) && length($2) == 40 {print $2}')
if [ "$mode" = local ]; then
    identity=${APPSHOTS_SIGNING_IDENTITY:-$ids}
else
    identity=${APPSHOTS_DEVELOPER_ID:-$ids}
fi
if [ "${#identity}" -ne 40 ] || ! printf '%s\n' "$ids" | grep -Fqx -- "$identity"; then
    echo "Select one valid $kind signing identity in Keychain." >&2
    exit 1
fi
if [ "$mode" = notarized ]; then
    : "${APPSHOTS_NOTARY_PROFILE:?Set the name of a notarytool Keychain profile}"
fi
cargo build --release --locked --workspace --lib --bins
out="$CARGO_TARGET_DIR/packages"
mkdir -p "$out"
stage=$(mktemp -d "$out/.build.XXXXXX")
trap 'rm -rf "$stage"' EXIT
app="$stage/AppShots.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Frameworks" "$app/Contents/Resources"
cp assets/AppShots.icns "$app/Contents/Resources/"
cp Info.plist "$app/Contents/Info.plist"
install -m 755 "$CARGO_TARGET_DIR/release/appshots-launcher" "$app/Contents/MacOS/AppShots"
install -m 755 "$CARGO_TARGET_DIR/release/libappshots_worker.dylib" "$app/Contents/Frameworks/libappshots_worker.dylib"
timestamp=--timestamp=none
if [ "$mode" = notarized ]; then timestamp=--timestamp; fi
codesign --force --options runtime "$timestamp" --identifier "dev.wcygan.AppShots.worker" --sign "$identity" "$app/Contents/Frameworks/libappshots_worker.dylib"
codesign --force --entitlements AppShots.entitlements --options runtime "$timestamp" --sign "$identity" "$app"
codesign --verify --strict --deep -R='anchor apple generic and identifier "dev.wcygan.AppShots"' "$app"
sh scripts/audit-binary.sh "$app" "$CARGO_TARGET_DIR/release/appshots-cli"
if [ "$mode" = notarized ]; then
    ditto -c -k --keepParent "$app" "$stage/submission.zip"
    xcrun notarytool submit "$stage/submission.zip" --keychain-profile "$APPSHOTS_NOTARY_PROFILE" --wait
    xcrun stapler staple "$app"
    xcrun stapler validate "$app"
    spctl --assess --type execute --verbose=2 "$app"
fi
version=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' Info.plist)
name="AppShots-$version-$(uname -m)-$mode.zip"
ditto -c -k --keepParent "$app" "$stage/$name"
ditto -xk "$stage/$name" "$stage/unpacked"
codesign --verify --strict --deep "$stage/unpacked/AppShots.app"
if [ "$mode" = notarized ]; then
    xcrun stapler validate "$stage/unpacked/AppShots.app"
fi
mv "$stage/$name" "$out/$name"
cd "$out"
shasum -a 256 "$name" > "$name.sha256"
shasum -a 256 -c "$name.sha256"
printf '%s\n' "$out/$name"
