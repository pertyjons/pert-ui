//! An isolated multi-selection inspector. The diagram file format has no
//! visibility or locking policy, so this mode uses its own in-memory shapes.
use crate::model::NodeId;
use pert_ui::{KeyCode, MetricRole, Viewport, prelude::*, testing::Driver};

#[derive(Clone, Debug, PartialEq)]
struct Shape {
    id: NodeId,
    name: &'static str,
    selected: bool,
    locked: bool,
    visible: bool,
    width: u16,
    fill: Option<Color>,
}

#[derive(Clone, Debug, PartialEq)]
struct Scene {
    shapes: Vec<Shape>,
    selection_revision: u64,
}

#[derive(Clone, Copy)]
enum Edit {
    Visibility(bool),
    Width(u16),
    Fill(Color),
}

#[derive(Clone)]
struct Inspector {
    scene: Signal<Scene>,
    width: Signal<String>,
    fill: Signal<String>,
}

impl Shape {
    fn fill_text(&self) -> String {
        self.fill.map_or_else(|| "Empty".to_owned(), Color::to_hex)
    }
}

impl Inspector {
    fn select(&self, id: NodeId, selected: bool) -> Result<(), RuntimeError> {
        self.scene.update(|scene| {
            if let Some(shape) = scene.shapes.iter_mut().find(|s| s.id == id) {
                shape.selected = selected;
                scene.selection_revision = scene.selection_revision.wrapping_add(1);
            }
        })?;
        self.width.set(String::new())?;
        self.fill.set(String::new())
    }

    // One publication for the whole edit. A delayed proposal cannot follow
    // a selection change, even after returning to the same set of IDs.
    fn apply(&self, revision: u64, edit: Edit) -> Result<(), RuntimeError> {
        let mut scene = self.scene.get()?;
        if scene.selection_revision != revision {
            return Ok(());
        }
        let mut accepted = false;
        for shape in scene.shapes.iter_mut().filter(|s| s.selected && !s.locked) {
            match edit {
                Edit::Visibility(value) => shape.visible = value,
                Edit::Width(value) => shape.width = value,
                Edit::Fill(value) => shape.fill = Some(value),
            }
            accepted = true;
        }
        if !accepted {
            return Ok(());
        }
        self.scene.set(scene)?;
        match edit {
            Edit::Visibility(_) => Ok(()),
            Edit::Width(_) => self.width.set(String::new()),
            Edit::Fill(_) => self.fill.set(String::new()),
        }
    }

    fn panel(
        &self,
        scene: &Scene,
        width_status: ReadSignal<FieldStatus>,
        fill_status: ReadSignal<FieldStatus>,
    ) -> Element {
        let selected: Vec<_> = scene.shapes.iter().filter(|s| s.selected).collect();
        let Some(first) = selected.first() else {
            return Label::new("Select a shape to inspect its properties.").key("empty");
        };
        let count = selected.len();
        let editable = selected.iter().filter(|s| !s.locked).count();
        let revision = scene.selection_revision;
        // Keep both actions mounted as the aggregate changes so keyboard
        // focus stays on the button that applied the edit.
        let visibility = if count == 1 {
            let model = self.clone();
            let check = Checkbox::controlled(first.visible, "Visible", move |_, value| {
                model.apply(revision, Edit::Visibility(value))
            });
            if editable == 0 {
                check.disabled()
            } else {
                check
            }
            .key("visible")
        } else {
            let action = |key: &str, title: &'static str, value| {
                let model = self.clone();
                Button::new(title, move |_| {
                    model.apply(revision, Edit::Visibility(value))
                })
                .enabled(editable > 0)
                .key(key)
            };
            let state = if selected.iter().any(|s| s.visible != first.visible) {
                "Mixed"
            } else if first.visible {
                "Visible"
            } else {
                "Hidden"
            };
            Row::new([
                Label::new(state).key("visibility-state"),
                action("show", "Show", true),
                action("hide", "Hide", false),
            ])
            .gap(MetricRole::ItemGap)
            .key("visibility-actions")
        };
        let width = if selected.iter().all(|s| s.width == first.width) {
            format!("{} px", first.width)
        } else {
            "Mixed".into()
        };
        let fill = if selected.iter().all(|s| s.fill == first.fill) {
            first.fill_text()
        } else {
            "Mixed".into()
        };
        let field = |key: &str, name: &str, current: String, input: TextField| {
            let value = Label::new(current).key("current");
            if editable == 0 {
                return value;
            }
            Row::new([value, input.key(key).with_label(name).with_grow(1)])
                .gap(MetricRole::ItemGap)
                .key("proposal")
        };
        let widths = self.clone();
        let colors = self.clone();
        let width_input = TextField::new(&self.width)
            .placeholder("New width in px")
            .on_submit(move |_, text| {
                if let Some(value) = parse_width(text) {
                    widths.apply(revision, Edit::Width(value))?;
                }
                Ok(())
            });
        let fill_input = TextField::new(&self.fill)
            .placeholder("New fill, e.g. #2468AC")
            .on_submit(move |_, text| {
                if let Ok(value) = Color::from_hex(text) {
                    colors.apply(revision, Edit::Fill(value))?;
                }
                Ok(())
            });
        let summary = if editable == 0 {
            "Read-only selection".to_owned()
        } else {
            format!("{count} selected · {editable} editable")
        };
        Column::new([
            Label::new(summary).key("summary"),
            PropertyGrid::new([
                Property::new("visibility", "Visibility", visibility),
                Property::new(
                    "width",
                    "Width",
                    field("width-input", "New width", width, width_input),
                )
                .status_signal(width_status),
                Property::new(
                    "fill",
                    "Fill",
                    field("fill-input", "New fill", fill, fill_input),
                )
                .status_signal(fill_status),
            ])
            .persist(false)
            .key("grid"),
        ])
        .gap(MetricRole::ItemGap)
        .key(format!("selection-{revision}"))
    }
}

fn parse_width(text: &str) -> Option<u16> {
    text.parse().ok().filter(|width| (1..=2000).contains(width))
}

fn mount(ui: &mut Runtime) -> Result<(WidgetId, Inspector), RuntimeError> {
    let shape = |id, name, locked: bool, visible, width, fill| Shape {
        id: NodeId(id),
        name,
        selected: !locked,
        locked,
        visible,
        width,
        fill,
    };
    let model = Inspector {
        scene: ui.signal(Scene {
            shapes: vec![
                shape(1, "Circle", false, true, 80, None),
                shape(2, "Square", false, false, 120, Some(Color::WHITE)),
                shape(3, "Frame", true, false, 240, None),
            ],
            selection_revision: 0,
        }),
        width: ui.signal(String::new()),
        fill: ui.signal(String::new()),
    };
    let width_status = model.width.map(|text| {
        if text.is_empty() || parse_width(text).is_some() {
            FieldStatus::Normal
        } else {
            FieldStatus::error("Enter a whole number from 1 to 2000.")
        }
    })?;
    let fill_status = model.fill.map(|text| {
        if text.is_empty() || Color::from_hex(text).is_ok() {
            FieldStatus::Normal
        } else {
            FieldStatus::error("Enter a hex color such as #2468AC.")
        }
    })?;
    let inspector = model.clone();
    let content = Dynamic::new(model.scene.read_only(), move |_, scene| {
        let rows = scene.shapes.iter().map(|s| {
            let model = inspector.clone();
            let id = s.id;
            let name = if s.locked {
                format!("{} (locked)", s.name)
            } else {
                s.name.to_owned()
            };
            let visibility = if s.visible { "Visible" } else { "Hidden" };
            let color = s.fill_text();
            Row::new([
                Checkbox::controlled(s.selected, name, move |_, value| model.select(id, value))
                    .key(format!("select-{}", id.key()))
                    .with_grow(1),
                Label::new(format!("{visibility} · {} px · {color}", s.width)).key("values"),
            ])
            .gap(MetricRole::ItemGap)
            .key(id.key())
        });
        Column::new([
            Label::new("Select shapes").key("title"),
            Column::new(rows).gap(MetricRole::ItemGap).key("shapes"),
            Label::new("Press Enter to apply a field. Locked shapes stay unchanged.").key("hint"),
            inspector.panel(scene, width_status.clone(), fill_status.clone()),
        ])
        .gap(MetricRole::SectionGap)
        .key("body")
    });
    let root = ui.mount_tree(
        Container::new(content.key("content"))
            .padding(Length::from(16))
            .key("root"),
    )?;
    Ok((root, model))
}

fn session() -> Result<(), Box<dyn std::error::Error>> {
    let mut ui = Runtime::with_fonts(crate::noto_fonts());
    ui.set_viewport(Viewport::new(680., 480., 1.)?)?;
    let (root, model) = mount(&mut ui)?;
    Driver::new(&mut ui).settle()?;
    let find = |ui: &Runtime, key: &str| -> Result<_, Box<dyn std::error::Error>> {
        Ok(ui
            .find_descendant(&root, key)?
            .ok_or_else(|| format!("Missing {key}"))?)
    };
    let click = |ui: &mut Runtime, key: &str| -> Result<(), Box<dyn std::error::Error>> {
        let id = find(ui, key)?;
        Driver::new(ui).click(&id)?;
        Ok(())
    };
    let labels = |ui: &Runtime, text: &str| {
        ui.inspect()
            .components
            .iter()
            .filter(|c| c.details.semantics.as_ref().and_then(|s| s.name.as_deref()) == Some(text))
            .count()
    };

    let original = model.scene.get()?;
    assert_eq!(labels(&ui, "Mixed"), 3);
    ui.paint()?;
    let width = find(&ui, "width-input")?;
    ui.focus(&width)?;
    let fill = find(&ui, "fill-input")?;
    ui.focus(&fill)?;
    Driver::new(&mut ui).settle()?;
    assert_eq!(model.scene.get()?, original);
    let mut driver = Driver::new(&mut ui);
    driver.replace_text(&width, "0")?;
    driver.key(KeyCode::Enter)?;
    driver.replace_text(&fill, "#ZZZ")?;
    driver.key(KeyCode::Enter)?;
    assert_eq!(model.scene.get()?, original);
    assert_eq!(model.width.get()?, "0");
    assert_eq!(model.fill.get()?, "#ZZZ");
    let invalid = |ui: &Runtime, key: &str| {
        ui.inspect()
            .components
            .iter()
            .any(|c| c.key == key && c.details.semantics.as_ref().is_some_and(|s| s.invalid))
    };
    assert!(invalid(&ui, "width") && invalid(&ui, "fill"));
    assert!(ui.validation_report().issues.is_empty());

    // Include a locked shape. Changing selection drops both invalid drafts.
    click(&mut ui, "select-n3")?;
    assert!(model.width.get()?.is_empty() && model.fill.get()?.is_empty());
    assert!(!invalid(&ui, "width") && !invalid(&ui, "fill"));
    let before = model.scene.get()?;
    let width = find(&ui, "width-input")?;
    let fill = find(&ui, "fill-input")?;
    let mut driver = Driver::new(&mut ui);
    driver.replace_text(&width, "150")?;
    driver.replace_text(&fill, "#2468AC")?;
    model.apply(original.selection_revision, Edit::Width(999))?;
    model.apply(original.selection_revision, Edit::Fill(Color::WHITE))?;
    assert_eq!(model.width.get()?, "150");
    assert_eq!(model.fill.get()?, "#2468AC");
    assert_eq!(model.scene.get()?, before);
    driver.key(KeyCode::Enter)?;
    assert_eq!(model.width.get()?, "150");
    ui.focus(&width)?;
    Driver::new(&mut ui).key(KeyCode::Enter)?;
    click(&mut ui, "show")?;
    let after = model.scene.get()?;
    for shape in after.shapes.iter().filter(|s| !s.locked) {
        assert_eq!(shape.width, 150);
        assert_eq!(shape.fill, Some(Color::from_hex("#2468AC")?));
        assert!(shape.visible);
    }
    let locked = |scene: &Scene| scene.shapes.iter().find(|s| s.locked).cloned();
    assert_eq!(locked(&after), locked(&before));
    assert_eq!(labels(&ui, "Mixed"), 3);
    let hide = find(&ui, "hide")?;
    ui.focus(&hide)?;
    Driver::new(&mut ui).key(KeyCode::Space)?;
    assert!(model.scene.get()?.shapes.iter().all(|s| !s.visible));
    assert_eq!(ui.focused(), Some(hide));
    assert_eq!(labels(&ui, "Hidden"), 1);
    let show = find(&ui, "show")?;
    ui.focus(&show)?;
    Driver::new(&mut ui).key(KeyCode::Space)?;
    assert_eq!(ui.focused(), Some(show));
    assert_eq!(labels(&ui, "Mixed"), 3);
    click(&mut ui, "select-n3")?;
    assert_eq!(labels(&ui, "Mixed"), 0);
    assert_eq!(labels(&ui, "Visible"), 1);
    assert!(
        model
            .scene
            .get()?
            .shapes
            .iter()
            .all(|s| s.visible != s.locked)
    );
    // A single editable selection must leave the unselected shape alone.
    click(&mut ui, "select-n1")?;
    click(&mut ui, "visible")?;
    assert!(model.scene.get()?.shapes[0].visible);
    assert!(!model.scene.get()?.shapes[1].visible);
    let width = find(&ui, "width-input")?;
    let mut driver = Driver::new(&mut ui);
    driver.replace_text(&width, "2000")?;
    driver.key(KeyCode::Enter)?;
    let single = model.scene.get()?;
    assert_eq!(single.shapes[0].width, 150);
    assert_eq!(single.shapes[1].width, 2000);
    click(&mut ui, "select-n2")?;
    find(&ui, "empty")?;
    click(&mut ui, "select-n3")?;
    assert_eq!(labels(&ui, "Read-only selection"), 1);
    assert_eq!(labels(&ui, "Empty"), 1);
    assert_eq!(labels(&ui, "240 px"), 1);
    assert!(ui.inspect().components.iter().any(|c| c.key == "visible"
        && c.details.semantics.as_ref().is_some_and(|s| s.disabled)));
    assert!(ui.find_descendant(&root, "width-input")?.is_none());
    assert!(ui.find_descendant(&root, "fill-input")?.is_none());
    assert_eq!(locked(&model.scene.get()?), locked(&before));
    assert!(ui.validation_report().issues.is_empty());
    Ok(())
}

pub(super) fn run() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args().any(|arg| arg == "--headless") {
        session()?;
    } else {
        App::new("Shape properties", |ui| Ok(mount(ui)?))
            .size(Size::from([680, 480]))?
            .run()?;
    }
    Ok(())
}
