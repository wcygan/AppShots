#!/bin/sh
# End-to-end formal verification gate for AppShots:
#   1. Re-extracts `crates/appshots-core` via Charon + Aeneas into a temporary directory
#   2. Fails if the generated `AppshotsCore.lean` contains any `axiom` or differs from
#      the committed `proofs/AppshotsCore.lean`
#   3. Builds all Lean 4 proofs (`lake build`)
#   4. Fails if any proof module contains `sorry` or `admit`
#   5. Runs `AppshotsProofs/AxiomAudit.lean` and asserts every theorem depends ONLY on
#      standard Lean 4 logical axioms (`propext`, `Classical.choice`, `Quot.sound`)
set -eu

REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$REPO_ROOT"

resolve_tool() {
  var_name="$1"
  bin_name="$2"
  flake_attr="$3"
  eval "current=\${$var_name:-}"
  if [ -n "$current" ] && [ -x "$current" ]; then
    printf '%s\n' "$current"
    return 0
  fi
  if command -v "$bin_name" >/dev/null 2>&1; then
    command -v "$bin_name"
    return 0
  fi
  if command -v nix >/dev/null 2>&1; then
    out_path="$(nix --extra-experimental-features 'nix-command flakes' build --no-link --print-out-paths "path:${REPO_ROOT}#${flake_attr}")"
    printf '%s/bin/%s\n' "$out_path" "$bin_name"
    return 0
  fi
  echo "FAIL: could not find $bin_name (set $var_name, put $bin_name on PATH, or install Nix)" >&2
  exit 1
}

CHARON_BIN="$(resolve_tool CHARON charon charon)"
AENEAS_BIN="$(resolve_tool AENEAS aeneas aeneas)"

TMP_DIR="$(mktemp -d "${TMPDIR:-/tmp}/appshots-verify-proofs.XXXXXX")"
trap 'rm -rf "$TMP_DIR"' EXIT

echo "1/5 Extracting crates/appshots-core with Charon..."
"$CHARON_BIN" cargo --preset=aeneas --dest-file "$TMP_DIR/appshots_core.llbc" -- \
  --manifest-path "$REPO_ROOT/crates/appshots-core/Cargo.toml" \
  --no-default-features

echo "2/5 Translating LLBC to Lean 4 with Aeneas..."
"$AENEAS_BIN" -backend lean -warnings-as-errors -dest "$TMP_DIR" "$TMP_DIR/appshots_core.llbc"

if grep -qE '^[[:space:]]*axiom[[:space:]]' "$TMP_DIR/AppshotsCore.lean"; then
  echo "FAIL: Aeneas emitted axioms in generated AppshotsCore.lean:" >&2
  grep -nE '^[[:space:]]*axiom[[:space:]]' "$TMP_DIR/AppshotsCore.lean" >&2
  exit 1
fi

echo "3/5 Verifying committed proofs/AppshotsCore.lean matches fresh extraction..."
if ! diff -u "$REPO_ROOT/proofs/AppshotsCore.lean" "$TMP_DIR/AppshotsCore.lean"; then
  echo "FAIL: proofs/AppshotsCore.lean is out of sync with crates/appshots-core." >&2
  echo "      Regenerate proofs/AppshotsCore.lean and re-run scripts/verify-proofs.sh." >&2
  exit 1
fi

echo "4/5 Building Lean 4 proof libraries (lake build)..."
(cd "$REPO_ROOT/proofs" && lake build)

echo "5/5 Auditing for sorry/admit and non-standard axioms..."
for f in "$REPO_ROOT"/proofs/AppshotsProofs/*.lean; do
  case "$(basename "$f")" in
    AxiomAudit.lean) continue ;;
  esac
  if grep -nE '(^|[^[:alnum:]_])(sorry|admit)([^[:alnum:]_]|$)' "$f" | grep -vE '^[0-9]+:[[:space:]]*(--|/-)'; then
    echo "FAIL: forbidden sorry/admit token found in $f" >&2
    exit 1
  fi
done

AUDIT_OUT="$(cd "$REPO_ROOT/proofs" && lake env lean AppshotsProofs/AxiomAudit.lean 2>&1)"
printf '%s\n' "$AUDIT_OUT"

python3 - "$AUDIT_OUT" <<'PY'
import re, sys

text = sys.argv[1]
allowed = {"propext", "Classical.choice", "Quot.sound"}

# Collapse wrapped multi-line `#print axioms` output into one record per theorem.
records = re.findall(r"'([^']+)' depends on axioms: \[([^\]]*)\]", text, flags=re.S)
no_axiom_records = re.findall(r"'([^']+)' does not depend on any axioms", text)

total = len(records) + len(no_axiom_records)
if total < 25:
    print(f"FAIL: expected at least 25 audited theorems, saw {total}", file=sys.stderr)
    sys.exit(1)

bad = []
for name, body in records:
    axioms = [a.strip() for a in body.split(",") if a.strip()]
    extra = [a for a in axioms if a not in allowed]
    if extra:
        bad.append((name, extra))

if bad:
    for name, extra in bad:
        print(f"FAIL: {name} depends on disallowed axioms: {extra}", file=sys.stderr)
    sys.exit(1)

print(f"PASS: {total} theorems verified with zero sorry and only standard Lean 4 axioms.")
PY
