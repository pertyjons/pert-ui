# Publishing and compatibility

These rules govern packaging, pre-release breaking changes and publication.
They supplement [AGENTS.md](../AGENTS.md) and the
[public compatibility policy](contracts/api-policies.md#public-compatibility-policy).

## Packaging and publication readiness

- Build for public consumption from the first working slice. Settle library
  package names, license, owner/repository metadata and asset attribution
  before release, and never copy a consumer's author, license or release
  version.
- The gallery and example applications are `publish = false`; every runtime
  dependency of a published library must be registry-resolvable, with a version
  requirement beside each local path.
- Follow the [package and consumer checks](verification.md#package-and-consumer-checks).
  Never use `--no-verify` to claim success, keep build scripts deterministic,
  and publish dependencies in order only when authorized.
- Each library package carries copies of `LICENSE-MIT` and `LICENSE-APACHE`. Keep
  them identical to the root files.
- After changing code without changing its version, package into a fresh
  `--target-dir`, since Cargo can reuse the earlier package.
- Public release requires completed independent review, package verification,
  relevant native checks and an explicit publication instruction. Preparing
  packages is not uploading them, and a request to prepare this repository is
  not a request to publish it.

## First registry release

The publishable packages are those without `publish = false`. `pert-ui-web`
stays out until browser support has matured. Each step needs the maintainer's
instruction:

1. Settle who owns the packages on crates.io. A lookup on 2026-12-26 found no
   package with any of the names; that reserves nothing.
2. Choose the version, move the changelog's `Unreleased` entries under it and
   update the workspace version and internal requirements in the root
   `Cargo.toml`, the root `Cargo.lock`, the manifests and lock files of
   `crates/web` and `apps/web-gallery`, and the version in
   `crates/ui/src/guide/testing.md`.
3. Run every check in the last row of the
   [verification table](../AGENTS.md#verification-and-review), and wait for CI on
   the release commit.
4. Rehearse with `cargo publish --workspace --dry-run --locked`. Cargo leaves out
   the `publish = false` members and orders the rest by dependency.
5. Publish with the same command without `--dry-run`. A published version cannot
   be replaced, only yanked.
6. Tag the commit `v<version>`, create the GitHub release and check that docs.rs
   built every package.
7. Replace the Git dependency in the root README and the [manual](manual.md)
   with the registry version, drop their sentences about `Cargo.lock` keeping a
   commit, and drop the statements that nothing is published from both,
   [CONTRIBUTING.md](../CONTRIBUTING.md), [AGENTS.md](../AGENTS.md),
   the changelog's introduction and the
   [compatibility policy](contracts/api-policies.md#public-compatibility-policy).
   The [web guide](web-guide.md) keeps Git for both of its packages: a registry
   `pert-ui` is a different package from the one `pert-ui-web` uses.

If publication stops partway because of the registry's limit on new packages,
continue later with the packages that are left.

## Breaking changes while unpublished

While the library is unpublished, breaking changes to public APIs and code
structure are welcome wherever they improve the API, its usability or the code:
the purpose of the component and usability reviews is to change what works
poorly, not to preserve it.

- Make them without compatibility aliases or a version bump solely for
  unpublished compatibility; record the replacement usage and migrate
  repository consumers, examples and documentation in the same change.
- This does not waive separately versioned persistence or authorize
  publication.
- An intentional breaking change must be explicit in the task or release scope;
  do not silently widen an ordinary fix.
- Published versions follow the
  [public compatibility policy](contracts/api-policies.md#public-compatibility-policy).
- Keep [CHANGELOG.md](../CHANGELOG.md) concise (one section per milestone:
  name added/removed public items and every breaking change with its one-line
  replacement; summarize other changes by user-visible effect; note dependency
  or toolchain churn as such; no plan, review or evidence narrative).
- Review exported API changes through `api/`, including defaults and errors.
  Prefer hiding backend churn behind the facade.
