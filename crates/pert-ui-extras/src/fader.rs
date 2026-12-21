use pert_ui::parameter::NormalizedValue;
use pert_ui::*;

const HANDLE_HEIGHT: f32 = 8.0;

/// The start of a fader's colored extent. This affects drawing only.
/// Double-click and Backspace always restore the parameter default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum FaderOrigin {
    /// Fill from the bottom of the track (the default).
    #[default]
    Minimum,
    /// Follow the current parameter specification's normalized default.
    Default,
    /// Fill from a fixed normalized position, independent of mapping changes.
    Position(NormalizedValue),
}

#[derive(Default, PartialEq)]
struct TrackFace {
    width: Option<Length>,
    height: Option<Length>,
    travel: Option<Length>,
    origin: FaderOrigin,
    markers: Vec<NormalizedValue>,
    show_effective: bool,
}

impl TrackFace {
    fn height(&self, density: Density) -> Length {
        self.height.unwrap_or_else(|| {
            Length::from(match density {
                Density::Compact => 104,
                Density::Standard => 128,
                Density::Comfortable => 152,
            })
        })
    }
}

impl DragFace for TrackFace {
    fn side(&self, density: Density) -> Length {
        self.width.unwrap_or_else(|| {
            Length::from(match density {
                Density::Compact => 30,
                Density::Standard => 36,
                Density::Comfortable => 44,
            })
        })
    }

    fn rectangular_height(&self, density: Density) -> Option<Length> {
        Some(self.height(density))
    }

    fn readout_above(&self) -> bool {
        true
    }

    fn travel(&self, density: Density) -> Length {
        self.travel.unwrap_or_else(|| {
            let height = self.height(density);
            // Subtracting from a finite length and flooring at one stays
            // finite and positive. Retain the full height as a fallback.
            Length::new((height.get() - HANDLE_HEIGHT).max(1.0)).unwrap_or(height)
        })
    }

    fn reset_on_double_click(&self) -> bool {
        true
    }

    fn paint(&self, p: &mut Painter, state: DragFaceState) -> Result<(), DrawError> {
        let [x, y, w, h] = state.bounds.values();
        let focus = p.metric(MetricRole::FocusWidth);
        let inset = if focus > 0.0 {
            focus + Painter::FOCUS_CONTRAST_WIDTH
        } else {
            0.0
        };
        let width = w - 2.0 * inset;
        let height = h - 2.0 * inset;
        if width <= 0.0 || height <= 0.0 {
            return Ok(());
        }
        let center = x + w * 0.5;
        let handle_h = HANDLE_HEIGHT.min(height);
        let span = height - handle_h;
        let top = y + inset + handle_h * 0.5;
        let at = |position: f32| top + (1.0 - position) * span;
        let current = at(state.position);
        if span > 0.0 {
            let track = width.min(3.0);
            let left = center - track * 0.5;
            p.fill_rect(
                Rect::new(left, top, track, span)?,
                p.color(ColorRole::Outline),
            );
            let origin = match self.origin {
                FaderOrigin::Minimum => 0.0,
                FaderOrigin::Default => state.default_position,
                FaderOrigin::Position(position) => position.get(),
            };
            let start = at(origin);
            if start != current {
                let role = if state.editable && state.position < origin {
                    ColorRole::Secondary
                } else {
                    state.accent
                };
                p.fill_rect(
                    Rect::new(left, start.min(current), track, (start - current).abs())?,
                    p.color(role),
                );
            }
            let mark = width.min(14.0);
            for position in &self.markers {
                p.fill_rect(
                    Rect::new(center - mark * 0.5, at(position.get()) - 0.5, mark, 1.0)?,
                    p.color(ColorRole::Muted),
                );
            }
        }
        // Reserve a visible side mark even on compact tracks, without
        // changing handle width when a reading appears or disappears.
        let handle_w = if self.show_effective {
            (width * 0.75).min(22.)
        } else {
            width.min(22.)
        };
        if self.show_effective
            && let Some(n) = state.effective_position
            && width > handle_w
            && span > 0.0
        {
            let mark = (width - handle_w) * 0.5;
            let h = handle_h.min(3.);
            p.fill_rect(
                Rect::new(center + handle_w * 0.5, at(n.get()) - h * 0.5, mark, h)?,
                p.color(if state.editable {
                    ColorRole::Secondary
                } else {
                    ColorRole::Muted
                }),
            );
        }
        let handle = if state.editable && !state.hovered && !state.dragging {
            ColorRole::OnSurface
        } else {
            state.accent
        };
        p.fill_shape(
            Rect::new(
                center - handle_w * 0.5,
                current - handle_h * 0.5,
                handle_w,
                handle_h,
            )?,
            Shape::rounded(Length::new(2.0_f32.min(handle_w.min(handle_h) * 0.5))?),
            p.color(handle),
        )
    }
}

/// A vertical parameter control with relative dragging and an optional readout above.
///
/// Press anywhere on the face without jumping, then drag up to increase.
/// A click cancels the edit. Double-click or press Backspace to reset.
/// Shift divides continuous drag sensitivity by ten. On stepped integers,
/// movement accumulates until the next step and Shift has no effect.
/// Releasing commits a moved continuous drag or a stepped drag that changed
/// value. Escape or loss of focus cancels. Keyboard, focused wheel, read-only
/// access, submission and inspection follow [`DragControl`], as on [`crate::Knob`].
/// The full allocated rectangle below the readout is interactive. A visible
/// readout and its gap do not start drags.
///
/// Keep the parameter host alive. Compose labels and rows outside the control.
/// Here zero is a visual reference distinct from the default.
///
/// ```
/// use pert_ui::{Element, ParameterId, ParameterSpec, Runtime, Viewport};
/// use pert_ui_extras::{Fader, FaderOrigin};
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
/// ui.set_viewport(Viewport::new(60.0, 160.0, 1.0)?)?;
/// let (amount, _host) = ui.parameter(ParameterId::new(1, 1, "amount")?,
///     ParameterSpec::new("Amount", -1.0, 2.0, 1.0)?)?;
/// let spec = amount.spec()?;
/// let zero = spec.normalize(&0.0)?;
/// let fader = Fader::new(amount)
///     .fill_origin(FaderOrigin::Position(zero))
///     .markers([zero, spec.normalize(&1.0)?])
///     .show_value(true).decimal_places(1)?;
/// ui.mount_tree(Element::new("amount", fader))?;
/// ui.flush(std::time::Duration::ZERO)?;
/// ui.paint()?;
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// Integer faders display whole steps and have no decimal precision setting.
///
/// ```compile_fail
/// use pert_ui::Parameter;
/// use pert_ui_extras::Fader;
/// fn fractional(count: Parameter<i64>) {
///     let _ = Fader::new(count).decimal_places(1);
/// }
/// ```
#[derive(Debug)]
#[must_use]
pub struct Fader<T: DragValue = f32>(DragControl<T, TrackFace>);

impl<T: DragValue> Fader<T> {
    /// Binds an enabled fader to a continuous or stepped parameter on the UI thread.
    pub fn new(parameter: Parameter<T>) -> Self {
        Self(DragControl::new(parameter, TrackFace::default()))
    }

    /// Preferred face width in logical pixels, excluding readout requirements.
    /// Compact, Standard and Comfortable use 30, 36 and 44. Zero requests no width.
    pub fn width(self, width: Length) -> Self {
        Self(self.0.map_face(|f| f.width = Some(width)))
    }

    /// Preferred face height in logical pixels, excluding readout and gap.
    /// Compact, Standard and Comfortable use 104, 128 and 152. Zero requests no height.
    pub fn height(self, height: Length) -> Self {
        Self(self.0.map_face(|f| f.height = Some(height)))
    }

    /// Overrides full-range drag distance in logical pixels. Defaults to preferred
    /// height less eight, independent of allocation. Values below one use one.
    pub fn travel(self, distance: Length) -> Self {
        Self(self.0.map_face(|f| f.travel = Some(distance)))
    }

    /// Fills from this origin to the value. Defaults to [`FaderOrigin::Minimum`].
    /// Editable values below the origin use the secondary accent. Changing the
    /// origin repaints without changing layout or interrupting an edit.
    pub fn fill_origin(self, origin: FaderOrigin) -> Self {
        Self(self.0.map_face(|f| f.origin = origin))
    }

    /// Replaces all reference marks (initially empty). Collects, sorts and
    /// deduplicates now. Paint cost is linear in distinct marks. Positions
    /// are visual only and stay fixed when the parameter mapping changes.
    /// Normalize domain values again when redescribing with a new mapping.
    pub fn markers(self, positions: impl IntoIterator<Item = NormalizedValue>) -> Self {
        Self(
            self.0
                .map_face(|f| f.markers = crate::reference_marks(positions)),
        )
    }
}

drag_widget!(
    Fader,
    "Shows a centered readout above the face. Hidden by default."
);
