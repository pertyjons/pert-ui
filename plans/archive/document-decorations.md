# Document decorations

Status: Done (Studio editor #15a, 2026-12-20).

A JSON editor can color a key and underline a diagnostic after multibyte
text. An edit before the diagnostic must hide the old result immediately.
The application can publish a fresh analysis and use the existing
`DocumentController::select` to reveal its range. Parsing, scheduling and
choosing which result to publish stay with the application.

## Design

- Build an immutable batch against a specific `TextDocument`. Keep its
  revision and indexed ranges without retaining the text. Validate ordered,
  nonempty half-open UTF-8 byte ranges at grapheme boundaries. A range may
  cross paragraphs. LF has no ink. Reject overlapping ranges within a paint
  layer and duplicate paragraph marks. Different layers can coincide.
- Resolve theme roles at paint time. Give selection ink priority over
  foreground tints and draw diagnostic underlines last. Mark the first
  visual line in the existing margin when numbers are enabled. Leave layout, wrapping,
  selection, history, inspection and hit testing unchanged.
- Observe the latest batch through a paint dependency. Show it only on the
  exact revision, including after undo, and suppress it during IME projection.
  Hosts handling asynchronous results check revision before publication so a
  late result cannot replace a newer batch in their signal.
- Use paragraph cluster boxes clipped to the text viewport. Look up
  intersecting ranges for prepared rows. Share painting
  with custom components through `DocumentLayout`. Text fields and selectable
  labels use a different layout and have no document revision or gutter.
  Keep indexing and freshness in the optional document module.
- Exercise invalid offsets, wrapped ranges, stale analysis, selection,
  composition and paint invalidation headlessly. Demonstrate a host analysis
  in the gallery. Completion and metrics-changing styles remain separate.

## Boundary cases

Revision identity is process-local and unique even across equal snapshots.
Editing and IME changes invalidate the whole document view. Check the
revision again when painting, including after cancellation and undo.
Workers can validate a snapshot and return the shared batch. Keep sorted
ranges intact across paragraphs and use binary search for each layer.

Accept adjacent ranges and LF-only ranges (no visual effect). The host
resolves conflicting diagnostics before publication and can mark the last
paragraph for an EOF error, including paragraph zero for empty input.
Paragraph marks may arrive in any order and must name existing paragraphs.

Use disjoint clips for foreground roles and ordinary text to avoid darkening
antialiased glyph edges. Color follows the visual box even for overhangs.
Use the spare leading space beside the number for a stripe that scrolls
away with it. Verify the resulting display commands and compare rendered
pixels for equivalent roles.

Use the same partition for selection ink, with selection taking priority.
Visit in visual order, cull outside the viewport and include ordinary
ink in gaps. Underlines retain their theme role over selections. Validate
endpoints locally. A batch can be empty or supplied in any order. Only
the latest batch is retained. Undo restores marks only if that batch still
matches. Redo, replacement and cancellation also recheck the full view.

## Result

Querying selection rectangles per token repeatedly scanned long unwrapped
lines. The public `ParagraphLayout::cluster_boxes` now visits clusters on
intersecting lines in one pass. The document maps visible clusters to roles
by their first byte, merges adjacent boxes and paints disjoint clips.
Custom components can use the same geometry independently. See the
[contract](../../docs/contracts/text-drafts.md#document-decorations) and
[gallery](../../apps/gallery/src/pages/text.rs) for the application boundary.
