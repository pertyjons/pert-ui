//! A press that ends without a release lets go of the pointer: whatever made
//! the control unavailable, the next control answers the pointer at once and
//! the rest of the old press activates nothing.
use crate::support::{self, frame, widget};
use pert_ui::testing::{Driver, HostIntegration};
use pert_ui::*;
use std::{cell::Cell, rc::Rc};

type TestResult = Result<(), Box<dyn std::error::Error>>;
/// Describes one kind of control. `allowed` restricts it, `changes` counts
/// what it does.
type Describe = fn(&Runtime, &Values, Permission, Rc<Cell<u32>>) -> Element;

struct Values {
    on: Signal<bool>,
    choice: Signal<u8>,
    several: Signal<Vec<u8>>,
}

fn counted(changes: Rc<Cell<u32>>) -> impl FnMut(&mut EventContext) -> Result<(), RuntimeError> {
    move |_| {
        changes.set(changes.get() + 1);
        Ok(())
    }
}
fn choices() -> [Choice<u8>; 2] {
    [Choice::new(1, "One"), Choice::new(2, "Two")]
}

fn controls() -> Vec<(&'static str, Describe)> {
    vec![
        ("button", |_, _, allowed, changes| {
            Element::new(
                "control",
                Button::new("Act", counted(changes)).enabled(allowed),
            )
        }),
        ("link", |_, _, allowed, changes| {
            Element::new(
                "control",
                Link::new("Act", counted(changes)).enabled(allowed),
            )
        }),
        ("swatch", |_, _, allowed, changes| {
            Element::new(
                "control",
                ColorSwatch::new(Color::WHITE)
                    .on_activate(counted(changes))
                    .enabled(allowed),
            )
        }),
        ("checkbox", |_, values, allowed, _| {
            Element::new(
                "control",
                Checkbox::new(values.on.clone(), "On").enabled(allowed),
            )
        }),
        ("toggle", |_, values, allowed, _| {
            Element::new(
                "control",
                Toggle::new(values.on.clone(), "On").enabled(allowed),
            )
        }),
        ("inline toggle", |_, values, allowed, _| {
            Element::new(
                "control",
                InlineToggle::new(values.on.clone(), "On").enabled(allowed),
            )
        }),
        ("radio group", |_, values, allowed, _| {
            Element::new(
                "control",
                RadioGroup::new(values.choice.clone(), choices())
                    .expect("distinct")
                    .enabled(allowed),
            )
        }),
        ("segmented control", |_, values, allowed, _| {
            Element::new(
                "control",
                SegmentedControl::new(values.choice.clone(), choices())
                    .expect("distinct")
                    .enabled(allowed),
            )
        }),
        ("select", |ui, values, allowed, _| {
            Element::new(
                "control",
                Select::new(ui, values.choice.clone(), choices())
                    .expect("distinct")
                    .enabled(allowed),
            )
        }),
        ("chip", |_, _, allowed, changes| {
            Element::new(
                "control",
                Chip::removable("", counted(changes)).enabled(allowed),
            )
        }),
        ("multi-select", |ui, values, allowed, _| {
            Element::new(
                "control",
                MultiSelect::new(ui, values.several.clone(), choices())
                    .expect("distinct")
                    .enabled(allowed),
            )
        }),
    ]
}

/// Presses each control, ends the press with `end`, and checks that the
/// button beside it can be clicked while the primary button is still held on
/// the first one.
fn check(
    end: impl Fn(&mut Runtime, &WidgetId, &Signal<bool>, Vec<Element>) -> Result<(), RuntimeError>,
) -> TestResult {
    for (name, describe) in controls() {
        let mut ui = support::noto_runtime();
        ui.set_viewport(Viewport::new(600.0, 400.0, 1.0)?)?;
        let values = Values {
            on: ui.signal(false),
            choice: ui.signal(1),
            several: ui.signal(Vec::new()),
        };
        let allowed = ui.signal(true);
        let changes = Rc::new(Cell::new(0));
        let clicks = Rc::new(Cell::new(0));
        let other = |clicks: &Rc<Cell<u32>>| {
            Element::new("other", Button::new("Other", counted(clicks.clone())))
        };
        let described = describe(&ui, &values, Permission::from(&allowed), changes.clone());
        let root = ui.mount_tree(Element::new(
            "root",
            Column::new([described, other(&clicks)]),
        ))?;
        frame(&mut ui);
        let children = ui.children(&root)?;
        let bounds = ui.bounds(&children[0])?.ok_or("control bounds")?;
        // The remove button of a chip without text fills its trailing end.
        let start = if name == "chip" {
            Point::new(bounds.x() + bounds.width() - 8.0, bounds.center().y())?
        } else {
            Point::new(bounds.x() + 8.0, bounds.y() + 8.0)?
        };
        Driver::new(&mut ui).pointer(start, PointerKind::Move)?;
        Driver::new(&mut ui).pointer(start, PointerKind::Press(PointerButton::Primary))?;

        assert!(
            ui.interaction_state().pointer_captured,
            "{name} was not pressed"
        );
        let disabled = describe(&ui, &values, false.into(), changes.clone());
        end(&mut ui, &root, &allowed, vec![disabled, other(&clicks)])?;
        frame(&mut ui);

        assert!(
            !ui.interaction_state().pointer_captured,
            "{name} kept the pointer"
        );
        let beside = ui.bounds(&children[1])?.ok_or("button bounds")?.center();
        Driver::new(&mut ui).click_at(beside)?;
        assert_eq!(clicks.get(), 1, "{name} kept the click");
        assert_eq!(changes.get(), 0, "{name} acted");
        assert!(!values.on.get()?, "{name} toggled");
        assert_eq!(values.choice.get()?, 1, "{name} chose");
    }
    Ok(())
}

#[test]
fn a_description_that_disables_a_pressed_control_releases_the_pointer() -> TestResult {
    check(|ui, root, _, disabled| ui.reconcile_children(root, disabled))
}

#[test]
fn a_denied_permission_releases_the_pointer_of_a_pressed_control() -> TestResult {
    check(|_, _, allowed, _| allowed.set(false))
}

/// Opens a list whose options come from a signal, presses its first row and
/// describes the control again with `next`. Returns whether the row kept the
/// pointer. `first` is a property that the
/// row has, or the list that draws it.
fn describe_again_under_a_press(
    describe: impl Fn(&Runtime, &Values, ReadSignal<Vec<Choice<u8>>>) -> Element,
    first: &str,
    next: Vec<Choice<u8>>,
) -> Result<bool, Box<dyn std::error::Error>> {
    let mut ui = support::noto_runtime();
    ui.set_viewport(Viewport::new(600.0, 400.0, 1.0)?)?;
    let values = Values {
        on: ui.signal(false),
        choice: ui.signal(1),
        several: ui.signal(Vec::new()),
    };
    let options = ui.signal(choices().to_vec());
    let next = ui.signal(next);
    let root = ui.mount_tree(Element::new(
        "root",
        Column::new([describe(&ui, &values, options.read_only())]),
    ))?;
    frame(&mut ui);
    let anchor = ui.bounds(&ui.children(&root)?[0])?.ok_or("anchor")?;
    Driver::new(&mut ui).click_at(anchor.center())?;
    frame(&mut ui);
    // A multi-select's rows are components; a select's list draws its own.
    let key = ui
        .inspect()
        .components
        .into_iter()
        .find(|part| part.details.properties.contains_key(first))
        .ok_or("row")?
        .key;
    let bounds = ui.bounds(&widget(&ui, &root, &key))?.ok_or("row bounds")?;
    let at = Point::new(bounds.x() + 20.0, bounds.y() + 12.0)?;
    Driver::new(&mut ui).pointer(at, PointerKind::Move)?;
    Driver::new(&mut ui).pointer(at, PointerKind::Press(PointerButton::Primary))?;
    assert!(ui.interaction_state().pointer_captured, "not pressed");
    ui.reconcile_children(&root, vec![describe(&ui, &values, next.read_only())])?;
    frame(&mut ui);
    Ok(ui.interaction_state().pointer_captured)
}
fn multi_select(ui: &Runtime, values: &Values, options: ReadSignal<Vec<Choice<u8>>>) -> Element {
    Element::new(
        "control",
        MultiSelect::bound(ui, values.several.clone(), options),
    )
}
fn select(ui: &Runtime, values: &Values, options: ReadSignal<Vec<Choice<u8>>>) -> Element {
    Element::new("control", Select::bound(ui, values.choice.clone(), options))
}

#[test]
fn a_row_disabled_under_a_press_releases_the_pointer() -> TestResult {
    let disabled = || vec![Choice::new(1, "One").disabled(), Choice::new(2, "Two")];
    let kept = describe_again_under_a_press(multi_select, "checked", disabled())?;
    assert!(!kept, "multi-select");
    let kept = describe_again_under_a_press(select, "options", disabled())?;
    assert!(!kept, "select");
    Ok(())
}
