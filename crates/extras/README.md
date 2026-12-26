# pert-ui-extras

Optional, domain-independent controls built on the public `pert-ui` facade.
Add this package alongside `pert-ui` at the same version and import
`pert_ui_extras::{Knob, Fader}`. Your application chooses the facade's desktop
or headless features. The examples on both controls run headlessly.

Both controls edit continuous or stepped parameters by relative vertical
dragging. Use `travel` to set the distance for a full drag in logical pixels.
Enable the numeric readout with `show_value(true)`.

- `Knob` draws a dial above the readout. Choose a `KnobVariant` and an
  `ArcOrigin`. Add normalized reference ticks with `markers`. Override the preferred diameter or stroke with `diameter`
  and `stroke`. Use `working_range` for a preferred interval on the full dial.
- `Fader` draws a vertical track below the readout. Choose a `FaderOrigin`,
  add normalized reference positions with `markers` and override the preferred
  `width` and `height`. Compose a bank with a row of keyed faders and labels.

Use `show_effective(true)` to add a secondary dot on a dial or a side
mark beside a fader when there is room beyond its handle. Only distinct
readings on the editable scale appear. The readout keeps the edited value.

## Latest readings

`Gauge` shows the latest delivered sample above a scale and can show a
second series below. Add normalized threshold bands and reference ticks
with `bands` and `markers`. `GaugeStyle::Dial` shows the same scale as a half
circle with needles, `gradient` blends its colors, `glide` moves the pointer
smoothly and `readout` writes the value. Use the facade's `LevelMeter` to hold peaks.

## Interval selection

`RangeSlider` edits a single `Signal<SliderRange>` with a continuous or
integer scale. Drag the selection to translate it. Press Space to switch
handles. Hold Shift to move both. The local signal changes on release or
a keyboard step. Share a formatter between `RangeSlider::format` and
`Signal::map` for consistent preview and saved text. Use
`SliderRange::with_endpoints` to validate an external edit on the existing
scale before writing the pair. Both methods have runnable examples.

## Line data

The optional `plot` feature exposes `pert_ui_extras::plot` for interactive plots.
Project records from the same `DataSource` as a table or list with
`PlotSeries::line_from`. Use `PlotSeries::line` for numeric iterators or
`PlotSeries::line_runs` for explicit gaps. X must strictly increase even
across gaps. Keep each `PlotSeriesId` for the lifetime of that series.
Publish the validated `PlotData` together with the corresponding row keys.
Use `Plot::new` for fixed layers or `Plot::bound` for updates. Share a
`PlotLink` across panels. Add permanent captions with `Plot::annotation`
or attach a caption to an exact sample with `PlotSeries::annotate`.

## Large documents

Enable `document` on this package. The application owns the text and file
I/O. Use a fixed snapshot or a read signal for `Document::view` and a writable
signal for `Document::edit`. Bind both to the same signal for a live preview.

```rust
use pert_ui::{Element, Row, Runtime};
use pert_ui_extras::document::{Document, TextDocument};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    let text = ui.signal(TextDocument::new("Draft\nSecond paragraph")?);
    ui.mount_tree(Element::new("documents", Row::new([
        Element::new("edit", Document::edit(text.clone())),
        Element::new("preview", Document::view(text.read_only())),
    ])))?;
    Ok(())
}
```

Add `.line_numbers(true)` and `.highlight_caret_line(true)` for orientation.
To highlight specific lines independently of the caret, pass
`DocumentDecoration::LineBackground(index, role)` in a `DocumentDecorations`
batch for the current snapshot. The zero-based paragraph index covers all
wrapped rows and remains independent of line numbering.
A `DocumentController` selects and reveals a range from application code, for
example the next match of a search.

Input uses LF line endings. Validation rejects oversized documents and
paragraphs before adoption. Enable `document-serde` to include `document`
and serialize `TextDocument` as a string. Loading validates the text and
creates a fresh revision without undo history.

Requires Rust 1.101.0 or later, edition 2024. Licensed under either MIT or
Apache-2.0, at your option; both license texts are included in this package.
