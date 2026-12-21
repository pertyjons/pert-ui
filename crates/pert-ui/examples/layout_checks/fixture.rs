//! The interface the checks run against, built anew for every check.
use crate::Checked;
use pert_ui::component::{ArrangeContext, Component, MeasureContext, UpdateContext};
use pert_ui::{parameter::*, prelude::*, testing::*};

/// A label and the numeric field it names, in the scrolled form.
pub const GAIN: &[&str] = &[
    "main", "page", "panels", "row", "form", "fields", "gain", "value",
];
/// The same key and label in another container.
pub const MONITOR_GAIN: &[&str] = &[
    "main", "page", "panels", "row", "monitor", "fields", "gain", "value",
];
/// A field below the part of the form that is scrolled into view.
pub const RELEASE: &[&str] = &[
    "main", "page", "panels", "row", "form", "fields", "release", "value",
];
/// The text field under the scrolled form, where `RELEASE` would be without
/// the form's clip.
pub const COMMENT: &[&str] = &["main", "page", "comment"];
/// A field that conceals what is typed into it.
pub const SECRET: &[&str] = &["main", "page", "secret"];
/// The container that can be detached into a window of its own.
pub const MONITOR: &[&str] = &["main", "page", "panels", "row", "monitor"];
/// A slider beside the form.
pub const LEVEL: &[&str] = &[
    "main", "page", "panels", "row", "monitor", "fields", "level",
];
/// The form's scroll view.
pub const FORM: &[&str] = &["main", "page", "panels", "row", "form"];
/// The component over the interface, when there is one.
pub const VEIL: &[&str] = &["main", "veil"];

/// Presents its second child over the first. The cover is a component of the
/// application: it fills the area, paints a tint, and the pointer reaches it
/// only while `takes_pointer` is true.
struct Covered(Vec<Element>);
impl Component for Covered {
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.0)
    }
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(&self, cx: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        cx.measure(0, space)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        for index in 0..cx.len() {
            cx.place(index, Rect::from_size(size))?;
        }
        Ok(())
    }
}

/// What lies over the interface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cover {
    None,
    /// Drawn over everything, but the pointer passes through it.
    PassesPointer,
    /// Takes every pointer event.
    TakesPointer,
}

struct Veil(bool);
impl Component for Veil {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn hit_test(&self, _: Point) -> bool {
        self.0
    }
    fn pointer_input(
        &mut self,
        _: &mut EventContext,
        _: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        Ok(InputOutcome::Handled)
    }
    fn paint(&self, painter: &mut pert_ui::Painter) -> Result<(), DrawError> {
        let bounds = Rect::from_size(painter.size());
        painter.fill_rect(bounds, pert_ui::Color::from_linear(0.0, 0.0, 0.0, 0.1)?);
        Ok(())
    }
    fn inspect(&self) -> ComponentDetails {
        let mut details = ComponentDetails::default();
        details.validation.overlap = pert_ui::OverlapPolicy::Allow;
        details
    }
}

/// The interface and the application values behind it.
pub struct Fixture {
    pub ui: Runtime,
    pub root: WidgetId,
    pub level: Parameter<f32>,
    pub comment: Signal<String>,
    pub secret: Signal<String>,
    _host: ParameterHost<f32>,
}

/// Explicit bundled Noto font source for deterministic layout check sessions.
pub fn noto_runtime() -> Runtime {
    Runtime::with_fonts(
        pert_ui::FontSource::fixed(
            pert_ui::FontData::from_static(pert_ui_noto::SANS),
            pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO),
        )
        .expect("bundled Noto fonts are valid"),
    )
}

impl Fixture {
    /// Mounts the interface without laying it out.
    pub fn mounted(cover: Cover) -> Checked<Self> {
        let mut ui = noto_runtime();
        ui.set_viewport(Viewport::new(640.0, 400.0, 1.0)?)?;
        let (level, host) = ui.parameter(
            ParameterId::new(1, 1, "level")?,
            ParameterSpec::new("Level", 0.0_f32, 1.0, 0.5)?,
        )?;
        let field = |key: &str, label: &str, value: Signal<i64>| {
            Element::new(
                key,
                Field::new(Element::new("value", IntegerInput::new(value))).label(label),
            )
        };
        let mut rows = vec![field("gain", "Gain", ui.signal(3))];
        for row in 0..6 {
            rows.push(Element::new(format!("note-{row}"), Label::new("Note")));
        }
        rows.push(field("release", "Release", ui.signal(20)));
        let form = ScrollArea::new(Element::new("fields", Column::new(rows)));
        let monitor = Container::new(Element::new(
            "fields",
            Column::new([
                field("gain", "Gain", ui.signal(7)),
                Element::new("level", Slider::new(level.clone())),
            ]),
        ));
        let panels = Row::new([Element::new("form", form), Element::new("monitor", monitor)]);
        let comment = ui.signal(String::new());
        let secret = ui.signal(String::new());
        let page = Column::new([
            Element::new(
                "panels",
                Container::new(Element::new("row", panels))
                    .preferred_size(Size::new(640.0, 240.0)?),
            ),
            Element::new("comment", TextField::new(comment.clone())),
            Element::new("secret", TextField::new(secret.clone()).concealed(true)),
        ]);
        let mut layers = vec![Element::new("page", page)];
        if cover != Cover::None {
            layers.push(Element::new("veil", Veil(cover == Cover::TakesPointer)));
        }
        let root = ui.mount_tree(Element::new("main", Covered(layers)))?;
        Ok(Self {
            ui,
            root,
            level,
            comment,
            secret,
            _host: host,
        })
    }
    /// Mounts the interface and lays it out.
    pub fn new(cover: Cover) -> Checked<Self> {
        let mut fixture = Self::mounted(cover)?;
        Driver::new(&mut fixture.ui).settle()?;
        Ok(fixture)
    }
    /// The slider's accepted value and the preview of an edit in progress.
    pub fn level(&self) -> Checked<(f32, Option<f32>)> {
        let level = self.level.snapshot().get()?;
        Ok((level.base, level.preview))
    }
    /// Moves [`MONITOR`] to a window of its own and lays both windows out.
    pub fn detach_monitor(&mut self) -> Checked {
        let root = self.root.clone();
        let monitor = Driver::new(&mut self.ui).find(&root, &MONITOR[1..])?;
        let main = self.ui.current_window();
        let options = pert_ui::windowing::NativeWindowOptions::new("Monitor")?;
        let prepared = self.ui.prepare_detach(&monitor, options)?;
        let window = self.ui.commit_detach(prepared)?;
        for window in [window, main] {
            self.ui.select_window(&window)?;
            Driver::new(&mut self.ui).settle()?;
        }
        Ok(())
    }
}
