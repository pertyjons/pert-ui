//! Every control with a one-line caption ends it in an ellipsis where it is
//! too narrow, keeps the full text as its name, and leaves text that fits alone.
use pert_ui::{component::*, testing::Driver, *};
use std::{cell::RefCell, rc::Rc};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

const LONG: &str = "Combined Note and Modulation";
const OTHER: &str = "Another long choice here";

fn choices(text: &str) -> [Choice<u8>; 2] {
    [Choice::new(1, text), Choice::new(2, OTHER)]
}
/// The controls that draw their text on one line in a width they are given.
const CONTROLS: [&str; 17] = [
    "button",
    "button with icons",
    "button with a rich icon",
    "link",
    "toggle",
    "checkbox",
    "radio",
    "segmented",
    "inline choice",
    "chip",
    "removable chip",
    "menu",
    "select",
    "inline select",
    "inline text",
    "breadcrumb",
    "label",
];
fn control(ui: &mut Runtime, name: &str, text: &str) -> TestResult<Element> {
    if name == "inline slider" {
        let id = ParameterId::new(1, 1, "amount")?;
        let spec = ParameterSpec::new("Amount", 0.0, 1.0, 0.5)?;
        let (parameter, _host) = ui.parameter(id, spec)?;
        return Ok(InlineSlider::new(parameter).label(text).key("control"));
    }
    let ui = &*ui;
    let press = |_: &mut EventContext| Ok(());
    let on = || ui.signal(true);
    let chosen = || ui.signal(1_u8);
    Ok(match name {
        "button" => Button::new(text, press).key("control"),
        "button with icons" => Button::new(text, press)
            .leading_icon(Icon::Check)
            .trailing_icon(Icon::Undo)
            .key("control"),
        "button with a rich icon" => {
            Button::new(RichText::from(text).leading_icon(Icon::Check), press).key("control")
        }
        "link" => Link::new(text, press).key("control"),
        "toggle" => Toggle::new(on(), text).key("control"),
        "checkbox" => Checkbox::new(on(), text).key("control"),
        "radio" => RadioGroup::new(chosen(), choices(text))?.key("control"),
        "segmented" => SegmentedControl::new(chosen(), choices(text))?.key("control"),
        "inline choice" => InlineChoice::new(chosen(), choices(text))?.key("control"),
        "chip" => Chip::new(text).key("control"),
        "removable chip" => Chip::removable(text, press).key("control"),
        "menu" => Menu::new(ui, text, vec![MenuItem::new("a", "A", press)])?.key("control"),
        "select" => Select::new(ui, chosen(), choices(text))?.key("control"),
        "inline select" => InlineSelect::new(ui, chosen(), choices(text))?.key("control"),
        "inline text" => InlineText::new(ui.signal(text.to_owned())).key("control"),
        "inline number" => InlineInteger::new(ui.signal(5_i64))
            .label(text)
            .key("control"),
        "inline readout" => InlineReadout::new("5").label(text).key("control"),
        "breadcrumb" => {
            Breadcrumb::new([BreadcrumbSegment::new("a", text)], |_, _| Ok(()))?.key("control")
        }
        _ => Label::new(text)
            .overflow(TextOverflow::Ellipsis)
            .key("control"),
    })
}
/// Mounts `name` at its natural size or in the width given to it.
fn mount(name: &str, width: Option<f32>, scale: f64) -> TestResult<Runtime> {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(width.unwrap_or(900.0), 400.0, scale)?)?;
    let control = control(&mut ui, name, LONG)?;
    let host = match width {
        Some(_) => Column::new([control]).align(Align::Stretch).key("host"),
        None => Row::new([control]).key("host"),
    };
    ui.mount_tree(host)?;
    Driver::new(&mut ui).settle()?;
    Ok(ui)
}
/// Every `truncated` report, and the texts shown in place of a longer one.
fn reports(ui: &Runtime) -> (Vec<bool>, Vec<String>) {
    let (mut truncated, mut shown) = (Vec::new(), Vec::new());
    for component in ui.inspect().components {
        match component.details.properties.get("truncated") {
            Some(InspectValue::Bool(value)) => truncated.push(*value),
            _ => continue,
        }
        match component.details.properties.get("shown") {
            Some(InspectValue::Text(text)) => shown.push(text.clone()),
            Some(InspectValue::List(texts)) => {
                shown.extend(texts.iter().filter_map(|text| match text {
                    InspectValue::Text(text) => Some(text.clone()),
                    _ => None,
                }));
            }
            _ => {}
        }
    }
    (truncated, shown)
}
/// Whether some component has the whole text as its name, value or item.
fn names_the_whole(ui: &Runtime) -> bool {
    ui.inspect().components.into_iter().any(|component| {
        component.details.semantics.is_some_and(|semantics| {
            semantics.name.as_deref() == Some(LONG)
                || matches!(&semantics.value, Some(SemanticValue::Text(text)) if text == LONG)
                || matches!(
                    &semantics.value,
                    Some(SemanticValue::Choice { label, .. }) if label.as_deref() == Some(LONG)
                )
                || semantics
                    .items
                    .iter()
                    .any(|item| item.name.as_deref() == Some(LONG))
        })
    })
}

#[test]
fn a_caption_wider_than_its_control_ends_in_an_ellipsis_and_keeps_its_name() -> TestResult {
    for name in CONTROLS {
        let ui = mount(name, Some(120.0), 1.0)?;
        let (truncated, shown) = reports(&ui);
        assert!(truncated.contains(&true), "{name}: {truncated:?}");
        for text in shown {
            assert!(
                text.strip_suffix('\u{2026}')
                    .is_some_and(|start| [LONG, OTHER].iter().any(|text| text.starts_with(start))),
                "{name} shows {text:?}"
            );
        }
        assert!(names_the_whole(&ui), "{name}");
    }
    Ok(())
}

#[test]
fn a_caption_at_its_natural_size_is_whole_at_every_scale() -> TestResult {
    for name in CONTROLS {
        for scale in [1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 3.0] {
            let (truncated, _) = reports(&mount(name, None, scale)?);
            assert!(!truncated.is_empty(), "{name} reports");
            assert!(!truncated.contains(&true), "{name} at {scale}");
        }
    }
    Ok(())
}

#[test]
fn a_caption_changes_with_its_width_and_source() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(120.0, 100.0, 1.0)?)?;
    let caption = ui.signal(LONG.to_owned());
    let button = Button::new(caption.read_only(), |_| Ok(())).key("control");
    ui.mount_tree(Column::new([button]).align(Align::Stretch).key("host"))?;
    Driver::new(&mut ui).settle()?;
    assert_eq!(reports(&ui).0, [true]);
    ui.set_viewport(Viewport::new(400.0, 100.0, 1.0)?)?;
    Driver::new(&mut ui).settle()?;
    assert_eq!(reports(&ui).0, [false]);
    ui.set_viewport(Viewport::new(120.0, 100.0, 1.0)?)?;
    Driver::new(&mut ui).settle()?;
    caption.set("Short".to_owned())?;
    Driver::new(&mut ui).settle()?;
    assert_eq!(reports(&ui), (vec![false], vec![]));
    Ok(())
}

#[test]
fn a_wrap_shortens_a_caption_wider_than_itself() -> TestResult {
    for name in [
        "button",
        "link",
        "toggle",
        "chip",
        "removable chip",
        "segmented",
        "inline text",
        "inline choice",
        "inline number",
        "inline slider",
        "inline readout",
    ] {
        let mut ui = crate::support::noto_runtime();
        ui.set_viewport(Viewport::new(120.0, 200.0, 1.0)?)?;
        let control = control(&mut ui, name, LONG)?;
        ui.mount_tree(Wrap::new([control]).key("host"))?;
        Driver::new(&mut ui).settle()?;
        let cut = ui
            .inspect()
            .components
            .into_iter()
            .any(|component| component.details.properties.contains_key("label_truncated"));
        assert!(cut || reports(&ui).0.contains(&true), "{name}");
        let control = ui
            .inspect()
            .components
            .into_iter()
            .find(|component| component.key == "control")
            .and_then(|component| component.details.box_model.border_box)
            .ok_or("control")?;
        assert!(control[2] <= 120.0, "{name}: {control:?}");
    }
    Ok(())
}

#[test]
fn an_inline_field_reports_a_shortened_label() -> TestResult {
    for (width, cut) in [(140.0, true), (600.0, false)] {
        let mut ui = crate::support::noto_runtime();
        ui.set_viewport(Viewport::new(width, 200.0, 1.0)?)?;
        let field = InlineInteger::new(ui.signal(5_i64))
            .range(0, 100)?
            .label(LONG);
        ui.mount_tree(
            Column::new([field.key("control")])
                .align(Align::Stretch)
                .key("host"),
        )?;
        Driver::new(&mut ui).settle()?;
        let field = ui
            .inspect()
            .components
            .into_iter()
            .find(|component| component.key == "control")
            .ok_or("control")?;
        assert_eq!(
            field.details.properties.contains_key("label_truncated"),
            cut,
            "{width}"
        );
        let name = field.details.semantics.and_then(|semantics| semantics.name);
        assert_eq!(name.as_deref(), Some(LONG));
    }
    Ok(())
}

#[test]
fn a_label_removed_from_an_inline_field_is_no_longer_reported_as_shortened() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(140.0, 200.0, 1.0)?)?;
    let (labelled, value) = (ui.signal(true), ui.signal(5_i64));
    let field = Dynamic::new(&labelled, move |_, labelled| {
        InlineInteger::new(value.clone())
            .label(if *labelled { LONG } else { "" })
            .key("control")
    });
    ui.mount_tree(
        Column::new([field.key("field")])
            .align(Align::Stretch)
            .key("host"),
    )?;
    let cut = |ui: &Runtime| {
        ui.inspect()
            .components
            .into_iter()
            .any(|component| component.details.properties.contains_key("label_truncated"))
    };
    Driver::new(&mut ui).settle()?;
    assert!(cut(&ui));
    labelled.set(false)?;
    Driver::new(&mut ui).settle()?;
    assert!(!cut(&ui));
    Ok(())
}

#[test]
fn a_segment_keeps_its_label_whole_under_a_wide_icon_gap() -> TestResult {
    let metrics = ThemeMetrics::for_density(Density::Standard)
        .with_metric(MetricRole::ControlPaddingX, 2.into())?
        .with_metric(MetricRole::IconGap, 12.into())?;
    for name in ["segmented", "inline choice"] {
        let mut ui = crate::support::noto_runtime();
        ui.theme().set_metrics(Density::Standard, metrics)?;
        ui.set_viewport(Viewport::new(900.0, 200.0, 1.0)?)?;
        let control = control(&mut ui, name, LONG)?;
        ui.mount_tree(Row::new([control]).key("host"))?;
        Driver::new(&mut ui).settle()?;
        assert_eq!(reports(&ui).0, [false], "{name}");
    }
    Ok(())
}

/// Draws a text in a fixed width and records what it showed.
struct Cell {
    width: f32,
    shown: Rc<RefCell<Vec<(bool, f32)>>>,
}
impl Component for Cell {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        let fitted =
            painter.fitted_text(LONG, self.width, TextStyle::Body, TextOverflow::Ellipsis)?;
        self.shown
            .borrow_mut()
            .push((fitted.is_truncated(), fitted.layout().size().width()));
        let color = painter.color(ColorRole::OnSurface);
        fitted.layout().paint(painter, Point::ZERO, color)
    }
}

#[test]
fn a_painter_fits_text_to_a_width() -> TestResult {
    for (width, cut) in [(100.0, true), (600.0, false)] {
        let mut ui = crate::support::noto_runtime();
        ui.set_viewport(Viewport::new(600.0, 100.0, 1.0)?)?;
        let shown = Rc::new(RefCell::new(Vec::new()));
        ui.mount_tree(Element::new(
            "cell",
            Cell {
                width,
                shown: shown.clone(),
            },
        ))?;
        ui.flush(ui.now())?;
        ui.paint()?;
        let shown = shown.borrow();
        let &(truncated, drawn) = shown.first().ok_or("painted")?;
        assert_eq!(truncated, cut);
        assert!(drawn <= width, "{drawn} in {width}");
    }
    Ok(())
}

struct OneRow;
impl TableItems for OneRow {
    fn len(&self) -> usize {
        1
    }
    fn key(&self, index: usize) -> Option<String> {
        (index == 0).then(|| "row".into())
    }
    fn cell(&self, _: usize, _: &str) -> Option<Element> {
        Some(Label::new("cell").key("text"))
    }
}

#[test]
fn a_table_and_a_list_of_options_report_their_shortened_texts() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(150.0, 200.0, 1.0)?)?;
    let state = TableController::new(
        &ui,
        ListSelection::new(&ui, SelectionMode::Single),
        [
            TableColumn::new("a", LONG).width(60.into()),
            TableColumn::new("b", "B").width(60.into()),
        ],
        TableSource::new(OneRow),
    )?;
    let table = Table::new(&state, 24.0)?;
    ui.mount_tree(table.key("control"))?;
    Driver::new(&mut ui).settle()?;
    let (truncated, shown) = reports(&ui);
    assert!(truncated.contains(&true), "{truncated:?}");
    assert!(shown.iter().any(|text| text.starts_with("Co")), "{shown:?}");

    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(120.0, 200.0, 1.0)?)?;
    let select = control(&mut ui, "select", LONG)?;
    let host = Column::new([select]).align(Align::Stretch).key("host");
    let root = ui.mount_tree(host)?;
    Driver::new(&mut ui).settle()?;
    let bounds = ui.bounds(&root)?.ok_or("bounds")?;
    crate::support::click_at(&mut ui, Point::new(bounds.x() + 20.0, bounds.y() + 10.0)?);
    Driver::new(&mut ui).settle()?;
    let (_, shown) = reports(&ui);
    assert!(
        shown.iter().any(|text| text.starts_with("Ano")),
        "the other option is in the open list only: {shown:?}"
    );
    Ok(())
}

#[test]
fn a_long_inline_value_is_hit_where_it_is_shown_and_reported_when_cut() -> TestResult {
    let mount = |width: f32| -> TestResult<(Runtime, WidgetId)> {
        let mut ui = crate::support::noto_runtime();
        ui.set_viewport(Viewport::new(width, 100.0, 1.0)?)?;
        let field = InlineReadout::new("123456789012345").width_hint("0");
        let host = Column::new([field.key("control")]).align(Align::Stretch);
        let root = ui.mount_tree(host.key("host"))?;
        // Without painting: input can arrive before the next frame.
        ui.flush(ui.now())?;
        Ok((ui, root))
    };
    let (mut ui, root) = mount(400.0)?;
    assert_eq!(reports(&ui).0, [false]);
    let field = ui.find(&root, &["control"])?.ok_or("control")?;
    let bounds = ui.bounds(&field)?.ok_or("bounds")?;
    // Near the start of the digits, far outside the reserved width.
    let start = Point::new(bounds.x() + bounds.width() - 100.0, bounds.center().y())?;
    crate::support::click_at(&mut ui, start);
    Driver::new(&mut ui).settle()?;
    let editing = ui.inspect().components.into_iter().any(|component| {
        component.details.properties.get("text_editing") == Some(&InspectValue::Bool(true))
    });
    assert!(editing);

    let (ui, _) = mount(60.0)?;
    let (truncated, shown) = reports(&ui);
    assert_eq!(truncated, [true]);
    assert!(
        shown[0].starts_with("12") && shown[0].ends_with('\u{2026}'),
        "{shown:?}"
    );
    Ok(())
}

#[test]
fn a_placeholder_is_not_reported_as_a_shortened_value() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(60.0, 100.0, 1.0)?)?;
    let field = InlineText::new(ui.signal(String::new())).placeholder(LONG);
    let host = Column::new([field.key("control")]).align(Align::Stretch);
    ui.mount_tree(host.key("host"))?;
    Driver::new(&mut ui).settle()?;
    assert_eq!(reports(&ui).0, [false]);
    Ok(())
}

#[test]
fn a_changed_inline_value_is_measured_before_it_is_painted() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(60.0, 100.0, 1.0)?)?;
    let value = ui.signal("1".to_owned());
    let field = InlineReadout::new(value.read_only()).width_hint("0");
    let host = Column::new([field.key("control")]).align(Align::Stretch);
    ui.mount_tree(host.key("host"))?;
    for (text, cut) in [("1", false), ("123456789012345", true), ("2", false)] {
        value.set(text.to_owned())?;
        ui.flush(ui.now())?;
        assert_eq!(reports(&ui).0, [cut], "{text}");
    }
    Ok(())
}

#[test]
fn a_long_unit_leaves_room_for_the_value_and_its_editor() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(60.0, 100.0, 1.0)?)?;
    let field = InlineReadout::new("4").unit("milliseconds");
    let host = Column::new([field.key("control")]).align(Align::Stretch);
    ui.mount_tree(host.key("host"))?;
    Driver::new(&mut ui).settle()?;
    assert_eq!(reports(&ui).0, [false], "the value itself is whole");
    for key in [KeyCode::Tab, KeyCode::F2] {
        crate::support::press(&mut ui, key);
        Driver::new(&mut ui).settle()?;
    }
    let editor = ui
        .inspect()
        .components
        .into_iter()
        .find(|component| component.focused)
        .and_then(|component| component.details.box_model.border_box)
        .ok_or("editor")?;
    assert!(editor[2] >= 10.0, "{editor:?}");
    Ok(())
}

#[test]
fn a_toggle_with_two_letters_stays_within_its_offer() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(12.0, 100.0, 1.0)?)?;
    let toggle = InlineToggle::new(ui.signal(true), "Write").glyph("WW");
    let root = ui.mount_tree(Wrap::new([toggle.key("control")]).key("host"))?;
    Driver::new(&mut ui).settle()?;
    let toggle = ui.find(&root, &["control"])?.ok_or("control")?;
    assert_eq!(ui.bounds(&toggle)?.ok_or("bounds")?.width(), 12.0);
    Ok(())
}

#[test]
fn a_wider_value_with_as_many_characters_is_measured_before_it_is_painted() -> TestResult {
    let accents = "e\u{301}".repeat(4);
    for (hint, narrow, style) in [
        ("iiiiiiii", "iiiiiiii", TextStyle::Body),
        ("eeee", accents.as_str(), TextStyle::Monospace),
    ] {
        let mut ui = crate::support::noto_runtime();
        ui.set_viewport(Viewport::new(60.0, 100.0, 1.0)?)?;
        let value = ui.signal(narrow.to_owned());
        let field = InlineReadout::new(value.read_only())
            .width_hint(hint)
            .style(style);
        let host = Column::new([field.key("control")]).align(Align::Stretch);
        ui.mount_tree(host.key("host"))?;
        ui.flush(ui.now())?;
        assert_eq!(reports(&ui).0, [false], "{hint}");
        value.set("WWWWWWWW".to_owned())?;
        ui.flush(ui.now())?;
        assert_eq!(reports(&ui).0, [true], "{hint}");
    }
    Ok(())
}

#[test]
fn a_caption_beyond_the_raster_limit_is_shortened_without_failing_the_flush() -> TestResult {
    let long = "W".repeat(2000);
    let inline = ["inline slider", "inline number", "inline readout"];
    for name in CONTROLS.into_iter().chain(inline) {
        for parent in ["wrap", "column", "row"] {
            let mut ui = crate::support::noto_runtime();
            ui.set_viewport(Viewport::new(120.0, 400.0, 1.0)?)?;
            let control = control(&mut ui, name, &long)?;
            let host = match parent {
                "wrap" => Wrap::new([control]).key("host"),
                "row" => Row::new([control.with_grow(1)]).key("host"),
                _ => Column::new([control]).align(Align::Stretch).key("host"),
            };
            let host = ui.mount_tree(host)?;
            let case = format!("{name} in a {parent}");
            Driver::new(&mut ui)
                .settle()
                .map_err(|error| format!("{case}: {error}"))?;
            let shown = reports(&ui).1;
            let cut = shown.iter().any(|text| text.starts_with('W'));
            // A row that keeps its value leaves a caption no room at all.
            assert!(cut || inline.contains(&name), "{case}: {shown:?}");
            let bounds = ui
                .bounds(&crate::support::widget(&ui, &host, "control"))?
                .unwrap();
            assert!(bounds.x() + bounds.width() <= 120.5, "{case}: {bounds:?}");
        }
    }
    Ok(())
}

#[test]
fn lists_with_a_text_beyond_the_raster_limit_open_with_it_shortened() -> TestResult {
    let long = "W".repeat(2000);
    let opened = |name: &str, element: Element, mut ui: Runtime| -> TestResult {
        let host = ui.mount_tree(Column::new([element]).key("host"))?;
        let anchor = crate::support::widget(&ui, &host, "control");
        let mut driver = Driver::new(&mut ui);
        driver.settle()?;
        driver
            .click(&anchor)
            .and_then(|()| driver.settle())
            .map_err(|error| format!("{name}: {error}"))?;
        let list = ui.inspect().components.into_iter().any(|component| {
            let shown = component.details.properties.get("shown");
            matches!(shown, Some(InspectValue::List(texts)) if !texts.is_empty())
        });
        assert!(list, "{name}");
        Ok(())
    };
    let runtime = || -> TestResult<Runtime> {
        let ui = crate::support::noto_runtime();
        ui.set_viewport(Viewport::new(400.0, 400.0, 1.0)?)?;
        Ok(ui)
    };
    let ui = runtime()?;
    let item = MenuItem::new("a", &*long, |_| Ok(()));
    let menu = Menu::new(&ui, "Menu", vec![item])?.key("control");
    opened("menu", menu, ui)?;
    let ui = runtime()?;
    let choices = [Choice::new(1_u8, "One"), Choice::new(2, &*long)];
    let select = Select::new(&ui, ui.signal(1), choices)?.key("control");
    opened("select", select, ui)?;
    let ui = runtime()?;
    let choices = [Choice::new(1_u8, "One"), Choice::new(2, &*long)];
    let select = InlineSelect::new(&ui, ui.signal(1), choices)?.key("control");
    opened("inline select", select, ui)?;
    let ui = runtime()?;
    let icon = Choice::new(2, &*long).trailing_icon(Icon::Undo);
    let choices = [Choice::new(1_u8, "One"), icon];
    let select = Select::new(&ui, ui.signal(1), choices)?.key("control");
    opened("select with an icon", select, ui)
}

/// Content that keeps its layout otherwise, and titles that are never shortened.
#[test]
fn other_lines_beyond_the_raster_limit_do_not_fail_the_flush() -> TestResult {
    let long = "W".repeat(2000);
    let press = |_: &mut EventContext| Ok(());
    let button = |text: RichText| Button::new(text, press).key("button");
    let styled = TextSpan::new(&*long).color_role(ColorRole::Error);
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(400.0, 400.0, 1.0)?)?;
    let item = MenuItem::submenu("a", &*long, vec![MenuItem::new("b", "B", press)]);
    let bar = MenuBar::new(&ui, vec![item])?.key("bar");
    let tab = Tab::new("tab", &*long, Label::new("Content").key("content"));
    let suffix = TextField::new(ui.signal(String::new())).suffix(&*long);
    let grid = |label: RichText, overflow| {
        let row = Label::new("Value").key("value");
        let grid = PropertyGrid::new([Property::new("row", label, row)]);
        grid.label_overflow(overflow).key("grid")
    };
    let ellipsis = TextOverflow::Ellipsis;
    let icon = RichText::from(&*long).leading_icon(Icon::Undo);
    let words = "Wide ".repeat(400);
    let section = Section::new("section", &*words, Label::new("In").key("in"));
    let cases = [
        ("styled", button(RichText::new().span(styled.clone()))),
        (
            "two lines",
            button(RichText::from(format!("\n{long}\nmore"))),
        ),
        ("tabs", Tabs::new([tab]).key("tabs")),
        ("suffix", suffix.key("field")),
        (
            "wrapped label",
            grid(RichText::from(&*words), TextOverflow::Wrap),
        ),
        ("plain label", grid(RichText::from(&*long), ellipsis)),
        (
            "styled label",
            grid(RichText::new().span(styled.clone()), ellipsis),
        ),
        ("icon label", grid(icon, ellipsis)),
        ("collapsible", Accordion::new([section]).key("sections")),
        ("menu bar", bar),
    ];
    for (name, element) in cases {
        let root = ui.mount_tree(Row::new([element]).key("host"))?;
        ui.flush(ui.now())
            .map_err(|error| format!("{name}: {error}"))?;
        ui.paint()?;
        ui.unmount(&root)?;
    }
    Ok(())
}

#[test]
fn a_placeholder_beyond_the_raster_limit_is_painted_shortened() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(200.0, 100.0, 1.0)?)?;
    let field = TextField::new(ui.signal(String::new())).placeholder("W".repeat(2000));
    ui.mount_tree(field.key("field"))?;
    ui.flush(ui.now())?;
    ui.paint()?;
    Ok(())
}

/// The lines that are left out show in an ellipsis, also when the first fits.
#[test]
fn a_short_first_line_of_a_refused_caption_ends_in_an_ellipsis() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(400.0, 400.0, 1.0)?)?;
    let caption = format!("\n OK\n{}", "W".repeat(2000));
    let button = Button::new(caption, |_: &mut EventContext| Ok(())).key("button");
    let host = Column::new([button]).align(Align::Start).key("host");
    let root = ui.mount_tree(host)?;
    ui.flush(ui.now())?;
    let mut shown = ui.inspect().components.into_iter();
    let node = shown.find(|node| node.key == "button").ok_or("no button")?;
    let shown = InspectValue::Text(" OK\u{2026}".into());
    assert_eq!(
        node.details.properties["truncated"],
        InspectValue::Bool(true)
    );
    assert_eq!(node.details.properties["shown"], shown);
    let width = ui
        .bounds(&crate::support::widget(&ui, &root, "button"))?
        .ok_or("no bounds")?
        .width();
    assert!(width < 100.0, "{width}");
    Ok(())
}

/// A stripe button shows a title of two lines whole, and cuts one that is too
/// wide to prepare. So does the header of an open tool window.
#[test]
fn a_tool_window_shortens_only_a_title_that_cannot_be_prepared() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(800.0, 600.0, 1.0)?)?;
    let height = |ui: &mut Runtime, title: &str| -> TestResult<f32> {
        let content = Label::new("Files").key("files-body");
        let window = ToolWindow::new("files", title, content)
            .edge(ToolEdge::Bottom)
            .expanded(true);
        let layout = ToolWindowLayout::new(Label::new("Main").key("main"))
            .edge(ToolEdge::Bottom, EdgeMode::Stripe)
            .window(window);
        let root = ui.mount_tree(layout.key("frame"))?;
        ui.flush(ui.now())?;
        ui.paint()?;
        let stripe = crate::support::widget(ui, &root, "stripe-bottom");
        let height = ui.bounds(&stripe)?.ok_or("no bounds")?.height();
        ui.unmount(&root)?;
        Ok(height)
    };
    let one = height(&mut ui, "Build")?;
    assert!(height(&mut ui, "Build\nOutput\nLog\nTests")? > one);
    assert_eq!(height(&mut ui, &"W".repeat(2000))?, one);
    Ok(())
}
