use pert_ui::parameter::NormalizedValue;
use pert_ui::*;
/// Angle of a knob's minimum, in degrees clockwise from the rightward radius:
/// the lower left, so the arc opens at the bottom.
const KNOB_START_DEGREES: f32 = 135.0;
/// Angular travel of a knob from minimum to maximum. An angle rather than a
/// length, so it is not a theme metric, which zoom and DPI would scale.
const KNOB_SWEEP_DEGREES: f32 = 270.0;
/// Dial appearance, independent of the parameter's mapping and edit gestures.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub enum KnobVariant {
    /// A rimmed face with major and minor scale marks and a radial pointer.
    #[default]
    Bakelite,
    /// A continuous value arc with a moving endpoint.
    Orbit,
    /// A dotted scale with a short pointer between the discrete marks.
    Diode,
}

/// Where a knob's value arc starts filling.
///
/// The arc always runs between this origin and the current value, so a
/// parameter whose rest position is inside its range, such as a balance or an
/// offset, can show its deviation in either direction. The knob attaches no
/// meaning to the origin: it is presentation only and never changes the value
/// or the edit protocol.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub enum ArcOrigin {
    /// The parameter's minimum; the default. The arc grows clockwise with the value.
    #[default]
    Minimum,
    /// The normalized position of the parameter's
    /// [`ParameterSpec::default_value`]. The arc is empty at the default and
    /// grows toward either end.
    Default,
}

#[derive(Debug, Default, PartialEq)]
struct Dial {
    markers: Vec<NormalizedValue>,
    working_range: Option<(NormalizedValue, NormalizedValue)>,
    show_effective: bool,
    variant: KnobVariant,
    arc_origin: ArcOrigin,
    diameter: Option<Length>,
    travel: Option<Length>,
    stroke: Option<Length>,
}

impl DragFace for Dial {
    fn side(&self, density: Density) -> Length {
        self.diameter.unwrap_or_else(|| {
            Length::from(match density {
                Density::Compact => 32,
                Density::Standard => 40,
                Density::Comfortable => 48,
            })
        })
    }
    fn travel(&self, _: Density) -> Length {
        self.travel.unwrap_or_else(|| Length::from(200))
    }
    fn reset_on_double_click(&self) -> bool {
        true
    }
    fn paint(&self, p: &mut Painter, state: DragFaceState) -> Result<(), DrawError> {
        let active = p.color(state.accent);
        let weight = self.stroke.map_or(
            match state.density {
                Density::Compact | Density::Standard => 3.0,
                Density::Comfortable => 4.0,
            },
            Length::get,
        );
        let [x, y, side, _] = state.bounds.values();
        let clearance = crate::focus_clearance(p);
        let radius = side * 0.5 - clearance;
        let stroke = weight.min(radius * 0.22);
        if stroke <= 0.0 {
            return Ok(());
        }
        let center = Point::new(x + side * 0.5, y + side * 0.5)?;
        let origin = match self.arc_origin {
            ArcOrigin::Minimum => 0.0,
            ArcOrigin::Default => state.default_position,
        };
        let n = state.position;
        let at = |position: f32, fraction: f32| {
            let angle = (KNOB_START_DEGREES + KNOB_SWEEP_DEGREES * position).to_radians();
            center.offset(
                radius * fraction * angle.cos(),
                radius * fraction * angle.sin(),
            )
        };
        // An arc of the scale between two positions.
        let arc = |p: &mut Painter, fraction: f32, ends: (f32, f32), width: f32, color| {
            p.stroke_arc(
                center,
                Length::new(radius * fraction)?,
                KNOB_START_DEGREES + KNOB_SWEEP_DEGREES * ends.0,
                KNOB_SWEEP_DEGREES * (ends.1 - ends.0),
                Length::new(width)?,
                color,
            )
        };
        let disc = |p: &mut Painter, point: Point, r: f32, color| {
            p.fill_ellipse(
                Rect::new(point.x() - r, point.y() - r, 2.0 * r, 2.0 * r)?,
                color,
            )
        };
        let outline = p.color(ColorRole::Outline);
        let rim = p.color(ColorRole::Muted);
        let face = p.color(if state.hovered {
            ColorRole::SurfaceHover
        } else {
            ColorRole::SurfaceContainer
        });
        let face_radius = radius
            * if self.variant == KnobVariant::Bakelite {
                0.74
            } else {
                0.67
            };
        p.with_part(PaintPart::Handle, |p| -> Result<(), DrawError> {
            disc(p, center, face_radius, rim)?;
            disc(p, center, face_radius - stroke * 0.55, face)
        })?;
        // The marks around the scale, those the value has passed lit.
        let steps = |count: u8| (0..=count).map(move |i| (i, f32::from(i) / f32::from(count)));
        let lit = |t: f32| n != origin && (origin.min(n)..=origin.max(n)).contains(&t);
        let color = |t: f32| if lit(t) { active } else { outline };
        let pointer = |p: &mut Painter, inner: f32| {
            p.stroke_polyline(
                &[at(n, inner)?, at(n, 0.57)?],
                StrokeStyle::new(Length::new(stroke)?).with_cap(LineCap::Round),
                active,
            )
        };
        match self.variant {
            KnobVariant::Orbit => {
                p.with_part(PaintPart::Track, |p| {
                    arc(p, 0.82, (0.0, 1.0), stroke * 0.45, outline)
                })?;
                p.with_part(PaintPart::Fill, |p| {
                    arc(p, 0.82, (n.min(origin), n.max(origin)), stroke, active)
                })?;
                p.with_part(PaintPart::Handle, |p| {
                    disc(p, at(n, 0.82)?, stroke.min(radius * 0.17), active)
                })?;
            }
            KnobVariant::Diode => {
                for (_, t) in steps(18) {
                    let is_lit = lit(t);
                    let r = stroke * if is_lit { 0.52 } else { 0.35 };
                    let part = if is_lit {
                        PaintPart::Fill
                    } else {
                        PaintPart::Track
                    };
                    p.with_part(part, |p| {
                        disc(p, at(t, 0.86)?, r.min(radius * 0.082), color(t))
                    })?;
                }
                pointer(p, 0.20)?;
            }
            KnobVariant::Bakelite => {
                for (i, t) in steps(20) {
                    let is_lit = lit(t);
                    let outer = if i % 5 == 0 { 0.98 } else { 0.92 };
                    let width = stroke * if is_lit { 0.66 } else { 0.40 };
                    let part = if is_lit {
                        PaintPart::Fill
                    } else {
                        PaintPart::Track
                    };
                    p.with_part(part, |p| {
                        p.stroke_polyline(
                            &[at(t, 0.81)?, at(t, outer)?],
                            StrokeStyle::new(Length::new(width)?),
                            color(t),
                        )
                    })?;
                }
                pointer(p, 0.08)?;
            }
        }
        if let Some((lo, hi)) = self.working_range {
            let info = p.color(crate::mark_role(&state, ColorRole::Info));
            arc(p, 0.62, (lo.get(), hi.get()), stroke * 0.55, info)?;
        }
        if let Some((n, role)) = crate::effective_mark(self.show_effective, &state) {
            let effective = p.color(role);
            disc(p, at(n.get(), 0.39)?, stroke.min(radius * 0.12), effective)?;
        }
        for mark in &self.markers {
            p.stroke_polyline(
                &[at(mark.get(), 0.62)?, at(mark.get(), 0.98)?],
                StrokeStyle::new(Length::new(stroke.min(2.0))?),
                p.color(crate::mark_role(&state, ColorRole::OnSurface)),
            )?;
        }
        Ok(())
    }
}
/// A rotary parameter control: the slider's edit protocol, keyboard and wheel behavior in a round dial.
///
/// The knob edits a continuous `Parameter<f32>` or a stepped `Parameter<i64>`; the parameter [`Knob::new`] receives selects the family ([`DragValue`]), so a stepped value such as a voice count sits in a row of dials beside its continuous neighbours. Over a stepped parameter, dragging moves through whole steps: the pointer's travel accumulates across events, so slow movement still reaches the next step, and the dial shows the value's own position. Arrows and the wheel move one step, Page keys a tenth of the steps (at least one), and Shift has no effect, since nothing is finer than a step. The readout shows the integer exactly and has no decimal places. Inspection reports the `value` property as exact text; the semantic value is an `f64`, exact up to 2^53. The pointer resolves about one part in 2^24 of the travel, so dragging across a very large domain cannot reach every value: type exact values into an [`InlineInteger`](pert_ui::InlineInteger) bound to the same parameter.
///
/// The dial uses the density defaults in [`Knob::diameter`], with a 270-degree scale open at the bottom. [`KnobVariant`] selects the face, Bakelite by default. Primary marks show the extent from [`ArcOrigin`] to the current value. [`Knob::stroke`] controls stroke weight. A larger allocation centers the largest square that fits; the optional readout (`show_value`) sits centered below. A primary press on the dial begins one edit without changing the value; vertical dragging moves it, upward increasing, by the full range over the distance set by [`Knob::travel`], and Shift divides the sensitivity by ten at any point in the drag. The matched release commits a drag that changed the value and cancels any other, so a click, or a drag too short to reach another value, records no edit for the host. A second primary press within 500 ms and four logical pixels of a press that began an edit and did not move the value is a double-click (counted by [`ClickCounter`]): it begins, previews and commits one edit to the parameter's default, as Backspace does. Hover shows `SurfaceHover` inside the face, and the focus ring surrounds the dial.
///
/// ```
/// use pert_ui_extras::{ArcOrigin, Knob};
/// use pert_ui::{Element, KeyAction, KeyCode, ParameterId, ParameterSpec, Runtime, Viewport};
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
/// ui.set_viewport(Viewport::new(120.0, 120.0, 1.0)?)?;
/// let (balance, _host) = ui.parameter(
///     ParameterId::new(1, 1, "balance")?,
///     ParameterSpec::new("Balance", -1.0, 1.0, 0.0)?,
/// )?;
/// let zero = balance.spec()?.normalize(&0.0)?;
/// let dial = Knob::new(balance.clone()).arc_origin(ArcOrigin::Default)
///     .markers([zero]).show_effective(true).show_value(true);
/// _host.set_effective(Some(0.5))?;
/// let knob = ui.mount_tree(Element::new("balance", dial))?;
/// ui.flush(std::time::Duration::ZERO)?;
/// assert!(ui.bounds(&knob)?.is_some_and(|dial| dial.width() > 0.0));
/// ui.focus(&knob)?;
/// ui.key_input(KeyCode::End, KeyAction::Press)?;
/// ui.key_input(KeyCode::End, KeyAction::Release)?;
/// assert_eq!(balance.snapshot().get()?.base, 1.0);
/// ui.key_input(KeyCode::Backspace, KeyAction::Press)?;
/// ui.key_input(KeyCode::Backspace, KeyAction::Release)?;
/// assert_eq!(balance.snapshot().get()?.base, 0.0);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// A stepped parameter moves in whole steps and keeps large integers exact:
///
/// ```
/// use pert_ui_extras::Knob;
/// use pert_ui::{Element, KeyAction, KeyCode, ParameterId, ParameterSpec, Runtime, Viewport};
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
/// ui.set_viewport(Viewport::new(120.0, 120.0, 1.0)?)?;
/// let (voices, _host) = ui.parameter(
///     ParameterId::new(1, 2, "voices")?,
///     ParameterSpec::stepped("Voices", 1, 7, 4)?,
/// )?;
/// let knob = ui.mount_tree(Element::new("voices", Knob::new(voices.clone()).show_value(true)))?;
/// ui.flush(std::time::Duration::ZERO)?;
/// ui.focus(&knob)?;
/// ui.key_input(KeyCode::ArrowUp, KeyAction::Press)?;
/// ui.key_input(KeyCode::ArrowUp, KeyAction::Release)?;
/// assert_eq!(voices.snapshot().get()?.base, 5);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// Keyboard, wheel, permission revocation, cancellation, inspection and
/// external authority follow [`DragControl`]. Same-key redescription preserves
/// focus and edits unless the parameter changes or editing is revoked.
#[derive(Debug)]
#[must_use]
pub struct Knob<T: DragValue = f32>(DragControl<T, Dial>);

impl<T: DragValue> Knob<T> {
    /// Binds an enabled dial to a parameter. Keep its host alive for editing.
    pub fn new(parameter: Parameter<T>) -> Self {
        Self(DragControl::new(parameter, Dial::default()))
    }
    /// Overrides the preferred diameter in logical pixels. The compact,
    /// standard and comfortable defaults are 32, 40 and 48 respectively.
    pub fn diameter(self, size: Length) -> Self {
        Self(self.0.map_face(|f| f.diameter = Some(size)))
    }
    /// Overrides the stroke weight in logical pixels, limited to fit the face.
    /// Defaults to 3, or 4 at comfortable density. Zero omits the entire dial, leaving the readout and focus ring.
    pub fn stroke(self, size: Length) -> Self {
        Self(self.0.map_face(|f| f.stroke = Some(size)))
    }
    /// Overrides the full-range drag distance in logical pixels. Defaults
    /// to 200. Values below one use one pixel.
    pub fn travel(self, distance: Length) -> Self {
        Self(self.0.map_face(|f| f.travel = Some(distance)))
    }
    /// Selects the dial face. Bakelite is the default. Changing the face
    /// preserves the dial geometry and any active parameter gesture.
    pub fn variant(self, variant: KnobVariant) -> Self {
        Self(self.0.map_face(|f| f.variant = variant))
    }

    /// Draws an inner arc for the preferred interval, absent by default.
    /// Replaces an earlier interval. Normalized positions stay fixed when the
    /// mapping changes. The full scale remains available to every input method.
    ///
    /// # Errors
    /// Returns [`ParameterError::InvalidRange`] unless `start < end`.
    ///
    /// ```
    /// use pert_ui::{ParameterId, ParameterSpec, Runtime};
    /// use pert_ui_extras::Knob;
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let spec = ParameterSpec::new("Speed", 0., 120., 60.)?;
    /// let (speed, host) = ui.parameter(ParameterId::new(1,1,"speed")?, spec.clone())?;
    /// let _knob = Knob::new(speed.clone())
    ///     .working_range(spec.normalize(&0.)?, spec.normalize(&100.)?)?;
    /// host.write_base(110.)?;
    /// assert_eq!(speed.snapshot().get()?.base, 110.);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn working_range(
        self,
        start: NormalizedValue,
        end: NormalizedValue,
    ) -> Result<Self, ParameterError> {
        if start >= end {
            return Err(ParameterError::InvalidRange);
        }
        Ok(Self(
            self.0.map_face(|f| f.working_range = Some((start, end))),
        ))
    }

    /// Replaces all reference ticks on the dial, initially empty. Like
    /// [`Fader::markers`](crate::Fader::markers), collects, sorts and
    /// deduplicates normalized positions now. Painting costs one stroke per
    /// distinct mark. Marks never snap the value or intercept input.
    /// Recompute positions for domain values if the mapping changes.
    pub fn markers(self, positions: impl IntoIterator<Item = NormalizedValue>) -> Self {
        Self(
            self.0
                .map_face(|f| f.markers = crate::reference_marks(positions)),
        )
    }

    /// Selects where the value arc starts, [`ArcOrigin::Minimum`] by default.
    /// Presentation only: the origin never changes the value, the mapping or
    /// the edit protocol, and changing it in place repaints without layout.
    pub fn arc_origin(self, origin: ArcOrigin) -> Self {
        Self(self.0.map_face(|f| f.arc_origin = origin))
    }
}

drag_widget!(
    Knob,
    "Shows a centered readout below the face. Hidden by default."
);
