# Publishing and compatibility

These rules govern packaging, pre-release breaking changes and publication.
They supplement [AGENTS.md](../AGENTS.md) and the
[public compatibility policy](contracts/api-policies.md#public-compatibility-policy).

## Packaging and publication readiness

- Build for public consumption from the first working slice. Settle library
  package names, license, owner/repository metadata and asset attribution
  before release, and never copy a consumer's author, license or release
  version.
- The gallery, the example applications and `pert-ui-mcp` are `publish = false`; every runtime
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

## Making a release

The publishable packages are those without `publish = false`; 0.3.220 was the
first version on crates.io. `pert-ui-web` stays out until browser support has
matured. Each release needs the maintainer's instruction:

1. Choose the version: a new minor version if any public API breaks since the
   last release, otherwise a patch. Move the changelog's `Unreleased` entries
   under it. Update the workspace version and internal requirements in the root
   `Cargo.toml`, the root `Cargo.lock`, the manifests and lock files of
   `crates/web` and `apps/web-gallery`, and the version in
   `crates/ui/src/guide/testing.md`. For a new minor version, also update the
   root README, the [manual](manual.md) and the guide's dependency lines.
2. Run every check in the last row of the
   [verification table](../AGENTS.md#verification-and-review), and wait for CI on
   the release commit.
3. Rehearse with `cargo publish --workspace --dry-run --locked`. Cargo leaves out
   the `publish = false` members and orders the rest by dependency.
4. Publish with the same command without `--dry-run`. A published version cannot
   be replaced, only yanked. If it stops partway, continue with the remaining
   packages in the same order. A package name that is new to crates.io is subject
   to a stricter rate limit.
5. Tag the published commit `v<version>`, create the GitHub release and check that
   docs.rs built every package.

The [web guide](web-guide.md) keeps Git for both of its packages: a registry
`pert-ui` is a different package from the one `pert-ui-web` uses.

## Breaking changes

Breaking changes to public APIs and code structure are welcome before 1.0
wherever they improve the API, its usability or the code. The next release then
needs a new minor version.

- Make them without compatibility aliases; record the replacement usage and
  migrate repository consumers, examples and documentation in the same change.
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
