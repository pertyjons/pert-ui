#!/usr/bin/env bash
# Regenerates the minimal built-in icon font (`MaterialIconsOutlined-Builtin.otf`)
# containing only the glyphs referenced by `Icon::ALL` in `src/text/icons.rs`,
# subsetted from an upstream `MaterialIconsOutlined-Regular.otf` file passed as
# `$1`. No Cargo build or test runs this script.
#
# Usage:
#   ./generate-builtin.sh <path-to-MaterialIconsOutlined-Regular.otf>
#
# Requires: hb-subset (HarfBuzz 15.0.0 was used to generate the checked-in file)
# and python3.
set -euo pipefail

if [ "$#" -ne 1 ]; then
    echo "Usage: $0 <path-to-MaterialIconsOutlined-Regular.otf>" >&2
    exit 2
fi

dir="$(cd "$(dirname "$0")" && pwd)"
repo_root="$(cd "$dir/../../.." && pwd)"
source_otf="$1"
icons_rs="$repo_root/crates/pert-ui-runtime/src/text/icons.rs"
output="$dir/MaterialIconsOutlined-Builtin.otf"

if [ ! -f "$source_otf" ]; then
    echo "generate-builtin.sh: source font not found: $source_otf" >&2
    exit 1
fi
if [ ! -f "$icons_rs" ]; then
    echo "generate-builtin.sh: icons.rs not found: $icons_rs" >&2
    exit 1
fi
if ! command -v hb-subset >/dev/null 2>&1; then
    echo "generate-builtin.sh: hb-subset is required" >&2
    exit 1
fi

unicodes="$(python3 - "$icons_rs" <<'EOF'
import pathlib
import re
import sys

src = pathlib.Path(sys.argv[1]).read_text(encoding="utf-8")
matches = re.findall(r"Self::\w+\s*=>\s*'\\u\{([0-9a-fA-F]+)\}'", src)
if not matches:
    raise SystemExit("no Icon::character mappings found")
print(",".join(f"U+{h.upper()}" for h in matches))
EOF
)"

hb-subset \
    "$source_otf" \
    --unicodes="$unicodes" \
    --no-layout-closure \
    --drop-tables+=GSUB,GPOS,GDEF \
    --output-file="$output"

sha256sum "$output"
