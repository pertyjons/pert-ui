# RENDER-05: the offscreen wgpu regression after phase 1

Measurement record for the `TODO.md` entry RENDER-05, 2026-11-16, on the
machine of the phase 1 probe (Fedora 45, GNOME/Wayland, Intel UHD Graphics
770, Mesa 26.2.6, Vulkan), every run pinned to core 2 through
`plans/rendering/tools/quiet-run.sh` (highest load during a run: 1.67). The
harness is `plans/rendering/phase1-probe/` unchanged except for
`PROBE_ONLY=cards`, which runs only the gallery's zoom workload. `gpu_*` is
`Renderer::render_offscreen` with read-back after a present, so the scene
is already prepared; `present_*` is UI-thread time of `Renderer::render`.

The variants were working-tree snapshots (`git stash create`), listed by
label and hash in each `checkouts.txt`; those commits are unreferenced, so
Git may prune them, and the descriptions below are the record of what they
held. `before` is 38a9cf9, the
checkout before phase 1, and `head` is 5b35dfc (0.3.119).

## Cause

Fragment work in the shape shader accounts for the regression in the
measured scenarios: removing it brings them back to their level before
phase 1. In
`results/variants-1` (quick mode, three runs), a diagnostic variant whose
fragment stage returned the fill without evaluating anything (`const`)
brought the knob page from 4.51 to 3.61 ms and the J1 scale series from
13.5 to 11.5 ms, the level before phase 1 (3.67 and 10.7 ms in a quick
baseline run that is not kept). Phase 1 draws panels' and cards' interiors
(`solid_box`) through the shape shader, where before they were `FillRect`s
through the trivial fill shader; moving them back removed most of it. Mesa compiles the shape shader (453 instructions) to SIMD8, 16
and 32 without spills, so its width is not the limit.

## What was tried

| Variant | Change | Outcome |
|---|---|---|
| `flat` | The vertex stage reads the record and passes it as flat varyings; the fragment stage reads no storage | About half of the page regression back (knob 4.51 → 4.13 ms); with many tiny quads, zoomed-out cards 14 to 15 % slower than `head` (`results/cards`) |
| `flat` + boxes | Also a solid box of at least 4096 pixels drawn as a fill quad (label `flat` in `results/full-3`, `fix` in `results/cards`) | Pages +2.3 % against `before` in median, but the zoomed-out cards stayed slower: the flat varyings, not the boxes, cost there |
| `storage` (kept) | `head`'s shader without the solid-box branch; a solid box of at least 4096 pixels is a fill quad, a smaller rectangle one record over its span | Best overall; below |
| `every` | `storage` with every solid box a fill quad | Zoomed-out cards up to 6 % slower on the GPU and 11 % slower to present than with the threshold (`results/cards-threshold`) |

## Result (`results/full-3`, five alternating runs)

Ratios of medians against `before`, over the gallery's pages at three
scales (`gpu_warm_median_ms`, `gpu_first_ms`) and the frame series
(`gpu_median_ms`):

| Metric | `head` median (max) | `storage` median (max) |
|---|---|---|
| Page, warm | 1.063 (1.197) | 1.016 (1.185) |
| Page, first | 1.135 (1.269) | 1.037 (1.663) |
| Series | 1.058 (1.231) | 1.025 (1.067) |
| Present, page warm | 0.973 (1.005) | 1.001 (1.050) |

The knob page goes from 4.52 to 3.88 ms (3.67 before), the J1 scale series
from 11.66 to 10.04 ms (9.79 before), and the zoomed-out cards stay at
`head`'s level. By the phase 1 slowdown rule, `head` has 211 GPU rows
slower than `before` and `storage` 20, of which 11 are first renders.

What remains: the cards workload's pans and zooms are up to 7 % slower than
before phase 1; a suspected cause, not isolated, is the per-pixel
evaluation of many small shapes, which were cached masks before. The first
render and a few pages at scale 1.25 are bimodal (about 5 or 8 ms for the
first render) in every checkout, `before` included, so single rows there
are not evidence. The page present time is at `before`'s level, about 3 %
above `head`'s, and the diagram pan's present median is 0.84 ms (0.72
before, 0.80 at `head`); the boxes' extra vertices to encode are the
suspected cause.

## 2026-11-19: shapes prepared once on the CPU

The same harness on the same machine, `before` 38a9cf9 and `head` 3721c83
(0.3.121). `results/2026-11-19/full` (three rounds, GPU included) also holds
`now`, the working tree with the fill masks rasterized on the frame's pixels
(0.3.122, RENDER-04): its medians are within 1.5 % of `head` in every metric,
so that change costs nothing in these workloads. Three rounds are below the
summarizer's five, and the first renders at scale 1.25 are bimodal as before,
so single rows there are not evidence.

`results/2026-11-19/cpu` (five rounds, `PROBE_GPU=0`) compares `fix`, the
working tree where `CpuRenderer` draws each shape from the preparation its
validation made instead of preparing it twice. Other builds ran on other
cores during some rounds (highest load 1.89; the probe was pinned to core
2), and the spread within a label stayed below 3 %.

| CPU frame, median ms (range) | `before` | `head` | `fix` |
|---|---|---|---|
| Mixer, one tick per frame | 0.920 (0.916–0.923) | 1.031 (1.028–1.053) | 1.029 (1.025–1.032) |
| Cards, zoomed out further, steps | 1.658 (1.645–1.668) | 1.733 (1.727–1.784) | 1.724 (1.718–1.737) |
| Diagram, pan | 2.844 (2.841–2.870) | 1.894 (1.884–1.932) | 1.875 (1.866–1.879) |

Over all scenarios `fix` is 0.3 % faster than `head` in median (between 3 %
faster and 2 % slower). Preparing shapes twice is therefore not what makes
the mixer frame 0.11 ms slower than before phase 1: preparation is a small
part of a shape's cost and its per-pixel evaluation the rest. The single
preparation is kept as the simpler code. The mixer row is the only CPU row
slower than `before` by the phase 1 rule. Not tried: a cheaper evaluation of
strips without corners, and, for the GPU, retaining encoded geometry across
a pure translation. In the full run the diagram pan's present median is 0.82
to 0.84 ms (0.72 before) and the cards' GPU steps are about 5 % above
`before`, as recorded above.

## 2026-12-01: cheaper runs, clear and encoding

The same harness on the same machine (Fedora 45, Mesa and adapter as above).
`results/2026-12-01` holds `before` (38a9cf9), `base` (the working tree
before these changes, 0.3.127) and `final` (with them), five rounds each in
alternating order, pinned to core 6. Unrelated simulations ran on other cores
throughout (1-minute load 6 to 13), so this is **not** a quiet run and its
absolute times are not comparable with the sections above. Compare
labels within it. A/A controls, the same binary against itself, gave medians
within 0.5 % for CPU frames in 30 rounds and within 1 % for GPU frames, and
within 7 % for present times, whose single frames vary more. `before` draws an older mixer, diagram editor and
gallery, so a row against it also holds what those examples gained since.

What changed, and what each part gave in CPU frames against `base`:

| Change | Mixer | Diagram pan | Cause found by |
|---|---|---|---|
| A rectangle's rows drawn as runs where no corner reaches (`pert-ui-cpu`'s `runs.rs`) | 0.967 | 0.974 | Counting: a meter's track evaluated 584 of 588 pixels to find no coverage |
| The frame cleared by filling pixels instead of appending four bytes at a time | 0.842 | 0.837 | Reading; it is part of every frame, shapes or not |
| Both | 0.809 | 0.810 | |
| Clearing by copying one row, against both | 0.958 | 0.949 | |

So most of the CPU gain is the clear, which was as slow before phase 1; the
shapes' own share is the first row. In the wgpu renderer quads and shape
records are encoded into the frame's buffers without allocations for each
command, a quad or record at a time, and the upload range is found in blocks of 64 bytes instead of byte by
byte. Nothing of the encoding is retained across a translation: what was slow
was the encoding itself.

| Median, ms (range) | `before` | `base` | `final` |
|---|---|---|---|
| Mixer, CPU | 1.133 (1.131–1.135) | 1.269 (1.269–1.271) | 1.002 (1.000–1.004) |
| Diagram pan, CPU | 3.480 (3.468–3.525) | 2.330 (2.325–2.337) | 1.822 (1.811–1.864) |
| Cards, zoom out further, CPU | 2.023 (2.012–2.093) | 2.107 (2.104–2.111) | 1.517 (1.513–1.521) |
| Diagram pan, present | 0.592 (0.583–0.596) | 0.740 (0.732–0.765) | 0.389 (0.383–0.405) |
| Cards pan, present | 0.464 (0.450–0.479) | 0.378 (0.375–0.389) | 0.340 (0.333–0.343) |
| Cards pan, GPU | 2.093 (2.064–2.109) | 2.178 (2.174–2.191) | 2.175 (2.173–2.183) |
| Cards zoom in, GPU | 2.049 (2.044–2.070) | 2.143 (2.136–2.144) | 2.145 (2.137–2.150) |
| Cards zoom out further, GPU | 2.201 (2.173–2.207) | 2.119 (2.115–2.123) | 2.111 (2.104–2.117) |

By the phase 1 rule no row of `final` is slower than `base`, and 186 are
faster. A review repair after these rounds checks
shape records against the budget in a scratch buffer before the frame takes
them. Six more rounds of the mixer and diagram against `base`, with `final`
and the repaired `final2`, gave the diagram pan's present time 0.579 and
0.584 of `base`, the live zoom's 0.809 and 0.815, and the mixer's CPU frame
0.810 and 0.802. Over every page and series the CPU frame is 12.6 % faster in median,
at least 5 %. Single `gpu_warm` pages at scale 1 lie at about 2.7 or 4.2 ms
from run to run; `page/workspace/1` was high in five of five runs of `final`
and in one of five of `base`. Measured alone in ten rounds it was high in six
of `final`, and in six and four of two series of `base`: both modes occur
without the change. What causes them is not known. Against `before`, 120 rows
count as slower, 112 of them of pages, whose content has changed since. The
others are the cards' zoom-in rest frame (GPU, median and p95) and six of the
J1 page's composition; all eight are the same in `base`.

**The GPU part is not resolved.** The cards' pans and zooms remain 4 to 5 %
slower than before phase 1 (0.08 ms, below the rule's limit except the rest
frame named above), and zoomed out further they are 4 % faster. Three changes
to the shape pipeline were measured with the cards or the diagram and left
out, since none moved the GPU median by more than 1 %, about the A/A spread:

| Variant | Change | GPU median against the same encoding |
|---|---|---|
| lazy | The fragment stage reads each record group through the buffer instead of copying the record | 1.00 to 1.01 |
| edge | A rectangle's quad covers its edges instead of its span, a pixel less on each side | 1.00 to 1.01 |
| skip | The corner loop is skipped for a pixel no corner reaches | 0.99 to 1.00 |

## 2026-12-08: the scene pass timed on the GPU

`pert-ui-wgpu::tests::native_pass_timing_probe`
(`crates/pert-ui-wgpu/src/tests/pass_timing_probe.rs`) rebuilds the cards workload
from the same built-in controls and times the scene pass alone with the
pass's begin and end timestamp queries: no encoding, submission or read-back
is in the time. Each kind of batch is left out, and drawn alone, in passes of
their own; every selection runs once per round, and the figure is the median
of 200 rounds. Two runs on Fedora 45 (kernel 7.3.8), GNOME/Wayland, Intel UHD
Graphics 770, Mesa 26.2.8, Vulkan, 960×640 at scale 1, not pinned to a core,
agreed within 0.011 ms in every figure and within 0.001 ms outside view
scale 0.25; the first is below. The content differs from the harness's in
one thing: the view's offset stays at the origin, where the harness pans.

| View scale | Batches | Whole pass, ms | Fill: without / alone | Shape: without / alone | Text: without / alone |
|---|---|---|---|---|---|
| 1 | 132 | 0.503 | 0.270 / 0.257 | 0.158 / 0.157 | 0.064 / 0.076 |
| 2 | 36 | 0.365 | 0.215 / 0.225 | 0.060 / 0.080 | 0.053 / 0.064 |
| 0.5 | 476 | 0.757 | 0.441 / 0.277 | 0.385 / 0.205 | 0.180 / 0.197 |
| 0.25 | 640 | 0.468 | 0.117 / 0.104 | 0.168 / 0.132 | 0.169 / 0.279 |

`without` is the whole pass less the pass with that kind left out, `alone`
the pass with only that kind less the empty pass (0.018 ms, the clear).

What the figures say:

- The scene pass is 0.37 to 0.76 ms of the 2.1 to 2.2 ms the harness
  reports as `gpu_*`: about three quarters of that time is submission, the
  wait and the read-back, which no shader change moves. The 0.08 ms the
  cards lost is 4 % of the harness's figure and 11 to 22 % of the pass.
- The shape pipeline alone is 23 to 32 % of the pass above the clear (0.08 to 0.21 ms for
  27 to 384 records), less than the plain fills (`FillRect` quads, mostly
  the cards' surfaces: 0.10 to 0.28 ms). At scale 1 its two figures agree
  (0.158 and 0.157 ms), so there the shader's own work is all of its share.
- Zoomed out to 0.5, where the pass is slowest, the shares no longer add up:
  fills, shapes and text cost 0.68 ms alone and 1.01 ms by what leaving each
  out saves, against 0.74 ms for the pass above the clear. Leaving the
  shapes out saves 0.385 ms where drawing them alone costs 0.205 ms. That
  view has 476 batches, three and a half times the 132 at scale 1 for the
  same cards, since kinds alternate in drawing order.

That pointed at the number of batches, so the probe was given a fourth
selection, `grouped`: every batch of the frame, drawn kind by kind instead
of in drawing order. The picture is wrong where kinds overlap, so it is a
measurement only: the same draw calls with far fewer changes of kind. It
measures what the alternation of kinds costs, not what merging draws would
save: each batch remains a draw call with its own state calls, and text
batches keep their order, so their mask bindings still change. Two further
runs the same day:

| View scale | Batches | Changes of kind | Whole pass, ms | Grouped, ms | Grouped / whole |
|---|---|---|---|---|---|
| 1 | 132 | 119 | 0.509, 0.505 | 0.503, 0.500 | 0.99 |
| 2 | 36 | 31 | 0.369, 0.370 | 0.377, 0.378 | 1.02 |
| 0.5 | 476 | 433 | 0.760, 0.362 | 0.682, 0.321 | 0.90, 0.89 |
| 0.25 | 640 | 575 | 0.229, 0.234 | 0.238, 0.238 | 1.04, 1.02 |

(The GPU ran some series at about twice the speed of others, the empty pass
at 0.009 instead of 0.019 ms, so absolute times compare within a row's run
only; the ratios hold in both.)

The alternation of kinds is not the lever. With every change of kind but
the last few removed, the pass is 1 % faster at scale 1, where the regression was
measured, slower at scales 2 and 0.25, and 10 % faster only at scale 0.5.
The changes of pipeline are therefore not what the `without` figures showed
at scale 0.5; leaving a kind out there also removes the pixels it covers
from what is drawn over them.

Where this leaves RENDER-05: the 0.08 ms is the shape pipeline's own
fragment work, as the first section found (0.16 ms for 81 records at scale
1), five variants of that shader moved it by no more than 1 %, and neither
the read-back nor the order of batches hides a further share. Not measured:
merging the draws of one kind into fewer draw calls, which needs the
vertices and records encoded in another order. No change to the renderer
is indicated by these measurements; the remaining choice is to
accept the cost of phase 1's analytic shapes in this workload or to draw
small shapes some other way, which is a design decision and not a repair.

**Closed 2026-12-08.** The maintainer accepted the cost of analytic shapes
in this workload; the `TODO.md` entry is removed. This file is the record.
