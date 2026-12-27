# Contributing to pert-ui

Thank you for helping improve pert-ui. The library is in early development.
Before 1.0, breaking API changes come in new minor versions.

Before opening a pull request, read [AGENTS.md](AGENTS.md) and the relevant
[design notes](docs/architecture.md). Open an issue for a substantial API or
behavior change so its scope can be discussed first. A focused bug fix can go
directly to a pull request with a reproduction and an explanation of the change.

Use stable Rust and the toolchain pinned in `rust-toolchain.toml`. Keep code,
documentation, examples and commit messages in English. Include a test when it
checks a meaningful behavior or contract. Run the checks required by the change
table in [AGENTS.md](AGENTS.md#verification-and-review), and state which checks
ran in the pull request. Native behavior needs the platform and result recorded
in [verification](docs/verification.md#native-evidence); headless checks alone do
not establish native support.

## Working in the repository

Rust 1.101.0, edition 2024, is pinned in `rust-toolchain.toml` and is the
minimum supported version. The [architecture](docs/architecture.md#package-boundaries)
describes each package. `scripts/gate.sh` holds the checks that CI runs; it needs
Bash, Python 3 and [`ast-grep`](https://ast-grep.github.io/).

```sh
cargo run -p pert-ui-gallery                # open the component gallery
cargo run -p pert-ui-gallery -- --headless  # the same content without a window
scripts/gate.sh dev-local                   # format, lints, tests, examples and docs
scripts/gate.sh packaging                   # build the publishable packages
scripts/gate.sh --help                      # every profile
```

Build output grows quickly. Run `cargo clean` when `target/` takes too much space.

## Public API changes

Public API changes need rustdoc and a complete example using the public facade.
The files under `api/` list each published package's public API per feature
configuration. When a change adds, removes or changes a public item, or updates
a dependency or the toolchain, install the tool version that
[`api/generate.sh`](api/generate.sh) names (`cargo install --locked
cargo-public-api@<version>`), run `api/generate.sh` on x86_64 Linux and commit
the changed listings; CI fails when they are out of date. Name the added and
removed items, and each breaking change with its replacement, in the
concise CHANGELOG entry.
Do not add application-specific semantics to general controls. See the
[architecture](docs/architecture.md) and [contracts](docs/contracts.md) for the
library boundaries and compatibility policy.

## Issues

Use GitHub issues for ordinary bugs and feature requests. Report suspected
vulnerabilities through the [security policy](SECURITY.md).
