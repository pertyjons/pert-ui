# Plan: improvements for application authors

Status: Active (OS services and application tutorial slices open).

The remaining work covers operating system services and an application
tutorial. Earlier slices are in Git history at `116ab0c`. Large-buffer
editing from slice 6 shipped separately as
[Document in pert-ui-extras](../docs/manual.md#editing-large-documents).
The [text editor example](../examples/text-editor/) demonstrates editing,
saving and close handling. The proposed tutorial also covers a value-driven
list and its editing workflow.

Accessibility integration and X11 remain outside the initial scope by
decision ([AGENTS.md](../AGENTS.md)); this plan does not change that.

## Working rules

- One slice per branch. Each slice updates rustdoc, examples, the gallery,
  the manual and the CHANGELOG with its own API, and records the replacement
  usage for every breaking change, migrating all repository consumers.
- The maintainer's convention is a patch version bump per slice; it is not a
  compatibility requirement while the library is unpublished.
- An independent Codex review (`codex exec -s read-only`) before a slice is
  called merge-ready.
- Read [contracts](../docs/contracts.md) before each slice, in particular
  component redescription and retained generated children, component
  notifications, user-write callbacks, calling the runtime from callbacks and
  workspace persistence.
- Gates, per the [AGENTS.md](../AGENTS.md) table:

  | Work | Required gate |
  |---|---|
  | Prose only | Author review, links and whitespace |
  | Rustdoc and tutorial examples | Targeted doctests, example compilation, warning-free rustdoc |
  | Public API changes, including prelude and module layout | Workspace gate, focused contract tests, semantic review |
  | Dependencies, features or platform integration | The full dependency/platform row, CI updated for new configurations, and native evidence recorded in [verification](../docs/verification.md) |

  A slice escalates to the last row as soon as it adds a dependency, a
  feature or platform integration. Loom models run only if the core `live`
  protocols change.

## Open slices

### 8. Operating system services

Each service needs native evidence for the platforms it claims. Keep OS
dependencies behind the facade and platform boundary and the runtime
window-free.

- **File dialogs:** asynchronous completion, cancellation distinct from
  failure, owner-window identity, modality, completion after the owner
  closed; no blocking file work in components.
  The proposed service invokes the system picker. Reuse the mode, filter
  and outcome types of the existing [in-app file dialog](../docs/contracts/component-and-host-authors.md#file-dialog-sessions)
  where their semantics match.
- **External file drop** and **opening a URL or file** in the default
  application.
- **Window controls:** icon, maximize, fullscreen and position, with
  unsupported operations reported per platform.
- **Window geometry persistence:** stable window addressing, units, requested
  versus observed geometry, restore fallback and how documents of the current
  workspace schema version are handled, with encode/decode, serde round-trip
  and rejection tests for removed windows and invalid geometry.
- **System dark/light preference** as an opt-in theme mode.

### 9. Application tutorial and API layout

- A notes or todo tutorial (state, value-driven list, editing, saving through
  background work, error feedback, shortcuts, close admission), written after
  the APIs it shows have settled; each slice still documents its own API.
- Present examples as small applications and hide test setup. Build on
  the [testing guide](../crates/pert-ui/src/guide/testing.md), which
  demonstrates headless inspection including `details.box_model.border_box`,
  and the existing prelude and thematic modules.

## Optional follow-ups

The optional follow-ups of this plan are in the
[follow-up index](follow-ups.md): a general signal observer outside
components (declined for now), find in an editor buffer, a longer editor undo
history, pruning duplicated dependencies and default insets.

## Not in this plan

Accessibility integration, X11, browser rendering, an undo framework owned by
the library, charts beyond the live widgets, and date/time pickers.

## Review record

2026-10-18, Codex (`codex exec -s read-only`) reviewed the plan; slices 1 to
7 each passed the workspace gate and an independent Codex implementation
review, as the squash commit 116ab0c states. The full record is in Git
history.
