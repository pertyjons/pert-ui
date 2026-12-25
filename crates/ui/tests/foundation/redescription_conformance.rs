//! Built-in controls and layouts present a new description like a fresh mount.
use pert_ui::*;

/// Checks that describing `old` again as `new` presents like a fresh `new`.
#[track_caller]
fn conforms(build: impl Fn(&Runtime, bool) -> Element) {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(600.0, 400.0, 1.0).unwrap())
        .unwrap();
    let (old, new, fresh) = (build(&ui, false), build(&ui, true), build(&ui, true));
    if let Err(error) = check_redescription(&mut ui, old, new, fresh) {
        panic!("{error}: {error:?}");
    }
}

fn leaf(text: &str) -> Element {
    Element::new("leaf", Label::new(text))
}

#[test]
fn actions_and_choices_present_a_new_description_like_a_fresh_mount() {
    conforms(|_, new| {
        Element::new(
            "c",
            Button::new(if new { "New" } else { "Old" }, |_| Ok(())),
        )
    });
    conforms(|_, new| {
        let link = Link::new(if new { "New" } else { "Old" }, |_| Ok(()));
        Element::new("c", if new { link.disabled() } else { link })
    });
    conforms(|_, new| Element::new("c", Chip::new(if new { "New" } else { "Old" })));
    let choices = |new: bool| {
        [
            Choice::new(1, "One"),
            Choice::new(2, if new { "Two!" } else { "Two" }),
        ]
    };
    conforms(|ui, new| {
        let value = ui.signal(if new { 2 } else { 1 });
        Element::new("c", RadioGroup::new(value, choices(new)).unwrap())
    });
    conforms(|ui, new| {
        let value = ui.signal(if new { 2 } else { 1 });
        Element::new("c", SegmentedControl::new(value, choices(new)).unwrap())
    });
    conforms(|ui, new| {
        let value = ui.signal(if new { 2 } else { 1 });
        Element::new("c", Select::new(ui, value, choices(new)).unwrap())
    });
    conforms(|ui, new| {
        let value = ui.signal(if new { vec![2] } else { vec![1] });
        Element::new("c", MultiSelect::new(ui, value, choices(new)).unwrap())
    });
    conforms(|ui, new| {
        let menu = Menu::new(
            ui,
            if new { "New" } else { "Old" },
            vec![MenuItem::new("a", "A", |_| Ok(()))],
        )
        .unwrap();
        Element::new("c", menu)
    });
}

#[test]
fn numeric_and_draft_controls_present_a_new_description_like_a_fresh_mount() {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(600.0, 400.0, 1.0).unwrap())
        .unwrap();
    let mut parameter = |id: u128, base: f32| {
        ui.parameter(
            ParameterId::new(1, id, "amount").unwrap(),
            ParameterSpec::new("Amount", 0.0, 100.0, base).unwrap(),
        )
        .unwrap()
        .0
    };
    let (old, new) = (parameter(1, 20.0), parameter(2, 70.0));
    type Build = fn(Parameter<f32>) -> Element;
    let builds: [Build; 3] = [
        |p| Element::new("c", Slider::new(p)),
        |p| Element::new("c", InlineSlider::new(p)),
        |p| Element::new("c", crate::support::drag(p)),
    ];
    for build in builds {
        let checked = check_redescription(
            &mut ui,
            build(old.clone()),
            build(new.clone()),
            build(new.clone()),
        )
        .unwrap_or_else(|error| panic!("{error}: {error:?}"));
        ui.unmount(&checked.root).unwrap();
    }
    conforms(|_, new| {
        let editor = DraftEditor::new(DraftEditorController::<()>::new());
        Element::new(
            "c",
            if new {
                editor.style(TextStyle::Heading)
            } else {
                editor
            },
        )
    });
}

#[test]
fn layouts_present_a_new_description_like_a_fresh_mount() {
    let text = |new: bool| if new { "New" } else { "Old" };
    let gap = |new: bool| Length::from(if new { 8 } else { 2 });
    conforms(|_, new| Element::new("c", Container::new(leaf(text(new)))));
    conforms(|_, new| Element::new("c", Column::new([leaf(text(new))]).gap(gap(new))));
    conforms(|_, new| Element::new("c", Row::new([leaf(text(new))]).gap(gap(new))));
    conforms(|_, new| {
        let tracks = [Track::weighted(1.0).unwrap(), Track::weighted(2.0).unwrap()];
        Element::new("c", Grid::new(tracks, [leaf(text(new))]).unwrap())
    });
}
