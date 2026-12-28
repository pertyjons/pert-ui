//! A control looks the same under a resting pointer however it became usable
//! there: the pointer is followed while the control is disabled, and a control
//! that lost its press or focus still knows that the pointer rests on it.
use crate::support::{key, noto_runtime, pointer_at, widget};
use pert_ui::testing::Driver;
use pert_ui::testing::HostIntegration;
use pert_ui::*;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

const CONTROLS: [&str; 25] = [
    "button",
    "frameless button",
    "link",
    "toggle",
    "checkbox",
    "inline toggle",
    "inline toggle that is on",
    "radio",
    "segmented",
    "inline choice",
    "removable chip",
    "select",
    "inline select",
    "multi select",
    "color swatch",
    "collapsible",
    "accordion",
    "slider",
    "inline slider",
    "text field",
    "search field",
    "number input",
    "concealed field",
    "split",
    "list",
];

/// A slider is usable while the returned host of its parameter lives.
fn slider(
    ui: &mut Runtime,
    name: &str,
    usable: Permission,
) -> TestResult<(Element, ParameterHost<f32>)> {
    let id = ParameterId::new(1, 1, "amount")?;
    let spec = ParameterSpec::new("Amount", 0.0, 1.0, 0.5)?;
    let (parameter, host) = ui.parameter(id, spec)?;
    let slider = if name == "slider" {
        Slider::new(parameter).enabled(usable).key("control")
    } else {
        InlineSlider::new(parameter).enabled(usable).key("control")
    };
    Ok((slider, host))
}

fn control(ui: &Runtime, name: &str, usable: Permission) -> TestResult<Element> {
    let press = |_: &mut EventContext| Ok(());
    let choices = [Choice::new(1_u8, "One"), Choice::new(2, "Two")];
    let on = ui.signal(true);
    let off = ui.signal(false);
    let chosen = ui.signal(1_u8);
    let text = ui.signal(String::from("text"));
    Ok(match name {
        "button" => Button::new("Press", press).enabled(usable).key("control"),
        "frameless button" => Button::new("Press", press)
            .frameless()
            .enabled(usable)
            .key("control"),
        "link" => Link::new("Go", press).enabled(usable).key("control"),
        "toggle" => Toggle::new(off, "On").enabled(usable).key("control"),
        "checkbox" => Checkbox::new(off, "On").enabled(usable).key("control"),
        "inline toggle" => InlineToggle::new(off, "M").enabled(usable).key("control"),
        "inline toggle that is on" => InlineToggle::new(on, "M").enabled(usable).key("control"),
        "radio" => RadioGroup::new(chosen, choices)?
            .enabled(usable)
            .key("control"),
        "segmented" => SegmentedControl::new(chosen, choices)?
            .enabled(usable)
            .key("control"),
        "inline choice" => InlineChoice::new(chosen, choices)?
            .enabled(usable)
            .key("control"),
        "removable chip" => Chip::removable("Chip", press)
            .enabled(usable)
            .key("control"),
        "select" => Select::new(ui, chosen, choices)?
            .enabled(usable)
            .key("control"),
        "inline select" => InlineSelect::new(ui, chosen, choices)?
            .enabled(usable)
            .key("control"),
        "multi select" => {
            let selected = ui.signal(Vec::<u8>::new());
            MultiSelect::new(ui, selected, choices)?
                .enabled(usable)
                .key("control")
        }
        "color swatch" => ColorSwatch::new(Color::ACCENT)
            .name("Color")
            .on_activate(press)
            .enabled(usable)
            .key("control"),
        "collapsible" => Collapsible::new("More", Label::new("Content").key("content"))
            .enabled(usable)
            .key("control"),
        "accordion" => {
            let section = Section::new("a", "More", Label::new("Content").key("content"));
            Accordion::new([section]).enabled(usable).key("control")
        }
        "text field" => TextField::new(text).enabled(usable).key("control"),
        "search field" => SearchField::new(text).enabled(usable).key("control"),
        "number input" => IntegerInput::new(ui.signal(5_i64))
            .stepper(true)
            .enabled(usable)
            .key("control"),
        "concealed field" => TextField::new(text)
            .concealed(true)
            .revealable(true)
            .enabled(usable)
            .key("control"),
        "split" => {
            let half = |key| Label::new("Half").key(key);
            SplitPane::new(SplitAxis::LeftRight, half("first"), half("second"))
                .resizable(usable)
                .key("control")
        }
        "list" => {
            let source = ui.signal(ListSource::new(Row));
            let list = VirtualList::new(source.read_only(), 24.0)?
                .reorderable(|_, _| Ok(false))
                .reorder_permission(usable);
            list.key("control")
        }
        _ => panic!("{name}"),
    })
}

struct Row;
impl ListItems for Row {
    fn len(&self) -> usize {
        1
    }
    fn key(&self, index: usize) -> Option<String> {
        (index == 0).then(|| "row".to_owned())
    }
    fn build(&self, index: usize) -> Option<RowItem> {
        let key = self.key(index)?;
        Some(Label::new("Row").key(key).into())
    }
}

/// Where the control shows its hover: at the button inside it, if it has one.
fn spot(name: &str, bounds: Rect) -> Point {
    let end = matches!(
        name,
        "removable chip" | "concealed field" | "inline choice" | "search field" | "number input"
    );
    let x = if end {
        bounds.width() - 14.0
    } else {
        bounds.width() / 2.0
    };
    Point::new(bounds.x() + x, bounds.y() + bounds.height() / 2.0).unwrap()
}

/// Shows its only child while `shown` is true.
struct Shutter {
    child: Vec<Element>,
    shown: Signal<bool>,
    visible: bool,
}
impl Component for Shutter {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.visible = cx.read(&self.shown)?;
        cx.request_layout();
        Ok(())
    }
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.child)
    }
    fn child_visible(&self, _: &str) -> bool {
        self.visible
    }
}

struct Case {
    ui: Runtime,
    allowed: Signal<bool>,
    shown: Signal<bool>,
    root: WidgetId,
    name: String,
    _host: Option<ParameterHost<f32>>,
}
impl Case {
    fn new(name: &str, allowed: bool) -> TestResult<Self> {
        let mut ui = noto_runtime();
        ui.set_viewport(Viewport::new(400.0, 400.0, 1.0)?)?;
        let allowed = ui.signal(allowed);
        let usable = Permission::from(&allowed);
        let (control, host) = if name.ends_with("slider") {
            let (slider, host) = slider(&mut ui, name, usable)?;
            (slider, Some(host))
        } else {
            (control(&ui, name, usable)?, None)
        };
        let other = Button::new("Other", |_| Ok(())).key("other");
        let shown = ui.signal(true);
        let shutter = Shutter {
            child: vec![control],
            shown: shown.clone(),
            visible: true,
        };
        let root = Column::new([shutter.key("shutter"), other]).align(Align::Start);
        let root = ui.mount_tree(root.key("root"))?;
        Driver::new(&mut ui).settle()?;
        Ok(Self {
            ui,
            allowed,
            shown,
            root,
            name: name.to_owned(),
            _host: host,
        })
    }
    fn id(&self, key: &str) -> WidgetId {
        widget(&self.ui, &self.root, key)
    }
    /// Where `on` shows its hover.
    fn spot(&self, on: &str) -> TestResult<Point> {
        let name = if on == "control" { &*self.name } else { on };
        let bounds = self.ui.bounds(&self.id(on))?.ok_or("no bounds")?;
        Ok(spot(name, bounds))
    }
    fn rest(&mut self, on: &str) -> TestResult {
        let at = self.spot(on)?;
        self.rest_at(at)
    }
    fn rest_at(&mut self, at: Point) -> TestResult {
        pointer_at(&mut self.ui, at, PointerKind::Move);
        Driver::new(&mut self.ui).settle()?;
        Ok(())
    }
    fn allow(&mut self, allowed: bool) -> TestResult {
        self.allowed.set(allowed)?;
        Driver::new(&mut self.ui).settle()?;
        Ok(())
    }
    fn focus(&mut self, on: &str) -> TestResult {
        let id = self.id(on);
        self.ui.focus(&id)?;
        Driver::new(&mut self.ui).settle()?;
        Ok(())
    }
    fn picture(&mut self) -> TestResult<Vec<DrawCommand>> {
        Ok(self.ui.paint()?.commands().to_vec())
    }
}

#[test]
fn a_control_enabled_under_a_resting_pointer_shows_its_hover() -> TestResult {
    for name in CONTROLS {
        let mut hovered = Case::new(name, true)?;
        let resting = hovered.picture()?;
        let at = hovered.spot("control")?;
        hovered.rest_at(at)?;
        let hovered = hovered.picture()?;
        // A radio group marks no hover.
        assert_eq!(hovered == resting, name == "radio", "{name}");

        let mut enabled = Case::new(name, false)?;
        // A chip gives up its button while it is disabled.
        enabled.rest_at(at)?;
        enabled.allow(true)?;
        assert_eq!(enabled.picture()?, hovered, "{name}");
    }
    Ok(())
}

#[test]
fn a_control_disabled_and_enabled_again_shows_its_hover() -> TestResult {
    for name in CONTROLS {
        let mut hovered = Case::new(name, true)?;
        hovered.rest("control")?;
        hovered.focus("other")?;
        let hovered = hovered.picture()?;

        let mut again = Case::new(name, true)?;
        again.rest("control")?;
        // Focus is lost with the permission, and its loss resets the control.
        again.focus("control")?;
        again.allow(false)?;
        again.allow(true)?;
        again.focus("other")?;
        assert_eq!(again.picture()?, hovered, "{name}");
    }
    Ok(())
}

#[test]
fn a_disabled_control_under_the_pointer_shows_no_hover() -> TestResult {
    for name in CONTROLS {
        let mut away = Case::new(name, false)?;
        let away = away.picture()?;
        let mut under = Case::new(name, false)?;
        under.rest("control")?;
        assert_eq!(under.picture()?, away, "{name}");
        // Nor when it is enabled after the pointer left.
        under.rest("other")?;
        under.allow(true)?;
        let mut left = Case::new(name, true)?;
        left.rest("other")?;
        assert_eq!(under.picture()?, left.picture()?, "{name}");
    }
    Ok(())
}

#[test]
fn a_control_shown_again_after_the_pointer_left_shows_no_hover() -> TestResult {
    for name in CONTROLS {
        let mut away = Case::new(name, true)?;
        let away = away.picture()?;
        let mut case = Case::new(name, true)?;
        case.rest("control")?;
        case.shown.set(false)?;
        Driver::new(&mut case.ui).settle()?;
        let far = Point::new(390.0, 390.0)?;
        pointer_at(&mut case.ui, far, PointerKind::Move);
        case.shown.set(true)?;
        Driver::new(&mut case.ui).settle()?;
        assert_eq!(case.picture()?, away, "{name}");
    }
    Ok(())
}

/// The pointer was captured while it moved onto the control.
#[test]
fn a_control_that_a_drag_is_released_over_shows_its_hover() -> TestResult {
    let mut hovered = Case::new("button", true)?;
    // The press leaves focus there.
    hovered.focus("other")?;
    hovered.rest("control")?;
    let hovered = hovered.picture()?;
    for (allowed, end) in [
        (true, "release"),
        (false, "release"),
        (true, "cancel"),
        (true, "escape"),
    ] {
        let mut case = Case::new("button", allowed)?;
        case.rest("other")?;
        let primary = PointerButton::Primary;
        let from = crate::support::center(&case.ui, &case.id("other"));
        let to = crate::support::center(&case.ui, &case.id("control"));
        pointer_at(&mut case.ui, from, PointerKind::Press(primary));
        pointer_at(&mut case.ui, to, PointerKind::Move);
        match end {
            "cancel" => case.ui.cancel_input()?,
            "escape" => key(&mut case.ui, KeyCode::Escape),
            _ => {
                pointer_at(&mut case.ui, to, PointerKind::Release(primary));
            }
        }
        case.allow(true)?;
        assert_eq!(case.picture()?, hovered, "allowed {allowed}, {end}");
    }
    Ok(())
}

#[test]
fn a_scrollbar_keeps_its_hover_only_under_the_pointer_when_input_is_cancelled() -> TestResult {
    let mut ui = noto_runtime();
    ui.set_viewport(Viewport::new(200.0, 100.0, 1.0)?)?;
    let tall = Column::new((0..40).map(|row| Label::new("Row").key(format!("r{row}"))));
    ui.mount_tree(ScrollArea::new(tall.key("rows")).key("area"))?;
    ui.flush(ui.now())?;
    let picture = |ui: &mut Runtime| -> TestResult<Vec<DrawCommand>> {
        ui.flush(ui.now())?;
        Ok(ui.paint()?.commands().to_vec())
    };
    let (bar, text) = (Point::new(197.0, 10.0)?, Point::new(50.0, 10.0)?);
    let primary = PointerButton::Primary;
    pointer_at(&mut ui, text, PointerKind::Move);
    let away = picture(&mut ui)?;
    pointer_at(&mut ui, bar, PointerKind::Move);
    let over = picture(&mut ui)?;
    assert_ne!(over, away);
    ui.cancel_input()?;
    assert_eq!(picture(&mut ui)?, over, "the pointer rests on it");
    // Pressed where it is, moved away at the same height, and cancelled there.
    pointer_at(&mut ui, bar, PointerKind::Press(primary));
    pointer_at(&mut ui, text, PointerKind::Move);
    ui.cancel_input()?;
    assert_eq!(picture(&mut ui)?, away, "the pointer left it");
    Ok(())
}
