//! A region layout whose center lets the pointer and the drawing below through.

use pert_ui::{component::*, host::HostIntegration, prelude::*, testing::Driver, *};
use std::{cell::Cell, rc::Rc};

type TestResult = Result<(), Box<dyn std::error::Error>>;

const PRESS: PointerKind = PointerKind::Press(PointerButton::Primary);
const RELEASE: PointerKind = PointerKind::Release(PointerButton::Primary);
/// The regions of [`layout`]: a tool bar 60 high, a sidebar 200 wide, dividers
/// of 8 and a center in the rest of 800 × 600.
const TOOLS: [f32; 2] = [400.0, 30.0];
const TOOLS_DIVIDER: [f32; 2] = [400.0, 64.0];
const SIDEBAR: [f32; 2] = [100.0, 300.0];
const DIVIDER: [f32; 2] = [204.0, 300.0];
const CENTER: [f32; 2] = [500.0, 400.0];

fn ui() -> Runtime {
    let ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(800.0, 600.0, 1.0).unwrap())
        .unwrap();
    ui
}
fn at([x, y]: [f32; 2]) -> Point {
    Point::new(x, y).unwrap()
}
fn send(ui: &mut Runtime, point: [f32; 2], kind: PointerKind) -> bool {
    let sent = ui.dispatch_pointer(PointerEvent::new(at(point), kind));
    sent.unwrap().claimed_by_ui
}
fn settle(ui: &mut Runtime) {
    let now = ui.now();
    ui.flush(now).unwrap();
}
fn hits<const N: usize>(ui: &Runtime, points: [[f32; 2]; N]) -> [bool; N] {
    points.map(|point| ui.pointer_hits_ui(at(point)))
}
fn text(key: &str) -> Element {
    Element::new(key, Label::new(key))
}
fn open_space() -> Element {
    Element::spacer("space").with_pass_through(true)
}
/// Edges with extents and no center.
fn edges() -> RegionLayout {
    RegionLayout::new()
        .top(text("tools"))
        .top_height(Length::from(60))
        .left(text("sidebar"))
        .left_width(Length::from(200))
        .left_resizable(true)
}
fn layout(open: bool) -> RegionLayout {
    edges().center(open_space()).center_pass_through(open)
}

/// What the host draws below. It counts drops and notes hovering.
#[derive(Clone, Default)]
struct Scene(Rc<Cell<usize>>, Rc<Cell<bool>>);
impl Component for Scene {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn reconcile(&mut self, _: Self) -> Option<Invalidation> {
        None
    }
    fn hover_changed(&mut self, _: &mut EventContext, hovered: bool) {
        self.1.set(hovered);
    }
    fn drag_event(
        &mut self,
        _: &mut EventContext,
        event: &DragEvent<'_>,
    ) -> Result<DropResponse, RuntimeError> {
        if event.phase() == DragPhase::Drop {
            self.0.set(self.0.get() + 1);
        }
        Ok(DropResponse::Accepted(DropOperation::Move))
    }
    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        painter.fill_rect(Rect::from_size(painter.size()), scene_color());
        Ok(())
    }
}
fn scene_color() -> Color {
    Color::from_srgb8(200, 30, 90, 255)
}

/// Gives every child the whole area, the last on top.
struct Layers(Vec<Element>);
impl Component for Layers {
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.0)
    }
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn stacks_children(&self) -> bool {
        true
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        for index in 0..cx.len() {
            cx.place(index, Rect::from_size(size))?;
        }
        Ok(())
    }
}

/// Starts a drag as soon as a held press moves.
#[derive(Default)]
struct Source(bool);
impl Component for Source {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        match event.kind() {
            PointerKind::Press(_) => {
                cx.capture_pointer()?;
                self.0 = true;
            }
            PointerKind::Move if self.0 => {
                self.0 = false;
                let preview = DragPreview::none();
                cx.start_drag(DragPayload::new(()), DropOperations::MOVE, preview)?;
            }
            _ => return Ok(InputOutcome::Ignored),
        }
        Ok(InputOutcome::Handled)
    }
}

#[test]
fn edges_and_dividers_claim_and_the_center_does_not() -> TestResult {
    for fixed in [false, true] {
        for open in [false, true] {
            let mut ui = ui();
            let layout = layout(open);
            let layout = if fixed { layout.fixed() } else { layout };
            ui.mount_tree(Element::new("shell", layout))?;
            settle(&mut ui);
            let points = [TOOLS, TOOLS_DIVIDER, SIDEBAR, DIVIDER, CENTER];
            let expected = [true, true, true, true, !open];
            assert_eq!(hits(&ui, points), expected, "{fixed}, {open}");
        }
    }
    Ok(())
}

#[test]
fn content_in_an_open_center_claims_its_own_bounds() -> TestResult {
    let mut ui = ui();
    let panel = Container::new(text("panel")).preferred_size(Size::from([100, 50]));
    let center = Column::new([panel.key("panel-box"), open_space().with_grow(1)])
        .align(Align::Start)
        .key("center-column")
        .with_pass_through(true);
    let layout = edges().center(center).center_pass_through(true).fixed();
    ui.mount_tree(Element::new("shell", layout))?;
    settle(&mut ui);
    assert_eq!(hits(&ui, [[230.0, 90.0], CENTER]), [true, false]);
    Ok(())
}

#[test]
fn a_divider_in_an_open_layout_drags_cancels_and_takes_keys() -> TestResult {
    let mut ui = ui();
    let root = ui.mount_tree(Element::new("shell", layout(true).fixed()))?;
    settle(&mut ui);
    let edge = |ui: &Runtime| hits(ui, [[254.0, 300.0], [258.0, 300.0], [268.0, 300.0]]);
    assert!(send(&mut ui, DIVIDER, PRESS));
    // The gesture stays with the interface over the open center.
    assert!(send(&mut ui, [264.0, 300.0], PointerKind::Move));
    assert!(send(&mut ui, [264.0, 300.0], RELEASE));
    settle(&mut ui);
    assert_eq!(edge(&ui), [true, true, false], "the sidebar is 260 wide");

    send(&mut ui, [264.0, 300.0], PRESS);
    send(&mut ui, [400.0, 300.0], PointerKind::Move);
    settle(&mut ui);
    Driver::new(&mut ui).key(KeyCode::Escape)?;
    send(&mut ui, [400.0, 300.0], RELEASE);
    settle(&mut ui);
    assert_eq!(edge(&ui), [true, true, false], "Escape restores it");

    let split = ui.find_descendant(&root, "split-left")?.ok_or("no split")?;
    ui.focus(&split)?;
    Driver::new(&mut ui).key(KeyCode::PageDown)?;
    settle(&mut ui);
    assert_eq!(edge(&ui), [true; 3], "32 wider with the keyboard");
    Ok(())
}

#[test]
fn perpendicular_dividers_meet_without_taking_each_others_hits() -> TestResult {
    let mut ui = ui();
    let layout = layout(true).fixed().top_resizable(true);
    let root = ui.mount_tree(Element::new("shell", layout))?;
    settle(&mut ui);
    let width = |ui: &Runtime, key: &str| {
        let widget = ui.find_descendant(&root, key).unwrap().unwrap();
        ui.bounds(&widget).unwrap().unwrap()
    };
    send(&mut ui, TOOLS_DIVIDER, PRESS);
    send(&mut ui, [400.0, 94.0], PointerKind::Move);
    send(&mut ui, [400.0, 94.0], RELEASE);
    settle(&mut ui);
    assert_eq!(width(&ui, "top").height(), 90.0);
    assert_eq!(width(&ui, "left").width(), 200.0);
    send(&mut ui, DIVIDER, PRESS);
    send(&mut ui, [234.0, 300.0], PointerKind::Move);
    send(&mut ui, [234.0, 300.0], RELEASE);
    settle(&mut ui);
    assert_eq!(width(&ui, "top").height(), 90.0);
    assert_eq!(width(&ui, "left").width(), 230.0);
    Ok(())
}

#[test]
fn a_marked_split_of_the_applications_own_keeps_its_divider() -> TestResult {
    for locked in [false, true] {
        let mut ui = ui();
        let second = Element::spacer("second").with_pass_through(true);
        let split = SplitPane::new(SplitAxis::LeftRight, open_space(), second)
            .sizing(SplitSizing::first(Length::from(200)));
        let split = if locked { split.locked() } else { split };
        ui.mount_tree(Element::new("split", split).with_pass_through(true))?;
        settle(&mut ui);
        assert_eq!(hits(&ui, [SIDEBAR, DIVIDER, CENTER]), [false, true, false]);
        send(&mut ui, DIVIDER, PointerKind::Move);
        settle(&mut ui);
        let resize = ui.cursor_icon() == CursorIcon::ResizeHorizontal;
        assert_eq!(resize, !locked);
    }
    Ok(())
}

#[test]
fn a_popup_over_a_divider_is_hit_first() -> TestResult {
    let mut ui = ui();
    let open = ui.signal(false);
    let presses = Rc::new(Cell::new(0));
    let count = presses.clone();
    let body = Container::new(Element::new(
        "body",
        Button::new("Body", move |_| {
            count.set(count.get() + 1);
            Ok(())
        }),
    ))
    .preferred_size(Size::from([600, 400]));
    // Short, so the popup opens below it and across the divider.
    let popover = Popover::new(open.clone(), text("anchor"), body.key("wide")).key("popover");
    let layout = edges()
        .left(Column::new([popover]).align(Align::Start).key("column"))
        .center(open_space())
        .center_pass_through(true);
    ui.mount_tree(Element::new("shell", layout.fixed()))?;
    settle(&mut ui);
    open.set(true)?;
    settle(&mut ui);
    let over = [204.0, 200.0];
    assert!(send(&mut ui, over, PRESS));
    send(&mut ui, over, RELEASE);
    settle(&mut ui);
    assert!(open.get()?, "a press on the divider would dismiss it");
    assert_eq!(presses.get(), 1);
    Ok(())
}

#[test]
fn a_wheel_over_the_open_center_reaches_the_host_but_a_scroll_bar_claims() -> TestResult {
    let mut ui = ui();
    ui.mount_tree(Element::new("shell", layout(true)))?;
    settle(&mut ui);
    let wheel =
        |ui: &mut Runtime, point: [f32; 2]| send(ui, point, PointerKind::Scroll(at([0.0, 40.0])));
    assert!(!wheel(&mut ui, CENTER));
    assert!(wheel(&mut ui, SIDEBAR));

    let mut ui = self::ui();
    let tall = Container::new(open_space())
        .preferred_size(Size::from([100, 3000]))
        .key("tall")
        .with_pass_through(true);
    let layout = edges().center(tall).center_pass_through(true);
    ui.mount_tree(Element::new("shell", layout))?;
    settle(&mut ui);
    assert_eq!(hits(&ui, [CENTER, [796.0, 100.0]]), [false, true]);
    Ok(())
}

#[cfg(feature = "cpu")]
#[test]
fn the_scene_below_shows_unchanged_in_the_open_center() -> TestResult {
    for open in [false, true] {
        let mut ui = ui();
        let shell = Element::new("shell", layout(open).fixed());
        let scene = Element::new("scene", Scene::default());
        ui.mount_tree(Element::new("layers", Layers(vec![scene, shell])))?;
        settle(&mut ui);
        let image = cpu::CpuRenderer::new().render(&ui.paint()?)?;
        let pixel = |[x, y]: [f32; 2]| {
            let start = (y as usize * 800 + x as usize) * 4;
            <[u8; 4]>::try_from(&image.pixels()[start..start + 4]).unwrap()
        };
        let scene = scene_color().to_srgb8();
        assert_eq!(pixel(CENTER) == scene, open);
        assert_ne!(pixel(SIDEBAR), scene);
        assert_ne!(pixel(TOOLS), scene);
    }
    Ok(())
}

#[test]
fn space_without_a_center_is_open_too() -> TestResult {
    let one = RegionLayout::new()
        .left(text("sidebar"))
        .left_width(Length::from(200));
    for (layout, tools) in [(one, false), (edges(), true)] {
        let mut ui = ui();
        ui.mount_tree(Element::new("shell", layout.center_pass_through(true)))?;
        settle(&mut ui);
        assert_eq!(hits(&ui, [TOOLS, SIDEBAR, CENTER]), [tools, true, false]);
    }
    let mut ui = ui();
    let empty = RegionLayout::new().center_pass_through(true);
    ui.mount_tree(Element::new("shell", empty))?;
    settle(&mut ui);
    assert_eq!(hits(&ui, [CENTER]), [false]);
    Ok(())
}

#[test]
fn switching_keeps_the_divider_and_refreshes_hover_and_a_drag() -> TestResult {
    let mut ui = ui();
    let below = Scene::default();
    let describe = |open: bool| {
        let shell = edges()
            .top(Element::new("source", Source::default()))
            .center(open_space())
            .center_pass_through(open)
            .fixed();
        [
            Element::new("scene", below.clone()),
            Element::new("shell", shell),
        ]
    };
    let root = ui.mount_tree(Element::new("layers", Layers(describe(false).into())))?;
    settle(&mut ui);
    send(&mut ui, DIVIDER, PRESS);
    send(&mut ui, [264.0, 300.0], PointerKind::Move);
    send(&mut ui, [264.0, 300.0], RELEASE);
    settle(&mut ui);
    let left = ui.find_descendant(&root, "left")?.ok_or("no sidebar")?;
    let width = |ui: &Runtime| ui.bounds(&left).unwrap().unwrap().width();
    assert_eq!(width(&ui), 260.0);
    // The pointer rests in the center while the mark changes.
    send(&mut ui, CENTER, PointerKind::Move);
    settle(&mut ui);
    for open in [true, false, true] {
        ui.reconcile_children(&root, describe(open).into())?;
        settle(&mut ui);
        assert_eq!(width(&ui), 260.0);
        assert_eq!(below.1.get(), open);
    }
    // A drag held still over the center finds its new target.
    for open in [false, true] {
        ui.reconcile_children(&root, describe(!open).into())?;
        settle(&mut ui);
        send(&mut ui, TOOLS, PRESS);
        for point in [[410.0, 40.0], CENTER] {
            send(&mut ui, point, PointerKind::Move);
            settle(&mut ui);
        }
        let before = below.0.get();
        ui.reconcile_children(&root, describe(open).into())?;
        settle(&mut ui);
        send(&mut ui, CENTER, RELEASE);
        settle(&mut ui);
        assert_eq!(below.0.get() - before, usize::from(open));
    }
    Ok(())
}

#[test]
fn marked_owners_around_an_unmarked_layout_keep_its_center_open() -> TestResult {
    let mut ui = ui();
    let (toasts, dialogs) = (ToastController::new(&ui), DialogController::new(&ui));
    let describe = |open: bool| {
        let shell = Element::new("shell", layout(open).fixed());
        let alert = AlertDialog::new(dialogs.clone(), shell, "Sure?", "Really", "Yes");
        let alert = alert.key("alert").with_pass_through(true);
        [ToastHost::new(toasts.clone(), alert)
            .key("toasts")
            .with_pass_through(true)]
    };
    let root =
        ui.mount_tree(Element::new("root", Layers(describe(true).into())).with_pass_through(true))?;
    for open in [true, false, true] {
        ui.reconcile_children(&root, describe(open).into())?;
        settle(&mut ui);
        assert_eq!(hits(&ui, [SIDEBAR, DIVIDER, CENTER]), [true, true, !open]);
    }
    Ok(())
}
