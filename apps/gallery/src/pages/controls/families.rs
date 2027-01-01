//! The four parameter families, with an undo log that the page owns.
use crate::gallery::{intro, label, page, section};
use pert_ui::component::*;
use pert_ui::parameter::*;
use pert_ui::prelude::*;
use std::{cell::RefCell, collections::HashMap, rc::Rc};

/// The application side of the parameter-families page: host owners, their
/// delivery monitors and an undo stack fed only by terminal notifications.
struct FamilyHost {
    hosts: HashMap<ParameterId, AnyParameterHost>,
    _monitors: Vec<AnyDeliveryMonitor>,
    undo: Rc<RefCell<Vec<(ParameterId, AnyValue)>>>,
}

/// Four parameter families created from host descriptors, each bound to its
/// standard and inline controls. A synthetic UI-thread host records an undo
/// entry for every committed edit from its terminal sink; "Undo" writes the
/// recorded value back as an authoritative host write.
pub(crate) fn parameter_families(
    ui: &mut Runtime,
    status: &Signal<String>,
) -> Result<Element, crate::GalleryError> {
    let choice = |id: &str, label: &str, help: &str| -> Result<ChoiceOption, ParameterError> {
        Ok(ChoiceOption::new(ChoiceId::new(id)?, label).with_description(help))
    };
    let descriptors = [
        (
            ParameterId::new(3, 1, "cutoff")?,
            AnySpec::from(
                ParameterSpec::new("Cutoff", 20.0, 20_000.0, 1_000.0)?
                    .with_mapping(ParameterMapping::Logarithmic)?,
            ),
        ),
        (
            // A power mapping gives the low end of a range that includes zero
            // more travel, which a logarithmic mapping cannot.
            ParameterId::new(3, 6, "drive")?,
            AnySpec::from(
                ParameterSpec::new("Drive", 0.0, 10.0, 1.0)?
                    .with_mapping(ParameterMapping::Power(PowerExponent::new(2.0)?))?
                    .with_decimals(2)?,
            ),
        ),
        (
            ParameterId::new(3, 2, "voices")?,
            AnySpec::from(ParameterSpec::stepped("Voices", 1, 16, 8)?),
        ),
        (
            ParameterId::new(3, 3, "bypass")?,
            AnySpec::from(ParameterSpec::boolean("Bypass", false)?),
        ),
        (
            ParameterId::new(3, 4, "waveform")?,
            AnySpec::from(ParameterSpec::choices(
                "Waveform",
                [
                    choice("sine", "Sine", "A smooth cycle with a single frequency.")?,
                    choice("saw", "Saw", "A rising ramp with an abrupt return.")?,
                    choice(
                        "square",
                        "Square",
                        "A cycle alternating between two levels.",
                    )?,
                ],
                ChoiceId::new("sine")?,
            )?),
        ),
    ];
    let undo = Rc::new(RefCell::new(Vec::new()));
    let mut hosts = HashMap::new();
    let mut monitors = Vec::new();
    let mut rows = Vec::new();
    for (id, spec) in descriptors {
        let (parameter, host) = ui.parameter_any(id.clone(), spec)?;
        let stack = undo.clone();
        let parameter_id = id.clone();
        monitors.push(host.on_outcome(move |event| {
            // Record application undo for commits only, keyed by the parameter.
            if let EditOutcome::Committed { .. } = event.outcome() {
                stack
                    .borrow_mut()
                    .push((parameter_id.clone(), event.begin_value()));
            }
            Ok(())
        })?);
        rows.push(match parameter {
            AnyParameter::Continuous(parameter)
                if matches!(parameter.spec()?.mapping(), ParameterMapping::Power(_)) =>
            {
                power_card(&parameter)?
            }
            AnyParameter::Continuous(parameter) => logarithmic_card(&parameter)?,
            AnyParameter::Stepped(parameter) => stepped_card(&parameter),
            AnyParameter::Boolean(parameter) => boolean_card(&parameter),
            AnyParameter::Choice(parameter) => choice_card(ui, &parameter),
        });
        hosts.insert(id, host);
    }
    let family = FamilyHost {
        hosts,
        _monitors: monitors,
        undo,
    };
    // Undo sits above the cards, where the page's Try it points, and says
    // what it restored next to it.
    let log = ui.signal("Edit a value, then undo it here.".to_owned());
    let (shown, status) = (log.clone(), status.clone());
    let undo = Element::new(
        "undo",
        Button::new("Undo last edit", move |_| {
            let last = family.undo.borrow_mut().pop();
            let message = match last {
                None => "Nothing to undo.".to_owned(),
                Some((id, value)) => match family.hosts.get(&id) {
                    Some(host) => match host.write_base(value.clone()) {
                        Ok(()) => format!("Undo restored {} to {}.", id.key(), plain(&value)),
                        Err(error) => format!("Undo rejected: {error}"),
                    },
                    None => format!("Undo entry names no parameter: {}.", id.key()),
                },
            };
            status.set(message.clone())?;
            shown.set(message)
        })
        .leading_icon(Icon::Undo),
    );
    rows.insert(
        0,
        Wrap::new([undo, label("undo-log", log.read_only())]).key("undo-row"),
    );
    Ok(page(rows))
}

/// A parameter value as the undo log names it.
fn plain(value: &AnyValue) -> String {
    match value {
        AnyValue::Continuous(value) => format!("{value:.2}"),
        AnyValue::Stepped(value) => value.to_string(),
        AnyValue::Boolean(true) => "on".to_owned(),
        AnyValue::Boolean(false) => "off".to_owned(),
        AnyValue::Choice(choice) => choice.as_str().to_owned(),
    }
}
/// A control under the name it has in code, so that a card reads as a
/// comparison of the controls that edit one parameter.
fn named(kind: &str, control: Element) -> Element {
    Column::new([
        Label::new(kind)
            .style(TextStyle::MonospaceCaption)
            .color_role(ColorRole::Muted)
            .key("kind"),
        control,
    ])
    .key(format!("as-{}", kind.to_lowercase()))
}
/// Where a quarter, half and three quarters of the track land, which shows
/// what the parameter's mapping does.
fn travel(parameter: &Parameter<f32>, unit: &str) -> Result<Element, RuntimeError> {
    let spec = parameter.spec()?;
    let mut at = Vec::new();
    for position in [0.25_f32, 0.5, 0.75] {
        let value = spec.denormalize(NormalizedValue::try_from(position)?);
        at.push(if value >= 100.0 {
            format!("{value:.0}{unit}")
        } else {
            format!("{value:.1}{unit}")
        });
    }
    Ok(label(
        "travel",
        format!(
            "A quarter, half and three quarters along the track: {}.",
            at.join(", ")
        ),
    ))
}
fn power_card(parameter: &Parameter<f32>) -> Result<Element, RuntimeError> {
    Ok(section(
        "power",
        "Continuous (power)",
        [
            intro(
                "family-help",
                "Drive runs from 0 to 10 with a power mapping, which gives the low end more of the track; a logarithmic mapping cannot, since its range may not include zero. It keeps two decimals, which every control saves and shows.",
            ),
            travel(parameter, "")?,
            named(
                "Slider",
                Slider::new(parameter.clone())
                    .show_value(true)
                    .key("slider"),
            ),
            named(
                "InlineSlider",
                InlineSlider::new(parameter.clone())
                    .label("Drive")
                    .key("inline"),
            ),
        ],
    ))
}
fn logarithmic_card(parameter: &Parameter<f32>) -> Result<Element, RuntimeError> {
    Ok(section(
        "continuous",
        "Continuous (logarithmic)",
        [
            intro(
                "family-help",
                "Cutoff runs from 20 Hz to 20 kHz with a logarithmic mapping: equal distances along the track multiply the frequency by the same factor.",
            ),
            travel(parameter, " Hz")?,
            named(
                "Slider",
                Slider::new(parameter.clone())
                    .show_value(true)
                    .unit("Hz")
                    .key("slider"),
            ),
            named(
                "InlineSlider",
                InlineSlider::new(parameter.clone())
                    .label("Cutoff")
                    .unit("Hz")
                    .key("inline"),
            ),
        ],
    ))
}
fn stepped_card(parameter: &Parameter<i64>) -> Element {
    section(
        "stepped",
        "Stepped",
        [
            intro(
                "family-help",
                "Voices takes whole numbers from 1 to 16, and every control steps by one.",
            ),
            named(
                "IntegerInput",
                IntegerInput::for_parameter(parameter.clone()).key("field"),
            ),
            named(
                "InlineInteger",
                InlineInteger::for_parameter(parameter.clone())
                    .label("Voices")
                    .stepper(true)
                    .key("inline"),
            ),
        ],
    )
}
fn boolean_card(parameter: &Parameter<bool>) -> Element {
    section(
        "boolean",
        "Boolean",
        [
            intro(
                "family-help",
                "Bypass is on or off. The inline toggle is the compact form for dense panels and shows an icon, with the name as its tooltip and accessible name.",
            ),
            named(
                "Toggle",
                Toggle::for_parameter(parameter.clone()).key("toggle"),
            ),
            named(
                "Checkbox",
                Checkbox::for_parameter(parameter.clone()).key("checkbox"),
            ),
            named(
                "InlineToggle",
                InlineToggle::for_parameter(parameter.clone())
                    .icon(Icon::Power)
                    .key("inline"),
            ),
        ],
    )
}
fn choice_card(ui: &Runtime, parameter: &Parameter<ChoiceId>) -> Element {
    section(
        "choice",
        "Choice",
        [
            intro(
                "family-help",
                "Waveform is one of three named choices, and each choice carries a description the controls can show.",
            ),
            named(
                "SegmentedControl",
                SegmentedControl::for_parameter(parameter.clone()).key("segments"),
            ),
            named(
                "Select",
                Select::for_parameter(ui, parameter.clone())
                    .key("select")
                    .with_label("Choice"),
            ),
            named(
                "InlineChoice",
                InlineChoice::for_parameter(parameter.clone()).key("inline"),
            ),
        ],
    )
}
