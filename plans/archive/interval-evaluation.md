# Interval editor integration

Status: Done (2026-12-16 integration evaluation of the interval editor).

The [design](wishlist-primitives.md) proposed general controls and rendering
primitives. The [interval editor](../../examples/interval-editor/README.md)
uses the public facade throughout. The comparison starts at the editor
commit `6d1b32f`. The library work was integrated from `45fded2`.

## What the editor demonstrated

| Capability | Finding and decision |
| --- | --- |
| Derived input | Use the permission from update on release. The no-flush cases in `session::cancellation` and `session::notes_at_hand` verify that locking stops both kinds of edit. A double-click calls application code within the press, so the grid checks permission again after opening a pattern. |
| Scrollbar geometry | Retire the example's separate scrollbar implementation. Both axes keep double-precision positions. The grid retains capture, hover and the mapping between pixels and musical time. The headless session drags each thumb to both ends, checks track presses and removes a bar during a drag. |
| Icon roles | First, previous, next and last resolve through replaceable roles. The pattern toolbar still looks up domain-specific glyphs by name. |
| Inner shadows | Keep the inner rim for sufficiently wide patterns and for selected or lifted notes. Draw the inner rim before text and miniature notes. Clip the straight top and bottom shadows to narrow strips where rows continue. Keep gradients for the horizontal fade to the background. |
| Transition | The playback clock owns one transition shared by the grids, keys, title and levels. The example chooses a linear 350 ms fade. Ordinary component-local animation can use `Transition::update`. The clock instead samples once per reader at the same runtime time, completing reduced motion through an event notification. Rapid preference changes cannot restart a completed fade. |
| Shared positions | Lane names are buttons keyed by lane identity. Activating one selects its current patterns, including after reordering. The header scroll area and the custom grid share a requested position and clamp it independently. The integration exposed a missing option to hide a duplicate thumb while retaining wheel, key and focus navigation. Use `show_scrollbars(false)` for that companion view. |
| Ruler marks | The application supplies the allowed musical steps, spacing, labels and exclusive page end. The axis chooses spacing and enumerates marks. The example tests exact steps near the end of the document. |
| Part help | `PartTooltip<IntervalId>` replaces the editor's local timer and panel. The grid supplies the visible rectangle and requests another update when layout changes hit geometry. The headless session checks direct moves between notes and a resize that clips a pattern under a stationary pointer. |

## How to check the interaction

1. Click **Drums**. All its patterns should be selected. Move the lane down
   from **Edit**, then activate it again and undo the move.
2. Scroll over a name, then over the grid. Drag the divider far enough to
   expose every row and back again. The same names and patterns should line
   up. The piano keyboard remains custom painted for per-note lighting.
3. Alternate play and pause before a fade finishes. Zoom the ruler and step
   through positions using the transport controls. The ruler, playhead and
   light should agree.
4. Compare a wide, rounded pattern and a short note. Check the inside edge
   and the shade below the ruler after scrolling down.

## Cost on the development machine

A local release-mode probe used the original editor and two integration
variants on Fedora 45 x86_64 on 2026-12-15. It rendered the same 1200 × 800
scene on the CPU, advancing the runtime by 20 ms per frame. Each process
rendered 65 frames at rest and 65 during playback, and encoded PNGs at
rest, during playback and after a switch to the light theme. The numbers
include application startup, composition, rasterization, captures and
shutdown. An idle application normally skips these repeated draws.

| Editor | Median CPU seconds per process | Relative to original |
| --- | ---: | ---: |
| Original | 6.73 | baseline |
| Inner shadows on every sufficiently wide interval | 8.36 | +24% |
| Same pattern rims, note rims only for selection and drag | 7.83 | +16% |

The probe used three runs per variant, rotating their order on one logical
CPU. Times are process user plus system time from Linux resource accounting.
Other work was active on the machine. Per-frame wall times varied too much
to use. These results describe the forced CPU workload only. The desktop
example uses the GPU, whose frame times were not measured.

The selective variant keeps the visual cue for interaction and avoids an
extra shadow on each idle note. A separate comparison replacing the straight
scroll-edge shadows with gradients changed the median from 7.83 to 7.77
seconds, too little to justify choosing by timing alone. Keep the clipped
inner shadows under the ruler and above the time bar. Fully transparent
parts of an inner shadow skip the second distance calculation on the CPU.
The idle and playing images matched byte for byte before and after that
optimization.

## Menu and pattern controls

Keep both rows for now. In a separate headless prototype, the menu retained
its titles and keyboard handling. Its trailing slot held a Toolbar with an
essential transport group and a collapsible timing group. The pattern Toolbar
had an essential title, a spacer and separate view and zoom groups.

At the native minimum width of 720 logical pixels with the default theme,
both layouts showed all controls. The measurements came from widget bounds
and CPU captures of the same initial document.

| Measurement in logical pixels | Row | Toolbar |
| --- | ---: | ---: |
| Transport width | 432 | 472 |
| Height of each strip | 32 | 44 |
| Width available to the pattern title | 504 | 300 |

The menu measures its trailing slot without a width constraint, so a Toolbar
there cannot collapse when the titles need more room. At a simulated width of
480, below the native minimum, both layouts clipped the transport. A separate
width-constrained Toolbar would make sense if more transport controls arrive.

The pattern Toolbar did collapse at 480. Opening More and clicking Velocity
hid the velocity lane. The current row still showed all its buttons directly
at that width. The spacer in the prototype takes spare space that the title
uses today. Reconsider grouping when direct access no longer fits, keeping
room for the title and playback status. The prototype also failed the
headless idle check before playback, so adopting it would require checking
the changed pointer geometry and pending work.
