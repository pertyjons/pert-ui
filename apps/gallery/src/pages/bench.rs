//! Workbenches: a component's options beside a live preview and the code that
//! builds it. `crate::tests::teaching` compiles that code and compares the
//! components and the drawing it makes with those of the preview.
use super::layout::guides::Guide;
use crate::card::{Bench, choose, described, pick, switch};
use crate::gallery::label;
use pert_ui::parameter::*;
use pert_ui::prelude::*;
use pert_ui::windowing::*;
use pert_ui_extras::{Knob, KnobVariant};
use std::rc::Rc;

type Choices = &'static [(&'static str, &'static str)];

/// Source lines that are only there when an option asks for them.
struct Source(String);
impl Source {
    fn new(first: impl Into<String>) -> Self {
        Self(first.into())
    }
    fn when(mut self, include: bool, line: impl AsRef<str>) -> Self {
        if include {
            self.0.push('\n');
            self.0.push_str(line.as_ref());
        }
        self
    }
    fn end(self, key: &str) -> String {
        format!("{}\n    .key(\"{key}\")", self.0)
    }
}

/// Both positions of two switches.
#[cfg(all(test, feature = "native"))]
const SWITCHES: [[bool; 2]; 4] = [[false, false], [false, true], [true, false], [true, true]];

/// The tile that the layouts arrange, as the listings make it.
const TILE: &str = "let tile = |key: &str, text: &str| {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key(\"label\"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
};";
fn tile(key: &str, text: &str) -> Element {
    let text = Label::new(text).color_role(ColorRole::OnPrimaryContainer);
    Container::new(text.key("label"))
        .padding(Length::from(12))
        .background_role(ColorRole::PrimaryContainer)
        .key(key)
}

#[derive(Clone, PartialEq)]
pub(crate) struct ButtonOptions {
    caption: String,
    icon: &'static str,
    frame: bool,
    enabled: bool,
}
const ICON_PLACES: Choices = &[
    ("none", "No icon"),
    ("leading", "Before the text"),
    ("trailing", "After the text"),
    ("only", "Icon only"),
];
impl ButtonOptions {
    fn code(&self) -> String {
        let press = "move |_| presses.update(|count| *count += 1)";
        let first = match self.icon {
            "only" => format!("Button::icon(Icon::Save, {:?}, {press})", self.caption),
            _ => format!("Button::new({:?}, {press})", self.caption),
        };
        Source::new(format!("let presses = ui.signal(0);\n{first}"))
            .when(self.icon == "leading", "    .leading_icon(Icon::Save)")
            .when(self.icon == "trailing", "    .trailing_icon(Icon::Save)")
            .when(!self.frame, "    .frameless()")
            .when(!self.enabled, "    .disabled()")
            .end("save")
    }
    fn show(&self, presses: &Signal<u32>) -> Element {
        let presses = presses.clone();
        let press = move |_: &mut EventContext| presses.update(|count| *count += 1);
        // A button without a caption has nothing to show.
        let caption = if self.caption.trim().is_empty() {
            "Button"
        } else {
            &self.caption
        };
        let mut button = match self.icon {
            "only" => Button::icon(Icon::Save, caption, press),
            _ => Button::new(caption, press),
        };
        button = match self.icon {
            "leading" => button.leading_icon(Icon::Save),
            "trailing" => button.trailing_icon(Icon::Save),
            _ => button,
        };
        if !self.frame {
            button = button.frameless();
        }
        if !self.enabled {
            button = button.disabled();
        }
        button.key("save")
    }
    #[cfg(all(test, feature = "native"))]
    fn all() -> Vec<Self> {
        let mut all = Vec::new();
        for (icon, _) in ICON_PLACES {
            for [frame, enabled] in SWITCHES {
                all.push(Self {
                    caption: "Save".to_owned(),
                    icon,
                    frame,
                    enabled,
                });
            }
        }
        all
    }
}

pub(crate) fn button(ui: &Runtime) -> Result<Element, RuntimeError> {
    let caption = ui.signal("Save".to_owned());
    let icon = ui.signal("leading");
    let (frame, enabled) = (ui.signal(true), ui.signal(true));
    let presses = ui.signal(0_u32);
    let state = ReadSignal::combine(
        (&caption, &icon, &frame, &enabled),
        |(caption, icon, frame, enabled)| ButtonOptions {
            caption: if caption.trim().is_empty() {
                "Button".to_owned()
            } else {
                caption.clone()
            },
            icon,
            frame: *frame,
            enabled: *enabled,
        },
    )?;
    // Keep the examples mounted as the workbench changes. The backing
    // tint marks the current presentation, even for the disabled example.
    let count = presses.clone();
    let press = move |_: &mut EventContext| count.update(|n| *n += 1);
    let mut variants = Vec::new();
    for (key, button) in [
        ("framed", Button::new("Framed", press.clone())),
        (
            "frameless",
            Button::new("Frameless", press.clone()).frameless(),
        ),
        (
            "disabled",
            Button::new("Disabled", press.clone()).disabled(),
        ),
        ("icon", Button::icon(Icon::Save, "Icon only", press)),
    ] {
        let tint = state.map(move |options| {
            let selected = if !options.enabled {
                "disabled"
            } else if options.icon == "only" {
                "icon"
            } else if options.frame {
                "framed"
            } else {
                "frameless"
            };
            if selected == key {
                ColorRole::PrimaryContainer
            } else {
                ColorRole::Surface
            }
        })?;
        variants.push(
            Container::new(button.key("example"))
                .padding(5)
                .background_role_signal(tint)
                .key(key),
        );
    }
    Bench {
        key: "bench-button",
        title: "Build a button",
        about: "Change the options to highlight the matching example. The preview and the examples share a press count.",
        options: vec![
            choose("Text", TextField::new(&caption).key("control")),
            pick(ui, "Icon", &icon, ICON_PLACES)?,
            switch("Frame", &frame),
            switch("Enabled", &enabled),
        ],
        result: Some(Column::new([
            Wrap::new(variants).key("button-variants"),
            label("bench-result", presses.map(|count| match count {
                1 => "Pressed once.".to_owned(),
                _ => format!("Pressed {count} times."),
            })?),
        ]).key("comparison")),
        fill: false,
    }
    .show(
        state,
        move |_, options| options.show(&presses),
        ButtonOptions::code,
    )
}

#[derive(Clone, PartialEq)]
pub(crate) struct OnOffOptions {
    control: &'static str,
    icon: bool,
    enabled: bool,
}
const ON_OFF: Choices = &[("Checkbox", "Checkbox"), ("Toggle", "Toggle")];
impl OnOffOptions {
    fn code(&self) -> String {
        Source::new(format!(
            "let sound = ui.signal(true);\n{}::new(&sound, \"Play sounds\")",
            self.control
        ))
        .when(self.icon, "    .leading_icon(Icon::VolumeOn)")
        .when(!self.enabled, "    .disabled()")
        .end("sound")
    }
    fn show(&self, sound: &Signal<bool>) -> Element {
        macro_rules! control {
            ($control:ident) => {{
                let mut control = $control::new(sound, "Play sounds");
                if self.icon {
                    control = control.leading_icon(Icon::VolumeOn);
                }
                if !self.enabled {
                    control = control.disabled();
                }
                control.key("sound")
            }};
        }
        match self.control {
            "Toggle" => control!(Toggle),
            _ => control!(Checkbox),
        }
    }
    #[cfg(all(test, feature = "native"))]
    fn all() -> Vec<Self> {
        let mut all = Vec::new();
        for (control, _) in ON_OFF {
            for [icon, enabled] in SWITCHES {
                all.push(Self {
                    control,
                    icon,
                    enabled,
                });
            }
        }
        all
    }
}

pub(crate) fn on_off(ui: &Runtime) -> Result<Element, RuntimeError> {
    let control = ui.signal("Toggle");
    let (icon, enabled) = (ui.signal(false), ui.signal(true));
    let sound = ui.signal(true);
    let state = ReadSignal::combine((&control, &icon, &enabled), |(control, icon, enabled)| {
        OnOffOptions {
            control,
            icon: *icon,
            enabled: *enabled,
        }
    })?;
    let result = sound.map(|on| format!("The signal holds {on}."))?;
    Bench {
        key: "bench-on-off",
        title: "Build an on/off control",
        about: "Checkbox and Toggle edit a signal of true or false. Use a toggle for what takes effect at once, and a checkbox in a form.",
        options: vec![
            pick(ui, "Control", &control, ON_OFF)?,
            switch("Icon", &icon),
            switch("Enabled", &enabled),
        ],
        result: Some(label("bench-result", result)),
        fill: false,
    }
    .show(
        state,
        move |_, options| options.show(&sound),
        OnOffOptions::code,
    )
}

#[derive(Clone, PartialEq)]
pub(crate) struct ChoiceOptions {
    control: &'static str,
    unavailable: bool,
    enabled: bool,
}
const CHOICES: Choices = &[
    ("SegmentedControl", "Segments"),
    ("RadioGroup", "Radio"),
    ("Select", "Select"),
];
impl ChoiceOptions {
    fn code(&self) -> String {
        let owner = if self.control == "Select" { "ui, " } else { "" };
        let last = if self.unavailable { ".disabled()" } else { "" };
        Source::new(format!(
            "let wave = ui.signal(\"sine\");
let choices = [
    Choice::new(\"sine\", \"Sine\"),
    Choice::new(\"saw\", \"Saw\"),
    Choice::new(\"square\", \"Square\"){last},
];
{}::new({owner}&wave, choices)?",
            self.control
        ))
        .when(!self.enabled, "    .disabled()")
        .end("wave")
            + "\n    .with_label(\"Waveform\")"
    }
    fn show(
        &self,
        ui: &impl StateOwner,
        wave: &Signal<&'static str>,
    ) -> Result<Element, RuntimeError> {
        let mut square = Choice::new("square", "Square");
        if self.unavailable {
            square = square.disabled();
        }
        let choices = [
            Choice::new("sine", "Sine"),
            Choice::new("saw", "Saw"),
            square,
        ];
        macro_rules! finish {
            ($control:expr) => {{
                let mut control = $control;
                if !self.enabled {
                    control = control.disabled();
                }
                Ok(control.key("wave").with_label("Waveform"))
            }};
        }
        match self.control {
            "SegmentedControl" => finish!(SegmentedControl::new(wave, choices)?),
            "RadioGroup" => finish!(RadioGroup::new(wave, choices)?),
            _ => finish!(Select::new(ui, wave, choices)?),
        }
    }
    #[cfg(all(test, feature = "native"))]
    fn all() -> Vec<Self> {
        let mut all = Vec::new();
        for (control, _) in CHOICES {
            for [unavailable, enabled] in SWITCHES {
                all.push(Self {
                    control,
                    unavailable,
                    enabled,
                });
            }
        }
        all
    }
}

pub(crate) fn choice(ui: &Runtime) -> Result<Element, RuntimeError> {
    let control = ui.signal("SegmentedControl");
    let (unavailable, enabled) = (ui.signal(false), ui.signal(true));
    let wave = ui.signal("sine");
    let state = ReadSignal::combine(
        (&control, &unavailable, &enabled),
        |(control, unavailable, enabled)| ChoiceOptions {
            control,
            unavailable: *unavailable,
            enabled: *enabled,
        },
    )?;
    let result = wave.map(|wave| format!("The signal holds {wave:?}."))?;
    Bench {
        key: "bench-choice",
        title: "Build a choice",
        about: "The same choices in three controls. Segments suit two to four short options, radio buttons show options that need reading, and a select saves space.",
        options: vec![
            pick(ui, "Control", &control, CHOICES)?,
            switch("Square unavailable", &unavailable),
            switch("Enabled", &enabled),
        ],
        result: Some(label("bench-result", result)),
        fill: false,
    }
    .show(
        state,
        move |cx, options| described("wave", options.show(cx, &wave)),
        ChoiceOptions::code,
    )
}

#[derive(Clone, PartialEq)]
pub(crate) struct TextOptions {
    kind: &'static str,
    access: &'static str,
    clearable: bool,
    counter: bool,
}
const TEXT_KINDS: Choices = &[
    ("line", "One line"),
    ("lines", "Several lines"),
    ("password", "Password"),
    ("search", "Search"),
];
const ACCESS: Choices = &[
    ("edit", "Editable"),
    ("read", "Read-only"),
    ("off", "Disabled"),
];
impl TextOptions {
    fn limited(&self) -> bool {
        self.counter && self.kind != "search"
    }
    fn clears(&self) -> bool {
        self.clearable && matches!(self.kind, "line" | "password")
    }
    fn code(&self) -> String {
        let component = match self.kind {
            "lines" => "TextArea",
            "search" => "SearchField",
            _ => "TextField",
        };
        Source::new(format!(
            "let text = ui.signal(String::new());\nlet editor = {component}::new(&text)"
        ))
        .when(true, "    .placeholder(\"Write something\")")
        .when(self.kind == "password", "    .concealed(true)")
        .when(self.kind == "password", "    .revealable(true)")
        .when(self.clears(), "    .clearable(true)")
        .when(self.limited(), "    .max_length(Some(20))")
        .when(self.limited(), "    .counter(true)")
        .when(self.access == "read", "    .read_only()")
        .when(self.access == "off", "    .disabled()")
        .end("text")
            + ";\nField::new(editor).label(\"Text\").key(\"field\")"
    }
    fn show(&self, text: &Signal<String>) -> Element {
        macro_rules! finish {
            ($field:expr) => {{
                let mut field = $field.placeholder("Write something");
                match self.access {
                    "read" => field = field.read_only(),
                    "off" => field = field.disabled(),
                    _ => {}
                }
                Field::new(field.key("text")).label("Text").key("field")
            }};
        }
        macro_rules! limited {
            ($field:expr) => {{
                let mut field = $field;
                if self.limited() {
                    field = field.max_length(Some(20)).counter(true);
                }
                field
            }};
        }
        match self.kind {
            "lines" => finish!(limited!(TextArea::new(text))),
            "search" => finish!(SearchField::new(text)),
            _ => {
                let mut field = limited!(TextField::new(text));
                if self.kind == "password" {
                    field = field.concealed(true).revealable(true);
                }
                if self.clears() {
                    field = field.clearable(true);
                }
                finish!(field)
            }
        }
    }
    #[cfg(all(test, feature = "native"))]
    fn all() -> Vec<Self> {
        let mut all = Vec::new();
        for (kind, _) in TEXT_KINDS {
            for (access, _) in ACCESS {
                for [clearable, counter] in SWITCHES {
                    all.push(Self {
                        kind,
                        access,
                        clearable,
                        counter,
                    });
                }
            }
        }
        all
    }
}

pub(crate) fn text(ui: &Runtime) -> Result<Element, RuntimeError> {
    let (kind, access) = (ui.signal("line"), ui.signal("edit"));
    let (clearable, counter) = (ui.signal(false), ui.signal(false));
    let text = ui.signal(String::new());
    let state = ReadSignal::combine(
        (&kind, &access, &clearable, &counter),
        |(kind, access, clearable, counter)| TextOptions {
            kind,
            access,
            clearable: *clearable,
            counter: *counter,
        },
    )?;
    let secret = kind.clone();
    let result = ReadSignal::combine((&text, &secret), |(text, kind)| {
        if *kind == "password" {
            format!("The signal holds {} characters.", text.chars().count())
        } else {
            format!("The signal holds {text:?}.")
        }
    })?;
    Bench {
        key: "bench-text",
        title: "Build a text field",
        about: "The editor updates the text as you type. Field adds the visible label above it.",
        options: vec![
            pick(ui, "Kind", &kind, TEXT_KINDS)?,
            pick(ui, "Access", &access, ACCESS)?,
            switch("Clear button", &clearable),
            switch("Limit and counter", &counter),
        ],
        result: Some(label("bench-result", result)),
        fill: false,
    }
    .show(
        state,
        move |_, options| options.show(&text),
        TextOptions::code,
    )
}

#[derive(Clone, PartialEq)]
pub(crate) struct NumberOptions {
    kind: &'static str,
    stepper: bool,
    unit: bool,
    access: &'static str,
}
const NUMBER_KINDS: Choices = &[("integer", "Whole"), ("decimal", "Decimal")];
impl NumberOptions {
    fn code(&self) -> String {
        let (value, component, range, step) = match self.kind {
            "decimal" => ("2.5", "DecimalInput", "0.0, 10.0", "0.5"),
            _ => ("2", "IntegerInput", "0, 10", "1"),
        };
        Source::new(format!(
            "let delay = ui.signal({value});\n{component}::new(&delay)\n    .range({range})?\n    .step({step})?"
        ))
        .when(self.kind == "decimal", "    .decimal_places(2)?")
        .when(self.stepper, "    .stepper(true)")
        .when(self.unit, "    .unit(\"ms\")")
        .when(self.access == "read", "    .read_only()")
        .when(self.access == "off", "    .disabled()")
        .end("delay")
            + "\n    .with_label(\"Delay\")"
    }
    fn show(&self, whole: &Signal<i64>, decimal: &Signal<f64>) -> Result<Element, RuntimeError> {
        macro_rules! finish {
            ($field:expr) => {{
                let mut field = $field;
                if self.stepper {
                    field = field.stepper(true);
                }
                if self.unit {
                    field = field.unit("ms");
                }
                match self.access {
                    "read" => field = field.read_only(),
                    "off" => field = field.disabled(),
                    _ => {}
                }
                Ok(field.key("delay").with_label("Delay"))
            }};
        }
        match self.kind {
            "decimal" => finish!(
                DecimalInput::new(decimal)
                    .range(0.0, 10.0)?
                    .step(0.5)?
                    .decimal_places(2)?
            ),
            _ => finish!(IntegerInput::new(whole).range(0, 10)?.step(1)?),
        }
    }
    #[cfg(all(test, feature = "native"))]
    fn all() -> Vec<Self> {
        let mut all = Vec::new();
        for (kind, _) in NUMBER_KINDS {
            for (access, _) in ACCESS {
                for [stepper, unit] in SWITCHES {
                    all.push(Self {
                        kind,
                        access,
                        stepper,
                        unit,
                    });
                }
            }
        }
        all
    }
}

pub(crate) fn number(ui: &Runtime) -> Result<Element, RuntimeError> {
    let (kind, access) = (ui.signal("integer"), ui.signal("edit"));
    let (stepper, unit) = (ui.signal(true), ui.signal(false));
    let (whole, decimal) = (ui.signal(2_i64), ui.signal(2.5_f64));
    let state = ReadSignal::combine(
        (&kind, &stepper, &unit, &access),
        |(kind, stepper, unit, access)| NumberOptions {
            kind,
            stepper: *stepper,
            unit: *unit,
            access,
        },
    )?;
    let result = ReadSignal::combine((&kind, &whole, &decimal), |(kind, whole, decimal)| {
        if *kind == "decimal" {
            format!("The signal holds {decimal}.")
        } else {
            format!("The signal holds {whole}.")
        }
    })?;
    Bench {
        key: "bench-number",
        title: "Build a number field",
        about: "A number field keeps what is typed as a draft and saves it on Enter or when focus leaves. A value outside the range is refused, never changed.",
        options: vec![
            pick(ui, "Number", &kind, NUMBER_KINDS)?,
            pick(ui, "Access", &access, ACCESS)?,
            switch("Step buttons", &stepper),
            switch("Unit", &unit),
        ],
        result: Some(label("bench-result", result)),
        fill: false,
    }
    .show(
        state,
        move |_, options| described("delay", options.show(&whole, &decimal)),
        NumberOptions::code,
    )
}

#[derive(Clone, PartialEq)]
pub(crate) struct DialOptions {
    control: &'static str,
    value: bool,
    unit: bool,
    enabled: bool,
}
const DIALS: Choices = &[
    ("Bakelite", "Knob: Bakelite"),
    ("Orbit", "Knob: Orbit"),
    ("Diode", "Knob: Diode"),
    ("Horizontal", "Slider: horizontal"),
    ("Vertical", "Slider: vertical"),
];
impl DialOptions {
    fn slider(&self) -> bool {
        matches!(self.control, "Horizontal" | "Vertical")
    }
    fn code(&self) -> String {
        let imports = match self.control {
            "Horizontal" | "Vertical" => "",
            "Bakelite" => "use pert_ui_extras::Knob;\n",
            _ => "use pert_ui_extras::{Knob, KnobVariant};\n",
        };
        let component = if self.slider() { "Slider" } else { "Knob" };
        let variant = match self.control {
            "Bakelite" | "Horizontal" => String::new(),
            "Vertical" => "    .orientation(Orientation::Vertical)".to_owned(),
            face => format!("    .variant(KnobVariant::{face})"),
        };
        Source::new(format!(
            "{imports}let (level, host) = ui.parameter(
    ParameterId::new(1, 1, \"level\")?,
    ParameterSpec::new(\"Level\", 0.0, 100.0, 50.0)?,
)?;
let control = {component}::new(level)"
        ))
        .when(!self.slider(), "    .diameter(Length::from(112))")
        .when(!variant.is_empty(), variant)
        .when(self.value, "    .show_value(true)")
        .when(self.unit, "    .unit(\"%\")")
        .when(!self.enabled, "    .disabled()")
        .end("level")
            + ";
// The application keeps the host for as long as the control is used.
(control, host)"
    }
    fn show(&self, level: &Parameter<f32>) -> Element {
        macro_rules! finish {
            ($control:expr) => {{
                let mut control = $control;
                if self.value {
                    control = control.show_value(true);
                }
                if self.unit {
                    control = control.unit("%");
                }
                if !self.enabled {
                    control = control.disabled();
                }
                control.key("level")
            }};
        }
        let level = level.clone();
        match self.control {
            "Horizontal" => finish!(Slider::new(level)),
            "Vertical" => finish!(Slider::new(level).orientation(Orientation::Vertical)),
            "Orbit" => finish!(
                Knob::new(level)
                    .diameter(Length::from(112))
                    .variant(KnobVariant::Orbit)
            ),
            "Diode" => finish!(
                Knob::new(level)
                    .diameter(Length::from(112))
                    .variant(KnobVariant::Diode)
            ),
            _ => finish!(Knob::new(level).diameter(Length::from(112))),
        }
    }
    #[cfg(all(test, feature = "native"))]
    fn all() -> Vec<Self> {
        let mut all = Vec::new();
        for (control, _) in DIALS {
            for [value, unit] in SWITCHES {
                for enabled in [true, false] {
                    all.push(Self {
                        control,
                        value,
                        unit,
                        enabled,
                    });
                }
            }
        }
        all
    }
}

pub(crate) fn dial(ui: &mut Runtime) -> Result<Element, crate::GalleryError> {
    let control = ui.signal("Bakelite");
    let (value, unit, enabled) = (ui.signal(true), ui.signal(true), ui.signal(true));
    let (level, host) = ui.parameter(
        ParameterId::new(9, 1, "bench-level")?,
        ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
    )?;
    let state = ReadSignal::combine(
        (&control, &value, &unit, &enabled),
        |(control, value, unit, enabled)| DialOptions {
            control,
            value: *value,
            unit: *unit,
            enabled: *enabled,
        },
    )?;
    let result = level.snapshot().map(|level| match level.preview {
        Some(preview) => format!("Saved {:.1}, dragging to {preview:.1}.", level.base),
        None => format!("Saved {:.1}.", level.base),
    })?;
    // The parameter lives as long as the workbench that shows it.
    let host = Rc::new(host);
    Ok(Bench {
        key: "bench-dial",
        title: "Build a knob or slider",
        about: "Both edit a parameter: a value with a range and a default that the application owns. While you drag it has a preview; releasing saves, Escape takes it back and a double-click restores the default.",
        options: vec![
            pick(ui, "Control", &control, DIALS)?,
            switch("Show the value", &value),
            switch("Unit", &unit),
            switch("Enabled", &enabled),
        ],
        result: Some(label("bench-result", result)),
        fill: false,
    }
    .show(
        state,
        move |_, options| {
            let _alive = &host;
            options.show(&level)
        },
        DialOptions::code,
    )?)
}

#[derive(Clone, PartialEq)]
pub(crate) struct ProgressOptions {
    status: &'static str,
    done: i64,
}
const STATUSES: Choices = &[
    ("Idle", "Not started"),
    ("Indeterminate", "Working, extent unknown"),
    ("Determinate", "Working, extent known"),
    ("Succeeded", "Succeeded"),
    ("Failed", "Failed on the way"),
    ("Cancelled", "Cancelled on the way"),
];
impl ProgressOptions {
    fn code(&self) -> String {
        let done = format!("ProgressStatus::of({}, 8)", self.done);
        let status = match self.status {
            "Determinate" => done,
            "Failed" | "Cancelled" => {
                format!("ProgressStatus::{}({done}.fraction())", self.status)
            }
            status => format!("ProgressStatus::{status}"),
        };
        format!(
            "let status = ui.signal({status});\nProgressBar::bound(&status)\n    .key(\"export\")\n    .with_label(\"Export\")"
        )
    }
    fn show(&self) -> Element {
        ProgressBar::new(self.status())
            .key("export")
            .with_label("Export")
    }
    fn status(&self) -> ProgressStatus {
        let total = 8;
        let done = ProgressStatus::of(u64::try_from(self.done).unwrap_or(0), total);
        match self.status {
            "Indeterminate" => ProgressStatus::Indeterminate,
            "Determinate" => done,
            "Succeeded" => ProgressStatus::Succeeded,
            "Failed" => ProgressStatus::Failed(done.fraction()),
            "Cancelled" => ProgressStatus::Cancelled(done.fraction()),
            _ => ProgressStatus::Idle,
        }
    }
    #[cfg(all(test, feature = "native"))]
    fn all() -> Vec<Self> {
        let mut all = Vec::new();
        for (status, _) in STATUSES {
            all.extend((0..=8).map(|done| Self { status, done }));
        }
        all
    }
}

pub(crate) fn progress(ui: &Runtime) -> Result<Element, RuntimeError> {
    let status = ui.signal("Determinate");
    let done = ui.signal(3_i64);
    let state = ReadSignal::combine((&status, &done), |(status, done)| ProgressOptions {
        status,
        done: *done,
    })?;
    Bench {
        key: "bench-progress",
        title: "Build a progress bar",
        about: "The application publishes a status and the bar follows it. Only work of unknown extent moves by itself.",
        options: vec![
            pick(ui, "Status", &status, STATUSES)?,
            choose(
                "Steps done of 8",
                IntegerInput::new(&done)
                    .range(0, 8)?
                    .stepper(true)
                    .key("control"),
            ),
        ],
        result: None,
        fill: false,
    }
    .show(
        state,
        |_, options| options.show(),
        ProgressOptions::code,
    )
}

#[derive(Clone, PartialEq)]
pub(crate) struct LabelOptions {
    style: &'static str,
    color: &'static str,
    overflow: &'static str,
}
const STYLES: Choices = &[
    ("Body", "Body"),
    ("Heading", "Heading"),
    ("Caption", "Caption"),
    ("Monospace", "Monospace"),
    ("Micro", "Micro"),
];
const COLORS: Choices = &[
    ("OnSurface", "Ordinary"),
    ("Muted", "Muted"),
    ("Success", "Success"),
    ("Warning", "Warning"),
    ("Error", "Error"),
];
const OVERFLOWS: Choices = &[
    ("Wrap", "Wrap"),
    ("Ellipsis", "End…"),
    ("MiddleEllipsis", "Mid…dle"),
];
const SENTENCE: &str = "The quick brown fox jumps over the lazy dog and keeps running.";
impl LabelOptions {
    fn code(&self) -> String {
        let text = Source::new(format!("let text = Label::new(\n    {SENTENCE:?},\n)"))
            .when(
                self.style != "Body",
                format!(".style(TextStyle::{})", self.style),
            )
            .when(
                self.color != "OnSurface",
                format!(".color_role(ColorRole::{})", self.color),
            )
            .when(
                self.overflow != "Wrap",
                format!(".overflow(TextOverflow::{})", self.overflow),
            )
            .0;
        format!(
            "{text};
// Narrower than the text, so that its overflow shows, and outlined.
let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
Container::new(text.key(\"message\"))
    .size_limits(narrow)
    .border_role(ColorRole::Outline)
    .key(\"narrow\")"
        )
    }
    fn show(&self) -> Result<Element, RuntimeError> {
        let style = match self.style {
            "Heading" => TextStyle::Heading,
            "Caption" => TextStyle::Caption,
            "Monospace" => TextStyle::Monospace,
            "Micro" => TextStyle::Micro,
            _ => TextStyle::Body,
        };
        let color = match self.color {
            "Muted" => ColorRole::Muted,
            "Success" => ColorRole::Success,
            "Warning" => ColorRole::Warning,
            "Error" => ColorRole::Error,
            _ => ColorRole::OnSurface,
        };
        let overflow = match self.overflow {
            "Ellipsis" => TextOverflow::Ellipsis,
            "MiddleEllipsis" => TextOverflow::MiddleEllipsis,
            _ => TextOverflow::Wrap,
        };
        let text = Label::new(SENTENCE)
            .style(style)
            .color_role(color)
            .overflow(overflow)
            .key("message");
        // Narrower than the text, so that its overflow shows, and outlined.
        let narrow = SizeLimits::new(Size::ZERO, Constraints::new(Some(230.0), None)?)?;
        Ok(Container::new(text)
            .size_limits(narrow)
            .border_role(ColorRole::Outline)
            .key("narrow"))
    }
    #[cfg(all(test, feature = "native"))]
    fn all() -> Vec<Self> {
        let mut all = Vec::new();
        for (style, _) in STYLES {
            for (color, _) in COLORS {
                for (overflow, _) in OVERFLOWS {
                    all.push(Self {
                        style,
                        color,
                        overflow,
                    });
                }
            }
        }
        all
    }
}

pub(crate) fn text_label(ui: &Runtime) -> Result<Element, RuntimeError> {
    let (style, color) = (ui.signal("Body"), ui.signal("OnSurface"));
    let overflow = ui.signal("Wrap");
    let state = ReadSignal::combine((&style, &color, &overflow), |(style, color, overflow)| {
        LabelOptions {
            style,
            color,
            overflow,
        }
    })?;
    Bench {
        key: "bench-label",
        title: "Build a label",
        about: "Styles and colors are roles of the theme, so a label follows the theme, the density and the zoom.",
        options: vec![
            pick(ui, "Style", &style, STYLES)?,
            pick(ui, "Color", &color, COLORS)?,
            pick(ui, "Overflow", &overflow, OVERFLOWS)?,
        ],
        result: None,
        fill: false,
    }
    .show(
        state,
        |_, options| described("narrow", options.show()),
        LabelOptions::code,
    )
}

#[derive(Clone, PartialEq)]
pub(crate) struct FlowOptions {
    container: &'static str,
    justify: &'static str,
    align: &'static str,
    grow: bool,
    gap: &'static str,
}
const FLOWS: Choices = &[("Row", "Row"), ("Column", "Column"), ("Wrap", "Wrap")];
const JUSTIFY: Choices = &[
    ("Start", "Start"),
    ("Center", "Center"),
    ("End", "End"),
    ("SpaceBetween", "Space between"),
];
const ALIGN: Choices = &[
    ("default", "The container's default"),
    ("Start", "Start"),
    ("Center", "Center"),
    ("End", "End"),
    ("Stretch", "Stretch"),
];
const GAPS: Choices = &[("theme", "Theme"), ("0", "None"), ("24", "24")];
impl FlowOptions {
    fn flexes(&self) -> bool {
        self.container != "Wrap"
    }
    fn code(&self) -> String {
        let grow = if self.grow && self.flexes() {
            ".with_grow(1)"
        } else {
            ""
        };
        let more = if self.flexes() {
            ""
        } else {
            "    tile(\"four\", \"Four\"),
    tile(\"five\", \"Five\"),
    tile(\"six\", \"Six\"),
    tile(\"seven\", \"Seven\"),
"
        };
        let items = Source::new(format!(
            "{TILE}
let items = {}::new([
    tile(\"one\", \"One\"),
    tile(\"two\", \"Two\"){grow},
    tile(\"three\", \"Three\"),
{more}])",
            self.container
        ))
        .when(self.gap != "theme", format!(".gap({})", self.gap))
        .when(
            self.flexes() && self.justify != "Start",
            format!(".justify(Justify::{})", self.justify),
        )
        .when(
            self.flexes() && self.align != "default",
            format!(".align(Align::{})", self.align),
        )
        .0;
        format!(
            "{items};
Container::new(items.key(\"items\"))
    .size_limits(SizeLimits::at_least(Size::from([0, 220])))
    .key(\"area\")"
        )
    }
    fn show(&self) -> Element {
        let mut two = tile("two", "Two");
        if self.grow && self.flexes() {
            two = two.with_grow(1);
        }
        let mut items = vec![tile("one", "One"), two, tile("three", "Three")];
        if !self.flexes() {
            items.extend([
                tile("four", "Four"),
                tile("five", "Five"),
                tile("six", "Six"),
                tile("seven", "Seven"),
            ]);
        }
        let justify = match self.justify {
            "Center" => Justify::Center,
            "End" => Justify::End,
            "SpaceBetween" => Justify::SpaceBetween,
            _ => Justify::Start,
        };
        let align = match self.align {
            "Start" => Some(Align::Start),
            "Center" => Some(Align::Center),
            "End" => Some(Align::End),
            "Stretch" => Some(Align::Stretch),
            _ => None,
        };
        let gap = match self.gap {
            "0" => Spacing::from(0),
            "24" => Spacing::from(24),
            _ => Spacing::from(MetricRole::ItemGap),
        };
        macro_rules! flex {
            ($container:ident) => {{
                let mut container = $container::new(items).gap(gap).justify(justify);
                if let Some(align) = align {
                    container = container.align(align);
                }
                container.key("items")
            }};
        }
        let items = match self.container {
            "Row" => flex!(Row),
            "Column" => flex!(Column),
            _ => Wrap::new(items).gap(gap).key("items"),
        };
        Container::new(items)
            .size_limits(SizeLimits::at_least(Size::from([0, 220])))
            .key("area")
    }
    #[cfg(all(test, feature = "native"))]
    fn all() -> Vec<Self> {
        let mut all = Vec::new();
        for (container, _) in FLOWS {
            let plain = Self {
                container,
                justify: "Start",
                align: "default",
                grow: false,
                gap: "theme",
            };
            // The gap is apart from the rest, and only the flexing containers
            // have more options.
            for (gap, _) in GAPS {
                all.push(Self {
                    gap,
                    ..plain.clone()
                });
            }
            if !plain.flexes() {
                continue;
            }
            for (justify, _) in JUSTIFY {
                for (align, _) in ALIGN {
                    for grow in [false, true] {
                        all.push(Self {
                            justify,
                            align,
                            grow,
                            ..plain.clone()
                        });
                    }
                }
            }
        }
        all
    }
}

pub(crate) fn flow(ui: &Runtime) -> Result<Element, RuntimeError> {
    let (container, justify) = (ui.signal("Row"), ui.signal("Start"));
    let (align, gap) = (ui.signal("default"), ui.signal("theme"));
    let grow = ui.signal(false);
    let state = ReadSignal::combine(
        (&container, &justify, &align, &grow, &gap),
        |(container, justify, align, grow, gap)| FlowOptions {
            container,
            justify,
            align,
            grow: *grow,
            gap,
        },
    )?;
    Bench {
        key: "bench-flow",
        title: "Build a layout",
        about: "Row and Column place children along a line. Justify says where along it when space is left, Align says where across it, and a growing child takes what is left. Wrap breaks lines and has neither.",
        options: vec![
            pick(ui, "Container", &container, FLOWS)?,
            pick(ui, "Justify", &justify, JUSTIFY)?,
            pick(ui, "Align", &align, ALIGN)?,
            pick(ui, "Gap", &gap, GAPS)?,
            switch("Let Two grow", &grow),
        ],
        result: Some(Label::new("Green shows unused space. Gold marks the distance between tiles.").style(TextStyle::Caption).key("guide-help")),
        fill: true,
    }
    .show(state, |cx, options| options.show().map_children(|items| {
        let guide = match options.container {
            "Column" => Guide::Column,
            "Wrap" => Guide::Wrap,
            _ => Guide::Row,
        };
        guide.around(cx, items)
    }), FlowOptions::code)
}

#[derive(Clone, PartialEq)]
pub(crate) struct SplitOptions {
    axis: &'static str,
    sizing: &'static str,
    locked: bool,
}
const AXES: Choices = &[("LeftRight", "Side by side"), ("TopBottom", "Stacked")];
const SIZINGS: Choices = &[
    ("equal", "Equal shares"),
    ("ratio", "30 % to the first"),
    ("first", "First is 120"),
    ("second", "Second is 120"),
    ("content", "First fits its content"),
];
impl SplitOptions {
    fn code(&self) -> String {
        let sizing = match self.sizing {
            "ratio" => ".sizing(SplitSizing::ratio(0.3)?)",
            "first" => ".sizing(SplitSizing::first(120.into()))",
            "second" => ".sizing(SplitSizing::second(120.into()))",
            "content" => ".sizing(SplitSizing::CONTENT_FIRST)",
            _ => "",
        };
        let panes = Source::new(format!(
            "{TILE}
let panes = SplitPane::new(
    SplitAxis::{},
    tile(\"first\", \"First\"),
    tile(\"second\", \"Second\"),
)",
            self.axis
        ))
        .when(!sizing.is_empty(), sizing)
        .when(self.locked, ".locked()")
        .0;
        format!(
            "{panes};
Container::new(panes.key(\"panes\"))
    .preferred_size(Size::from([480, 220]))
    .key(\"area\")"
        )
    }
    fn axis(&self) -> SplitAxis {
        match self.axis {
            "TopBottom" => SplitAxis::TopBottom,
            _ => SplitAxis::LeftRight,
        }
    }
    fn show(&self) -> Result<Element, RuntimeError> {
        let axis = self.axis();
        let sizing = match self.sizing {
            "ratio" => SplitSizing::ratio(0.3)?,
            "first" => SplitSizing::first(120.into()),
            "second" => SplitSizing::second(120.into()),
            "content" => SplitSizing::CONTENT_FIRST,
            _ => SplitSizing::EQUAL,
        };
        let mut split =
            SplitPane::new(axis, tile("first", "First"), tile("second", "Second")).sizing(sizing);
        if self.locked {
            split = split.locked();
        }
        Ok(Container::new(split.key("panes"))
            .preferred_size(Size::from([480, 220]))
            .key("area"))
    }
    #[cfg(all(test, feature = "native"))]
    fn all() -> Vec<Self> {
        let mut all = Vec::new();
        for (axis, _) in AXES {
            for (sizing, _) in SIZINGS {
                for locked in [false, true] {
                    all.push(Self {
                        axis,
                        sizing,
                        locked,
                    });
                }
            }
        }
        all
    }
}

pub(crate) fn split(ui: &Runtime) -> Result<Element, RuntimeError> {
    let (axis, sizing) = (ui.signal("LeftRight"), ui.signal("equal"));
    let locked = ui.signal(false);
    let state = ReadSignal::combine((&axis, &sizing, &locked), |(axis, sizing, locked)| {
        SplitOptions {
            axis,
            sizing,
            locked: *locked,
        }
    })?;
    Bench {
        key: "bench-split",
        title: "Build a split",
        about: "The sizing rule decides where the divider starts and which pane keeps its size when the window is resized. Dragging the divider replaces it.",
        options: vec![
            pick(ui, "Direction", &axis, AXES)?,
            pick(ui, "Sizing", &sizing, SIZINGS)?,
            switch("Locked", &locked),
        ],
        result: Some(Label::new("Gold marks the minimum size of each pane. Drag the divider to either limit.").style(TextStyle::Caption).key("guide-help")),
        fill: true,
    }
    .show(
        state,
        |cx, options| described("panes", options.show().map(|area| area.map_children(|panes| {
            Guide::Split(options.axis()).around(cx, panes)
        }))),
        SplitOptions::code,
    )
}

/// A workbench's code and what it shows, for one combination of its options.
#[cfg(all(test, feature = "native"))]
pub(crate) struct Recipe {
    pub(crate) name: String,
    pub(crate) code: String,
    /// Make the previews that show this code, with signals and parameters of
    /// their own. Options without an effect on each other share their code.
    pub(crate) previews: Vec<Preview>,
}
#[cfg(all(test, feature = "native"))]
type Preview = Box<dyn Fn(&mut Runtime) -> Result<Element, crate::GalleryError>>;

/// Every workbench's recipes: the combinations of its options. A layout's gap,
/// which nothing else depends on, is only combined with the defaults.
#[cfg(all(test, feature = "native"))]
pub(crate) fn recipes() -> Vec<Recipe> {
    fn named<T: Clone + 'static>(
        name: &str,
        all: Vec<T>,
        code: fn(&T) -> String,
        preview: fn(&T, &mut Runtime) -> Result<Element, crate::GalleryError>,
    ) -> Vec<Recipe> {
        let mut recipes: Vec<Recipe> = Vec::new();
        for options in all {
            let code = code(&options);
            let show: Preview = Box::new(move |ui| preview(&options, ui));
            match recipes.iter_mut().find(|recipe| recipe.code == code) {
                Some(recipe) => recipe.previews.push(show),
                None => recipes.push(Recipe {
                    name: format!("{name}_{}", recipes.len()),
                    code,
                    previews: vec![show],
                }),
            }
        }
        recipes
    }
    let mut all = named(
        "button",
        ButtonOptions::all(),
        ButtonOptions::code,
        |options, ui| Ok(options.show(&ui.signal(0))),
    );
    all.extend(named(
        "on_off",
        OnOffOptions::all(),
        OnOffOptions::code,
        |options, ui| Ok(options.show(&ui.signal(true))),
    ));
    all.extend(named(
        "choice",
        ChoiceOptions::all(),
        ChoiceOptions::code,
        |options, ui| Ok(options.show(ui, &ui.signal("sine"))?),
    ));
    all.extend(named(
        "text",
        TextOptions::all(),
        TextOptions::code,
        |options, ui| Ok(options.show(&ui.signal(String::new()))),
    ));
    all.extend(named(
        "number",
        NumberOptions::all(),
        NumberOptions::code,
        |options, ui| Ok(options.show(&ui.signal(2), &ui.signal(2.5))?),
    ));
    all.extend(named(
        "dial",
        DialOptions::all(),
        DialOptions::code,
        |options, ui| {
            let (level, host) = ui.parameter(
                ParameterId::new(1, 1, "level")?,
                ParameterSpec::new("Level", 0.0, 100.0, 50.0)?,
            )?;
            ui.keep_alive(host);
            Ok(options.show(&level))
        },
    ));
    all.extend(named(
        "progress",
        ProgressOptions::all(),
        ProgressOptions::code,
        |options, _| Ok(options.show()),
    ));
    all.extend(named(
        "label",
        LabelOptions::all(),
        LabelOptions::code,
        |options, _| Ok(options.show()?),
    ));
    all.extend(named(
        "flow",
        FlowOptions::all(),
        FlowOptions::code,
        |options, _| Ok(options.show()),
    ));
    all.extend(named(
        "split",
        SplitOptions::all(),
        SplitOptions::code,
        |options, _| Ok(options.show()?),
    ));
    all
}
