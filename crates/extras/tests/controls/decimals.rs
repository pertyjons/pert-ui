//! Every control that edits a continuous parameter saves the same decimals for
//! the same gesture, whichever of them a person uses.

use pert_ui::testing::Driver;
use pert_ui::*;
use pert_ui_extras::*;

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// Controls that move along the parameter's travel.
const ALONG: [&str; 6] = [
    "slider",
    "vertical",
    "inline-slider",
    "drag",
    "knob",
    "fader",
];
/// Number fields, which step by a number of their own.
const FIELDS: [&str; 2] = ["number", "inline-number"];

#[derive(PartialEq)]
struct Plain;
impl DragFace for Plain {
    fn side(&self, _: Density) -> Length {
        Length::from(40)
    }
    fn travel(&self, _: Density) -> Length {
        Length::from(150)
    }
    fn paint(&self, _: &mut Painter, _: DragFaceState) -> Result<(), DrawError> {
        Ok(())
    }
}

struct Setup {
    ui: Runtime,
    parameter: Parameter<f32>,
    host: ParameterHost<f32>,
    kind: &'static str,
    id: WidgetId,
}

fn setup(
    kind: &'static str,
    spec: ParameterSpec<f32>,
) -> Result<Setup, Box<dyn std::error::Error>> {
    setup_shown(kind, spec, None)
}

/// Mounts one control, which shows `shown` decimals if any are given.
fn setup_shown(
    kind: &'static str,
    spec: ParameterSpec<f32>,
    shown: Option<u8>,
) -> Result<Setup, Box<dyn std::error::Error>> {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(500.0, 400.0, 1.0)?)?;
    let (parameter, host) = ui.parameter(ParameterId::new(1, 1, "value")?, spec)?;
    let p = parameter.clone();
    macro_rules! element {
        ($control:expr) => {{
            let control = $control;
            match shown {
                Some(shown) => control.decimals(shown)?.key(kind),
                None => control.key(kind),
            }
        }};
    }
    let element = match kind {
        "slider" => element!(Slider::new(p).show_value(true)),
        "vertical" => element!(
            Slider::new(p)
                .orientation(Orientation::Vertical)
                .show_value(true)
        ),
        "inline-slider" => element!(InlineSlider::new(p)),
        "drag" => element!(DragControl::new(p, Plain).show_value(true)),
        "knob" => element!(Knob::new(p).show_value(true)),
        "fader" => element!(Fader::new(p).show_value(true)),
        "number" => element!(DecimalInput::for_parameter(p)),
        "inline-number" => element!(InlineDecimal::for_parameter(p)),
        _ => unreachable!("{kind}"),
    };
    let root = ui.mount_tree(Column::new([element]).key("root"))?;
    let id = ui.children(&root)?[0].clone();
    let mut setup = Setup {
        ui,
        parameter,
        host,
        kind,
        id,
    };
    setup.settle()?;
    Ok(setup)
}

impl Setup {
    fn settle(&mut self) -> TestResult {
        self.ui.flush(self.ui.now())?;
        self.ui.paint()?;
        Ok(())
    }
    fn base(&self) -> Result<f32, RuntimeError> {
        let snapshot = self.parameter.snapshot().get()?;
        assert_eq!(snapshot.preview, None, "{}: an edit is open", self.kind);
        Ok(snapshot.base)
    }
    fn write(&mut self, value: f32) -> TestResult {
        self.host.write_base(value)?;
        self.settle()
    }
    /// One press of a key with or without Shift, saved with Enter where a
    /// field keeps the step as a draft.
    fn key(&mut self, code: KeyCode, fine: bool) -> Result<f32, Box<dyn std::error::Error>> {
        self.ui.focus(&self.id)?;
        self.settle()?;
        if fine {
            self.ui.key_input(KeyCode::ShiftLeft, KeyAction::Press)?;
        }
        self.ui.key_input(code, KeyAction::Press)?;
        self.settle()?;
        self.ui.key_input(code, KeyAction::Release)?;
        if fine {
            self.ui.key_input(KeyCode::ShiftLeft, KeyAction::Release)?;
        }
        if self.kind == "number" {
            Driver::new(&mut self.ui).key(KeyCode::Enter)?;
        }
        self.settle()?;
        Ok(self.base()?)
    }
    /// A point that a drag, a wheel or a click for the number may start at.
    fn grip(&self) -> Result<Point, Box<dyn std::error::Error>> {
        let bounds = self.ui.bounds(&self.id)?.ok_or("no bounds")?;
        let [x, y, w, h] = bounds.values();
        Ok(match self.kind {
            // The value of an inline row ends at its right edge.
            "inline-slider" | "inline-number" => Point::new(x + w - 12.0, y + h / 2.0)?,
            // The readout is beside or below the track.
            "slider" => Point::new(x + w / 3.0, y + h / 2.0)?,
            _ => Point::new(x + w / 2.0, y + h / 3.0)?,
        })
    }
    fn wheel(&mut self, up: bool) -> Result<f32, Box<dyn std::error::Error>> {
        self.ui.focus(&self.id)?;
        self.settle()?;
        let turned = PointerKind::Scroll(Point::new(0.0, if up { -1.0 } else { 1.0 })?);
        self.ui
            .pointer_input(PointerEvent::new(self.grip()?, turned))?;
        if self.kind == "number" {
            Driver::new(&mut self.ui).key(KeyCode::Enter)?;
        }
        self.settle()?;
        Ok(self.base()?)
    }
    /// Drags forward by whole pixels, showing every frame, and returns what was
    /// previewed on the way and the value saved.
    fn drag(
        &mut self,
        pixels: u8,
        fine: bool,
    ) -> Result<(Vec<f32>, f32), Box<dyn std::error::Error>> {
        let from = self.grip()?;
        // Shift from the start, so that a slider moves from where it is.
        self.ui.key_input(KeyCode::ShiftLeft, KeyAction::Press)?;
        let event = |ui: &mut Runtime, at, kind| ui.pointer_input(PointerEvent::new(at, kind));
        event(
            &mut self.ui,
            from,
            PointerKind::Press(PointerButton::Primary),
        )?;
        if !fine {
            self.ui.key_input(KeyCode::ShiftLeft, KeyAction::Release)?;
        }
        let sideways = matches!(self.kind, "slider" | "inline-slider" | "inline-number");
        let mut previews = Vec::new();
        let mut at = from;
        for pixel in 1..=pixels {
            let moved = f32::from(pixel);
            at = if sideways {
                from.offset(moved, 0.0)?
            } else {
                from.offset(0.0, -moved)?
            };
            event(&mut self.ui, at, PointerKind::Move)?;
            self.settle()?;
            previews.extend(self.parameter.snapshot().get()?.preview);
        }
        event(
            &mut self.ui,
            at,
            PointerKind::Release(PointerButton::Primary),
        )?;
        if fine {
            self.ui.key_input(KeyCode::ShiftLeft, KeyAction::Release)?;
        }
        self.settle()?;
        Ok((previews, self.base()?))
    }
    /// Clicks the center of the thumb, which stands at the value.
    fn click_thumb(&mut self, shift: bool) -> TestResult {
        if !matches!(self.kind, "slider" | "vertical" | "inline-slider") {
            return Ok(());
        }
        // The thumb is painted over the filled part of the track.
        let accent = self.ui.theme().palette(ThemeMode::Dark)?;
        let accent = accent.color(ColorRole::Primary);
        let scene = self.ui.paint()?;
        let thumb = scene
            .commands()
            .iter()
            .rev()
            .find_map(|command| match command {
                DrawCommand::DrawShape {
                    geometry: ShapeGeometry::Rect { rect, .. },
                    fill: Some(Paint::Solid(color)),
                    ..
                } if *color == accent => Some(*rect),
                _ => None,
            });
        let [x, y, w, h] = thumb.ok_or("no thumb")?.values();
        let at = Point::new(x + w / 2.0, y + h / 2.0)?;
        if shift {
            self.ui.key_input(KeyCode::ShiftLeft, KeyAction::Press)?;
        }
        let press = PointerKind::Press(PointerButton::Primary);
        self.ui.pointer_input(PointerEvent::new(at, press))?;
        self.settle()?;
        let edited = self.parameter.snapshot().get()?.edit_source.is_some();
        assert!(edited, "{}: missed the thumb", self.kind);
        let release = PointerKind::Release(PointerButton::Primary);
        self.ui.pointer_input(PointerEvent::new(at, release))?;
        if shift {
            self.ui.key_input(KeyCode::ShiftLeft, KeyAction::Release)?;
        }
        self.settle()
    }
    /// The text being edited.
    fn text(&self) -> Option<String> {
        self.ui.inspect().components.iter().rev().find_map(|c| {
            match c.details.properties.get("text") {
                Some(InspectValue::Text(text)) => Some(text.clone()),
                _ => None,
            }
        })
    }
    fn open(&mut self) -> TestResult {
        self.ui.focus(&self.id)?;
        self.settle()?;
        if self.kind != "number" {
            Driver::new(&mut self.ui).key(KeyCode::F2)?;
        }
        self.settle()
    }
    fn enter(&mut self) -> Result<f32, Box<dyn std::error::Error>> {
        Driver::new(&mut self.ui).key(KeyCode::Enter)?;
        self.settle()?;
        Ok(self.base()?)
    }
    /// Replaces the number with `text` and saves it.
    fn type_number(&mut self, text: &str) -> Result<f32, Box<dyn std::error::Error>> {
        self.open()?;
        let mut driver = Driver::new(&mut self.ui);
        driver.chord(KeyChord::primary('a'), KeyCode::KeyA)?;
        driver.type_text(text)?;
        self.enter()
    }
    fn property(&self, key: &str) -> Option<InspectValue> {
        let inspected = self.ui.inspect();
        let control = inspected.components.iter().find(|c| c.key == self.kind)?;
        control.details.properties.get(key).cloned()
    }
    /// The number the control shows at rest.
    fn shown(&self) -> Option<String> {
        let property = if self.kind.starts_with("inline") {
            "display_value"
        } else if self.kind == "number" {
            "text"
        } else {
            "readout"
        };
        match self.property(property)? {
            InspectValue::Text(text) => Some(text.trim().to_owned()),
            _ => None,
        }
    }
}

fn fraction(value: f32) -> usize {
    value
        .to_string()
        .split_once('.')
        .map_or(0, |(_, digits)| digits.len())
}

fn signed() -> Result<ParameterSpec<f32>, ParameterError> {
    ParameterSpec::new("Level", -100.0, 100.0, 0.0)
}
fn drive() -> Result<ParameterSpec<f32>, ParameterError> {
    ParameterSpec::new("Drive", 0.0, 10.0, 2.0)?
        .with_mapping(ParameterMapping::Power(PowerExponent::new(2.0)?))
}
fn cutoff() -> Result<ParameterSpec<f32>, ParameterError> {
    ParameterSpec::new("Cutoff", 20.0, 20_000.0, 1000.0)?
        .with_mapping(ParameterMapping::Logarithmic)
}

#[test]
fn keys_and_the_wheel_reach_the_same_numbers_on_every_control() -> TestResult {
    // A key, whether with Shift, and the number it reaches.
    type Keys = &'static [(KeyCode, bool, f32)];
    let cases: [(ParameterSpec<f32>, Keys, f32); 6] = [
        (
            signed()?,
            &[
                (KeyCode::ArrowUp, false, 2.0),
                (KeyCode::ArrowUp, false, 4.0),
                (KeyCode::ArrowUp, true, 4.2),
                (KeyCode::PageUp, false, 24.2),
                (KeyCode::PageDown, true, 22.2),
                (KeyCode::ArrowDown, false, 20.2),
                (KeyCode::Backspace, false, 0.0),
                (KeyCode::Home, false, -100.0),
                (KeyCode::End, false, 100.0),
            ],
            98.0,
        ),
        (
            signed()?.with_decimals(0)?,
            &[
                (KeyCode::ArrowUp, false, 2.0),
                (KeyCode::ArrowUp, true, 3.0),
                (KeyCode::ArrowDown, true, 2.0),
            ],
            0.0,
        ),
        (
            ParameterSpec::new("Level", 0.0, 120.0, 0.0)?,
            &[
                (KeyCode::ArrowUp, false, 1.2),
                (KeyCode::ArrowUp, false, 2.4),
                (KeyCode::ArrowUp, false, 3.6),
            ],
            2.4,
        ),
        (
            drive()?,
            &[
                (KeyCode::ArrowUp, false, 2.09),
                (KeyCode::ArrowDown, false, 2.0),
            ],
            1.912,
        ),
        (
            cutoff()?,
            &[
                (KeyCode::ArrowUp, false, 1072.0),
                (KeyCode::ArrowUp, true, 1079.4),
            ],
            1007.0,
        ),
        (
            cutoff()?.with_decimals(1)?,
            &[(KeyCode::ArrowUp, false, 1071.5)],
            1000.0,
        ),
    ];
    for (spec, keys, wheeled) in cases {
        for kind in ALONG {
            let mut control = setup(kind, spec.clone())?;
            for (code, fine, expected) in keys {
                assert_eq!(
                    control.key(*code, *fine)?,
                    *expected,
                    "{kind} {spec:?} {code:?} {fine}"
                );
            }
            assert_eq!(control.wheel(false)?, wheeled, "{kind} {spec:?} wheel");
        }
    }
    Ok(())
}

#[test]
fn a_drag_saves_no_more_decimals_than_it_can_tell_apart() -> TestResult {
    // The widest travel here is a few hundred pixels, so one pixel is at least
    // this much of the range.
    for (spec, coarse) in [(signed()?, 1), (drive()?, 3), (cutoff()?, 1)] {
        for kind in ALONG {
            let mut control = setup(kind, spec.clone())?;
            let start = control.base()?;
            let (previews, saved) = control.drag(9, false)?;
            assert!(saved > start, "{kind} {spec:?}: {saved}");
            assert_eq!(previews.last(), Some(&saved), "{kind}");
            for value in &previews {
                assert!(fraction(*value) <= coarse, "{kind} {spec:?}: {value}");
            }
            assert!(previews.is_sorted(), "{kind}: {previews:?}");
            // Ten times finer movements show at most one decimal more.
            control.write(start)?;
            let (previews, fine) = control.drag(9, true)?;
            assert!(fine > start && fine < saved, "{kind} {spec:?}: {fine}");
            for value in &previews {
                assert!(fraction(*value) <= coarse + 1, "{kind} {spec:?}: {value}");
            }
        }
    }
    Ok(())
}

#[test]
fn small_movements_add_up_even_where_the_decimals_are_few() -> TestResult {
    let spec = ParameterSpec::new("Level", 0.0, 4.0, 1.0)?.with_decimals(0)?;
    for kind in ALONG {
        let mut control = setup(kind, spec.clone())?;
        // Each pixel is a few hundredths, far less than the one the value has.
        let (previews, saved) = control.drag(90, false)?;
        assert!(saved > 1.0 && fraction(saved) == 0, "{kind}: {saved}");
        // Every value in between, and each one from the pixel it is reached.
        let mut steps = previews.clone();
        steps.dedup();
        let expected: Vec<f32> = (1..=4)
            .map(|step: u8| f32::from(step))
            .filter(|value| *value <= saved && *value >= steps[0])
            .collect();
        assert_eq!(steps, expected, "{kind}");
        // The indicator stands at the value, not at the pointer.
        assert_eq!(
            control.property("normalized"),
            Some(InspectValue::Number(f64::from(saved) / 4.0)),
            "{kind}"
        );
    }
    Ok(())
}

#[test]
fn decimals_hold_for_every_gesture_on_every_control() -> TestResult {
    for spec in [signed()?, drive()?, cutoff()?] {
        for decimals in 0..=3_u8 {
            let spec = spec.clone().with_decimals(decimals)?;
            for kind in ALONG.into_iter().chain(FIELDS) {
                let mut control = setup(kind, spec.clone())?;
                // A number of the application's own with more digits than that.
                let start = 31.234_567_f32.min(spec.maximum() / 2.1);
                let check = |value: f32, what: &str| {
                    assert!(
                        fraction(value) <= usize::from(decimals),
                        "{kind} {spec:?} {what}: {value}"
                    );
                };
                for (code, fine) in [
                    (KeyCode::ArrowUp, false),
                    (KeyCode::ArrowUp, true),
                    (KeyCode::ArrowDown, false),
                    (KeyCode::ArrowDown, true),
                ] {
                    control.write(start)?;
                    let value = control.key(code, fine)?;
                    check(value, "key");
                    let up = code == KeyCode::ArrowUp;
                    assert!(
                        if up { value > start } else { value < start },
                        "{kind} {spec:?} {code:?} {fine} stood still at {value}"
                    );
                }
                control.write(start)?;
                let value = control.wheel(true)?;
                check(value, "wheel");
                assert!(value > start, "{kind} {spec:?} wheel: {value}");
                if kind != "number" {
                    control.write(start)?;
                    let (previews, value) = control.drag(40, false)?;
                    previews.iter().for_each(|value| check(*value, "drag"));
                    check(value, "drag");
                    assert!(value > start, "{kind} {spec:?} drag: {value}");
                }
            }
        }
    }
    Ok(())
}

#[test]
fn typed_numbers_are_saved_alike_in_every_field() -> TestResult {
    let plain = ParameterSpec::new("Level", -10.0, 10.04, 0.0)?;
    for kind in ["inline-slider", "number", "inline-number"] {
        let mut exact = setup(kind, plain.clone())?;
        let mut two = setup(kind, plain.clone().with_decimals(2)?)?;
        let mut whole = setup(kind, plain.clone().with_decimals(0)?)?;
        for (typed, saved, hundredths, units) in [
            ("1.234567", 1.234_567_f32, 1.23_f32, 1.0_f32),
            ("1.005", 1.005, 1.01, 1.0),
            ("0.345", 0.345, 0.35, 0.0),
            ("-0.004", -0.004, 0.0, 0.0),
            ("2,5", 2.5, 2.5, 3.0),
            ("10.04", 10.04, 10.04, 10.04),
            ("7", 7.0, 7.0, 7.0),
        ] {
            assert_eq!(exact.type_number(typed)?, saved, "{kind} {typed}");
            assert_eq!(two.type_number(typed)?, hundredths, "{kind} {typed}");
            assert_eq!(whole.type_number(typed)?, units, "{kind} {typed}");
        }
        // Outside the range is refused, however it would round.
        let before = two.base()?;
        two.open()?;
        Driver::new(&mut two.ui).chord(KeyChord::primary('a'), KeyCode::KeyA)?;
        Driver::new(&mut two.ui).type_text("10.041")?;
        assert_eq!(two.enter()?, before, "{kind}");
    }
    Ok(())
}

#[test]
fn the_applications_own_values_stay_exact_until_somebody_changes_them() -> TestResult {
    let own = 1.254_340_4_f32;
    for spec in [
        ParameterSpec::new("Drive", 0.0, 10.0, own)?,
        ParameterSpec::new("Drive", 0.0, 10.0, own)?.with_decimals(2)?,
    ] {
        for kind in ALONG.into_iter().chain(FIELDS) {
            let mut control = setup(kind, spec.clone())?;
            let case = format!("{kind} {:?}", spec.decimals());
            assert_eq!(control.base()?, own, "{case}");
            assert_eq!(
                control.property("value").map(|value| match value {
                    InspectValue::Number(value) => value.to_string(),
                    InspectValue::Text(value) => value,
                    _ => String::new(),
                }),
                Some(own.to_string()),
                "{case}"
            );
            // Focus, and opening and confirming the text, change nothing.
            control.open()?;
            control.enter()?;
            assert_eq!(control.base()?, own, "{case} opened");
            // A press that does not move leaves it as well, also on the thumb
            // of a track, with and without Shift.
            for shift in [false, true] {
                control.click_thumb(shift)?;
                assert_eq!(control.base()?, own, "{case} thumb, Shift {shift}");
            }
            let at = control.grip()?;
            control.ui.key_input(KeyCode::ShiftLeft, KeyAction::Press)?;
            for kind in [
                PointerKind::Press(PointerButton::Primary),
                PointerKind::Release(PointerButton::Primary),
            ] {
                control.ui.pointer_input(PointerEvent::new(at, kind))?;
            }
            control
                .ui
                .key_input(KeyCode::ShiftLeft, KeyAction::Release)?;
            Driver::new(&mut control.ui).key(KeyCode::Escape)?;
            control.settle()?;
            assert_eq!(control.base()?, own, "{case} pressed");
            // The default is a value of the application too.
            if ALONG.contains(&kind) {
                control.write(5.0)?;
                assert_eq!(control.key(KeyCode::Backspace, false)?, own, "{case} reset");
            }
        }
    }
    Ok(())
}

#[test]
fn controls_show_the_parameters_decimals_unless_they_choose_their_own() -> TestResult {
    let value = 1.254_340_4_f32;
    let plain = ParameterSpec::new("Drive", 0.0, 10.0, value)?;
    for kind in ALONG.into_iter().chain(FIELDS) {
        let field = FIELDS.contains(&kind);
        let shown = |spec: &ParameterSpec<f32>, own| -> Result<_, Box<dyn std::error::Error>> {
            Ok(setup_shown(kind, spec.clone(), own)?.shown())
        };
        // A number field shows every digit by default, other controls two.
        let default = if field { "1.2543404" } else { "1.25" };
        assert_eq!(shown(&plain, None)?.as_deref(), Some(default), "{kind}");
        assert_eq!(shown(&plain, Some(1))?.as_deref(), Some("1.3"), "{kind}");
        let three = plain.clone().with_decimals(3)?;
        assert_eq!(shown(&three, None)?.as_deref(), Some("1.254"), "{kind}");
        assert_eq!(shown(&three, Some(1))?.as_deref(), Some("1.3"), "{kind}");
        let whole = plain.clone().with_decimals(0)?;
        assert_eq!(shown(&whole, None)?.as_deref(), Some("1"), "{kind}");
        // A new specification is followed in place.
        let mut control = setup(kind, plain.clone())?;
        control.host.replace_spec(three)?;
        control.settle()?;
        assert_eq!(control.shown().as_deref(), Some("1.254"), "{kind}");
        assert_eq!(control.base()?, value, "{kind}");
        control.host.replace_spec(plain.clone())?;
        control.settle()?;
        assert_eq!(control.shown().as_deref(), Some(default), "{kind}");
    }
    Ok(())
}

#[test]
fn an_inline_value_opens_with_the_decimals_it_is_saved_with() -> TestResult {
    let plain = ParameterSpec::new("Drive", 0.0, 10.0, 1.254_340_4)?;
    for kind in ["inline-slider", "inline-number"] {
        let mut control = setup(kind, plain.clone())?;
        control.open()?;
        assert_eq!(control.text().as_deref(), Some("1.2543404"), "{kind}");
        // One that shows fewer still edits all that are saved.
        for shown in [None, Some(0)] {
            let mut control = setup_shown(kind, plain.clone().with_decimals(2)?, shown)?;
            control.open()?;
            assert_eq!(control.text().as_deref(), Some("1.25"), "{kind} {shown:?}");
            // Arrows step the text; both have saved decimals only.
            Driver::new(&mut control.ui).key(KeyCode::ArrowUp)?;
            control.settle()?;
            assert_eq!(control.text().as_deref(), Some("1.35"), "{kind}");
            assert_eq!(control.enter()?, 1.35, "{kind}");
        }
        // After a drag there are no more digits than the drag could choose.
        let (_, saved) = control_after_drag(kind, &plain)?;
        assert!(fraction(saved) <= 2, "{kind}: {saved}");
    }
    Ok(())
}

fn control_after_drag(
    kind: &'static str,
    spec: &ParameterSpec<f32>,
) -> Result<(String, f32), Box<dyn std::error::Error>> {
    let spec = ParameterSpec::new(spec.name(), spec.minimum(), spec.maximum(), 2.0)?;
    let mut control = setup(kind, spec)?;
    let (_, saved) = control.drag(30, false)?;
    control.open()?;
    let text = control.text().ok_or("no text")?;
    assert_eq!(text, saved.to_string(), "{kind}");
    Ok((text, saved))
}

#[test]
fn a_number_set_by_a_tool_is_taken_exactly_or_refused() -> TestResult {
    let own = 1.254_340_4_f32;
    let spec = ParameterSpec::new("Drive", 0.0, 9.96, own)?.with_decimals(1)?;
    for kind in ALONG.into_iter().chain(FIELDS) {
        let mut control = setup(kind, spec.clone())?;
        let mut set = |number: f64| -> Result<_, Box<dyn std::error::Error>> {
            let outcome = control.ui.set_number(&control.id, number)?;
            control.settle()?;
            Ok((outcome, control.base()?))
        };
        use SetNumberOutcome::{Refused, Set};
        // What it is already needs no edit, whatever its decimals.
        assert_eq!(set(1.254_340_4)?, (Set, own), "{kind}");
        assert_eq!(set(2.25)?, (Refused, own), "{kind}");
        assert_eq!(set(0.1 + 0.2)?, (Set, 0.3), "{kind}");
        assert_eq!(set(9.96)?, (Set, 9.96), "{kind}: a bound");
    }
    Ok(())
}

#[test]
fn a_press_on_a_track_sets_a_short_number() -> TestResult {
    for kind in ["slider", "vertical", "inline-slider"] {
        let mut control = setup(kind, ParameterSpec::new("Level", 0.0, 1.0, 0.123_456_7)?)?;
        let bounds = control.ui.bounds(&control.id)?.ok_or("no bounds")?;
        let [x, y, w, h] = bounds.values();
        for share in [0.31, 0.37, 0.43] {
            let at = match kind {
                "vertical" => Point::new(x + w / 2.0, y + h * share)?,
                "slider" => Point::new(x + w * share, y + h / 2.0)?,
                _ => Point::new(x + w * share * 0.8, y + h / 2.0)?,
            };
            Driver::new(&mut control.ui).click_at(at)?;
            control.settle()?;
            let value = control.base()?;
            assert!(fraction(value) <= 3, "{kind} at {share}: {value}");
        }
        assert_ne!(control.base()?, 0.123_456_7, "{kind}");
    }
    Ok(())
}

#[test]
fn a_drag_never_takes_the_value_the_other_way() -> TestResult {
    // Rounded, 1.4 is less than it was, and stays until the drag passes it.
    let spec = ParameterSpec::new("Level", 0.0, 4.0, 1.4)?.with_decimals(0)?;
    for kind in ALONG {
        let mut control = setup(kind, spec.clone())?;
        let (previews, saved) = control.drag(1, false)?;
        assert!(
            previews.iter().all(|value| *value >= 1.4),
            "{kind}: {previews:?}"
        );
        assert_eq!(saved, 1.4, "{kind}");
        // Anew, since so short a drag is a click on an inline value.
        let mut control = setup(kind, spec.clone())?;
        let (previews, saved) = control.drag(60, false)?;
        assert!(previews.is_sorted() && saved >= 2.0, "{kind}: {previews:?}");
    }
    // Shift changes the decimals in the middle of a drag.
    for kind in ALONG {
        let mut control = setup(kind, signed()?)?;
        let from = control.grip()?;
        let sideways = matches!(kind, "slider" | "inline-slider");
        let at = |pixel: u8| {
            let moved = f32::from(pixel);
            if sideways {
                from.offset(moved, 0.0)
            } else {
                from.offset(0.0, -moved)
            }
        };
        control.ui.key_input(KeyCode::ShiftLeft, KeyAction::Press)?;
        let press = PointerKind::Press(PointerButton::Primary);
        control.ui.pointer_input(PointerEvent::new(from, press))?;
        let mut last = 0.0;
        for pixel in 1..=24 {
            let action = if pixel % 5 == 0 {
                KeyAction::Press
            } else {
                KeyAction::Release
            };
            control.ui.key_input(KeyCode::ShiftLeft, action)?;
            let moved = PointerEvent::new(at(pixel)?, PointerKind::Move);
            control.ui.pointer_input(moved)?;
            control.settle()?;
            let value = control.parameter.snapshot().get()?.preview.unwrap_or(last);
            assert!(value >= last, "{kind} at {pixel}: {last} to {value}");
            last = value;
        }
        // Shift alone, at rest before the release, changes nothing either.
        control.ui.key_input(KeyCode::ShiftLeft, KeyAction::Press)?;
        let release = PointerKind::Release(PointerButton::Primary);
        control
            .ui
            .pointer_input(PointerEvent::new(at(24)?, release))?;
        control
            .ui
            .key_input(KeyCode::ShiftLeft, KeyAction::Release)?;
        control.settle()?;
        assert!(last > 0.0, "{kind} did not move");
        assert_eq!(control.base()?, last, "{kind}");
    }
    Ok(())
}

#[test]
fn number_fields_step_from_an_uneven_value_as_the_other_controls_do() -> TestResult {
    let own = 1.254_340_4_f32;
    let plain = ParameterSpec::new("Level", 0.0, 10.0, own)?;
    let one = plain.clone().with_decimals(1)?;
    use KeyCode::{ArrowDown, ArrowUp};
    for kind in ALONG.into_iter().chain(FIELDS) {
        // One percent of the range is the field's own step of a tenth.
        let key =
            |spec: &ParameterSpec<f32>, code, fine| setup(kind, spec.clone())?.key(code, fine);
        assert_eq!(key(&plain, ArrowUp, false)?, 1.354, "{kind}");
        assert_eq!(key(&plain, ArrowUp, true)?, 1.264, "{kind}");
        assert_eq!(key(&one, ArrowUp, true)?, 1.3, "{kind}");
        assert_eq!(key(&one, ArrowDown, true)?, 1.2, "{kind}");
        assert_eq!(setup(kind, one.clone())?.wheel(true)?, 1.4, "{kind}");
    }
    // A drag over many small steps at once goes as far as over each of them.
    let mut far = Vec::new();
    for pixels in [&[40_u8][..], &[8, 16, 24, 32, 40]] {
        let mut control = setup("inline-number", one.clone())?;
        control.ui.key_input(KeyCode::ShiftLeft, KeyAction::Press)?;
        let from = control.grip()?;
        let press = PointerKind::Press(PointerButton::Primary);
        control.ui.pointer_input(PointerEvent::new(from, press))?;
        for pixel in pixels {
            let at = from.offset(f32::from(*pixel), 0.0)?;
            let moved = PointerEvent::new(at, PointerKind::Move);
            control.ui.pointer_input(moved)?;
            control.settle()?;
        }
        far.extend(control.parameter.snapshot().get()?.preview);
    }
    assert!(
        far.len() == 2 && far[0] == far[1] && far[0] > own,
        "{far:?}"
    );
    Ok(())
}

#[test]
fn the_most_decimals_look_alike_and_a_number_outside_is_refused_alike() -> TestResult {
    let spec = ParameterSpec::new("Level", 0.0, 10.0, 0.1)?.with_decimals(15)?;
    for kind in ALONG.into_iter().chain(FIELDS) {
        let mut control = setup(kind, spec.clone())?;
        let shown = control.shown();
        assert_eq!(shown.as_deref(), Some("0.100000000000000"), "{kind}");
        control.ui.set_number(&control.id, -0.0)?;
        control.settle()?;
        assert!(control.base()?.is_sign_positive(), "{kind}");
    }
    let plain = ParameterSpec::new("Level", 0.0, 10.0, 5.0)?;
    for spec in [plain.clone(), plain.with_decimals(2)?] {
        for kind in FIELDS {
            let mut control = setup(kind, spec.clone())?;
            let saved = control.type_number("10.0000001")?;
            assert_eq!(saved, 5.0, "{kind} {:?}", spec.decimals());
        }
    }
    Ok(())
}

#[test]
fn a_range_request_brings_its_decimals_at_once() -> TestResult {
    let mut ui = crate::noto_runtime();
    ui.set_viewport(Viewport::new(300.0, 100.0, 1.0)?)?;
    let spec = ParameterSpec::new("Level", 20.0, 100.0, 50.0)?;
    let (level, host) = ui.parameter(ParameterId::new(1, 1, "level")?, spec)?;
    let wider = ParameterSpec::new("Level", 10.0, 100.0, 50.0)?.with_decimals(2)?;
    let field = DecimalInput::for_parameter(level.clone())
        .on_range_request(move |_, _| host.replace_spec(wider.clone()).map(|_| ()));
    let id = ui.mount_tree(field?.key("number"))?;
    ui.focus(&id)?;
    let mut driver = Driver::new(&mut ui);
    driver.chord(KeyChord::primary('a'), KeyCode::KeyA)?;
    driver.type_text("12.345")?;
    // Before the field is updated with the new specification as well.
    ui.key_input(KeyCode::Enter, KeyAction::Press)?;
    let inspected = ui.inspect();
    let text = &inspected.components[0].details.properties["text"];
    assert_eq!(*text, InspectValue::Text("12.35".into()));
    assert_eq!(level.snapshot().get()?.base, 12.35);
    Ok(())
}

#[test]
fn every_control_leaves_its_bounds_with_steps_smaller_than_a_decimal() -> TestResult {
    let spec = ParameterSpec::new("Level", 0.0, 1.0, 1.0)?.with_decimals(1)?;
    for kind in ALONG.into_iter().chain(FIELDS) {
        let mut control = setup(kind, spec.clone())?;
        assert_eq!(control.key(KeyCode::ArrowDown, true)?, 0.9, "{kind}");
        control.write(0.0)?;
        assert_eq!(control.key(KeyCode::ArrowUp, true)?, 0.1, "{kind}");
    }
    Ok(())
}

#[test]
fn a_fields_own_step_of_seven_tenths_is_rounded_as_any_other() -> TestResult {
    for (step, up) in [(0.7, 1.954), (0.07, 1.3243)] {
        let mut ui = crate::noto_runtime();
        ui.set_viewport(Viewport::new(300.0, 100.0, 1.0)?)?;
        let spec = ParameterSpec::new("Level", 0.0, 10.0, 1.254_340_4)?;
        let (level, _host) = ui.parameter(ParameterId::new(1, 1, "level")?, spec)?;
        let field = InlineDecimal::for_parameter(level.clone()).step(step)?;
        let id = ui.mount_tree(field.key("number"))?;
        ui.focus(&id)?;
        Driver::new(&mut ui).key(KeyCode::ArrowUp)?;
        assert_eq!(level.snapshot().get()?.base, up, "{step}");
    }
    Ok(())
}

#[test]
fn a_press_at_the_end_of_a_track_reaches_the_bound_from_beside_it() -> TestResult {
    for kind in ["slider", "vertical"] {
        for (own, end) in [(0.001, 0.0), (0.999, 1.0)] {
            let spec = ParameterSpec::new("Level", 0.0, 1.0, own)?;
            let mut control = setup(kind, spec)?;
            let bounds = control.ui.bounds(&control.id)?.ok_or("no bounds")?;
            let [x, y, w, h] = bounds.values();
            // The readout of a horizontal slider is above or beside its track,
            // so the far end is found by searching inwards.
            let mut reached = false;
            for inward in 1..=80_u8 {
                let inward = f32::from(inward);
                let at = match (kind, end == 0.0) {
                    ("vertical", true) => Point::new(x + w / 2.0, y + h - inward)?,
                    ("vertical", false) => Point::new(x + w / 2.0, y + inward)?,
                    (_, true) => Point::new(x + inward, y + h / 2.0)?,
                    (_, false) => Point::new(x + w - inward, y + h / 2.0)?,
                };
                let press = PointerKind::Press(PointerButton::Primary);
                control.ui.pointer_input(PointerEvent::new(at, press))?;
                control.settle()?;
                let edited = control.parameter.snapshot().get()?.preview;
                let release = PointerKind::Release(PointerButton::Primary);
                control.ui.pointer_input(PointerEvent::new(at, release))?;
                control.settle()?;
                if let Some(value) = edited {
                    assert_eq!(value, end, "{kind}");
                    reached = true;
                    break;
                }
            }
            assert!(reached, "{kind}: no press hit the track");
        }
    }
    Ok(())
}
