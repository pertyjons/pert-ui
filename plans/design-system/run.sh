#!/usr/bin/env bash
# Run from the repository root. Keep the study outside the library workspace.
set -euo pipefail
case "${1:-fixed}" in
    fixed) output=target/design-audit ;;
    system) output=target/design-audit-system ;;
    *) echo "Usage: $0 [fixed|system]" >&2; exit 2 ;;
esac
mkdir -p "$output"
cp Cargo.lock "$output/"
cd "$output"
cat > Cargo.toml <<'TOML'
[workspace]
[package]
name = "design-audit"
version = "0.0.0"
edition = "2024"
publish = false

[[bin]]
name = "design-audit"
path = "../../plans/design-system/probe.rs"

[features]
system = ["pert-ui/system-fonts"]
fixed = ["dep:pert-ui-noto"]

[dependencies]
pert-ui = { path = "../../crates/pert-ui", default-features = false, features = ["cpu"] }
pert-ui-noto = { path = "../../crates/pert-ui-noto", optional = true }
pert-ui-extras = { path = "../../crates/pert-ui-extras", features = ["document", "plot"] }
TOML
cargo run --offline --target-dir .. --features "${1:-fixed}"
