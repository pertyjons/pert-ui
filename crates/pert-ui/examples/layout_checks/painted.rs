//! Parts one component paints itself, found by their semantic items.
use crate::{Checked, placement::component};
use pert_ui::component::{Component, MeasureContext, UpdateContext};
use pert_ui::windowing::NativeWindowOptions;
use pert_ui::{ColorRole, ScaleLimits, ViewScale, ViewTransform, ZoomController, ZoomView};
use pert_ui::{prelude::*, testing::*};

const PADS: usize = 4;

/// A row of pads. Painting, hit testing and inspection share [`Pads::pad`],
/// which is what makes the reported rectangles true.
struct Pads {
    pressed: Signal<Option<usize>>,
}
impl Pads {
    fn pad(index: usize) -> Result<Rect, pert_ui::GeometryError> {
        Rect::new(index as f32 * 50.0, 0.0, 40.0, 30.0)
    }
    fn at(point: Point) -> Option<usize> {
        (0..PADS).find(|&index| Self::pad(index).is_ok_and(|pad| pad.contains(point)))
    }
}
impl Component for Pads {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(190.0, 30.0)?)
    }
    fn paint(&self, painter: &mut pert_ui::Painter) -> Result<(), DrawError> {
        for index in 0..PADS {
            painter.fill_rect(Self::pad(index)?, painter.color(ColorRole::Primary));
        }
        Ok(())
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        if event.kind() != PointerKind::Press(PointerButton::Primary) {
            return Ok(InputOutcome::Ignored);
        }
        self.pressed
            .set(cx.to_local(event.position()).and_then(Self::at))?;
        Ok(InputOutcome::Handled)
    }
    fn inspect(&self) -> ComponentDetails {
        let pads = (0..PADS).filter_map(|index| {
            let bounds = Self::pad(index).ok()?;
            Some(SemanticItem::new(format!("Pad {}", index + 1)).local_bounds(bounds))
        });
        ComponentDetails {
            semantics: Some(Semantics::new(SemanticRole::Group).name("Pads").items(pads)),
            ..ComponentDetails::default()
        }
    }
}

/// The window rectangle of each pad's visible part, `None` for a pad out of
/// view or not laid out.
fn rectangles(ui: &Runtime) -> Checked<Vec<Option<[f32; 4]>>> {
    let semantics = component(ui, &["main", "canvas", "pads"])?
        .details
        .semantics;
    let items = semantics.ok_or("the pads report no semantics")?.items;
    Ok(items.into_iter().map(|item| item.bounds).collect())
}

/// The positions of the pads that have a rectangle.
fn shown(ui: &Runtime) -> Checked<Vec<usize>> {
    let rectangles = rectangles(ui)?;
    assert_eq!(rectangles.len(), PADS, "every pad is listed");
    let shown = (0..PADS).filter(|&index| rectangles[index].is_some());
    Ok(shown.collect())
}

/// Presses just inside every corner of every reported rectangle and just
/// outside its left and right edges, and compares with the pad that reacted.
fn hits_match(ui: &mut Runtime, pressed: &Signal<Option<usize>>) -> Checked {
    for (index, bounds) in rectangles(ui)?.into_iter().enumerate() {
        let Some([x, y, width, height]) = bounds else {
            continue;
        };
        let (right, bottom) = (x + width, y + height);
        for (x, y, inside) in [
            (x + 0.5, y + 0.5, true),
            (right - 0.5, y + 0.5, true),
            (x + 0.5, bottom - 0.5, true),
            (right - 0.5, bottom - 0.5, true),
            (x - 0.5, y + 0.5, false),
            (right + 0.5, y + 0.5, false),
        ] {
            pressed.set(None)?;
            let at = Point::new(x, y)?;
            for kind in [
                PointerKind::Press(PointerButton::Primary),
                PointerKind::Release(PointerButton::Primary),
            ] {
                ui.pointer_input(PointerEvent::new(at, kind))?;
            }
            Driver::new(ui).settle()?;
            assert_eq!(
                pressed.get()? == Some(index),
                inside,
                "pad {index} at {at:?}"
            );
        }
    }
    Ok(())
}

pub fn check() -> Checked {
    let mut ui = Runtime::new();
    ui.set_viewport(Viewport::new(300.0, 120.0, 1.0)?)?;
    let pressed = ui.signal(None);
    let view = ZoomController::new(&ui);
    let pads = Pads {
        pressed: pressed.clone(),
    };
    let canvas = ZoomView::new([(Point::new(10.0, 10.0)?, Element::new("pads", pads))])
        .scale_limits(ScaleLimits::new(ViewScale::new(1.0)?, ViewScale::new(4.0)?))
        .controller(&view);
    let root = ui.mount_tree(Element::new(
        "main",
        Container::new(Element::new("canvas", canvas)),
    ))?;
    assert_eq!(rectangles(&ui)?, [None; PADS], "not laid out yet");

    // All pads in view, then enlarged until one is cut and one is gone.
    Driver::new(&mut ui).settle()?;
    assert_eq!(shown(&ui)?, [0, 1, 2, 3]);
    hits_match(&mut ui, &pressed)?;
    view.set(ViewTransform::new(
        ViewScale::new(2.0)?,
        Point::new(0.0, 0.0)?,
    ))?;
    Driver::new(&mut ui).settle()?;
    let enlarged = rectangles(&ui)?;
    assert_eq!(enlarged[0], Some([20.0, 20.0, 80.0, 60.0]));
    assert_eq!(enlarged[2], Some([220.0, 20.0, 80.0, 60.0]));
    assert_eq!(enlarged[3], None, "outside the canvas");
    view.set(ViewTransform::new(
        ViewScale::new(2.0)?,
        Point::new(-30.0, 0.0)?,
    ))?;
    Driver::new(&mut ui).settle()?;
    let moved = rectangles(&ui)?;
    assert_eq!(moved[0], Some([0.0, 20.0, 70.0, 60.0]), "cut on the left");
    assert_eq!(
        moved[3],
        Some([290.0, 20.0, 10.0, 60.0]),
        "cut on the right"
    );
    hits_match(&mut ui, &pressed)?;

    // In a window of its own: nothing until that window is laid out.
    let canvas = Driver::new(&mut ui).find(&root, &["canvas"])?;
    let prepared = ui.prepare_detach(&canvas, NativeWindowOptions::new("Pads")?)?;
    let window = ui.commit_detach(prepared)?;
    assert_eq!(rectangles(&ui)?, [None; PADS]);
    ui.select_window(&window)?;
    Driver::new(&mut ui).settle()?;
    assert_eq!(shown(&ui)?, [0, 1, 2, 3]);
    hits_match(&mut ui, &pressed)
}
