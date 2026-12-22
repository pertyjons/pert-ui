#!/usr/bin/env bash
# Build the local GitHub Pages preview site (landing page + WebAssembly gallery)
# into apps/web-gallery/dist/ for local verification. Does not publish or push.
set -euo pipefail

script_dir="$(cd "$(dirname "$0")" && pwd)"
repo_root="$(cd "$script_dir/../.." && pwd)"
cd "$script_dir"

expected_bindgen="0.2.130"
if ! command -v wasm-bindgen >/dev/null 2>&1; then
    echo "error: wasm-bindgen CLI not found on PATH." >&2
    echo "Install matching version: cargo install --locked wasm-bindgen-cli --version $expected_bindgen" >&2
    exit 1
fi
actual_bindgen="$(wasm-bindgen --version | awk '{print $2}')"
if [ "$actual_bindgen" != "$expected_bindgen" ]; then
    echo "error: wasm-bindgen $actual_bindgen found, expected $expected_bindgen." >&2
    echo "Install matching version: cargo install --locked wasm-bindgen-cli --version $expected_bindgen" >&2
    exit 1
fi

echo "==> Building pert-ui-web-gallery (wasm32-unknown-unknown, release)..."
cargo build --locked --target wasm32-unknown-unknown --release

wasm_file="target/wasm32-unknown-unknown/release/pert_ui_web_gallery.wasm"
dist_dir="$script_dir/dist"
rm -rf "$dist_dir"
mkdir -p \
    "$dist_dir/gallery/pkg" \
    "$dist_dir/assets/fonts" \
    "$dist_dir/assets/brand" \
    "$dist_dir/assets/screenshots"

echo "==> Running wasm-bindgen..."
wasm-bindgen \
    --target web \
    --out-dir "$dist_dir/gallery/pkg" \
    --no-typescript \
    "$wasm_file"

if command -v wasm-opt >/dev/null 2>&1; then
    echo "==> Running wasm-opt -Os..."
    opt_tmp="$dist_dir/gallery/pkg/pert_ui_web_gallery_bg.opt.wasm"
    if wasm-opt -Os --all-features "$dist_dir/gallery/pkg/pert_ui_web_gallery_bg.wasm" -o "$opt_tmp"; then
        mv "$opt_tmp" "$dist_dir/gallery/pkg/pert_ui_web_gallery_bg.wasm"
    else
        rm -f "$opt_tmp"
        echo "warning: wasm-opt failed; keeping unoptimized wasm-bindgen output." >&2
    fi
else
    echo "note: wasm-opt not found; skipping binaryen size optimization."
fi

# Prevent GitHub Pages Jekyll processing of static assets
touch "$dist_dir/.nojekyll"

# Landing page at dist/ and interactive gallery at dist/gallery/
cp site/index.html site/style.css "$dist_dir/"
cp web/index.html web/style.css web/app.js "$dist_dir/gallery/"

# Externalized fonts (fetched in parallel by gallery/app.js and cached separately)
cp "$repo_root/crates/pert-ui-noto/assets/NotoSans.ttf" \
   "$repo_root/crates/pert-ui-noto/assets/NotoSansMono.ttf" \
   "$repo_root/crates/pert-ui-noto/assets/OFL.txt" \
   "$repo_root/crates/pert-ui-noto/assets/OFL-NotoSansMono.txt" \
   "$dist_dir/assets/fonts/"

# Brand & screenshot assets for the landing page
cp "$repo_root/assets/brand/pert-ui-logo-dark.svg" \
   "$repo_root/assets/brand/pert-ui-icon.svg" \
   "$dist_dir/assets/brand/"
cp "$repo_root/docs/screenshots/gallery-tour.webp" \
   "$repo_root/docs/screenshots/theme-tour.webp" \
   "$repo_root/docs/screenshots/floating-windows.webp" \
   "$repo_root/docs/screenshots/tool-windows.webp" \
   "$dist_dir/assets/screenshots/"

wasm_raw=$(wc -c < "$dist_dir/gallery/pkg/pert_ui_web_gallery_bg.wasm")
wasm_gz=$(gzip -c "$dist_dir/gallery/pkg/pert_ui_web_gallery_bg.wasm" | wc -c)
fonts_raw=$(cat "$dist_dir/assets/fonts/NotoSans.ttf" "$dist_dir/assets/fonts/NotoSansMono.ttf" | wc -c)
fonts_gz=$(cat "$dist_dir/assets/fonts/NotoSans.ttf" "$dist_dir/assets/fonts/NotoSansMono.ttf" | gzip -c | wc -c)

echo ""
echo "Build complete: $dist_dir"
echo "  WASM module : $((wasm_raw / 1024)) KiB raw, $((wasm_gz / 1024)) KiB gzipped"
echo "  Noto fonts  : $((fonts_raw / 1024)) KiB raw, $((fonts_gz / 1024)) KiB gzipped (fetched in parallel)"
echo ""
echo "Serve locally with:"
echo "  python3 -m http.server --bind 127.0.0.1 -d apps/web-gallery/dist 8080"
echo "Then open:"
echo "  http://127.0.0.1:8080/          (landing page)"
echo "  http://127.0.0.1:8080/gallery/  (interactive WASM gallery)"
