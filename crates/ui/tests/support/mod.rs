//! Helpers shared by the facade's integration tests, using the public API only.
//!
//! A test binary's `main.rs` declares it with `#[path = "../support/mod.rs"]
//! mod support;` and its modules opt in with `use crate::support;`. Each binary
//! compiles its own copy and uses only some helpers, so unused ones are allowed
//! rather than warned about per binary.
//!
//! The helpers panic instead of returning errors: they drive a runtime the test
//! itself built, so a failure here is a failed test, and `#[track_caller]`
//! reports the calling line.
#![allow(dead_code)]

pub mod font;

use pert_ui::{
    Clipboard, ClipboardError, Color, DisplayList, DrawCommand, FontData, FontSource, InputOutcome,
    KeyAction, KeyCode, Paint, Point, PointerKind, Rect, Runtime, Semantics, ShapeGeometry,
    ShownTaskReceipt, TaskReceipt, TaskStatus, Viewport, WidgetId, testing::Driver,
};
use std::{cell::RefCell, rc::Rc};

/// Explicit bundled Noto Sans / Noto Sans Mono source for deterministic
/// reference tests and pixel captures.
pub fn noto_fonts() -> FontSource {
    FontSource::fixed(
        FontData::from_static(pert_ui_noto::SANS),
        FontData::from_static(pert_ui_noto::SANS_MONO),
    )
    .expect("bundled Noto fonts are valid")
}

/// A fresh runtime explicitly pinned to [`noto_fonts`].
pub fn noto_runtime() -> Runtime {
    Runtime::with_fonts(noto_fonts())
}

/// [`noto_runtime`] with a viewport of `width` by `height` at scale 1.
///
/// # Panics
/// When the viewport has no usable size.
#[track_caller]
pub fn sized_runtime(width: f32, height: f32) -> Runtime {
    let ui = noto_runtime();
    ui.set_viewport(Viewport::new(width, height, 1.0).unwrap())
        .unwrap();
    ui
}

/// A clipboard in memory. A clone shares its text, so a test keeps one to read
/// what was copied and to set what is pasted.
#[derive(Clone, Default)]
pub struct MemoryClipboard(pub Rc<RefCell<String>>);
impl Clipboard for MemoryClipboard {
    fn read_text(&mut self) -> Result<String, ClipboardError> {
        Ok(self.0.borrow().clone())
    }
    fn write_text(&mut self, text: &str) -> Result<(), ClipboardError> {
        text.clone_into(&mut self.0.borrow_mut());
        Ok(())
    }
}

/// The middle of a laid-out component, in window coordinates.
#[track_caller]
pub fn center(ui: &Runtime, id: &WidgetId) -> Point {
    match ui.bounds(id) {
        Ok(Some(bounds)) => bounds.center(),
        other => panic!("{id:?} has no bounds: {other:?}"),
    }
}

/// The coordinates of a point, for a test that derives others from them.
pub fn xy(at: Point) -> (f32, f32) {
    (at.x(), at.y())
}

/// One pointer event at window coordinates, settled as [`Driver::pointer`]
/// does. A test of input before a flush calls [`Runtime::pointer_input`].
#[track_caller]
pub fn pointer(ui: &mut Runtime, x: f32, y: f32, kind: PointerKind) -> InputOutcome {
    match Point::new(x, y) {
        Ok(at) => pointer_at(ui, at, kind),
        Err(error) => panic!("({x}, {y}): {error}"),
    }
}

/// [`pointer`] at a point.
#[track_caller]
pub fn pointer_at(ui: &mut Runtime, at: Point, kind: PointerKind) -> InputOutcome {
    match Driver::new(ui).pointer(at, kind) {
        Ok(outcome) => outcome,
        Err(error) => panic!("{kind:?} at {at:?}: {error}"),
    }
}

/// A primary click at a window point, as [`Driver::click_at`] makes it.
#[track_caller]
pub fn click_at(ui: &mut Runtime, at: Point) {
    if let Err(error) = Driver::new(ui).click_at(at) {
        panic!("a click at {at:?}: {error}");
    }
}

/// A primary drag between two window points, as [`Driver::drag`] makes it.
#[track_caller]
pub fn drag_between(ui: &mut Runtime, from: Point, to: Point) {
    if let Err(error) = Driver::new(ui).drag(from, to) {
        panic!("a drag from {from:?} to {to:?}: {error}");
    }
}

/// The solid colors a rectangle, mask or shape command paints with: a
/// shape's fill and then its border. Other commands give none.
pub fn paints(command: &DrawCommand) -> Vec<Color> {
    let solid = |paint: pert_ui::RecordedPaint| match paint {
        Paint::Solid(color) => Some(color),
        _ => None,
    };
    match command {
        DrawCommand::FillRect { color, .. } => vec![*color],
        DrawCommand::DrawMask { paint, .. } => solid(*paint).into_iter().collect(),
        DrawCommand::DrawShape { fill, border, .. } => fill
            .and_then(solid)
            .into_iter()
            .chain(border.and_then(|border| solid(border.paint())))
            .collect(),
        _ => Vec::new(),
    }
}

/// Whether a rectangle, mask or shape command paints with `color`.
pub fn paints_with(command: &DrawCommand, color: Color) -> bool {
    paints(command).contains(&color)
}

/// Whether any rectangle, mask or shape command in `scene` paints with `color`.
pub fn uses(scene: &DisplayList, color: Color) -> bool {
    scene
        .commands()
        .iter()
        .any(|command| paints_with(command, color))
}

/// The logical rectangle a rectangle, mask or rectangular shape command
/// covers; `None` for arcs, triangles and other commands.
pub fn extent(command: &DrawCommand) -> Option<Rect> {
    match command {
        DrawCommand::FillRect { rect, .. } | DrawCommand::DrawMask { rect, .. } => Some(*rect),
        DrawCommand::DrawShape {
            geometry: ShapeGeometry::Rect { rect, .. },
            ..
        } => Some(*rect),
        _ => None,
    }
}

/// The rectangles of the rectangle, mask and rectangular shape commands in
/// `scene` that paint with `color`.
pub fn colored(scene: &DisplayList, color: Color) -> Vec<Rect> {
    scene
        .commands()
        .iter()
        .filter(|command| paints_with(command, color))
        .filter_map(extent)
        .collect()
}

/// Either deferral receipt, so a test that queues with every call reads their
/// statuses through one type: [`TaskReceipt`] from `defer`, `spawn` and
/// `Runtime::defer`, [`ShownTaskReceipt`] from `defer_while_shown`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Receipt {
    /// From `EventContext::defer`, `EventContext::spawn` or `Runtime::defer`.
    Task(TaskReceipt),
    /// From `EventContext::defer_while_shown`.
    Shown(ShownTaskReceipt),
}
impl Receipt {
    /// The receipt's owned status.
    pub fn status(&self) -> TaskStatus {
        match self {
            Self::Task(receipt) => receipt.status(),
            Self::Shown(receipt) => receipt.status(),
        }
    }
}
impl From<TaskReceipt> for Receipt {
    fn from(receipt: TaskReceipt) -> Self {
        Self::Task(receipt)
    }
}
impl From<ShownTaskReceipt> for Receipt {
    fn from(receipt: ShownTaskReceipt) -> Self {
        Self::Shown(receipt)
    }
}

/// The descendant of `root` reached by `keys`, one key per level and every
/// level named, including the keys built-in composites give the parts they
/// create; an empty path is `root` itself. `None` when a level has no child
/// with its key.
///
/// This is how a test of a composite's internal parts names them. It walks
/// the public [`Runtime::children`] and [`Runtime::key`]; an application
/// addresses a component with [`Runtime::find`], whose path skips
/// library-internal structure.
///
/// # Panics
/// When `root` or a child on the way is not mounted in `ui`.
#[track_caller]
pub fn key_path(ui: &Runtime, root: &WidgetId, keys: &[&str]) -> Option<WidgetId> {
    let mut current = root.clone();
    for wanted in keys {
        let children = match ui.children(&current) {
            Ok(children) => children,
            Err(error) => panic!("walking {keys:?}: the children of {current:?}: {error}"),
        };
        let mut next = None;
        for child in children {
            match ui.key(&child) {
                Ok(key) if key == *wanted => {
                    next = Some(child);
                    break;
                }
                Ok(_) => {}
                Err(error) => panic!("walking {keys:?}: the key of {child:?}: {error}"),
            }
        }
        current = next?;
    }
    Some(current)
}

/// The widget keyed `key` in the subtree rooted at `root`, `root` itself
/// included, or `None`.
///
/// Keys are unique only among siblings, so the lookup never picks one of
/// several matches: it panics when more than one widget in the subtree carries
/// `key`, so a repeated key fails the test instead of silently retargeting it.
/// Search below a uniquely keyed ancestor, or give the widgets distinct keys.
/// Below `root` it is [`Runtime::find_descendant`]. This is the one key lookup
/// the tests share, so every test resolves a key the same way.
///
/// # Panics
/// When several widgets carry `key`, or when `root` is not mounted in `ui`:
/// looking up a key in a tree that is gone is a test failure, not an absent
/// key.
#[track_caller]
pub fn find(ui: &Runtime, root: &WidgetId, key: &str) -> Option<WidgetId> {
    let own = match ui.key(root) {
        Ok(own) => own == key,
        Err(error) => panic!("looking up {key:?}: reading the key of {root:?}: {error}"),
    };
    let below = match ui.find_descendant(root, key) {
        Ok(below) => below,
        Err(error) => panic!("looking up {key:?} below {root:?}: {error}"),
    };
    match (own, below) {
        (true, Some(_)) => panic!("looking up {key:?}: both {root:?} and a descendant carry it"),
        (true, None) => Some(root.clone()),
        (false, below) => below,
    }
}

/// The widget keyed `key` under `root`, as [`find`] looks it up.
///
/// # Panics
/// When no widget has the key, or as [`find`] does.
#[track_caller]
pub fn widget(ui: &Runtime, root: &WidgetId, key: &str) -> WidgetId {
    match find(ui, root, key) {
        Some(id) => id,
        None => panic!("no widget keyed {key:?} under {root:?}"),
    }
}

/// What inspection reports for `id` now: its semantics, or `None` when it
/// reports none.
///
/// # Panics
/// When `id` is not mounted in `ui`.
#[track_caller]
pub fn semantics_of(ui: &Runtime, id: &WidgetId) -> Option<Semantics> {
    let wanted = match ui.inspection_id(id) {
        Ok(wanted) => wanted,
        Err(error) => panic!("inspecting {id:?}: {error}"),
    };
    ui.inspect()
        .components
        .into_iter()
        .find(|component| component.id == wanted)
        .and_then(|component| component.details.semantics)
}

/// The result list the `QuickPick` (or a control wrapping one) `picker`
/// exposes as the `options` part of its `surface`, as inspection describes it
/// now, or `None` while the picker shows no results and so has no list.
///
/// # Panics
/// When `picker` has no `surface` address.
#[track_caller]
pub fn picker_results(ui: &Runtime, picker: &WidgetId) -> Option<Semantics> {
    let surface = match ui.find(picker, &["surface"]) {
        Ok(Some(surface)) => surface,
        other => panic!("looking up the picker's surface: {other:?}"),
    };
    let options = match ui.find_exposed_part(&surface, "options") {
        Ok(options) => options?,
        Err(error) => panic!("looking up the picker's options: {error}"),
    };
    semantics_of(ui, &options)
}

/// Presses and releases `code`, without flushing.
///
/// # Panics
/// When the runtime rejects either key event.
#[track_caller]
pub fn key(ui: &mut Runtime, code: KeyCode) {
    for action in [KeyAction::Press, KeyAction::Release] {
        if let Err(error) = ui.key_input(code, action) {
            panic!("{code:?} {action:?}: {error}");
        }
    }
}

/// Flushes at the runtime's current time.
///
/// `Runtime::flush` rejects time moving backwards, so a helper that flushed at
/// a fixed time would fail once a test had advanced the clock; this one never
/// advances or rewinds it.
///
/// # Panics
/// When the flush fails.
#[track_caller]
pub fn settle(ui: &mut Runtime) {
    if let Err(error) = ui.flush(ui.now()) {
        panic!("flush: {error}");
    }
}

/// [`settle`], then paints, as a host frame does.
///
/// # Panics
/// When the flush or the paint fails.
#[track_caller]
pub fn frame(ui: &mut Runtime) {
    settle(ui);
    if let Err(error) = ui.paint() {
        panic!("paint: {error}");
    }
}

/// [`key`], then [`settle`], so the effects of the key are visible.
///
/// # Panics
/// As [`key`] and [`settle`] do.
#[track_caller]
pub fn press(ui: &mut Runtime, code: KeyCode) {
    key(ui, code);
    settle(ui);
}

/// [`press`] with the platform's primary modifier held.
///
/// # Panics
/// As [`press`] does, or when the runtime rejects the modifier's events.
#[track_caller]
pub fn press_primary(ui: &mut Runtime, code: KeyCode) {
    let modifier = |ui: &mut Runtime, action| {
        if let Err(error) = ui.key_input(KeyCode::primary(), action) {
            panic!("the primary modifier, {action:?}: {error}");
        }
    };
    modifier(ui, KeyAction::Press);
    press(ui, code);
    modifier(ui, KeyAction::Release);
    settle(ui);
}

/// Presses the platform's key for listing a file browser's folder again.
///
/// # Panics
/// As [`press_primary`] does.
#[track_caller]
pub fn press_refresh(ui: &mut Runtime) {
    if cfg!(target_os = "macos") {
        press_primary(ui, KeyCode::KeyR);
    } else {
        press(ui, KeyCode::F5);
    }
}

/// A third-party face for exercising relative controls through the facade.
#[derive(PartialEq)]
pub struct Fill;
impl pert_ui::DragFace for Fill {
    fn side(&self, _: pert_ui::Density) -> pert_ui::Length {
        40.into()
    }
    fn travel(&self, _: pert_ui::Density) -> pert_ui::Length {
        200.into()
    }
    fn paint(
        &self,
        p: &mut pert_ui::Painter,
        state: pert_ui::DragFaceState,
    ) -> Result<(), pert_ui::DrawError> {
        let r = state.bounds;
        p.fill_rect(r, p.color(pert_ui::ColorRole::SurfaceContainer));
        p.fill_rect(
            Rect::new(r.x(), r.y(), r.width() * state.position, r.height())?,
            p.color(state.accent),
        );
        Ok(())
    }
}

pub fn drag(parameter: pert_ui::Parameter<f32>) -> pert_ui::DragControl<f32, Fill> {
    pert_ui::DragControl::new(parameter, Fill)
}
