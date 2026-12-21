#!/usr/bin/env bash
# Regenerates the checked-in static Material Symbols Outlined subset font
# (`MaterialSymbolsOutlined-Regular.ttf`) from the pinned upstream variable font
# and codepoints catalog. No Cargo build or test executes this script.
#
# Usage:
#   ./generate.sh <path-to-upstream-MaterialSymbolsOutlined[FILL,GRAD,opsz,wght].ttf>
#
# Requires: hb-subset (HarfBuzz 15.0.0 was used to generate the checked-in file)
# and python3.
set -euo pipefail

if [ "$#" -ne 1 ]; then
    echo "Usage: $0 <path-to-upstream-MaterialSymbolsOutlined.ttf>" >&2
    exit 2
fi

upstream_ttf="$1"
dir="$(cd "$(dirname "$0")" && pwd)"
codepoints="$dir/MaterialSymbolsOutlined-Regular.codepoints"
output="$dir/MaterialSymbolsOutlined-Regular.ttf"

if [ ! -f "$upstream_ttf" ]; then
    echo "generate.sh: upstream font not found: $upstream_ttf" >&2
    exit 1
fi
if [ ! -f "$codepoints" ]; then
    echo "generate.sh: codepoints catalog not found: $codepoints" >&2
    exit 1
fi
if ! command -v hb-subset >/dev/null 2>&1; then
    echo "generate.sh: hb-subset is required" >&2
    exit 1
fi

unicodes_file="$(mktemp)"
trap 'rm -f "$unicodes_file"' EXIT

python3 - "$codepoints" "$unicodes_file" <<'EOF'
import pathlib
import sys

cp_path = pathlib.Path(sys.argv[1])
out_path = pathlib.Path(sys.argv[2])
codes = []
for line in cp_path.read_text(encoding="utf-8").splitlines():
    if not line.strip():
        continue
    _, hex_code = line.split(" ")
    codes.append(f"U+{int(hex_code, 16):04X}")
out_path.write_text("\n".join(codes) + "\n", encoding="utf-8")
EOF

hb-subset \
    "$upstream_ttf" \
    --unicodes-file="$unicodes_file" \
    --variations="FILL=0,GRAD=0,opsz=24,wght=400" \
    --no-layout-closure \
    --drop-tables+=GSUB,GPOS,GDEF \
    --output-file="$output"

sha256sum "$output" "$codepoints"
