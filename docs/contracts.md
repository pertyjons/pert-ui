# State, composition and interaction contracts

This document collects cross-cutting rules. Use the guide in the `pert-ui`
rustdoc (see the [manual](manual.md)) for construction examples and generated Rust documentation for each item's full
signature, defaults and errors. [Architecture](architecture.md) describes the
package boundaries; [verification](verification.md) records tested behavior.

The sections up to the public naming rules hold what an application relies
on. What a custom component or a custom host needs beyond that is under
[For component and host authors](contracts/component-and-host-authors.md#for-component-and-host-authors). The
[implementation notes](internals.md) record, for maintainers, the rationale
and internal ordering behind some of these rules; nothing there is a
guarantee this document does not state.

## Contents

- [Identity and composition](contracts/composition.md#identity-and-composition)
  - [Choice sources](contracts/composition.md#choice-sources)
  - [Element trees and identity](contracts/composition.md#element-trees-and-identity)
  - [Text sources and labels](contracts/composition.md#text-sources-and-labels)
  - [Component redescription](contracts/composition.md#component-redescription)
  - [Permissions and availability](contracts/composition.md#permissions-and-availability)
  - [Container composition and validation](contracts/composition.md#container-composition-and-validation)
  - [Layout, visibility and focus](contracts/composition.md#layout-visibility-and-focus)
  - [User-write callbacks](contracts/composition.md#user-write-callbacks)
- [Callback timing](contracts/callback-timing.md#callback-timing)
- [Data and edit ownership](contracts/data-ownership.md#data-and-edit-ownership)
  - [Controlled controls](contracts/data-ownership.md#controlled-controls)
  - [Parameters and gestures](contracts/data-ownership.md#parameters-and-gestures)
  - [Component notifications](contracts/data-ownership.md#component-notifications)
  - [Producer data and mailboxes](contracts/data-ownership.md#producer-data-and-mailboxes)
- [Input and focus](contracts/input-focus.md#input-and-focus)
  - [Physical keys and held actions](contracts/input-focus.md#physical-keys-and-held-actions)
  - [Commands and modal admission](contracts/input-focus.md#commands-and-modal-admission)
  - [Reveal and focus](contracts/input-focus.md#reveal-and-focus)
  - [Drag and drop](contracts/input-focus.md#drag-and-drop)
  - [Closing a window](contracts/input-focus.md#closing-a-window)
  - [Runtime shutdown](contracts/input-focus.md#runtime-shutdown)
  - [Calling the runtime from callbacks](contracts/input-focus.md#calling-the-runtime-from-callbacks)
- [Text and draft editing](contracts/text-drafts.md#text-and-draft-editing)
  - [Draft policy](contracts/text-drafts.md#draft-policy)
  - [Frozen table columns](contracts/text-drafts.md#frozen-table-columns)
  - [Table cell ranges](contracts/text-drafts.md#table-cell-ranges)
  - [Table cell edits](contracts/text-drafts.md#table-cell-edits)
  - [Document word completion](contracts/text-drafts.md#document-word-completion)
- [Theme palettes](contracts/theme-and-workspace.md#theme-palettes)
- [Workspace persistence](contracts/theme-and-workspace.md#workspace-persistence)
- [Inspection and diagnostics](contracts/inspection.md#inspection-and-diagnostics)
- [Public compatibility policy](contracts/api-policies.md#public-compatibility-policy)
- [Error policy](contracts/api-policies.md#error-policy)
- [Public naming rules](contracts/api-policies.md#public-naming-rules)
- [For component and host authors](contracts/component-and-host-authors.md#for-component-and-host-authors)
  - [Describing and redescribing components](contracts/component-and-host-authors.md#describing-and-redescribing-components)
  - [Layout and focus hooks](contracts/component-and-host-authors.md#layout-and-focus-hooks)
  - [Reporting component notifications](contracts/component-and-host-authors.md#reporting-component-notifications)
  - [Failure cleanup in components](contracts/component-and-host-authors.md#failure-cleanup-in-components)
  - [Stacking, hit testing and pointer refresh](contracts/component-and-host-authors.md#stacking-hit-testing-and-pointer-refresh)
  - [Content search hooks](contracts/component-and-host-authors.md#content-search-hooks)
  - [Host-loaded data](contracts/component-and-host-authors.md#host-loaded-data)
  - [File dialog sessions](contracts/component-and-host-authors.md#file-dialog-sessions)
  - [Editor sessions](contracts/component-and-host-authors.md#editor-sessions)
  - [Workspace hooks](contracts/component-and-host-authors.md#workspace-hooks)
  - [Inspection in custom components](contracts/component-and-host-authors.md#inspection-in-custom-components)
  - [Custom hosts](contracts/component-and-host-authors.md#custom-hosts)
