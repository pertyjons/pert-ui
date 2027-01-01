use crate::{
    ArrangeContext, CaptureRequest, CaptureTarget, Color, ColorRole, Component, Constraints,
    DrawCommand, DrawError, Element, EventContext, FontSource, InputOutcome, MeasureContext,
    ModalScope, NativeWindowOptions, Painter, PhysicalExtent, Point, PointerButton, PointerEvent,
    PointerKind, Rect, Runtime, RuntimeError, Signal, Size, SurfaceKind, ThemeMode, UpdateContext,
    Viewport,
    host::{HostIntegration, PointerDispatch},
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

mod background;
mod drag;
mod ime;
mod pointer;
mod settle;

struct ThemeBackgroundBox;
impl Component for ThemeBackgroundBox {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        let color = painter.color(ColorRole::Background);
        painter.fill_rect(Rect::from_size(painter.size()), color);
        Ok(())
    }
}

struct AccentBox;
impl Component for AccentBox {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        painter.fill_rect(Rect::from_size(painter.size()), Color::ACCENT);
        Ok(())
    }
}

fn runtime_with_viewport() -> Runtime {
    let ui = Runtime::with_fonts(FontSource::none());
    ui.set_viewport(Viewport::from_physical(PhysicalExtent::new(120, 80), 1.0).unwrap())
        .unwrap();
    ui
}

/// Dispatches one pointer event, which must not fail.
fn dispatch(ui: &mut Runtime, at: Point, kind: PointerKind) -> PointerDispatch {
    ui.dispatch_pointer(PointerEvent::new(at, kind)).unwrap()
}

struct FixedPlacementHost {
    placements: Vec<(&'static str, Rect)>,
    children: RefCell<Vec<Element>>,
}
impl FixedPlacementHost {
    fn new(placements: Vec<(&'static str, Rect)>, children: Vec<Element>) -> Self {
        Self {
            placements,
            children: RefCell::new(children),
        }
    }
}
impl Component for FixedPlacementHost {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut *self.children.borrow_mut())
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, _: Size) -> Result<(), RuntimeError> {
        let count = cx.len();
        for index in 0..count {
            let key = cx.measurement().key(index)?.to_owned();
            if let Some(&(_, rect)) = self.placements.iter().find(|&&(k, _)| k == key) {
                cx.place(index, rect)?;
            }
        }
        Ok(())
    }
}

struct HoverTracker {
    hovered: Rc<Cell<bool>>,
    measures: Rc<Cell<usize>>,
    foreground_hit: Option<Rect>,
}
impl Component for HoverTracker {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        self.measures.set(self.measures.get() + 1);
        Ok(Size::from([50, 40]))
    }
    fn hover_changed(&mut self, _: &mut EventContext, hovered: bool) {
        self.hovered.set(hovered);
    }
    fn hit_test_foreground(&self, point: Point) -> bool {
        self.foreground_hit.is_some_and(|r| r.contains(point))
    }
}

struct CapturingControl {
    releases: Rc<Cell<usize>>,
}
impl Component for CapturingControl {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        match event.kind() {
            PointerKind::Press(PointerButton::Primary) => {
                cx.capture_pointer()?;
                Ok(InputOutcome::Handled)
            }
            PointerKind::Release(PointerButton::Primary) => {
                self.releases.set(self.releases.get() + 1);
                Ok(InputOutcome::Handled)
            }
            _ => Ok(InputOutcome::Ignored),
        }
    }
}

struct SurfaceOwner {
    open: Signal<bool>,
    is_open: bool,
    kind: SurfaceKind,
    dismissed: Rc<Cell<usize>>,
    popup: RefCell<Option<Element>>,
}
impl Component for SurfaceOwner {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.is_open = cx.read(&self.open)?;
        Ok(())
    }
    fn take_children(&mut self) -> Vec<Element> {
        self.popup.borrow_mut().take().into_iter().collect()
    }
    fn child_visible(&self, _: &str) -> bool {
        self.is_open
    }
    fn child_surface(&self, _: &str) -> Option<SurfaceKind> {
        Some(self.kind)
    }
    fn dismiss_surface(
        &mut self,
        _: &mut EventContext,
        _: crate::SurfaceDismissal,
    ) -> Result<(), RuntimeError> {
        self.dismissed.set(self.dismissed.get() + 1);
        self.open.set(false)?;
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::from([30, 20]))
    }
}

struct FixedSizeBox(Size);
impl Component for FixedSizeBox {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(self.0)
    }
}
