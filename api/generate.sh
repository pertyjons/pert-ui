#!/usr/bin/env bash
# Regenerates the public API listings in this directory: one file per
# published package and feature configuration, `<package>/<configuration>.txt`.
# CI runs it and fails when the committed listings differ; CONTRIBUTING.md
# describes when to run it.
#
# Needs cargo-public-api at TOOL_VERSION (`cargo install --locked
# cargo-public-api@<version>`) and the toolchain pinned in rust-toolchain.toml.
# The listings are a view for x86_64 Linux and depend on both versions, so a
# toolchain or tool update regenerates them in the same change.
#
# rustdoc's JSON output is unstable. Instead of a nightly toolchain, the JSON is
# built with the pinned stable toolchain and RUSTC_BOOTSTRAP=1, set for that one
# command only; no build, test or package of the library uses it.
#
# Listings are built into a staging directory under `target/api` first and
# moved into place per file only after every requested listing succeeds (atomic
# rename when `target/api` and `api/` reside on the same filesystem), so
# concurrent `cargo test` readers never see missing files in `api/`. Running
# two `api/generate.sh` processes concurrently in the same checkout is not
# supported because they share `target/api`.
set -euo pipefail

TOOL_VERSION=0.52.0
TARGET=x86_64-unknown-linux-gnu

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

tool="$(cargo-public-api --version 2>/dev/null || true)"
if [ "$tool" != "cargo-public-api $TOOL_VERSION" ]; then
    echo "api/generate.sh: needs cargo-public-api $TOOL_VERSION, found '${tool:-none}';" \
        "run: cargo install --locked cargo-public-api@$TOOL_VERSION" >&2
    exit 1
fi
pinned="$(sed -n 's/^channel = "\(.*\)"$/\1/p' rust-toolchain.toml)"
rustc="$(rustc --version)"
case "$rustc" in
    "rustc $pinned "*) ;;
    *) echo "api/generate.sh: needs the pinned Rust $pinned, found '$rustc'" >&2; exit 1 ;;
esac

filter=("$@")
known_packages=()
generated_files=()
selected_packages=()
mode="discover"

record_unique() {
    local array_name="$1" value="$2" existing
    local -n arr="$array_name"
    for existing in "${arr[@]}"; do
        if [ "$existing" = "$value" ]; then
            return 0
        fi
    done
    arr+=("$value")
}

want_package() {
    local package="$1"
    if [ "${#filter[@]}" -eq 0 ]; then
        return 0
    fi
    local wanted
    for wanted in "${filter[@]}"; do
        if [ "$wanted" = "$package" ]; then
            return 0
        fi
    done
    return 1
}

# listing <package> <configuration> [feature arguments...]
listing() {
    local package="$1" configuration="$2"
    shift 2
    if [ "$mode" = "discover" ]; then
        record_unique known_packages "$package"
        return 0
    fi
    if ! want_package "$package"; then
        return 0
    fi
    record_unique selected_packages "$package"
    # Empty encoded flags take precedence over every other flag source
    # (environment, target-specific variables and Cargo configuration).
    CARGO_ENCODED_RUSTFLAGS='' CARGO_ENCODED_RUSTDOCFLAGS='' RUSTC_BOOTSTRAP=1 \
        cargo rustdoc --locked --quiet -p "$package" --target "$TARGET" \
        --target-dir "$target_dir" "$@" -- -Z unstable-options --output-format json
    mkdir -p "$staging_dir/$package"
    cargo-public-api --color=never --simplified \
        --rustdoc-json "$target_dir/$TARGET/doc/${package//-/_}.json" \
        >"$staging_dir/$package/$configuration.txt"
    generated_files+=("$package/$configuration.txt")
    echo "api/$package/$configuration.txt"
}

# Single source of truth for the configurations CI checks, each package on its own.
run_listings() {
    listing pert-ui-core default
    listing pert-ui-core serde --features serde
    listing pert-ui-noto default
    listing pert-ui-scene default
    listing pert-ui-scene serde --features serde
    listing pert-ui-runtime default
    listing pert-ui-runtime serde --features serde
    listing pert-ui-system-fonts default
    listing pert-ui-widgets default
    listing pert-ui-cpu default
    listing pert-ui-wgpu default
    listing pert-ui-wgpu no-default-wgpu31 --no-default-features --features wgpu31
    listing pert-ui-wgpu no-default-wgpu30 --no-default-features --features wgpu30
    listing pert-ui-wgpu no-default-wgpu30-wgpu31 --no-default-features --features wgpu30,wgpu31
    listing pert-ui-wgpu wgpu30 --features wgpu30
    listing pert-ui-extras default
    listing pert-ui-extras no-default --no-default-features
    listing pert-ui-extras plot --features plot
    listing pert-ui-extras document --features document
    listing pert-ui-extras document-serde --features document-serde
    listing pert-ui-mcp default
    listing pert-ui-mcp no-default --no-default-features
    listing pert-ui default
    listing pert-ui no-default --no-default-features
    listing pert-ui images --features images
    listing pert-ui image-formats --features image-formats
    listing pert-ui no-default-png --no-default-features --features png
    listing pert-ui svg --features svg
    listing pert-ui no-default-svg --no-default-features --features svg
    listing pert-ui serde --features serde
    listing pert-ui no-default-serde --no-default-features --features serde
    listing pert-ui cpu --features cpu
    listing pert-ui no-default-cpu --no-default-features --features cpu
    listing pert-ui no-default-system-fonts --no-default-features --features system-fonts
    listing pert-ui no-default-cpu-system-fonts --no-default-features --features cpu,system-fonts
    listing pert-ui desktop-cpu --features desktop-cpu
    listing pert-ui no-default-desktop-cpu --no-default-features --features desktop-cpu
}

# Validate filter arguments against the packages declared in run_listings above.
run_listings
for wanted in "${filter[@]}"; do
    found=0
    for known in "${known_packages[@]}"; do
        if [ "$wanted" = "$known" ]; then
            found=1
            break
        fi
    done
    if [ "$found" -eq 0 ]; then
        echo "api/generate.sh: unknown package '$wanted'; valid packages: ${known_packages[*]}" >&2
        exit 1
    fi
done

target_dir="$root/target/api"
mkdir -p "$target_dir"
staging_dir="$(mktemp -d "$target_dir/staging.XXXXXX")"
trap 'rm -rf "$staging_dir"' EXIT

mode="generate"
run_listings

# Replace generated listings per file, then remove obsolete listings only for
# regenerated packages (or all packages when unfiltered).
for rel in "${generated_files[@]}"; do
    pkg="${rel%%/*}"
    mkdir -p "api/$pkg"
    mv -f "$staging_dir/$rel" "api/$rel"
done

cleanup_targets=()
if [ "${#filter[@]}" -eq 0 ]; then
    for existing in api/*/*.txt; do
        [ -e "$existing" ] && cleanup_targets+=("$existing")
    done
else
    for pkg in "${selected_packages[@]}"; do
        for existing in "api/$pkg"/*.txt; do
            [ -e "$existing" ] && cleanup_targets+=("$existing")
        done
    done
fi

for existing in "${cleanup_targets[@]}"; do
    rel="${existing#api/}"
    keep=0
    for gen in "${generated_files[@]}"; do
        if [ "$gen" = "$rel" ]; then
            keep=1
            break
        fi
    done
    if [ "$keep" -eq 0 ]; then
        rm -f "$existing"
    fi
done
