# Matched line recording probe

Run from the repository root. This is a separate, unpublished study like the
rendering probes. Its optional thread-local allocation counter stays out of
the library, application examples and timing binary.

```sh
export CARGO_TARGET_DIR="$PWD/target/plot-probe"
mkdir -p "$CARGO_TARGET_DIR"
cd plans/plot-probe
cargo run --locked --release > "$CARGO_TARGET_DIR/time.csv"
cargo run --locked --release --features allocation-counter > "$CARGO_TARGET_DIR/memory.csv"
```

For CPU affinity, build
with the same flags and run the executable under the desired affinity mask.
Use the timing columns only from the first binary and allocation columns only
from the second. Unmeasured columns are zero.

The reference uses the dense example's vertex projection, with the same
6.8 logical pixel clipping margin as the default two-pixel Plot stroke at
1.25 scale. Both draw a grid without tick text, no title or legend, identical
round isolated points and the same exact-sample cursor readout. Both use a
PlotLink and the same immutable series. A separate pass asserts equality of
the complete display lists at each tested window, cursor and size. This
measures the headless runtime through recording, excluding rasterization,
presentation and input dispatch.

- Samples use x = 10^(1 + 3u²) and y = 0.44 sin(90u) + 0.12 cos(3000u)
  for u = i/n starting at zero. Sparse and dense contain one continuous run
  of 128 and 100000 samples respectively. Broken contains 4096 singleton runs.
- Reduce times the common public reduction and disposal at full width.
  Cold measures construction, mount, flush and recording into a fresh runtime
  with viewport, link and series already created. Each timed display list is
  dropped inside the measurement. Cold means a new mount in a warm process.
- Pan alternates log windows 20–4000 and 30–6000 from limits 10–10000.
  Cursor alternates original samples at n/2 and 3n/4 in the latter window.
  Resize clears the cursor before alternating widths 760 and 920. The default
  viewport is 920 × 460 logical pixels. Idle only flushes, asserting no updates
  or deadlines. Active frames include the change, flush and recording.
- Each row uses 60 observations with six extra warmups for the ongoing phases.
  Times are nearest-rank p50 and p95 in nanoseconds. Allocation count is p50.
  Net bytes are the integer mean of signed UI-thread heap changes, including
  runtime caches. Cold measures retained growth after first paint. Later rows
  measure changes from the preceding frame, not total resident memory.
  Peak bytes give the largest increase above frame entry during any sample.
  Command, vector path and path element counts describe the final view.
  Isolated dots use shape commands. Reduce and idle record no scene.

## Recording decision, 2026-12-20

Keep the shared widget and its geometry cache in extras. Keep the public
owned reduction adapter for custom components. The measurements support
neither a universal sample limit nor moving plot-specific code to the base
widgets. Revisit the dot cache if a workload needs many disconnected runs.
A separate rendering or interaction investigation should include the actual
backend, typography, hit testing and application event delivery.

[Recorded results](recording.csv) use the implementation at 45ee9c6a on
Fedora 45 x86_64, Intel Core i9-12900, Rust 1.100.0, release profile, pinned
to logical CPU 2 with `taskset -c 2`. Each timing column is the median of
the corresponding percentile from three process runs. Memory columns come
from one separate instrumented process. The host was shared and clock
frequency was uncontrolled. Treat small differences as observations.

| Input and phase | Hand p50 / p95 (µs) | Plot p50 / p95 (µs) |
|---|---:|---:|
| Sparse cold | 9.4 / 10.4 | 12.5 / 14.5 |
| Sparse cursor | 7.6 / 7.7 | 3.5 / 3.6 |
| Dense cold | 915.8 / 932.2 | 931.6 / 962.8 |
| Dense pan | 569.8 / 607.0 | 610.4 / 646.5 |
| Dense cursor | 554.9 / 563.8 | 21.4 / 22.1 |
| Dense resize | 550.2 / 564.0 | 566.3 / 588.0 |
| Broken cold | 597.2 / 623.0 | 537.6 / 558.8 |
| Broken pan | 346.0 / 361.6 | 323.8 / 337.9 |
| Broken cursor | 330.4 / 341.7 | 251.2 / 255.2 |

The full dense path contained 2852 elements. Full-width reduction alone
took 798.2 µs at p50. Cursor changes reuse the path. On pan the widget
projects each retained endpoint once and clips segments against both axes.
The hand version only adjusts the crossing neighbors along x because y
stays within bounds. A temporary diagnostic replaced its vertex loop with
the widget's two-axis segment clipper and continuity check. In a separate
[paired check](clipping.csv), the two binaries ran back to back four
times, reversing order on even pairs. Median dense pan p50 changed from
580.6 to 597.9 µs in Hand and from 608.1 to 615.5 µs in Plot. The gap
between medians decreased from 27.5 to 17.6 µs. The ranges overlap and
even the unchanged Plot moved. Clipping is a plausible contributor.
The remaining difference is unresolved.
Keep clipping for arbitrary y windows. Sparse cold also includes widget
validation and state setup, with 106 allocations versus 60 for the reference.

On the broken input, borrowing isolated runs internally cut cold Plot
allocations from [4220 at 1594f02c](before.csv) to 124. Pan fell from 2421 to 66. The
public adapter still returns owned runs. The 4096 dots still require distinct
commands and retained marks. Even a cursor-only update records 2344
commands in the narrower window, compared with 16 in the dense case. Net cold growth was 1291027 bytes for Plot
versus 1123045 for Hand, a 167982-byte premium. Dense cold growth differed
by 4302 bytes. All idle samples had zero updates and no deadline. The
instrumented idle rows recorded zero peak growth and zero median allocations.
