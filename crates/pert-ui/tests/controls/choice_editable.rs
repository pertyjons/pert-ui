//! The `editable` permission of the choice controls: a signal-bound control
//! made read-only by its own description, with the presentation and rules of
//! a read-only parameter.
use crate::support;
use pert_ui::*;
use std::time::Duration;
use support::{find, press};
type TestResult = Result<(), Box<dyn std::error::Error>>;

/// The control kinds under test, by the order of [`control`].
const KINDS: usize = 8;

/// Where a kind's value lives: the boolean controls toggle `flag`, the
/// others choose in `choice`.
struct Values {
    flag: Signal<bool>,
    choice: Signal<i32>,
}
impl Values {
    fn new(ui: &Runtime) -> Self {
        Self {
            flag: ui.signal(false),
            choice: ui.signal(1),
        }
    }
    /// Whether the kind's value still is what `new` gave it.
    fn untouched(&self, kind: usize) -> Result<bool, RuntimeError> {
        Ok(if kind < 3 {
            !self.flag.get()?
        } else {
            self.choice.get()? == 1
        })
    }
    fn reset(&self) -> Result<(), RuntimeError> {
        self.flag.set(false)?;
        self.choice.set(1)?;
        Ok(())
    }
}

/// One control of `kind`, keyed `control`, restricted by `editable` and
/// `enabled`.
fn control(
    ui: &Runtime,
    kind: usize,
    values: &Values,
    editable: Permission,
    enabled: Permission,
) -> Result<Element, ChoiceError> {
    let choices = || [Choice::new(1, "One"), Choice::new(2, "Two")];
    let flag = values.flag.clone();
    let choice = values.choice.clone();
    Ok(match kind {
        0 => Element::new(
            "control",
            Checkbox::new(flag, "Flag")
                .editable(editable)
                .enabled(enabled),
        ),
        1 => Element::new(
            "control",
            Toggle::new(flag, "Flag")
                .editable(editable)
                .enabled(enabled),
        ),
        2 => Element::new(
            "control",
            InlineToggle::new(flag, "Flag")
                .editable(editable)
                .enabled(enabled),
        ),
        3 => Element::new(
            "control",
            RadioGroup::new(choice, choices())?
                .editable(editable)
                .enabled(enabled),
        ),
        4 => Element::new(
            "control",
            SegmentedControl::new(choice, choices())?
                .editable(editable)
                .enabled(enabled),
        ),
        5 => Element::new(
            "control",
            InlineChoice::new(choice, choices())?
                .editable(editable)
                .enabled(enabled),
        ),
        6 => Element::new(
            "control",
            Select::new(ui, choice, choices())?
                .editable(editable)
                .enabled(enabled),
        ),
        _ => Element::new(
            "control",
            InlineSelect::new(ui, choice, choices())?
                .editable(editable)
                .enabled(enabled),
        ),
    })
}

/// The key of the component that takes focus and reports semantics.
fn target_key(kind: usize) -> &'static str {
    if kind < 6 { "control" } else { "select" }
}

/// Every key a user changes the value with, on the focused control.
fn edit(ui: &mut Runtime, kind: usize) {
    match kind {
        0..=2 => press(ui, KeyCode::Space),
        3..=5 => press(ui, KeyCode::ArrowDown),
        _ => {
            press(ui, KeyCode::ArrowDown);
            press(ui, KeyCode::ArrowDown);
            press(ui, KeyCode::Enter);
        }
    }
}

fn semantics(ui: &Runtime, kind: usize) -> Semantics {
    ui.inspect()
        .components
        .into_iter()
        .find(|component| component.key == target_key(kind))
        .and_then(|component| component.details.semantics)
        .expect("the control reports semantics")
}

fn mounted(
    ui: &mut Runtime,
    element: Element,
    kind: usize,
) -> Result<(WidgetId, WidgetId), Box<dyn std::error::Error>> {
    ui.set_viewport(Viewport::new(400.0, 300.0, 1.0)?)?;
    let root = ui.mount_tree(Element::new("root", Column::new([element])))?;
    ui.flush(Duration::ZERO)?;
    let target = find(ui, &root, target_key(kind)).ok_or("no target")?;
    Ok((root, target))
}

#[test]
fn a_read_only_choice_control_is_a_tab_stop_that_refuses_edits() -> TestResult {
    for kind in 0..KINDS {
        let mut ui = Runtime::new();
        let values = Values::new(&ui);
        let element = control(&ui, kind, &values, false.into(), true.into())?;
        let (_, target) = mounted(&mut ui, element, kind)?;
        ui.focus_next(FocusDirection::Forward)?;
        assert_eq!(ui.focused(), Some(target), "kind {kind}");
        edit(&mut ui, kind);
        assert!(values.untouched(kind)?, "kind {kind}");
        let semantics = semantics(&ui, kind);
        assert!(semantics.read_only && !semantics.disabled, "kind {kind}");
        assert!(semantics.actions.is_empty(), "kind {kind}");
        // A dropdown in that state does not open.
        assert!(
            !ui.inspect()
                .components
                .iter()
                .any(|component| component.key == "options" && component.visible),
            "kind {kind}"
        );
    }
    Ok(())
}

#[test]
fn a_bound_editable_permission_is_followed_at_update() -> TestResult {
    for kind in 0..KINDS {
        let mut ui = Runtime::new();
        let values = Values::new(&ui);
        let allowed = ui.signal(true);
        let element = control(&ui, kind, &values, allowed.read_only().into(), true.into())?;
        let (_, target) = mounted(&mut ui, element, kind)?;
        ui.focus(&target)?;
        edit(&mut ui, kind);
        assert!(!values.untouched(kind)?, "kind {kind} edits while allowed");
        assert!(!semantics(&ui, kind).read_only, "kind {kind}");

        values.reset()?;
        allowed.set(false)?;
        ui.flush(Duration::ZERO)?;
        assert_eq!(
            ui.focused(),
            Some(target.clone()),
            "kind {kind} keeps focus"
        );
        edit(&mut ui, kind);
        assert!(values.untouched(kind)?, "kind {kind} refuses while denied");
        assert!(semantics(&ui, kind).read_only, "kind {kind}");

        allowed.set(true)?;
        ui.flush(Duration::ZERO)?;
        edit(&mut ui, kind);
        assert!(!values.untouched(kind)?, "kind {kind} edits again");
    }
    Ok(())
}

#[test]
fn redescription_replaces_the_editable_permission() -> TestResult {
    for kind in 0..KINDS {
        let mut ui = Runtime::new();
        let values = Values::new(&ui);
        let element = control(&ui, kind, &values, false.into(), true.into())?;
        let (root, target) = mounted(&mut ui, element, kind)?;
        ui.focus(&target)?;
        edit(&mut ui, kind);
        assert!(values.untouched(kind)?, "kind {kind}");

        // A description without the restriction lifts it.
        let next = control(&ui, kind, &values, true.into(), true.into())?;
        ui.reconcile_children(&root, vec![next])?;
        ui.flush(Duration::ZERO)?;
        assert_eq!(find(&ui, &root, target_key(kind)), Some(target.clone()));
        assert!(!semantics(&ui, kind).read_only, "kind {kind}");
        ui.focus(&target)?;
        edit(&mut ui, kind);
        assert!(!values.untouched(kind)?, "kind {kind} edits once lifted");

        // And a fixed denial applies again, in the flush that reconciles.
        values.reset()?;
        let next = control(&ui, kind, &values, false.into(), true.into())?;
        ui.reconcile_children(&root, vec![next])?;
        ui.flush(Duration::ZERO)?;
        assert!(semantics(&ui, kind).read_only, "kind {kind}");
        edit(&mut ui, kind);
        assert!(values.untouched(kind)?, "kind {kind} refuses again");
    }
    Ok(())
}

#[test]
fn a_denied_editable_permission_does_not_lift_disablement() -> TestResult {
    for kind in 0..KINDS {
        let mut ui = Runtime::new();
        let values = Values::new(&ui);
        let element = control(&ui, kind, &values, false.into(), false.into())?;
        let (_, target) = mounted(&mut ui, element, kind)?;
        ui.focus_next(FocusDirection::Forward)?;
        assert_ne!(ui.focused(), Some(target), "kind {kind} takes no focus");
        let semantics = semantics(&ui, kind);
        assert!(semantics.disabled && !semantics.read_only, "kind {kind}");
    }
    Ok(())
}

#[test]
fn revoking_editability_cancels_a_held_press_without_choosing() -> TestResult {
    // The boolean controls arm on press and act on release.
    for kind in 0..3 {
        let mut ui = Runtime::new();
        let values = Values::new(&ui);
        let allowed = ui.signal(true);
        let element = control(&ui, kind, &values, allowed.read_only().into(), true.into())?;
        let (_, target) = mounted(&mut ui, element, kind)?;
        let bounds = ui.bounds(&target)?.ok_or("no bounds")?;
        let point = Point::new(
            bounds.x() + bounds.height() / 2.0,
            bounds.y() + bounds.height() / 2.0,
        )?;
        let down = PointerEvent::new(point, PointerKind::Press(PointerButton::Primary));
        let up = PointerEvent::new(point, PointerKind::Release(PointerButton::Primary));
        ui.pointer_input(PointerEvent::new(point, PointerKind::Move))?;
        ui.pointer_input(down)?;
        allowed.set(false)?;
        ui.flush(Duration::ZERO)?;
        ui.pointer_input(up)?;
        ui.flush(Duration::ZERO)?;
        assert!(values.untouched(kind)?, "kind {kind}: the press is gone");
        // Allowing again does not replay it, and a fresh press works.
        allowed.set(true)?;
        ui.flush(Duration::ZERO)?;
        assert!(values.untouched(kind)?, "kind {kind}: nothing is replayed");
        ui.pointer_input(down)?;
        ui.pointer_input(up)?;
        ui.flush(Duration::ZERO)?;
        assert!(!values.untouched(kind)?, "kind {kind}: a fresh press edits");
    }
    Ok(())
}

#[test]
fn an_open_dropdown_refuses_choices_while_editing_is_denied() -> TestResult {
    for kind in 6..KINDS {
        let mut ui = Runtime::new();
        let values = Values::new(&ui);
        let allowed = ui.signal(true);
        let element = control(&ui, kind, &values, allowed.read_only().into(), true.into())?;
        let (_, target) = mounted(&mut ui, element, kind)?;
        ui.focus(&target)?;
        press(&mut ui, KeyCode::ArrowDown);
        let shown = |ui: &Runtime| {
            ui.inspect()
                .components
                .into_iter()
                .find(|component| component.key == "options" && component.visible)
        };
        assert!(shown(&ui).is_some(), "kind {kind}: the list opened");
        allowed.set(false)?;
        ui.flush(Duration::ZERO)?;
        let list = shown(&ui).ok_or("the list stays open")?;
        let listed = list.details.semantics.ok_or("the list has semantics")?;
        assert!(listed.read_only && !listed.disabled, "kind {kind}");
        assert_eq!(listed.actions, [SemanticAction::Dismiss], "kind {kind}");
        assert!(
            listed.items.iter().all(|item| item.disabled),
            "kind {kind}: its rows are disabled"
        );
        assert_ne!(
            ui.focused(),
            Some(target.clone()),
            "kind {kind}: the list keeps focus"
        );
        assert!(ui.focused().is_some(), "kind {kind}");
        press(&mut ui, KeyCode::ArrowDown);
        press(&mut ui, KeyCode::Enter);
        assert!(values.untouched(kind)?, "kind {kind}: no choice is taken");
        press(&mut ui, KeyCode::Escape);
        assert!(shown(&ui).is_none(), "kind {kind}: Escape still closes");
        assert_eq!(
            ui.focused(),
            Some(target.clone()),
            "kind {kind}: focus returns"
        );
        // A list that is still open when editing is allowed again chooses.
        allowed.set(true)?;
        ui.flush(Duration::ZERO)?;
        press(&mut ui, KeyCode::ArrowDown);
        allowed.set(false)?;
        ui.flush(Duration::ZERO)?;
        allowed.set(true)?;
        ui.flush(Duration::ZERO)?;
        press(&mut ui, KeyCode::ArrowDown);
        press(&mut ui, KeyCode::Enter);
        assert!(
            !values.untouched(kind)?,
            "kind {kind}: the open list chooses"
        );
        assert!(
            shown(&ui).is_none(),
            "kind {kind}: a choice closes the list"
        );
    }
    Ok(())
}

/// A parameter whose specification becomes read-only under an open list
/// keeps that list, as a denied `editable` permission does.
#[test]
fn an_open_dropdown_stays_open_when_its_parameter_becomes_read_only() -> TestResult {
    for inline in [false, true] {
        let mut ui = Runtime::new();
        let one = ChoiceId::new("one")?;
        let spec = || {
            ParameterSpec::choices(
                "Choice",
                [
                    ChoiceOption::new(one.clone(), "One"),
                    ChoiceOption::new(ChoiceId::new("two")?, "Two"),
                ],
                one.clone(),
            )
        };
        let (value, host) = ui.parameter(ParameterId::new(1, 1, "choice")?, spec()?)?;
        let element = if inline {
            Element::new("control", InlineSelect::for_parameter(&ui, value.clone()))
        } else {
            Element::new("control", Select::for_parameter(&ui, value.clone()))
        };
        let (_, target) = mounted(&mut ui, element, 6)?;
        ui.focus(&target)?;
        press(&mut ui, KeyCode::ArrowDown);
        host.replace_spec(spec()?.read_only())?;
        ui.flush(Duration::ZERO)?;
        let shown = |ui: &Runtime| {
            ui.inspect()
                .components
                .into_iter()
                .any(|component| component.key == "options" && component.visible)
        };
        assert!(shown(&ui), "inline {inline}: the list stays open");
        press(&mut ui, KeyCode::ArrowDown);
        press(&mut ui, KeyCode::Enter);
        assert_eq!(value.snapshot().get()?.base, one, "inline {inline}");
        press(&mut ui, KeyCode::Escape);
        assert!(!shown(&ui), "inline {inline}: Escape still closes");
        assert_eq!(ui.focused(), Some(target), "inline {inline}");
    }
    Ok(())
}

#[test]
fn a_read_only_parameter_stays_read_only_under_an_allowing_permission() -> TestResult {
    let mut ui = Runtime::new();
    let (value, _host) = ui.parameter(
        ParameterId::new(1, 1, "flag")?,
        ParameterSpec::boolean("Flag", false)?.read_only(),
    )?;
    let element = Element::new(
        "control",
        Checkbox::for_parameter(value.clone()).editable(true),
    );
    let (_, target) = mounted(&mut ui, element, 0)?;
    ui.focus(&target)?;
    press(&mut ui, KeyCode::Space);
    assert!(!value.snapshot().get()?.base);
    assert!(semantics(&ui, 0).read_only);
    Ok(())
}

/// Denying `editable` under a held press ends the press and gives the
/// pointer back, so the next press reaches another control: for a fixed
/// denial in a redescription and for a bound one. A press held on a row of
/// an open list is not covered: an outside press dismisses the list whoever
/// holds the pointer, so this observation cannot tell.
#[test]
fn a_denial_under_a_held_press_releases_the_pointer() -> TestResult {
    // A fixed denial, a bound one, and a fixed one that also rebinds the value.
    let cases = (0..KINDS).flat_map(|kind| {
        [
            (kind, true, false),
            (kind, false, false),
            (kind, true, true),
        ]
    });
    for (kind, fixed, rebound) in cases {
        let case = format!("kind {kind}, fixed {fixed}, rebound {rebound}");
        let mut ui = Runtime::new();
        ui.set_viewport(Viewport::new(400.0, 300.0, 1.0)?)?;
        let values = Values::new(&ui);
        let others = Values::new(&ui);
        let allowed = ui.signal(true);
        let clicks = ui.signal(0);
        let other = |clicks: &Signal<i32>| {
            let clicks = clicks.clone();
            Element::new(
                "other",
                Button::new("Other", move |_| clicks.set(clicks.get()? + 1)),
            )
        };
        let editable = |fixed_value: bool| -> Permission {
            if fixed {
                fixed_value.into()
            } else {
                allowed.read_only().into()
            }
        };
        let element = control(&ui, kind, &values, editable(true), true.into())?;
        let root = ui.mount_tree(Element::new("root", Column::new([other(&clicks), element])))?;
        ui.flush(Duration::ZERO)?;
        let target = find(&ui, &root, target_key(kind)).ok_or("no target")?;
        let near_start =
            |ui: &Runtime, id: &WidgetId| -> Result<Point, Box<dyn std::error::Error>> {
                let bounds = ui.bounds(id)?.ok_or("no bounds")?;
                Ok(Point::new(bounds.x() + 12.0, bounds.y() + 12.0)?)
            };
        let held = near_start(&ui, &target)?;
        ui.pointer_input(PointerEvent::new(held, PointerKind::Move))?;
        ui.pointer_input(PointerEvent::new(
            held,
            PointerKind::Press(PointerButton::Primary),
        ))?;
        if fixed {
            let bound = if rebound { &others } else { &values };
            let next = control(&ui, kind, bound, editable(false), true.into())?;
            ui.reconcile_children(&root, vec![other(&clicks), next])?;
        } else {
            allowed.set(false)?;
        }
        ui.flush(Duration::ZERO)?;
        assert!(semantics(&ui, kind).read_only, "{case}");
        // The button is still held; the next press belongs to the button.
        let button = find(&ui, &root, "other").ok_or("no button")?;
        let there = near_start(&ui, &button)?;
        ui.pointer_input(PointerEvent::new(there, PointerKind::Move))?;
        ui.pointer_input(PointerEvent::new(
            there,
            PointerKind::Press(PointerButton::Primary),
        ))?;
        ui.pointer_input(PointerEvent::new(
            there,
            PointerKind::Release(PointerButton::Primary),
        ))?;
        ui.flush(Duration::ZERO)?;
        assert!(values.untouched(kind)?, "{case}: nothing was chosen");
        assert!(others.untouched(kind)?, "{case}: nothing was chosen");
        assert_eq!(clicks.get()?, 1, "{case}: the pointer was released");
    }
    Ok(())
}

/// A description that is read-only from the start refuses input and reports
/// itself before any flush has run its first update.
#[test]
fn a_fixed_denial_applies_before_the_first_update() -> TestResult {
    for kind in 0..KINDS {
        let mut ui = Runtime::new();
        ui.set_viewport(Viewport::new(400.0, 300.0, 1.0)?)?;
        let values = Values::new(&ui);
        let element = control(&ui, kind, &values, false.into(), true.into())?;
        let root = ui.mount_tree(Element::new("root", Column::new([element])))?;
        let semantics = semantics(&ui, kind);
        assert!(semantics.read_only && !semantics.disabled, "kind {kind}");
        let target = find(&ui, &root, target_key(kind)).ok_or("no target")?;
        ui.focus(&target)?;
        edit(&mut ui, kind);
        assert!(values.untouched(kind)?, "kind {kind}");
    }
    Ok(())
}

/// Disablement wins over a read-only description in every part, before any
/// flush has run an update.
#[test]
fn a_disabled_read_only_control_reports_no_read_only_part() -> TestResult {
    for kind in 0..KINDS {
        let mut ui = Runtime::new();
        ui.set_viewport(Viewport::new(400.0, 300.0, 1.0)?)?;
        let values = Values::new(&ui);
        let element = control(&ui, kind, &values, false.into(), false.into())?;
        ui.mount_tree(Element::new("root", Column::new([element])))?;
        for flushed in [false, true] {
            if flushed {
                ui.flush(Duration::ZERO)?;
            }
            let target = semantics(&ui, kind);
            assert!(target.disabled, "kind {kind}, flushed {flushed}");
            for component in ui.inspect().components {
                let Some(part) = component.details.semantics else {
                    continue;
                };
                assert!(
                    !part.read_only,
                    "kind {kind}, flushed {flushed}: {} is read-only",
                    component.key
                );
                assert!(
                    !component.details.validation.interactive,
                    "kind {kind}, flushed {flushed}: {} is interactive",
                    component.key
                );
            }
        }
    }
    Ok(())
}
