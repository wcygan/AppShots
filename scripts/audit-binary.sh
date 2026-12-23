#!/bin/sh
# Deterministic Mach-O, code-signing, and dependency gate for AppShots offline builds.
# Usage: sh scripts/audit-binary.sh <path/to/AppShots.app> [path/to/appshots-cli]
set -eu

if [ "$#" -lt 1 ]; then
    echo "Usage: sh scripts/audit-binary.sh <AppShots.app> [appshots-cli]" >&2
    exit 2
fi

app="$1"
cli="${2:-}"
launcher="$app/Contents/MacOS/AppShots"
worker="$app/Contents/Frameworks/libappshots_worker.dylib"

fail() {
    echo "AUDIT FAILED: $*" >&2
    exit 1
}

check_otool_allowlist() {
    bin="$1"
    allow_regex="$2"
    label="$3"
    # A dylib lists its own install name first. Drop only that exact line.
    id=$(otool -D "$bin" | tail -n +2)
    libs=$(otool -L "$bin" | tail -n +2 | awk -v id="$id" '$1 != id {print $1}')
    bad=$(printf '%s\n' "$libs" | grep -Ev "$allow_regex" || true)
    if [ -n "$bad" ]; then
        fail "$label links non-allowlisted libraries:
$bad"
    fi
}

check_nm_forbidden() {
    bin="$1"
    deny_regex="$2"
    label="$3"
    hits=$(nm -u "$bin" | grep -E "$deny_regex" || true)
    if [ -n "$hits" ]; then
        fail "$label imports forbidden symbols:
$hits"
    fi
}

check_nm_required() {
    bin="$1"
    sym="$2"
    label="$3"
    if ! nm -u "$bin" | grep -Fqx -- "$sym"; then
        fail "$label is missing required symbol: $sym"
    fi
}

[ -f "$launcher" ] || fail "missing launcher executable: $launcher"
[ -f "$worker" ] || fail "missing worker library: $worker"

# 1. Launcher must link ZERO Apple frameworks (only libSystem + libiconv).
LAUNCHER_ALLOW='^(/usr/lib/libSystem\.B\.dylib|/usr/lib/libiconv\.2\.dylib)$'
check_otool_allowlist "$launcher" "$LAUNCHER_ALLOW" "AppShots launcher"
check_nm_required "$launcher" "_sandbox_init" "AppShots launcher"
check_nm_required "$launcher" "_dlopen" "AppShots launcher"
check_nm_forbidden "$launcher" '^_(socket|connect|bind|listen|accept|send|sendto|sendmsg|recv|recvfrom|recvmsg|getaddrinfo|gethostbyname|getnameinfo|fork|vfork|exec|posix_spawn|popen|system|nw_|CFStream|CFSocket|NSURLSession)' "AppShots launcher"

# 2. GUI Worker must link ONLY minimal local capture/UI/media frameworks and
#    ZERO network, DNS, socket, or subprocess symbols.
WORKER_ALLOW='^(/usr/lib/libSystem\.B\.dylib|/usr/lib/libiconv\.2\.dylib|/usr/lib/libobjc\.A\.dylib|/System/Library/Frameworks/(Accelerate|AppKit|ApplicationServices|AVFAudio|AVFoundation|AVKit|Carbon|CoreFoundation|CoreGraphics|CoreMedia|CoreVideo|Foundation|ImageIO|QuartzCore|ScreenCaptureKit|ServiceManagement)\.framework/Versions/[A-Z]/[^/]+)$'
check_otool_allowlist "$worker" "$WORKER_ALLOW" "AppShots worker"
check_nm_forbidden "$worker" '^_(socket|connect|bind|listen|accept|send|sendto|sendmsg|recv|recvfrom|recvmsg|getaddrinfo|gethostbyname|getnameinfo|fork|vfork|exec|posix_spawn|popen|system|nw_|CFStream|CFSocket|NSURLSession)' "AppShots worker"

# 3. Optional CLI binary check (Seatbelt-confined; allows local Unix sockets only).
if [ -n "$cli" ] && [ -f "$cli" ]; then
    check_otool_allowlist "$cli" "$WORKER_ALLOW" "appshots-cli"
    check_nm_required "$cli" "_sandbox_init" "appshots-cli"
    check_nm_forbidden "$cli" '^_(getaddrinfo|gethostbyname|getnameinfo|fork|vfork|exec|posix_spawn|popen|system|nw_|CFStream|CFSocket|NSURLSession)' "appshots-cli"
fi

# 4. Supply-chain check on Cargo.lock (when run from repo root).
if [ -f "Cargo.lock" ]; then
    bad_crates=$(grep -E '^name = "(reqwest|hyper|ureq|curl|tokio|mio|socket2|rustls|native-tls|objc2-cloud-kit|objc2-network|objc2-web-kit)"$' Cargo.lock || true)
    if [ -n "$bad_crates" ]; then
        fail "Cargo.lock contains forbidden networking crates:
$bad_crates"
    fi
fi

# 5. Signature & entitlements audit.
codesign --verify --strict --deep "$app"
entitlements=$(codesign -d --entitlements - --xml "$app" 2>/dev/null || true)
if printf '%s\n' "$entitlements" | grep -Eq 'com\.apple\.security\.network\.(client|server)'; then
    fail "AppShots.app declares forbidden network entitlement"
fi

echo "AUDIT PASSED: $app"
echo "  launcher : 0 Apple frameworks, _sandbox_init + _dlopen verified, 0 exec symbols"
echo "  worker   : allowlisted local frameworks only, 0 socket/DNS/exec symbols"
if [ -n "$cli" ] && [ -f "$cli" ]; then
    echo "  cli      : allowlisted local frameworks only, _sandbox_init verified, 0 DNS/exec symbols"
fi
