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
- Public release requires completed independent review, package verification,
  relevant native checks and an explicit publication instruction. Preparing
  packages is not uploading them, and a request to prepare this repository is
  not a request to publish it.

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
