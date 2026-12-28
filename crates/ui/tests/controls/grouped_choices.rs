//! Grouped choices: a dropdown's headings and dividers, how a closed dropdown
//! names and reports a grouped choice, keyboard and pointer choice past headings, an
//! inline dropdown over a bound list that regroups, blank group labels,
//! revealing rows and paging past headings, and groups from a choice
//! parameter.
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
    let mut ui = crate::support::noto_runtime();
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
    // The value keeps the option's label and names its group beside it, so
    // two choices labelled "Out" stay distinct without reading the items.
    let anchor = driver.semantics(&control)?;
    assert_eq!(anchor.items[3].group.as_deref(), Some("LFO 1"));
    assert_eq!(
        anchor.value,
        Some(SemanticValue::Choice {
            selected: Some(3),
            count: 5,
            label: Some("Out".into()),
            group: Some("LFO 1".into()),
        })
    );
    // The open list's value follows the highlight the same way.
    driver.click(&control)?;
    let list = driver.semantics(&options)?;
    assert!(matches!(
        list.value,
        Some(SemanticValue::Choice { selected: Some(3), group: Some(ref group), .. })
            if group == "LFO 1"
    ));
    driver.key(KeyCode::Home)?;
    let list = driver.semantics(&options)?;
    assert!(matches!(
        list.value,
        Some(SemanticValue::Choice {
            selected: Some(0),
            group: None,
            ..
        })
    ));
    driver.key(KeyCode::Escape)?;
    Ok(())
}

#[test]
fn an_inline_dropdown_heads_groups_and_reserves_the_widest_grouped_name() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    let value = ui.signal("none");
    let choices = ui.signal(sources().collect::<Vec<_>>());
    let control = InlineSelect::bound(&ui, value.clone(), choices.read_only()).label("From");
    let select = mount(&mut ui, control)?;
    let mut driver = Driver::new(&mut ui);
    driver.settle()?;
    let control = driver.exposed_part(&select, "control")?;
    let options = driver.exposed_part(&select, "options")?;
    let width = |driver: &Driver<'_>| -> TestResult<f32> {
        Ok(driver
            .runtime()
            .bounds(&control)?
            .ok_or("anchor laid out")?
            .values()[2])
    };
    let closed = width(&driver)?;
    assert!(closed < 400.0, "the inline anchor keeps its own width");
    driver.click(&control)?;
    let items = driver.semantics(&options)?.items;
    let groups: Vec<_> = items.iter().map(|item| item.group.as_deref()).collect();
    assert_eq!(
        groups,
        [None, Some("Macros"), Some("Macros"), Some("LFO 1"), None]
    );
    let heading = gap(&items, 0, 1)?;
    assert!(heading > 10.0, "heading band {heading}");
    assert_eq!(gap(&items, 2, 3)?, heading);

    // Choosing the longest grouped name neither widens nor moves the anchor.
    driver.click_item(&options, 2)?;
    assert_eq!(value.get()?, "m2");
    assert_eq!(
        anchor_text(driver.runtime(), &control)?,
        "Macros \u{203a} Macro 2"
    );
    assert_eq!(width(&driver)?, closed);

    // A bound list that drops its groups while open loses its headings, and
    // the closed anchor names the choice by its own label.
    driver.click(&control)?;
    choices.set(vec![
        Choice::new("none", "None"),
        Choice::new("m2", "Macro 2"),
    ])?;
    driver.settle()?;
    let items = driver.semantics(&options)?.items;
    assert!(items.iter().all(|item| item.group.is_none()));
    assert_eq!(gap(&items, 0, 1)?, 0.0, "the heading band is gone");
    driver.key(KeyCode::Escape)?;
    assert_eq!(anchor_text(driver.runtime(), &control)?, "Macro 2");
    Ok(())
}

#[test]
fn a_blank_group_label_is_no_group() -> TestResult {
    let blank = ChoiceGroup::new(" \t", [Choice::new(1, "One")])
        .into_iter()
        .next()
        .ok_or("one choice")?;
    assert_eq!(blank.group(), None);
    let mut ui = crate::support::noto_runtime();
    let value = ui.signal(0);
    let choices = [Choice::new(0, "Zero")]
        .into_iter()
        .chain(ChoiceGroup::new("  ", [Choice::new(1, "One")]));
    let control = Select::new(&ui, value, choices)?;
    let select = mount(&mut ui, control)?;
    let mut driver = Driver::new(&mut ui);
    driver.settle()?;
    let control = driver.exposed_part(&select, "control")?;
    let options = driver.exposed_part(&select, "options")?;
    driver.click(&control)?;
    let items = driver.semantics(&options)?.items;
    assert_eq!(items[1].group, None);
    assert_eq!(gap(&items, 0, 1)?, 0.0, "no heading band");
    Ok(())
}

#[test]
fn a_selection_below_many_headings_is_revealed_when_the_list_opens() -> TestResult {
    let mut ui = crate::support::noto_runtime();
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
    // Home scrolls back to the top with the first group's heading in view.
    driver.key(KeyCode::Home)?;
    let items = driver.semantics(&options)?.items;
    let heading = gap(&items, 3, 4)?;
    let first = items[0].bounds.ok_or("first row visible")?;
    assert!(
        first[1] >= list[1] + heading - 0.01,
        "the first heading is visible: row at {} in a list at {}",
        first[1],
        list[1]
    );
    // Pressing End from the top reaches the same row, so the scroll range
    // counts every heading band.
    driver.key(KeyCode::End)?;
    let items = driver.semantics(&options)?.items;
    assert_eq!(items.last().and_then(|item| item.bounds), last.bounds);
    // Moving up onto a group's first row brings its heading into view.
    while !driver.semantics(&options)?.items[4].selected {
        driver.key(KeyCode::ArrowUp)?;
    }
    let row = driver.semantics(&options)?.items[4]
        .bounds
        .ok_or("row 4 visible")?;
    assert!(
        row[1] >= list[1] + heading - 0.01,
        "Module 2's heading is visible: row at {} in a list at {}",
        row[1],
        list[1]
    );
    Ok(())
}

#[test]
fn paging_steps_by_the_rows_visible_between_headings() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    let modules = (1..=6).map(|module| {
        ChoiceGroup::new(
            format!("Module {module}"),
            (1..=4).map(move |output| Choice::new(module * 10 + output, format!("Out {output}"))),
        )
    });
    let value = ui.signal(11);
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
    // A whole row's height, from the list as it opens.
    let whole = driver
        .semantics(&options)?
        .items
        .iter()
        .filter_map(|item| item.bounds)
        .map(|[.., height]| height)
        .fold(0.0_f32, f32::max);
    // A wheel scroll of a little more than a row cuts the first row.
    // Bounds are clipped to the list, so a cut row reports less than a whole
    // row's height and does not count as visible.
    let over = Point::new(list[0] + list[2] / 2.0, list[1] + 2.0)?;
    driver
        .runtime_mut()
        .pointer_input(PointerEvent::new(over, PointerKind::Move))?;
    driver.runtime_mut().pointer_input(PointerEvent::new(
        over,
        PointerKind::Scroll(Point::new(0.0, 40.0)?),
    ))?;
    driver.settle()?;
    let inside = |bounds: Option<[f32; 4]>| {
        bounds.is_some_and(|[_, top, _, height]| {
            height >= whole - 0.01
                && top >= list[1] - 0.01
                && top + height <= list[1] + list[3] + 0.01
        })
    };
    let items = driver.semantics(&options)?.items;
    assert!(
        items.iter().any(|item| item
            .bounds
            .is_some_and(|[.., height]| height < whole - 0.01)),
        "the scroll cuts a row at an edge of the list"
    );
    let visible = items.iter().filter(|item| inside(item.bounds)).count();
    assert!(
        visible > 1 && visible < items.len(),
        "{visible} rows visible"
    );
    let from = items
        .iter()
        .position(|item| item.selected)
        .ok_or("a highlighted row")?;
    // PageDown moves by the rows wholly in view, not by rows the headings
    // pushed out of view or the rows the edges cut.
    driver.key(KeyCode::PageDown)?;
    let items = driver.semantics(&options)?.items;
    let highlighted = items.iter().position(|item| item.selected);
    assert_eq!(highlighted, Some(from + visible));
    Ok(())
}

#[test]
fn a_choice_parameter_takes_its_groups_from_the_specification() -> TestResult {
    let mut ui = crate::support::noto_runtime();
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

    // A replaced specification regroups the open list's rows and renames the
    // closed anchor's choice.
    driver.click(&control)?;
    host.replace_spec(ParameterSpec::choices(
        "From",
        [option("none", "None")?, option("lfo1-out", "LFO 1 out")?],
        ChoiceId::new("none")?,
    )?)?;
    driver.settle()?;
    let items = driver.semantics(&options)?.items;
    let groups: Vec<_> = items.iter().map(|item| item.group.as_deref()).collect();
    assert_eq!(groups, [None, None]);
    assert_eq!(gap(&items, 0, 1)?, 0.0, "the heading band is gone");
    assert_eq!(anchor_text(driver.runtime(), &control)?, "LFO 1 out");
    Ok(())
}

/// Opens a 30-option dropdown whose options in `disabled` are disabled,
/// highlighting the first; returns the driver's runtime, the list and the
/// number of rows wholly in view.
fn open_long_list(ui: &mut Runtime, disabled: &[usize]) -> TestResult<(WidgetId, WidgetId, usize)> {
    let choices = (0..30_usize).map(|index| {
        let choice = Choice::new(index, format!("Row {index}"));
        if disabled.contains(&index) {
            choice.disabled()
        } else {
            choice
        }
    });
    let control = Select::new(ui, ui.signal(0_usize), choices)?;
    let select = mount(ui, control)?;
    let mut driver = Driver::new(ui);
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
    let whole = items[0].bounds.ok_or("first row visible")?[3];
    let visible = items
        .iter()
        .filter(|item| {
            item.bounds.is_some_and(|[_, top, _, height]| {
                height >= whole - 0.01 && top + height <= list[1] + list[3] + 0.01
            })
        })
        .count();
    Ok((select, options, visible))
}

#[test]
fn paging_counts_disabled_rows_and_lands_on_an_enabled_one() -> TestResult {
    // Disabled rows inside the page are stepped over, not counted twice.
    let mut ui = crate::support::noto_runtime();
    let (_, options, visible) = open_long_list(&mut ui, &[1, 2])?;
    assert!(visible > 3, "{visible} rows visible");
    let mut driver = Driver::new(&mut ui);
    driver.key(KeyCode::PageDown)?;
    let highlighted = driver
        .semantics(&options)?
        .items
        .iter()
        .position(|item| item.selected);
    assert_eq!(highlighted, Some(visible), "one page below the first row");

    // A disabled row at the end of the page gives way to the next one.
    let mut ui = crate::support::noto_runtime();
    let (_, options, again) = open_long_list(&mut ui, &[1, 2, visible])?;
    assert_eq!(again, visible);
    let mut driver = Driver::new(&mut ui);
    driver.key(KeyCode::PageDown)?;
    let items = driver.semantics(&options)?.items;
    let highlighted = items.iter().position(|item| item.selected);
    assert_eq!(highlighted, Some(visible + 1));
    // PageUp from there passes back over the disabled rows to the first.
    driver.key(KeyCode::PageUp)?;
    let items = driver.semantics(&options)?.items;
    let highlighted = items.iter().position(|item| item.selected);
    assert_eq!(highlighted, Some(0));
    Ok(())
}

#[test]
fn an_option_rectangle_leaves_out_the_scrollbar_lane() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    // A lane wider than half the list puts the middle of a full-width row
    // over the bar.
    let density = ui.theme().density()?;
    ui.theme().set_metrics(
        density,
        ThemeMetrics::for_density(density)
            .with_metric(MetricRole::ScrollbarLane, Length::from(50))?,
    )?;
    let (select, options, _) = open_long_list(&mut ui, &[])?;
    let mut driver = Driver::new(&mut ui);
    let list = driver
        .runtime()
        .bounds(&options)?
        .ok_or("list laid out")?
        .values();
    assert!(
        list[2] < 100.0,
        "the lane is wider than half of {}",
        list[2]
    );
    let lane = list[0] + list[2] - 50.0;
    let row = driver.semantics(&options)?.items[2]
        .bounds
        .ok_or("row 2 visible")?;
    assert!(
        row[0] + row[2] <= lane + 0.01,
        "row ends at {} before the lane at {lane}",
        row[0] + row[2]
    );
    // Clicking the row's rectangle therefore chooses it.
    driver.click_item(&options, 2)?;
    let control = driver.exposed_part(&select, "control")?;
    assert_eq!(anchor_text(driver.runtime(), &control)?, "Row 2");
    Ok(())
}

#[test]
fn a_narrow_dropdown_with_a_wrapped_group_shows_one_chevron() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(400.0, 400.0, 1.0)?)?;
    // The group's first line is too long for the anchor; its second line,
    // the label and the caption's own chevron are short.
    let choices = ChoiceGroup::new(
        "A group heading far longer than the dropdown\nB",
        [Choice::new(1, "x")],
    );
    let control = Select::new(&ui, ui.signal(1), choices)?;
    let root = ui.mount_tree(Element::new(
        "root",
        Column::new([Element::new(
            "narrow",
            Container::new(Element::new("control", control))
                .limits(Size::ZERO, Some(Size::new(120.0, 200.0)?))?,
        )]),
    ))?;
    ui.flush(std::time::Duration::ZERO)?;
    let select = ui.find(&root, &["narrow", "control"])?.ok_or("select")?;
    let anchor = ui.find_exposed_part(&select, "control")?.ok_or("anchor")?;
    let bounds = ui.bounds(&anchor)?.ok_or("anchor laid out")?;
    let scene = ui.paint()?;
    // Text and icons in the anchor, with their paint.
    let masks: Vec<_> = scene
        .commands()
        .iter()
        .filter_map(|command| match command {
            DrawCommand::DrawMask {
                rect, clip, paint, ..
            } => {
                let visible = clip.map_or(*rect, |clip| rect.intersection(clip));
                let centre = visible.center();
                (visible.width() > 0.0 && visible.height() > 0.0 && bounds.contains(centre))
                    .then_some((visible, *paint))
            }
            _ => None,
        })
        .collect();
    let (chevron, foreground) = masks
        .iter()
        .max_by(|a, b| a.0.x().total_cmp(&b.0.x()))
        .cloned()
        .ok_or("the trailing chevron")?;
    assert!(chevron.x() + chevron.width() > bounds.x() + bounds.width() - 20.0);
    // The caption is one text; a chevron of its own would be a third.
    let shown = masks
        .iter()
        .filter(|(_, paint)| *paint == foreground)
        .count();
    assert_eq!(shown, 2, "the caption and one chevron among {masks:?}");
    Ok(())
}

/// Muted text is too faint on the fill of a button, more so under the pointer.
#[test]
fn a_framed_dropdown_names_the_group_in_the_color_of_its_value() -> TestResult {
    for inline in [false, true] {
        let mut ui = crate::support::noto_runtime();
        ui.set_viewport(Viewport::new(400.0, 400.0, 1.0)?)?;
        let choices = ChoiceGroup::new("Oscillator", [Choice::new(1, "Out")]);
        let value = ui.signal(1);
        let control = if inline {
            InlineSelect::new(&ui, value, choices)?.key("control")
        } else {
            Select::new(&ui, value, choices)?.key("control")
        };
        ui.mount_tree(Column::new([control]).align(Align::Start).key("root"))?;
        ui.flush(ui.now())?;
        let palette = ui.theme().palette(ui.theme().mode()?)?;
        let muted = RecordedPaint::Solid(palette.color(ColorRole::Muted));
        let text = RecordedPaint::Solid(palette.color(ColorRole::OnButton));
        for at in [Point::new(300.0, 300.0)?, Point::new(20.0, 12.0)?] {
            crate::support::pointer_at(&mut ui, at, PointerKind::Move);
            ui.flush(ui.now())?;
            let scene = ui.paint()?;
            let texts = scene.commands().iter().filter_map(|command| match command {
                DrawCommand::DrawMask { paint, .. } => Some(*paint),
                _ => None,
            });
            let texts: Vec<_> = texts.collect();
            assert!(!texts.is_empty());
            assert_eq!(texts.contains(&muted), inline, "{texts:?}");
            let framed = texts.iter().all(|paint| *paint == text);
            assert!(inline || framed, "{texts:?}");
        }
    }
    Ok(())
}

#[test]
fn a_framed_dropdown_ends_a_long_group_in_an_ellipsis() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(160.0, 100.0, 1.0)?)?;
    let choices = ChoiceGroup::new("Low-frequency oscillator", [Choice::new(1, "Out")]);
    let control = Select::new(&ui, ui.signal(1), choices)?.key("control");
    ui.mount_tree(Column::new([control]).align(Align::Stretch).key("root"))?;
    ui.flush(ui.now())?;
    let components = ui.inspect().components.into_iter();
    let shown: Vec<_> = components
        .filter_map(|component| component.details.properties.get("shown").cloned())
        .collect();
    let [InspectValue::Text(shown)] = &*shown else {
        panic!("{shown:?}");
    };
    assert!(
        shown.starts_with("Low-") && shown.ends_with('\u{2026}'),
        "{shown}"
    );
    Ok(())
}
