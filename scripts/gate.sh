#!/usr/bin/env bash
# Unified verification gate runner shared by CI (.github/workflows/ci.yml) and
# local agent/developer runs. Keep command lists here rather than duplicating
# them across workflow files and documentation.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

usage() {
    cat <<'EOF'
Usage: scripts/gate.sh <profile> [profile ...]

Profiles:
  fmt               Check formatting (`cargo fmt --all --check`).
  clippy            Run Clippy across the workspace with -D warnings.
  test              Run workspace tests (`cargo test --locked --workspace`).
  examples          Run all facade and example application headless sessions.
  doc               Run strict doctests and rustdoc (`RUSTDOCFLAGS="-D warnings"`).
  workspace-dev     Run fmt, clippy, test, examples and doc.
  workspace-release Run release-profile workspace tests.
  loom              Run pert-ui-core live-data loom models (release profile).
  diagnostics       Run ignored trybuild compiler-diagnostic snapshots.
  consistency       Run structural consistency rules (`scripts/consistency-guard.sh`)
                    and require unit tests in their own files (`scripts/test-placement.py`).
  doc-hygiene       Run `scripts/doc-hygiene.sh --self-test` and repo hygiene checks.
  api-update        Regenerate `api/` listings locally and print any diff (exits 0).
  api               Regenerate `api/` listings and fail if any tracked listing differs.
  feature-matrix    Run the supported feature configurations across pert-ui crates.
  web               Check wasm32-unknown-unknown builds for runtime, wgpu, gallery, pert-ui-web and web-gallery.
  web-browser       Drive pert-ui-web in headless Chrome, and in Firefox where installed
                    (needs Node 22 and the wasm-bindgen CLI; not part of CI).
  packaging         Inspect and verify publishable library packages.
  dev-local         Run workspace-dev, diagnostics, consistency and doc-hygiene.
EOF
}

section_start() {
    local title="$1"
    if [ "${GITHUB_ACTIONS:-}" = "true" ]; then
        printf '::group::%s\n' "$title"
    else
        printf '=== %s ===\n' "$title"
    fi
}

section_end() {
    if [ "${GITHUB_ACTIONS:-}" = "true" ]; then
        printf '::endgroup::\n'
    fi
}

run_fmt() {
    cargo fmt --all --check
}

run_clippy() {
    cargo clippy --locked --workspace --all-targets -- -D warnings
}

run_test() {
    cargo test --locked --workspace
}

run_examples() {
    cargo run --locked -p pert-ui --features png,svg,desktop-cpu --example dynamic_documents
    cargo run --locked -p pert-ui --features png,svg,desktop-cpu --example layout_checks
    cargo run --locked -p pert-ui-example-text-editor -- --headless
    cargo run --locked -p pert-ui-example-interval-editor -- --headless
    cargo run --locked -p pert-ui-example-diagram-editor -- --headless
    cargo run --locked -p pert-ui-example-diagram-editor -- --properties --headless
    cargo run --locked -p pert-ui-example-tone-curve -- --headless
    cargo run --locked -p pert-ui-example-live-mixer -- --headless
    cargo run --locked -p pert-ui-example-log-explorer -- --headless --lines 10000
    cargo run --locked -p pert-ui-example-inventory -- --headless --items 2000
    cargo run --locked -p pert-ui-example-plot-records -- --headless
    cargo run --locked -p pert-ui-example-plot-records -- --dense --headless
    cargo run --locked -p pert-ui-example-plot-records -- --linked --headless
    cargo run --locked -p pert-ui-example-plot-records -- --frequency --headless
    cargo run --locked -p pert-ui-gallery -- --headless
}

run_doc() {
    RUSTDOCFLAGS="-D warnings" cargo test --locked --workspace --doc
    RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --no-deps
}

run_workspace_dev() {
    run_fmt
    run_clippy
    run_test
    run_examples
    run_doc
}

run_workspace_release() {
    cargo test --locked --release --workspace
    cargo test --locked --release -p pert-ui-gallery --no-default-features --features mcp --test mcp
}

run_loom() {
    RUSTFLAGS="--cfg loom" cargo test --locked -p pert-ui-core --test loom --release
}

run_diagnostics() {
    cargo test --locked -p pert-ui-diagnostics -- --ignored
}

run_consistency() {
    scripts/consistency-guard.sh
    python3 scripts/test-placement.py
}

run_doc_hygiene() {
    scripts/doc-hygiene.sh --self-test
    scripts/doc-hygiene.sh
}

run_api_update() {
    api/generate.sh
    if [ -n "$(git status --porcelain -- api/)" ]; then
        git status --short -- api/
        git diff --stat -- api/
    else
        echo "scripts/gate.sh api-update: api/ listings are up to date."
    fi
}

run_api() {
    api/generate.sh
    if [ -n "$(git status --porcelain -- api/)" ]; then
        git status --short -- api/
        git diff --stat -- api/
        echo "scripts/gate.sh api: public API listings under api/ are out of date." >&2
        exit 1
    fi
}

run_feature_matrix() {
    local rustdocflags="-D warnings"

    section_start "pert-ui (--no-default-features)"
    cargo clippy --locked -p pert-ui --no-default-features --all-targets -- -D warnings
    cargo test --locked -p pert-ui --no-default-features --lib --test features
    RUSTDOCFLAGS="$rustdocflags" cargo doc --locked -p pert-ui --no-default-features --no-deps
    section_end

    section_start "pert-ui-extras (default, no-default, document, document-serde, plot combinations)"
    cargo test --locked -p pert-ui-extras
    cargo clippy --locked -p pert-ui-extras --all-targets -- -D warnings
    RUSTDOCFLAGS="$rustdocflags" cargo doc --locked -p pert-ui-extras --no-deps
    cargo test --locked -p pert-ui-extras --no-default-features
    cargo test --locked -p pert-ui-extras --features document
    cargo clippy --locked -p pert-ui-extras --features document --all-targets -- -D warnings
    RUSTDOCFLAGS="$rustdocflags" cargo doc --locked -p pert-ui-extras --features document --no-deps
    cargo test --locked -p pert-ui-extras --features document-serde
    cargo clippy --locked -p pert-ui-extras --features document-serde --all-targets -- -D warnings
    RUSTDOCFLAGS="$rustdocflags" cargo doc --locked -p pert-ui-extras --features document-serde --no-deps
    local features
    for features in plot plot,document plot,document-serde; do
        cargo test --locked -p pert-ui-extras --no-default-features --features "$features"
        cargo clippy --locked -p pert-ui-extras --no-default-features --features "$features" --all-targets -- -D warnings
        RUSTDOCFLAGS="$rustdocflags" cargo doc --locked -p pert-ui-extras --no-default-features --features "$features" --no-deps
    done
    section_end

    section_start "pert-ui (images, image-formats, png, svg)"
    cargo clippy --locked -p pert-ui --features image-formats --all-targets -- -D warnings
    cargo test --locked -p pert-ui --features image-formats --lib --test features
    RUSTDOCFLAGS="$rustdocflags" cargo doc --locked -p pert-ui --features image-formats --no-deps
    cargo clippy --locked -p pert-ui --no-default-features --features png --all-targets -- -D warnings
    cargo test --locked -p pert-ui --no-default-features --features png --lib --test features
    cargo clippy --locked -p pert-ui --features images --all-targets -- -D warnings
    cargo test --locked -p pert-ui --features images --lib --test features
    cargo clippy --locked -p pert-ui --features svg --all-targets -- -D warnings
    cargo test --locked -p pert-ui --features svg --lib --test features
    RUSTDOCFLAGS="$rustdocflags" cargo doc --locked -p pert-ui --features svg --no-deps
    cargo clippy --locked -p pert-ui --no-default-features --features svg --all-targets -- -D warnings
    cargo test --locked -p pert-ui --no-default-features --features svg --lib --test features
    section_end

    section_start "serde (pert-ui, pert-ui-core, pert-ui-scene, pert-ui-runtime)"
    cargo clippy --locked -p pert-ui --features serde --all-targets -- -D warnings
    cargo test --locked -p pert-ui --features serde --lib --test features
    RUSTDOCFLAGS="$rustdocflags" cargo doc --locked -p pert-ui --features serde --no-deps
    cargo clippy --locked -p pert-ui --no-default-features --features serde --all-targets -- -D warnings
    cargo test --locked -p pert-ui --no-default-features --features serde --lib --test features
    cargo clippy --locked -p pert-ui-core --features serde --all-targets -- -D warnings
    cargo test --locked -p pert-ui-core --features serde
    cargo clippy --locked -p pert-ui-scene --features serde --all-targets -- -D warnings
    cargo test --locked -p pert-ui-scene --features serde
    cargo clippy --locked -p pert-ui-runtime --features serde --all-targets -- -D warnings
    cargo test --locked -p pert-ui-runtime --features serde
    section_end

    section_start "pert-ui (cpu, desktop-cpu, system-fonts)"
    cargo clippy --locked -p pert-ui-system-fonts --all-targets -- -D warnings
    cargo test --locked -p pert-ui-system-fonts
    RUSTDOCFLAGS="$rustdocflags" cargo doc --locked -p pert-ui-system-fonts --no-deps
    cargo clippy --locked -p pert-ui --no-default-features --features system-fonts --all-targets -- -D warnings
    cargo test --locked -p pert-ui --no-default-features --features system-fonts --lib --test features
    RUSTDOCFLAGS="$rustdocflags" cargo doc --locked -p pert-ui --no-default-features --features system-fonts --no-deps
    cargo clippy --locked -p pert-ui --no-default-features --features cpu,system-fonts --all-targets -- -D warnings
    cargo test --locked -p pert-ui --no-default-features --features cpu,system-fonts --lib --test features
    RUSTDOCFLAGS="$rustdocflags" cargo doc --locked -p pert-ui --no-default-features --features cpu,system-fonts --no-deps
    cargo clippy --locked -p pert-ui --features cpu --all-targets -- -D warnings
    cargo test --locked -p pert-ui --features cpu --lib --test features
    RUSTDOCFLAGS="$rustdocflags" cargo doc --locked -p pert-ui --features cpu --no-deps
    cargo clippy --locked -p pert-ui --no-default-features --features cpu --all-targets -- -D warnings
    cargo test --locked -p pert-ui --no-default-features --features cpu --lib --test features
    RUSTDOCFLAGS="$rustdocflags" cargo doc --locked -p pert-ui --no-default-features --features cpu --no-deps
    cargo clippy --locked -p pert-ui --features desktop-cpu --all-targets -- -D warnings
    cargo test --locked -p pert-ui --features desktop-cpu --lib --test features
    RUSTDOCFLAGS="$rustdocflags" cargo doc --locked -p pert-ui --features desktop-cpu --no-deps
    cargo clippy --locked -p pert-ui --no-default-features --features desktop-cpu --all-targets -- -D warnings
    cargo test --locked -p pert-ui --no-default-features --features desktop-cpu --lib --test features
    RUSTDOCFLAGS="$rustdocflags" cargo doc --locked -p pert-ui --no-default-features --features desktop-cpu --no-deps
    section_end

    section_start "pert-ui-mcp (stdio, no-default) and the gallery with mcp"
    cargo clippy --locked -p pert-ui-mcp --all-targets -- -D warnings
    cargo test --locked -p pert-ui-mcp
    cargo clippy --locked -p pert-ui-mcp --no-default-features --all-targets -- -D warnings
    # Without the desktop feature that its examples add.
    cargo clippy --locked -p pert-ui-mcp --no-default-features -- -D warnings
    cargo test --locked -p pert-ui-mcp --no-default-features
    RUSTDOCFLAGS="$rustdocflags" cargo doc --locked -p pert-ui-mcp --no-default-features --no-deps
    local dependencies
    # On its own, so that a failing `cargo tree` is not taken for a clean one.
    dependencies="$(cargo tree --locked -p pert-ui-mcp --no-default-features -e normal)"
    if grep -qE '(rmcp|tokio) v' <<<"$dependencies"; then
        echo "ERROR: pert-ui-mcp --no-default-features pulled in the MCP SDK or Tokio" >&2
        exit 1
    fi
    cargo clippy --locked -p pert-ui-gallery --features mcp --all-targets -- -D warnings
    cargo clippy --locked -p pert-ui-gallery --no-default-features --features mcp --all-targets -- -D warnings
    cargo test --locked -p pert-ui-gallery --no-default-features --features mcp --lib --test mcp
    cargo test --locked -p pert-ui-gallery --features mcp --lib cli::
    section_end

    section_start "pert-ui-wgpu (wgpu31, wgpu30, wgpu30+wgpu31, default + wgpu30)"
    cargo clippy --locked -p pert-ui-wgpu --no-default-features --features wgpu31 --all-targets -- -D warnings
    cargo test --locked -p pert-ui-wgpu --no-default-features --features wgpu31 --lib
    RUSTDOCFLAGS="$rustdocflags" cargo test --locked -p pert-ui-wgpu --no-default-features --features wgpu31 --doc
    RUSTDOCFLAGS="$rustdocflags" cargo doc --locked -p pert-ui-wgpu --no-default-features --features wgpu31 --no-deps
    cargo clippy --locked -p pert-ui-wgpu --no-default-features --features wgpu30 --all-targets -- -D warnings
    cargo test --locked -p pert-ui-wgpu --no-default-features --features wgpu30 --lib
    RUSTDOCFLAGS="$rustdocflags" cargo test --locked -p pert-ui-wgpu --no-default-features --features wgpu30 --doc
    RUSTDOCFLAGS="$rustdocflags" cargo doc --locked -p pert-ui-wgpu --no-default-features --features wgpu30 --no-deps
    if cargo tree --locked -p pert-ui-wgpu --no-default-features --features wgpu30 -e normal | grep -q 'wgpu v31\.'; then
        echo "ERROR: pert-ui-wgpu --no-default-features --features wgpu30 pulled in wgpu 31" >&2
        exit 1
    fi
    cargo clippy --locked -p pert-ui-wgpu --no-default-features --features wgpu30,wgpu31 --all-targets -- -D warnings
    cargo test --locked -p pert-ui-wgpu --no-default-features --features wgpu30,wgpu31 --lib
    RUSTDOCFLAGS="$rustdocflags" cargo test --locked -p pert-ui-wgpu --no-default-features --features wgpu30,wgpu31 --doc
    RUSTDOCFLAGS="$rustdocflags" cargo doc --locked -p pert-ui-wgpu --no-default-features --features wgpu30,wgpu31 --no-deps
    cargo clippy --locked -p pert-ui-wgpu --features wgpu30 --all-targets -- -D warnings
    cargo test --locked -p pert-ui-wgpu --features wgpu30 --lib
    RUSTDOCFLAGS="$rustdocflags" cargo test --locked -p pert-ui-wgpu --features wgpu30 --doc
    RUSTDOCFLAGS="$rustdocflags" cargo doc --locked -p pert-ui-wgpu --features wgpu30 --no-deps
    if cargo check --locked -p pert-ui-wgpu --no-default-features >/dev/null 2>&1; then
        echo "ERROR: pert-ui-wgpu --no-default-features unexpectedly compiled without a backend" >&2
        exit 1
    fi
    section_end

    section_start "pert-ui-gallery (--no-default-features, noto)"
    cargo clippy --locked -p pert-ui-gallery --no-default-features --all-targets -- -D warnings
    cargo test --locked -p pert-ui-gallery --no-default-features --lib
    cargo clippy --locked -p pert-ui-gallery --no-default-features --features noto --all-targets -- -D warnings
    RUSTDOCFLAGS="$rustdocflags" cargo doc --locked -p pert-ui-gallery --no-default-features --no-deps
    section_end
}

run_web() {
    local rustdocflags="-D warnings"

    section_start "wasm32-unknown-unknown (workspace crates + pert-ui-web + web-gallery)"
    cargo fmt --manifest-path crates/web/Cargo.toml --check
    cargo fmt --manifest-path apps/web-gallery/Cargo.toml --check
    cargo clippy --locked --target wasm32-unknown-unknown -p pert-ui-runtime -p pert-ui-wgpu -- -D warnings
    cargo clippy --locked --target wasm32-unknown-unknown -p pert-ui-wgpu --no-default-features --features wgpu31 -- -D warnings
    cargo clippy --locked --target wasm32-unknown-unknown -p pert-ui-wgpu --no-default-features --features wgpu30 -- -D warnings
    cargo clippy --locked --target wasm32-unknown-unknown -p pert-ui --no-default-features --features cpu,png,svg,serde -- -D warnings
    cargo clippy --locked --target wasm32-unknown-unknown -p pert-ui-gallery --no-default-features -- -D warnings
    cargo clippy --locked --target wasm32-unknown-unknown --no-default-features \
        -p pert-ui-example-diagram-editor \
        -p pert-ui-example-interval-editor \
        -p pert-ui-example-inventory \
        -p pert-ui-example-live-mixer \
        -p pert-ui-example-log-explorer \
        -p pert-ui-example-plot-records \
        -p pert-ui-example-text-editor \
        -p pert-ui-example-tone-curve -- -D warnings
    cargo clippy --locked --manifest-path crates/web/Cargo.toml --target wasm32-unknown-unknown --lib --examples -- -D warnings
    RUSTDOCFLAGS="$rustdocflags" cargo doc --locked --manifest-path crates/web/Cargo.toml --target wasm32-unknown-unknown --no-deps
    cargo clippy --locked --manifest-path apps/web-gallery/Cargo.toml --target wasm32-unknown-unknown -- -D warnings
    # The MCP adapter is for processes that a client starts, never for a page.
    local dependencies
    dependencies="$(cargo tree --locked --manifest-path apps/web-gallery/Cargo.toml --target wasm32-unknown-unknown -e normal)"
    if grep -qE '(pert-ui-mcp|rmcp|tokio) v' <<<"$dependencies"; then
        echo "ERROR: the web gallery pulled in the MCP adapter, its SDK or Tokio" >&2
        exit 1
    fi
    section_end
}

run_web_browser() {
    local web="crates/web"
    local served="$web/target/browser-checks"

    section_start "pert-ui-web in a browser"
    cargo build --locked --manifest-path "$web/Cargo.toml" --target-dir "$web/target" \
        --target wasm32-unknown-unknown --example browser-checks
    mkdir -p "$served"
    wasm-bindgen --target web --no-typescript --out-dir "$served/pkg" --out-name app \
        "$web/target/wasm32-unknown-unknown/debug/examples/browser_checks.wasm"
    cp "$web/tests/browser/index.html" crates/noto/assets/NotoSans.ttf \
        crates/noto/assets/NotoSansMono.ttf "$served/"
    node "$web/tests/browser/run.mjs" "$served" chrome
    if command -v "${FIREFOX:-firefox}" >/dev/null 2>&1; then
        node "$web/tests/browser/run.mjs" "$served" firefox
    else
        echo "note: Firefox not found; its checks did not run."
    fi
    section_end
}

run_packaging() {
    cargo package --locked --workspace \
        --exclude pert-ui-gallery \
        --exclude pert-ui-native-checks \
        --exclude pert-ui-diagnostics \
        --exclude pert-ui-mcp \
        --exclude 'pert-ui-example-*' \
        --list
    cargo package --locked --workspace \
        --exclude pert-ui-gallery \
        --exclude pert-ui-native-checks \
        --exclude pert-ui-diagnostics \
        --exclude pert-ui-mcp \
        --exclude 'pert-ui-example-*'
}

run_dev_local() {
    run_workspace_dev
    run_diagnostics
    run_consistency
    run_doc_hygiene
}

if [ "$#" -eq 0 ]; then
    usage
    exit 0
fi

# Validate all arguments before executing any profile.
for profile in "$@"; do
    case "$profile" in
        -h|--help)
            usage
            exit 0
            ;;
        fmt|clippy|test|examples|doc|workspace-dev|workspace-release|loom|diagnostics|consistency|doc-hygiene|api-update|api|feature-matrix|web|web-browser|packaging|dev-local)
            ;;
        *)
            echo "scripts/gate.sh: unknown profile '$profile'" >&2
            usage >&2
            exit 2
            ;;
    esac
done

for profile in "$@"; do
    case "$profile" in
        fmt) run_fmt ;;
        clippy) run_clippy ;;
        test) run_test ;;
        examples) run_examples ;;
        doc) run_doc ;;
        workspace-dev) run_workspace_dev ;;
        workspace-release) run_workspace_release ;;
        loom) run_loom ;;
        diagnostics) run_diagnostics ;;
        consistency) run_consistency ;;
        doc-hygiene) run_doc_hygiene ;;
        api-update) run_api_update ;;
        api) run_api ;;
        feature-matrix) run_feature_matrix ;;
        web) run_web ;;
        web-browser) run_web_browser ;;
        packaging) run_packaging ;;
        dev-local) run_dev_local ;;
    esac
done
