#!/bin/sh
set -eu
cd "$(dirname "$0")"
export MACOSX_DEPLOYMENT_TARGET=14.4
export CARGO_TARGET_DIR="$PWD/target"
bundle="$CARGO_TARGET_DIR/AppShots.app"

cli_versions() {
    for cli in codex claude agy; do
        if command -v "$cli" >/dev/null 2>&1; then
            version=$("$cli" --version 2>/dev/null | head -n 1)
            printf '%s | %s | local paths | version only\n' "$cli" "${version:-unknown}"
        else
            printf '%s | - | local paths | not on PATH\n' "$cli"
        fi
    done
    # Pi is optional. Other tools also use this executable name.
    if command -v pi >/dev/null 2>&1; then
        PI_OFFLINE=1 pi --version 2>/dev/null | awk '
            NR == 1 && /^[0-9]+\.[0-9]+\.[0-9]+([-+][0-9A-Za-z.-]+)?$/ {
                print "pi | " $0 " | local paths | version only"
            }
        '
    fi
}

if [ "${1:-}" = "--check-permissions" ] || [ "${1:-}" = "--check-clients" ] ||
   [ "${1:-}" = "--launch-at-login" ]; then
    # Run version probes during Launch Services startup and AX discovery.
    # Wait for the signed app and preserve deterministic desktop-first output.
    report=$(mktemp)
    trap 'rm -f "$report"' EXIT
    open -n -g -W --stdout "$report" "$bundle" --args "$@" &
    launch=$!
    versions=
    if [ "$1" = "--check-clients" ]; then
        versions=$(cli_versions)
    fi
    wait "$launch"
    test -s "$report"
    cat "$report"
    if [ -n "$versions" ]; then
        printf '%s\n' "$versions"
    fi
    exit 0
fi

# Prefer the installed certificate even if another development team is added.
identities=$(security find-identity -v -p codesigning |
    awk '/"Apple Development:/ && $2 ~ /^[0-9A-Fa-f]+$/ && length($2) == 40 {print $2}')
identity=${APPSHOTS_SIGNING_IDENTITY:-}
if [ -z "$identity" ] && [ -d "$bundle" ]; then
    for fingerprint in $identities; do
        if codesign --verify -R="certificate leaf = H\"$fingerprint\"" "$bundle" 2>/dev/null; then
            identity=$fingerprint
            break
        fi
    done
fi
identity=${identity:-$identities}
if [ "${#identity}" -ne 40 ] || ! printf '%s\n' "$identities" | grep -Fqx -- "$identity"; then
    echo "AppShots needs one valid Apple Development signing identity." >&2
    echo "Run security find-identity -v -p codesigning and set APPSHOTS_SIGNING_IDENTITY to its SHA-1 fingerprint." >&2
    exit 1
fi

cargo build --release --locked --workspace --lib --bins
stage=$(mktemp -d "$CARGO_TARGET_DIR/appshots.XXXXXX")
cleanup() {
    if [ -d "$stage/previous.app" ] && [ ! -e "$bundle" ]; then
        mv "$stage/previous.app" "$bundle" || return 1
    fi
    rm -rf "$stage"
}
trap cleanup EXIT
next="$stage/AppShots.app"
mkdir -p "$next/Contents/MacOS" "$next/Contents/Frameworks" "$next/Contents/Resources"
cp assets/AppShots.icns "$next/Contents/Resources/"
cp Info.plist "$next/Contents/Info.plist"
install -m 755 "$CARGO_TARGET_DIR/release/appshots-launcher" "$next/Contents/MacOS/AppShots"
install -m 755 "$CARGO_TARGET_DIR/release/libappshots_worker.dylib" "$next/Contents/Frameworks/libappshots_worker.dylib"
codesign --force --timestamp=none --identifier "dev.wcygan.AppShots.worker" --sign "$identity" "$next/Contents/Frameworks/libappshots_worker.dylib"
codesign --force --entitlements AppShots.entitlements --timestamp=none --sign "$identity" "$next"
codesign --verify --strict --deep -R='anchor apple generic and identifier "dev.wcygan.AppShots"' "$next"
sh scripts/audit-binary.sh "$next" "$CARGO_TARGET_DIR/release/appshots-cli"

# macOS remembers the previous build's designated requirement for privacy grants.
designated_requirement() {
    codesign -d -r- "$1" 2>&1 | sed -n 's/^# //;s/^designated => //p'
}
if [ -d "$bundle" ]; then
    requirement=$(designated_requirement "$bundle")
    case "$requirement" in
        "cdhash "*) echo "Switching from ad hoc signing. macOS may ask for permissions once more." ;;
        "") echo "Cannot verify the existing AppShots identity." >&2; exit 1 ;;
        *)
            if ! codesign --verify --strict -R="$requirement" "$next" ||
               ! codesign --verify --strict -R="$(designated_requirement "$next")" "$bundle"; then
                echo "Update would change AppShots' privacy identity. Kept the installed app." >&2
                exit 1
            fi
            ;;
    esac

    # Quit only this checkout's menu bar app, after the replacement is ready.
    # Older builds exec into AppShotsWorker.
    for proc in AppShots AppShotsWorker; do
        for pid in $(pgrep -x "$proc" || true); do
            if [ "$(ps -p "$pid" -o comm=)" = "$bundle/Contents/MacOS/$proc" ]; then
                kill -TERM "$pid"
                for attempt in 1 2 3 4 5 6 7 8 9 10; do
                    kill -0 "$pid" 2>/dev/null || break
                    sleep 0.1
                done
                if kill -0 "$pid" 2>/dev/null; then
                    echo "AppShots is still running. Quit it and retry." >&2
                    exit 1
                fi
            fi
        done
    done
    mv "$bundle" "$stage/previous.app"
fi
mv "$next" "$bundle"
open -g "$bundle"
