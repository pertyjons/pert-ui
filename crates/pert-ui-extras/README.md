# pert-ui-extras

Optional, domain-independent controls built on the public `pert-ui` facade.
Add this package alongside `pert-ui` at the same workspace version and import
`pert_ui_extras::{Knob, KnobVariant, ArcOrigin}`. Your application chooses the
facade's desktop or headless features. The examples on `Knob` run headlessly.

The dial accepts continuous and stepped parameters. Its `diameter`, `stroke`
and `travel` builders override density defaults in logical pixels.
