//! Overlay owners around content that lets the pointer through: the wrappers
//! they build never claim a point, so the owner's own mark decides.

use pert_ui::{
    component::*, host::HostIntegration, inspection::PressTarget, prelude::*, testing::Driver, *,
};
use std::{cell::Cell, rc::Rc, time::Duration};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn ui() -> Runtime {
    let ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(800.0, 600.0, 1.0).unwrap())
        .unwrap();
    ui
}
fn at(x: f32, y: f32) -> Point {
    Point::new(x, y).unwrap()
}
/// On the button at the top left of [`page`].
fn button() -> Point {
    at(12.0, 12.0)
}
/// In the empty part of [`page`].
fn hole() -> Point {
    at(400.0, 400.0)
}

/// Gives every child the whole area, the last on top.
struct Layers(Vec<Element>);
impl Component for Layers {
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.0)
    }
    fn reconcile(&mut self, _: Self) -> Option<Invalidation> {
        None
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

/// What a host draws below the interface. It counts drops.
#[derive(Default)]
struct Scene(Rc<Cell<usize>>);
impl Component for Scene {
    fn reconcile(&mut self, _: Self) -> Option<Invalidation> {
        None
    }
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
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
}

/// Starts a drag as soon as a held press moves.
#[derive(Default)]
struct Source {
    held: bool,
}
impl Component for Source {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::from([40, 40]))
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        match event.kind() {
            PointerKind::Press(_) => {
                cx.capture_pointer()?;
                self.held = true;
            }
            PointerKind::Move if self.held => {
                self.held = false;
                cx.start_drag(
                    DragPayload::new(()),
                    DropOperations::MOVE,
                    DragPreview::none(),
                )?;
            }
            _ => return Ok(InputOutcome::Ignored),
        }
        Ok(InputOutcome::Handled)
    }
}

/// Declines the pointer below its first 40 pixels by itself.
struct Holed;
impl Component for Holed {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn hit_test(&self, point: Point) -> bool {
        point.y() < 40.0
    }
}

fn first_row(first: Element, marked: bool) -> Element {
    Column::new([
        first,
        Element::spacer("space")
            .with_pass_through(marked)
            .with_grow(1),
    ])
    .key("page")
    .with_pass_through(marked)
}
fn page(marked: bool) -> Element {
    first_row(
        Element::new("tool", Button::new("Tool", |_| Ok(()))),
        marked,
    )
}
fn layers(owner: Element) -> Element {
    Element::new(
        "layers",
        Layers(vec![Element::new("scene", Scene::default()), owner]),
    )
    .with_pass_through(true)
}

type Build = fn(&Runtime, Element) -> Element;
/// Every overlay owner, by name.
fn owners() -> Vec<(&'static str, Build)> {
    vec![
        ("toast host", |ui, content| {
            ToastHost::new(ToastController::new(ui), content).key("overlay")
        }),
        ("dialog", |ui, content| {
            let body = Element::new("body", Label::new("Body"));
            Dialog::new(DialogController::new(ui), content, body).key("overlay")
        }),
        ("alert dialog", |ui, content| {
            AlertDialog::new(DialogController::new(ui), content, "Sure?", "Really", "Yes")
                .key("overlay")
        }),
        ("file dialog", |ui, content| {
            let files = FileDialogController::new(ui, ["/r"], |_| {}).unwrap();
            FileDialog::in_window(ui, &files, content).key("overlay")
        }),
        ("popover", |ui, content| {
            let body = Element::new("body", Label::new("Body"));
            Popover::new(ui.signal(false), content, body).key("overlay")
        }),
        ("tooltip", |_, content| {
            Tooltip::new(content, "Help").key("overlay")
        }),
        ("context menu", |ui, content| {
            let items = vec![MenuItem::new("run", "Run", |_| Ok(()))];
            ContextMenu::new(ui, content, items).unwrap().key("overlay")
        }),
        ("quick pick", |ui, content| {
            QuickPick::new(QuickPickController::new(ui), content, |_, _| {
                Ok(PickChoice::Done)
            })
            .key("overlay")
        }),
        ("command palette", |ui, content| {
            CommandPalette::new(CommandPaletteController::new(ui), content).key("overlay")
        }),
    ]
}

fn target(ui: &Runtime, point: Point) -> PressTarget {
    ui.press_target(&ui.primary_window(), point).unwrap()
}
fn named(ui: &Runtime, root: &WidgetId, key: &str) -> WidgetId {
    ui.find_descendant(root, key).unwrap().unwrap()
}
fn send(ui: &mut Runtime, point: Point, kind: PointerKind) -> bool {
    ui.dispatch_pointer(PointerEvent::new(point, kind))
        .unwrap()
        .claimed_by_ui
}
const PRESS: PointerKind = PointerKind::Press(PointerButton::Primary);
const RELEASE: PointerKind = PointerKind::Release(PointerButton::Primary);

#[test]
fn a_marked_owner_lets_the_pointer_through_and_an_unmarked_one_claims_it() -> TestResult {
    for (name, build) in owners() {
        for marked in [true, false] {
            let mut ui = ui();
            let owner = build(&ui, page(true)).with_pass_through(marked);
            let root = ui.mount_tree(layers(owner))?;
            ui.flush(Duration::ZERO)?;
            let bar = named(&ui, &root, "tool");
            assert_eq!(
                target(&ui, button()),
                PressTarget::Component(bar),
                "{name}, {marked}"
            );
            let below = named(&ui, &root, if marked { "scene" } else { "overlay" });
            assert_eq!(
                target(&ui, hole()),
                PressTarget::Component(below),
                "{name}, {marked}"
            );
        }
    }
    Ok(())
}

#[test]
fn a_component_that_declines_points_itself_is_respected() -> TestResult {
    for (name, build) in owners() {
        let mut ui = ui();
        let owner = build(&ui, Element::new("holed", Holed)).with_pass_through(true);
        // Without a scene, so that nothing at all is below.
        let root = Element::new("layers", Layers(vec![owner])).with_pass_through(true);
        ui.mount_tree(root)?;
        ui.flush(Duration::ZERO)?;
        assert!(ui.pointer_hits_ui(button()), "{name}");
        assert!(!ui.pointer_hits_ui(hole()), "{name}");
        // The host owns the whole gesture, also where it ends over a control.
        assert!(!send(&mut ui, hole(), PRESS), "{name}");
        assert!(!send(&mut ui, button(), RELEASE), "{name}");
        assert!(send(&mut ui, button(), PRESS), "{name}");
        assert!(send(&mut ui, hole(), RELEASE), "{name}");
    }
    Ok(())
}

#[test]
fn ordinary_content_is_still_what_a_press_reaches() -> TestResult {
    for (name, build) in owners() {
        let mut ui = ui();
        let owner = build(&ui, page(false)).with_pass_through(true);
        let root = ui.mount_tree(layers(owner))?;
        ui.flush(Duration::ZERO)?;
        let hit = target(&ui, hole());
        let inside = ["space", "page"].map(|key| PressTarget::Component(named(&ui, &root, key)));
        assert!(inside.contains(&hit), "{name}: {hit:?}");
    }
    Ok(())
}

#[test]
fn marking_by_redescription_changes_the_hit() -> TestResult {
    let mut ui = ui();
    let toasts = ToastController::new(&ui);
    let describe = |marked| {
        let owner = ToastHost::new(toasts.clone(), page(marked)).key("overlay");
        vec![
            Element::new("scene", Scene::default()),
            owner.with_pass_through(true),
        ]
    };
    let root = ui.mount_tree(Element::new("layers", Layers(describe(false))))?;
    for marked in [false, true, false] {
        ui.reconcile_children(&root, describe(marked))?;
        let now = ui.now();
        ui.flush(now)?;
        let scene = PressTarget::Component(named(&ui, &root, "scene"));
        assert_eq!(target(&ui, hole()) == scene, marked);
    }
    Ok(())
}

#[test]
fn focus_on_a_toast_moves_only_for_ordinary_content() -> TestResult {
    for marked in [false, true] {
        let mut ui = ui();
        let toasts = ToastController::new(&ui);
        toasts.push(Toast::new("Saved").action("Undo", |_| Ok(())))?;
        let host = ToastHost::new(toasts, page(marked)).key("overlay");
        let split = SplitPane::new(
            SplitAxis::LeftRight,
            host,
            Element::new("side", Label::new("Side")),
        )
        .sizing(SplitSizing::first(Length::from(600)));
        let root = ui.mount_tree(split.key("split"))?;
        ui.flush(Duration::ZERO)?;
        let stack = named(&ui, &root, "toasts");
        ui.focus(&stack)?;
        ui.flush(Duration::ZERO)?;
        let owner = PressTarget::Component(named(&ui, &root, "overlay"));
        assert_eq!(target(&ui, hole()) == owner, marked);
        send(&mut ui, hole(), PRESS);
        send(&mut ui, hole(), RELEASE);
        let expected = if marked { stack } else { root };
        assert_eq!(ui.focused(), Some(expected), "{marked}");
    }
    Ok(())
}

#[test]
fn open_surfaces_claim_the_pointer_over_a_hole() -> TestResult {
    let mut ui = ui();
    let open = ui.signal(true);
    let body = Element::new("body", Button::new("Body", |_| Ok(())));
    let owner = Popover::new(open.clone(), page(true), body).key("overlay");
    // A popup never covers its anchor, so leave room for it in the window.
    let framed = Container::new(owner.with_pass_through(true))
        .preferred_size(Size::from([600, 450]))
        .key("framed");
    let corner = Column::new([framed.with_pass_through(true)]).align(Align::Start);
    let root = ui.mount_tree(layers(corner.key("corner").with_pass_through(true)))?;
    ui.flush(Duration::ZERO)?;
    assert!(open.get()?, "it found room");
    assert!(matches!(target(&ui, hole()), PressTarget::Dismisses(_)));
    assert!(send(&mut ui, hole(), PRESS), "dismisses");
    assert!(send(&mut ui, hole(), RELEASE));
    assert!(!open.get()?);
    let now = ui.now();
    ui.flush(now)?;
    let scene = PressTarget::Component(named(&ui, &root, "scene"));
    assert_eq!(target(&ui, hole()), scene, "closed again");

    for alert in [false, true] {
        let mut ui = self::ui();
        let dialog = DialogController::new(&ui);
        let owner = if alert {
            AlertDialog::new(dialog.clone(), page(true), "Sure?", "Really", "Yes").key("overlay")
        } else {
            let body = Element::new("body", Button::new("Body", |_| Ok(())));
            Dialog::new(dialog.clone(), page(true), body).key("overlay")
        };
        ui.mount_tree(layers(owner.with_pass_through(true)))?;
        dialog.open()?;
        ui.flush(Duration::ZERO)?;
        for corner in [at(780.0, 580.0), button()] {
            assert!(
                matches!(target(&ui, corner), PressTarget::Blocked { .. }),
                "{alert}"
            );
            assert!(send(&mut ui, corner, PRESS), "{alert}");
            assert!(send(&mut ui, corner, RELEASE), "{alert}");
        }
    }
    Ok(())
}

#[test]
fn an_open_file_dialog_blocks_its_own_scope() -> TestResult {
    for view in [false, true] {
        let mut ui = ui();
        ui.set_viewport(Viewport::new(1400.0, 600.0, 1.0)?)?;
        let files = FileDialogController::new(&ui, ["/r"], |_| {})?;
        let owner = if view {
            FileDialog::in_view(&ui, &files, page(true))
        } else {
            FileDialog::in_window(&ui, &files, page(true))
        };
        let root = Row::new([
            owner.key("overlay").with_pass_through(true).with_grow(3),
            Element::new("sibling", Button::new("Sibling", |_| Ok(()))).with_grow(1),
        ])
        .align(Align::Stretch);
        let root = ui.mount_tree(root.key("root"))?;
        files.open(FileDialogRequest::new(FileDialogMode::OpenFile))?;
        ui.flush(Duration::ZERO)?;
        assert!(matches!(
            target(&ui, at(2.0, 598.0)),
            PressTarget::Blocked { .. }
        ));
        assert!(send(&mut ui, at(2.0, 598.0), PRESS));
        assert!(send(&mut ui, at(2.0, 598.0), RELEASE));
        let sibling = named(&ui, &root, "sibling");
        let bounds = ui.bounds(&sibling)?.unwrap();
        let hit = target(&ui, at(bounds.x() + bounds.width() - 8.0, 12.0));
        assert_eq!(hit == PressTarget::Component(sibling), view, "{hit:?}");
    }
    Ok(())
}

#[test]
fn a_context_menu_opens_only_where_it_is_reached() -> TestResult {
    for (marked, point, opens) in [
        (true, button(), true),
        (true, hole(), false),
        (false, button(), true),
        (false, hole(), true),
    ] {
        let mut ui = ui();
        let items = vec![MenuItem::new("run", "Run", |_| Ok(()))];
        let owner = ContextMenu::new(&ui, page(true), items)?.key("overlay");
        let root = ui.mount_tree(layers(owner.with_pass_through(marked)))?;
        ui.flush(Duration::ZERO)?;
        send(&mut ui, point, PointerKind::Press(PointerButton::Secondary));
        let now = ui.now();
        ui.flush(now)?;
        let owner = named(&ui, &root, "overlay");
        let expanded = Driver::new(&mut ui).semantics(&owner)?.expanded;
        assert_eq!(expanded, Some(opens), "{marked}, {point:?}");
    }
    Ok(())
}

#[test]
fn a_tooltip_follows_the_pointer_out_into_a_hole_but_keeps_help_for_focus() -> TestResult {
    let mut ui = ui();
    let owner = Tooltip::new(page(true), "Help").key("overlay");
    // Help never covers its anchor, so leave room for it in the window.
    let framed = Container::new(owner.with_pass_through(true))
        .preferred_size(Size::from([600, 450]))
        .key("framed");
    let corner = Column::new([framed.with_pass_through(true)]).align(Align::Start);
    let root = ui.mount_tree(layers(corner.key("corner").with_pass_through(true)))?;
    ui.flush(Duration::ZERO)?;
    let popup = named(&ui, &root, "popup");
    let mut now = Duration::ZERO;
    // The first flush starts the delay, the second is past it.
    let mut wait = |ui: &mut Runtime| {
        for step in [1, 2] {
            now += Duration::from_secs(step);
            ui.flush(now).unwrap();
        }
        popup.is_visible()
    };
    send(&mut ui, hole(), PointerKind::Move);
    assert!(!wait(&mut ui), "no help over a hole");
    send(&mut ui, button(), PointerKind::Move);
    ui.flush(ui.now() + Duration::from_millis(100))?;
    send(&mut ui, hole(), PointerKind::Move);
    assert!(!wait(&mut ui), "pending help is cancelled");
    send(&mut ui, button(), PointerKind::Move);
    assert!(wait(&mut ui), "help over the button");
    send(&mut ui, hole(), PointerKind::Move);
    assert!(!wait(&mut ui), "help ends in the hole");
    let bar = named(&ui, &root, "tool");
    ui.focus(&bar)?;
    assert!(wait(&mut ui), "focus in the anchor holds the help");
    Ok(())
}

#[test]
fn a_drop_reaches_what_lies_below_a_hole() -> TestResult {
    for marked in [true, false] {
        let mut ui = ui();
        let drops = Rc::new(Cell::new(0));
        let content = first_row(Element::new("source", Source::default()), true);
        let owner = ToastHost::new(ToastController::new(&ui), content).key("overlay");
        ui.mount_tree(
            Element::new(
                "layers",
                Layers(vec![
                    Element::new("scene", Scene(drops.clone())),
                    owner.with_pass_through(marked),
                ]),
            )
            .with_pass_through(true),
        )?;
        ui.flush(Duration::ZERO)?;
        send(&mut ui, button(), PRESS);
        for point in [at(30.0, 30.0), at(300.0, 300.0), hole()] {
            send(&mut ui, point, PointerKind::Move);
            let now = ui.now();
            ui.flush(now)?;
        }
        send(&mut ui, hole(), RELEASE);
        assert_eq!(drops.get(), usize::from(marked));
    }
    Ok(())
}
