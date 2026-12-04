//! Grouped choices: a dropdown's headings and dividers, how a closed dropdown
//! names a grouped choice, keyboard and pointer choice past headings, a
//! revealed selection below headings, and groups from a choice parameter.
use pert_ui::testing::Driver;
use pert_ui::*;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// Mounts `control` in a column of a 400 × 400 window and returns its id.
fn mount(ui: &mut Runtime, control: impl Component + 'static) -> TestResult<WidgetId> {
    ui.set_viewport(Viewport::new(400.0, 400.0, 1.0)?)?;
    let root = ui.mount_tree(Element::new(
        "root",
        Column::new([Element::new("control", control)]),
    ))?;
    Ok(ui.children(&root)?[0].clone())
}
/// The anchor's shown text, as inspection reports it.
fn anchor_text(ui: &Runtime, anchor: &WidgetId) -> TestResult<String> {
    let id = ui.inspection_id(anchor)?;
    let component = ui
        .inspect()
        .components
        .into_iter()
        .find(|component| component.id == id)
        .ok_or("anchor inspected")?;
    match component.details.properties.get("text") {
        Some(InspectValue::Text(text)) => Ok(text.clone()),
        other => Err(format!("anchor text {other:?}").into()),
    }
}
/// The gap between the bottom of row `upper` and the top of row `lower`.
fn gap(items: &[SemanticItem], upper: usize, lower: usize) -> TestResult<f32> {
    let [_, top, _, height] = items[upper].bounds.ok_or("upper row visible")?;
    let [_, below, ..] = items[lower].bounds.ok_or("lower row visible")?;
    Ok(below - (top + height))
}
fn sources() -> impl Iterator<Item = Choice<&'static str>> {
    [Choice::new("none", "None")]
        .into_iter()
        .chain(ChoiceGroup::new(
            "Macros",
            [Choice::new("m1", "Macro 1"), Choice::new("m2", "Macro 2")],
        ))
        .chain(ChoiceGroup::new("LFO 1", [Choice::new("lfo1", "Out")]))
        .chain([Choice::new("off", "Off")])
}

#[test]
fn a_grouped_dropdown_heads_each_group_and_names_the_group_when_closed() -> TestResult {
    let mut ui = Runtime::new();
    let value = ui.signal("none");
    let control = Select::new(&ui, value.clone(), sources())?;
    let select = mount(&mut ui, control)?;
    let mut driver = Driver::new(&mut ui);
    driver.settle()?;
    let control = driver.exposed_part(&select, "control")?;
    let options = driver.exposed_part(&select, "options")?;
    assert_eq!(anchor_text(driver.runtime(), &control)?, "None");
    driver.click(&control)?;
    let items = driver.semantics(&options)?.items;
    let groups: Vec<_> = items.iter().map(|item| item.group.as_deref()).collect();
    assert_eq!(
        groups,
        [None, Some("Macros"), Some("Macros"), Some("LFO 1"), None],
        "headings are bands, not items"
    );
    // A heading takes a band of its own before its group; rows of one group
    // touch, and grouped rows giving way to ungrouped ones get a divider.
    let heading = gap(&items, 0, 1)?;
    assert!(heading > 10.0, "heading band {heading}");
    assert_eq!(gap(&items, 1, 2)?, 0.0);
    assert_eq!(gap(&items, 2, 3)?, heading);
    let divider = gap(&items, 3, 4)?;
    assert!(divider > 0.0 && divider < heading, "divider band {divider}");

    // The keyboard passes over the heading to the group's first row.
    driver.key(KeyCode::ArrowDown)?;
    let items = driver.semantics(&options)?.items;
    assert!(items[1].selected, "Macro 1 highlighted after None");
    driver.key(KeyCode::Enter)?;
    assert_eq!(value.get()?, "m1");
    assert_eq!(
        anchor_text(driver.runtime(), &control)?,
        "Macros \u{203a} Macro 1"
    );

    // The pointer chooses a row under a heading; the anchor names its group.
    driver.click(&control)?;
    driver.click_item(&options, 3)?;
    assert_eq!(value.get()?, "lfo1");
    assert_eq!(
        anchor_text(driver.runtime(), &control)?,
        "LFO 1 \u{203a} Out"
    );
    let anchor = driver.semantics(&control)?;
    assert_eq!(anchor.items[3].group.as_deref(), Some("LFO 1"));
    Ok(())
}

#[test]
fn a_selection_below_many_headings_is_revealed_when_the_list_opens() -> TestResult {
    let mut ui = Runtime::new();
    let modules = (1..=6).map(|module| {
        ChoiceGroup::new(
            format!("Module {module}"),
            (1..=4).map(move |output| Choice::new(module * 10 + output, format!("Out {output}"))),
        )
    });
    let value = ui.signal(64);
    let control = Select::new(&ui, value, modules.flatten())?;
    let select = mount(&mut ui, control)?;
    let mut driver = Driver::new(&mut ui);
    driver.settle()?;
    let control = driver.exposed_part(&select, "control")?;
    let options = driver.exposed_part(&select, "options")?;
    driver.click(&control)?;
    let list = driver
        .runtime()
        .bounds(&options)?
        .ok_or("list laid out")?
        .values();
    let items = driver.semantics(&options)?.items;
    let last = items.last().ok_or("rows")?;
    assert!(last.selected);
    let [_, top, _, height] = last.bounds.ok_or("selected row revealed")?;
    let previous = items[items.len() - 2].bounds.ok_or("row above visible")?;
    assert_eq!(height, previous[3], "the selected row is not clipped");
    assert!(
        top + height <= list[1] + list[3] + 0.01,
        "the whole row is inside the list"
    );
    // Pressing End from the top reaches the same row, so the scroll range
    // counts every heading band.
    driver.key(KeyCode::Home)?;
    driver.key(KeyCode::End)?;
    let items = driver.semantics(&options)?.items;
    assert_eq!(items.last().and_then(|item| item.bounds), last.bounds);
    Ok(())
}

#[test]
fn a_choice_parameter_takes_its_groups_from_the_specification() -> TestResult {
    let mut ui = Runtime::new();
    let option = |id: &str, label: &str| -> TestResult<ChoiceOption> {
        Ok(ChoiceOption::new(ChoiceId::new(id)?, label))
    };
    let none = ChoiceId::new("none")?;
    let spec = ParameterSpec::choices(
        "From",
        [option("none", "None")?]
            .into_iter()
            .chain(ChoiceOptionGroup::new(
                "LFO 1",
                [option("lfo1-out", "Out")?],
            ))
            .chain(ChoiceOptionGroup::new(
                "Envelope 1",
                [option("env1-out", "Out")?],
            )),
        none,
    )?;
    let (from, host) = ui.parameter(ParameterId::new(1, 1, "from")?, spec)?;
    let control = Select::for_parameter(&ui, from.clone());
    let select = mount(&mut ui, control)?;
    let mut driver = Driver::new(&mut ui);
    driver.settle()?;
    let control = driver.exposed_part(&select, "control")?;
    let options = driver.exposed_part(&select, "options")?;
    driver.click(&control)?;
    let groups: Vec<_> = driver
        .semantics(&options)?
        .items
        .into_iter()
        .map(|item| item.group)
        .collect();
    assert_eq!(
        groups,
        [None, Some("LFO 1".into()), Some("Envelope 1".into())]
    );
    driver.click_item(&options, 1)?;
    assert_eq!(from.snapshot().get()?.base.as_str(), "lfo1-out");
    assert_eq!(
        anchor_text(driver.runtime(), &control)?,
        "LFO 1 \u{203a} Out"
    );

    // A replaced specification regroups the open list's rows.
    host.replace_spec(ParameterSpec::choices(
        "From",
        [option("none", "None")?, option("lfo1-out", "LFO 1 out")?],
        ChoiceId::new("none")?,
    )?)?;
    driver.settle()?;
    assert_eq!(anchor_text(driver.runtime(), &control)?, "LFO 1 out");
    Ok(())
}
