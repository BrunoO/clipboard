#!/usr/bin/env bash
# Subset Material Symbols Rounded (outlined + filled) TTFs to the exact codepoints
# defined in src/icons.rs.
#
# Usage:
#   ./scripts/subset-material-icons.sh <outlined.ttf> <filled.ttf>
#
# Requires `pyftsubset` (from `fonttools`, or `uvx --from fonttools pyftsubset`).
set -euo pipefail

if [ "$#" -ne 2 ]; then
    echo "Usage: $0 <MaterialSymbolsRounded-Regular.ttf> <MaterialSymbolsRounded_Filled-Regular.ttf>" >&2
    exit 1
fi

OUTLINED_SRC="$1"
FILLED_SRC="$2"
REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT_DIR="$REPO_ROOT/assets/fonts"

UNICODES="$(python3 - "$REPO_ROOT/src/icons.rs" <<'PY'
import re, sys
with open(sys.argv[1], encoding="utf-8") as f:
    cps = sorted(set(re.findall(r'\\u\{([0-9a-fA-F]+)\}', f.read())))
if not cps:
    sys.exit("No \\u{...} codepoints found in src/icons.rs")
print(",".join(f"U+{cp.upper()}" for cp in cps))
PY
)"

if command -v pyftsubset >/dev/null 2>&1; then
    SUBSET_CMD=(pyftsubset)
elif command -v uvx >/dev/null 2>&1; then
    SUBSET_CMD=(uvx --from fonttools pyftsubset)
else
    echo "Error: neither pyftsubset nor uvx is installed (install fonttools)." >&2
    exit 1
fi

mkdir -p "$OUT_DIR"
"${SUBSET_CMD[@]}" "$OUTLINED_SRC" --unicodes="$UNICODES" --output-file="$OUT_DIR/MaterialSymbolsRounded-Regular.ttf"
"${SUBSET_CMD[@]}" "$FILLED_SRC" --unicodes="$UNICODES" --output-file="$OUT_DIR/MaterialSymbolsRounded_Filled-Regular.ttf"

ls -lh "$OUT_DIR/MaterialSymbolsRounded-Regular.ttf" "$OUT_DIR/MaterialSymbolsRounded_Filled-Regular.ttf"
