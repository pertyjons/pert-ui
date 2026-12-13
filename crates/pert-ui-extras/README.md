# pert-ui-extras

Optional, domain-independent controls built on the public `pert-ui` facade.
Add this package alongside `pert-ui` at the same workspace version and import
`pert_ui_extras::{Knob, Fader}`. Your application chooses the facade's desktop
or headless features. The examples on both controls run headlessly.

Both controls edit continuous or stepped parameters by relative vertical
dragging. Use `travel` to set the distance for a full drag in logical pixels.
Enable the numeric readout with `show_value(true)`.

- `Knob` draws a dial above the readout. Choose a `KnobVariant` and an
  `ArcOrigin`. Override the preferred diameter or stroke with `diameter`
  and `stroke`.
- `Fader` draws a vertical track below the readout. Choose a `FaderOrigin`,
  add normalized reference positions with `markers` and override the preferred
  `width` and `height`. Compose a bank with a row of keyed faders and labels.
