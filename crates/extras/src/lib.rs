//! Optional controls built on the public [`pert_ui`] facade.
//!
//! Add this package directly alongside the facade. The application chooses
//! desktop features. See [`Knob`] and [`Fader`] for continuous and stepped examples.

#![cfg_attr(
    not(feature = "document"),
    doc = r#"
Enable the optional `document` feature to import document controls.
With this feature disabled the module is absent.

```compile_fail,E0432
use pert_ui_extras::document::TextDocument;
```
"#
)]
#![cfg_attr(
    not(feature = "plot"),
    doc = r#"
Enable the optional `plot` feature to project typed records into series.

```compile_fail,E0432
use pert_ui_extras::plot::PlotSeries;
```
"#
)]

#[cfg(feature = "plot")]
pub mod plot;

fn reference_marks(
    positions: impl IntoIterator<Item = pert_ui::parameter::NormalizedValue>,
) -> Vec<pert_ui::parameter::NormalizedValue> {
    let mut marks: Vec<_> = positions.into_iter().collect();
    marks.sort_unstable();
    marks.dedup();
    marks
}

/// Where a face marks the effective value, and how: quiet when the control does
/// not take edits.
fn effective_mark(
    show: bool,
    state: &pert_ui::DragFaceState,
) -> Option<(pert_ui::parameter::NormalizedValue, pert_ui::ColorRole)> {
    let place = state.effective_position.filter(|_| show)?;
    Some((place, mark_role(state, pert_ui::ColorRole::Secondary)))
}

/// The role of a mark on a face, which is muted while its value cannot be
/// edited.
fn mark_role(state: &pert_ui::DragFaceState, role: pert_ui::ColorRole) -> pert_ui::ColorRole {
    if state.editable {
        role
    } else {
        pert_ui::ColorRole::Muted
    }
}

// Keep parameter builders and lifecycle forwarding identical for both faces.
macro_rules! drag_widget {
    ($name:ident, $readout:literal) => {
        impl<T: DragValue> $name<T> {
            /// Shows a separate read-only indicator for a distinct, representable
            /// [`DragFaceState::effective_position`]. Hidden by default.
            /// Changing visibility repaints without changing gesture ownership.
            pub fn show_effective(self, visible: bool) -> Self {
                Self(self.0.map_face(|f| f.show_effective = visible))
            }
            /// Appends a literal unit to the visible readout. Empty by default.
            pub fn unit(self, unit: impl Into<String>) -> Self {
                Self(self.0.unit(unit))
            }
            /// Denies edits from this view while retaining focus and full text
            /// contrast when available. Equivalent to `editable(false)`.
            pub fn read_only(self) -> Self {
                Self(self.0.read_only())
            }
            /// Restricts local editing as in [`DragControl::editable`]. Allowed
            /// by default. Calls combine with AND and cannot grant authority.
            /// Redescription replaces the permission. Revocation cancels this
            /// view's gesture without committing. A foreign binding fails update
            /// with [`RuntimeError::ForeignRuntime`].
            pub fn editable(self, permission: impl Into<Permission>) -> Self {
                Self(self.0.editable(permission))
            }
            /// Denies user interaction and focus, cancelling any current gesture.
            pub fn disabled(self) -> Self {
                Self(self.0.disabled())
            }
            /// Restricts interaction and focus, allowed by default. Permissions
            /// compose with AND. Revocation cancels the gesture without committing.
            /// Same-key redescription replaces the permission. A foreign binding
            /// fails update with [`RuntimeError::ForeignRuntime`].
            pub fn enabled(self, permission: impl Into<Permission>) -> Self {
                Self(self.0.enabled(permission))
            }
            /// Sets readout typography, [`TextStyle::MonospaceMicro`] by default.
            pub fn style(self, style: TextStyle) -> Self {
                Self(self.0.style(style))
            }
            #[doc = $readout]
            pub fn show_value(self, visible: bool) -> Self {
                Self(self.0.show_value(visible))
            }
            /// Sets the display format and width hint as in [`DragControl::format`].
            /// Overrides decimal places without enabling the readout.
            pub fn format(self, format: NumberFormat<T>) -> Self {
                Self(self.0.format(format))
            }
        }
        impl $name<f32> {
            /// Sets the decimals of the default readout. The parameter's own
            /// ([`ParameterSpec::with_decimals`](pert_ui::ParameterSpec::with_decimals))
            /// are the default, and two if it has none. What is saved does not
            /// change.
            ///
            /// # Errors
            /// Returns [`NumberInputError::InvalidPrecision`] above [`NumberInputError::MAX_PRECISION`].
            pub fn decimals(self, places: u8) -> Result<Self, NumberInputError> {
                self.0.decimals(places).map(Self)
            }
        }
        impl<T: DragValue> Component for $name<T> {
            fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
                self.0.reconcile(next.0)
            }
            fn cursor(&self, point: Point) -> Option<CursorIcon> {
                self.0.cursor(point)
            }
            fn set_number(
                &mut self,
                cx: &mut EventContext,
                number: f64,
            ) -> Result<SetNumberOutcome, RuntimeError> {
                self.0.set_number(cx, number)
            }
            fn focusable(&self) -> bool {
                self.0.focusable()
            }
            fn focus_lost(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
                self.0.focus_lost(cx)
            }
            fn input_reset(&mut self) {
                self.0.input_reset()
            }
            fn hover_changed(&mut self, cx: &mut EventContext, hovered: bool) {
                self.0.hover_changed(cx, hovered)
            }
            fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
                self.0.paint(p)
            }
            fn inspect(&self) -> ComponentDetails {
                self.0.inspect()
            }
            fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
                self.0.update(cx)
            }
            fn measure(
                &self,
                cx: &MeasureContext<'_>,
                a: Constraints,
            ) -> Result<Size, RuntimeError> {
                self.0.measure(cx, a)
            }
            fn arrange(&self, cx: &mut ArrangeContext<'_>, s: Size) -> Result<(), RuntimeError> {
                self.0.arrange(cx, s)
            }
            fn pointer_input(
                &mut self,
                cx: &mut EventContext,
                e: PointerEvent,
            ) -> Result<InputOutcome, RuntimeError> {
                self.0.pointer_input(cx, e)
            }
            fn keyboard_event(
                &mut self,
                cx: &mut EventContext,
                e: KeyEvent,
                k: &KeyboardState,
            ) -> Result<InputOutcome, RuntimeError> {
                self.0.keyboard_event(cx, e, k)
            }
        }
    };
}

mod fader;
mod gauge;
pub use gauge::{Gauge, GaugeStyle};
mod knob;
mod range_slider;
pub use fader::{Fader, FaderOrigin};
pub use knob::{ArcOrigin, Knob, KnobVariant};
pub use range_slider::{RangeSlider, SliderRange};

#[cfg(feature = "document")]
pub mod document;

/// Unpainted clearance for control artwork, including at rest.
fn focus_clearance(p: &pert_ui::Painter) -> f32 {
    let focus = p.metric(pert_ui::MetricRole::FocusWidth);
    if focus > 0.0 {
        focus + pert_ui::Painter::FOCUS_CONTRAST_WIDTH
    } else {
        0.0
    }
}
