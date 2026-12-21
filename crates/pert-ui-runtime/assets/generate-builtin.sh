#!/usr/bin/env bash
# Regenerates the minimal built-in icon font (`MaterialIconsOutlined-Builtin.otf`)
# containing only the glyphs referenced by `Icon::ALL` in `src/text/icons.rs`,
# subsetted from the unmodified `MaterialIconsOutlined-Regular.otf` shipped in
# `crates/pert-ui-material-icons/assets/`. No Cargo build or test runs this script.
#
# Requires: hb-subset (HarfBuzz 15.0.0 was used to generate the checked-in file)
# and python3.
set -euo pipefail

dir="$(cd "$(dirname "$0")" && pwd)"
repo_root="$(cd "$dir/../../.." && pwd)"
source_otf="${1:-$repo_root/crates/pert-ui-material-icons/assets/MaterialIconsOutlined-Regular.otf}"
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
