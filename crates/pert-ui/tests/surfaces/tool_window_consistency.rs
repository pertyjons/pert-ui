//! Tool window layouts keep their state and their presented parts in step:
//! an application change made outside a flush, a workspace restore, a reveal
//! and a redescription never leave a layout that cannot be laid out.
use pert_ui::*;
use std::time::Duration;

fn center(rect: Rect) -> (f32, f32) {
    (
        rect.x() + rect.width() / 2.0,
        rect.y() + rect.height() / 2.0,
    )
}

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn button(key: &str) -> Element {
    Element::new(key, Button::new(key, |_| Ok(())))
}

fn window(key: &str, edge: ToolEdge) -> ToolWindow {
    ToolWindow::new(key, format!("{key} title"), button(&format!("{key}-body")))
        .icon(Icon::Folder)
        .edge(edge)
}

fn shown(ui: &Runtime, key: &str) -> bool {
    ui.inspect()
        .components
        .iter()
        .any(|component| component.key == key && component.visible)
}

fn rect(ui: &Runtime, root: &WidgetId, key: &str) -> Rect {
    let id = ui
        .find_descendant(root, key)
        .unwrap()
        .unwrap_or_else(|| panic!("{key} is not mounted"));
    ui.bounds(&id).unwrap().unwrap()
}

fn pointer(ui: &mut Runtime, x: f32, y: f32, kind: PointerKind) {
    ui.pointer_input(PointerEvent::new(Point::new(x, y).unwrap(), kind))
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();
}

/// What makes the runtime lay out again between an application change and
/// the next flush.
#[derive(Clone, Copy, Debug)]
enum Disturbance {
    /// The window takes another size.
    Viewport,
    /// The center's content changes size; the layout keeps its own.
    Content,
}

struct Fixture {
    ui: Runtime,
    root: WidgetId,
    controller: ToolWindowController,
    note: Signal<String>,
}

/// `files` and `search` share the left start group, `outline` is in the left
/// end group and `log` is on the bottom. `files`, `outline` and `log` start
/// expanded.
fn fixture() -> Fixture {
    let mut ui = Runtime::new();
    ui.set_viewport(Viewport::new(800.0, 600.0, 1.0).unwrap())
        .unwrap();
    let controller = ToolWindowController::new();
    let note = ui.signal(String::from("note"));
    let root = ui
        .mount_tree(Element::new(
            "frame",
            ToolWindowLayout::new(Element::new("main", Label::new(&note)))
                .edge(ToolEdge::Left, EdgeMode::Stripe)
                .edge(ToolEdge::Bottom, EdgeMode::Stripe)
                .window(window("files", ToolEdge::Left))
                .window(window("search", ToolEdge::Left))
                .window(window("outline", ToolEdge::Left).group(StripeGroup::End))
                .window(window("log", ToolEdge::Bottom))
                .controller(&controller),
        ))
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    for key in ["files", "outline", "log"] {
        controller.expand(key).unwrap();
    }
    ui.flush(Duration::ZERO).unwrap();
    Fixture {
        ui,
        root,
        controller,
        note,
    }
}

impl Fixture {
    fn disturb(&mut self, disturbance: Disturbance) {
        match disturbance {
            Disturbance::Viewport => self
                .ui
                .set_viewport(Viewport::new(990.0, 560.0, 1.0).unwrap())
                .unwrap(),
            Disturbance::Content => {
                self.note
                    .set(String::from("a considerably longer note than before"))
                    .unwrap();
            }
        }
    }
    /// Flushes twice: a layout that failed once must not be hidden by a
    /// second flush, and one that succeeded must stay settled.
    fn settle(&mut self, what: &str) {
        for pass in ["first", "second"] {
            assert_eq!(
                self.ui.flush(Duration::ZERO).map(drop),
                Ok(()),
                "{what}: {pass} flush"
            );
        }
    }
    fn shown(&self, key: &str) -> bool {
        shown(&self.ui, &format!("{key}-body"))
    }
}

type Step = fn(&mut Fixture) -> Result<(), RuntimeError>;
type Check = fn(&Fixture);

/// Every controller change that alters which parts the layout shows, with
/// the state it must present afterwards.
fn changes() -> Vec<(&'static str, Step, Check)> {
    vec![
        (
            "collapse",
            |f| f.controller.collapse("files").map(drop),
            |f| assert!(!f.shown("files")),
        ),
        (
            "collapse the only panel of an edge",
            |f| f.controller.collapse("log").map(drop),
            |f| {
                assert!(!f.shown("log"));
                assert!(!shown(&f.ui, "divider-bottom"));
            },
        ),
        (
            "expand over a sibling of the group",
            |f| f.controller.expand("search").map(drop),
            |f| {
                assert!(f.shown("search"));
                assert!(!f.shown("files"));
            },
        ),
        (
            "float a docked tool window",
            |f| {
                f.controller
                    .set_mode("files", ToolWindowMode::Floating)
                    .map(drop)
            },
            |f| {
                assert!(f.shown("files"));
                assert!(f.shown("outline"));
            },
        ),
        (
            "float the last docked tool window of an edge",
            |f| {
                f.controller
                    .set_mode("log", ToolWindowMode::Floating)
                    .map(drop)
            },
            |f| {
                assert!(f.shown("log"));
                assert!(!shown(&f.ui, "divider-bottom"));
            },
        ),
        (
            "overlay the last docked tool window of an edge",
            |f| f.controller.set_overlay("log", true).map(drop),
            |f| {
                assert!(f.shown("log"));
                assert!(!shown(&f.ui, "divider-bottom"));
            },
        ),
        (
            "move an expanded tool window over another",
            |f| {
                f.controller
                    .move_to("files", ToolEdge::Bottom, StripeGroup::Start)
                    .map(drop)
            },
            |f| {
                assert!(f.shown("files"));
                assert!(!f.shown("log"));
            },
        ),
        (
            "move the last tool windows off an edge",
            |f| {
                f.controller
                    .move_to("log", ToolEdge::Left, StripeGroup::Start)
                    .map(drop)
            },
            |f| {
                assert!(f.shown("log"));
                assert!(!f.shown("files"));
                assert!(!shown(&f.ui, "divider-bottom"));
            },
        ),
        (
            "reorder",
            |f| f.controller.reorder("files", 1).map(drop),
            |f| {
                assert!(f.shown("files"));
                assert_eq!(
                    f.controller.placement("files").unwrap(),
                    (ToolEdge::Left, StripeGroup::Start, 1)
                );
            },
        ),
        (
            "show names",
            |f| f.controller.set_show_names(true).map(drop),
            |f| assert!(rect(&f.ui, &f.root, "stripe-left").width() > 40.0),
        ),
    ]
}

#[test]
fn a_controller_change_before_another_layout_pass_presents_the_new_state() {
    for disturbance in [Disturbance::Viewport, Disturbance::Content] {
        for (name, change, check) in changes() {
            let what = format!("{name}, {disturbance:?}");
            let mut fixture = fixture();
            change(&mut fixture).unwrap_or_else(|error| panic!("{what}: {error}"));
            fixture.disturb(disturbance);
            fixture.settle(&what);
            check(&fixture);
        }
    }
}

#[test]
fn a_controller_change_returning_from_floating_or_overlay_presents_the_new_state() {
    for disturbance in [Disturbance::Viewport, Disturbance::Content] {
        // Docking a floating tool window collapses the one docked in its group.
        let mut fixture = fixture();
        fixture
            .controller
            .set_mode("search", ToolWindowMode::Floating)
            .unwrap();
        fixture.controller.expand("search").unwrap();
        fixture.settle("float search");
        assert!(fixture.shown("search") && fixture.shown("files"));
        fixture
            .controller
            .set_mode("search", ToolWindowMode::Docked)
            .unwrap();
        fixture.disturb(disturbance);
        fixture.settle(&format!("dock a floating tool window, {disturbance:?}"));
        assert!(fixture.shown("search"));
        assert!(!fixture.shown("files"));

        // Docking an overlay brings the edge's divider back.
        let mut fixture = self::fixture();
        fixture.controller.set_overlay("log", true).unwrap();
        fixture.settle("overlay log");
        fixture.controller.set_overlay("log", false).unwrap();
        fixture.disturb(disturbance);
        fixture.settle(&format!("dock an overlay, {disturbance:?}"));
        assert!(fixture.shown("log"));
        assert!(shown(&fixture.ui, "divider-bottom"));
    }
}

#[test]
fn a_restore_a_reveal_and_a_redescription_before_another_layout_pass_stay_consistent() -> TestResult
{
    for disturbance in [Disturbance::Viewport, Disturbance::Content] {
        // Workspace restore to a state with other parts shown.
        let mut fixture = fixture();
        let saved = fixture.ui.capture_workspace()?;
        for key in ["files", "outline", "log"] {
            fixture.controller.collapse(key)?;
        }
        fixture.settle("collapse all");
        assert!(fixture.ui.restore_workspace(&saved)?.is_complete());
        fixture.disturb(disturbance);
        fixture.settle(&format!("restore, {disturbance:?}"));
        assert!(fixture.shown("files") && fixture.shown("outline") && fixture.shown("log"));

        // And to a state that hides parts now shown, which is the direction
        // that leaves a visible part unplaced if it goes wrong.
        let mut fixture = self::fixture();
        for key in ["files", "outline", "log"] {
            fixture.controller.collapse(key)?;
        }
        fixture.settle("collapse all");
        let collapsed = fixture.ui.capture_workspace()?;
        for key in ["files", "outline", "log"] {
            fixture.controller.expand(key)?;
        }
        fixture.settle("expand all");
        assert!(fixture.ui.restore_workspace(&collapsed)?.is_complete());
        fixture.disturb(disturbance);
        fixture.settle(&format!("restore to collapsed, {disturbance:?}"));
        assert!(!fixture.shown("files") && !fixture.shown("outline") && !fixture.shown("log"));
        assert!(!shown(&fixture.ui, "divider-bottom"));

        // A reveal expands a collapsed tool window over its group's sibling.
        let mut fixture = self::fixture();
        let body = fixture
            .ui
            .find_descendant(&fixture.root, "search-body")?
            .unwrap();
        fixture.ui.reveal(&body)?;
        fixture.disturb(disturbance);
        fixture.settle(&format!("reveal, {disturbance:?}"));
        assert!(fixture.shown("search"));
        assert!(!fixture.shown("files"));
    }

    // A redescription that removes an expanded tool window and an edge.
    for disturbance in [Disturbance::Viewport, Disturbance::Content] {
        let mut ui = Runtime::new();
        ui.set_viewport(Viewport::new(800.0, 600.0, 1.0)?)?;
        let controller = ToolWindowController::new();
        let note = ui.signal(String::from("note"));
        let describe = |bottom: bool| {
            let mut layout = ToolWindowLayout::new(Element::new("main", Label::new(&note)))
                .edge(ToolEdge::Left, EdgeMode::Stripe)
                .window(window("files", ToolEdge::Left))
                .controller(&controller);
            if bottom {
                layout = layout
                    .edge(ToolEdge::Bottom, EdgeMode::Stripe)
                    .window(window("log", ToolEdge::Bottom));
            }
            Element::new("frame", layout)
        };
        let parent = ui.mount_tree(Element::new("stack", Column::new([describe(true)])))?;
        ui.flush(Duration::ZERO)?;
        controller.expand("files")?;
        controller.expand("log")?;
        ui.flush(Duration::ZERO)?;
        ui.reconcile_children(&parent, vec![describe(false)])?;
        match disturbance {
            Disturbance::Viewport => ui.set_viewport(Viewport::new(990.0, 560.0, 1.0)?)?,
            Disturbance::Content => note.set(String::from("a considerably longer note"))?,
        }
        for pass in ["first", "second"] {
            assert_eq!(
                ui.flush(Duration::ZERO).map(drop),
                Ok(()),
                "redescription, {disturbance:?}: {pass} flush"
            );
        }
        assert!(shown(&ui, "files-body"));
        assert!(!shown(&ui, "log-body"));
    }
    Ok(())
}

#[test]
fn a_layout_recovers_from_a_failed_flush_once_its_state_is_valid_again() -> TestResult {
    // A tool window with an empty title cannot open its own native window:
    // the flush that asks for it fails, and the layout shows it docked.
    let mut ui = Runtime::new();
    ui.set_viewport(Viewport::new(800.0, 600.0, 1.0)?)?;
    let controller = ToolWindowController::new();
    ui.mount_tree(Element::new(
        "frame",
        ToolWindowLayout::new(button("main"))
            .edge(ToolEdge::Left, EdgeMode::Stripe)
            .window(window("good", ToolEdge::Left))
            .window(ToolWindow::new("bad", "", button("bad-body")))
            .controller(&controller),
    ))?;
    ui.flush(Duration::ZERO)?;
    controller.expand("good")?;
    ui.flush(Duration::ZERO)?;
    assert!(shown(&ui, "good-body"));

    controller.set_mode("bad", ToolWindowMode::Window)?;
    controller.expand("bad")?;
    ui.set_viewport(Viewport::new(990.0, 560.0, 1.0)?)?;
    assert_eq!(
        ui.flush(Duration::ZERO).map(drop),
        Err(RuntimeError::EmptyWindowTitle)
    );
    // The refused tool window docked over its group's sibling.
    assert_eq!(controller.mode("bad")?, ToolWindowMode::Docked);
    assert!(controller.is_expanded("bad")?);
    assert!(!controller.is_expanded("good")?);
    for pass in ["first", "second"] {
        assert_eq!(
            ui.flush(Duration::ZERO).map(drop),
            Ok(()),
            "{pass} flush after"
        );
    }
    assert!(shown(&ui, "bad-body"));
    assert!(!shown(&ui, "good-body"));
    Ok(())
}

#[test]
fn a_redescription_that_revokes_a_permission_cancels_the_held_gesture() -> TestResult {
    // Resizing: the divider follows the redescribed permission.
    let mut ui = Runtime::new();
    ui.set_viewport(Viewport::new(800.0, 600.0, 1.0)?)?;
    let controller = ToolWindowController::new();
    let describe = |resizable: bool, floatable: bool| {
        Element::new(
            "frame",
            ToolWindowLayout::new(button("main"))
                .edge(ToolEdge::Left, EdgeMode::Stripe)
                .window(window("files", ToolEdge::Left))
                .resizable(resizable)
                .floatable(floatable)
                .controller(&controller),
        )
    };
    let parent = ui.mount_tree(Element::new("stack", Column::new([describe(true, true)])))?;
    ui.flush(Duration::ZERO)?;
    let root = ui.find_descendant(&parent, "frame")?.unwrap();
    controller.expand("files")?;
    ui.flush(Duration::ZERO)?;
    let before = rect(&ui, &root, "files").width();
    let divider = rect(&ui, &root, "divider-left");
    let (x, y) = (
        divider.x() + divider.width() / 2.0,
        divider.y() + divider.height() / 2.0,
    );
    pointer(&mut ui, x, y, PointerKind::Press(PointerButton::Primary));
    pointer(&mut ui, x + 30.0, y, PointerKind::Move);
    assert_eq!(rect(&ui, &root, "files").width(), before + 30.0);
    ui.reconcile_children(&parent, vec![describe(false, true)])?;
    ui.flush(Duration::ZERO)?;
    assert_eq!(rect(&ui, &root, "files").width(), before, "restored");
    pointer(&mut ui, x + 60.0, y, PointerKind::Move);
    pointer(
        &mut ui,
        x + 60.0,
        y,
        PointerKind::Release(PointerButton::Primary),
    );
    assert_eq!(rect(&ui, &root, "files").width(), before);
    // A fresh press on the divider no longer resizes.
    pointer(&mut ui, x, y, PointerKind::Press(PointerButton::Primary));
    pointer(&mut ui, x + 30.0, y, PointerKind::Move);
    pointer(
        &mut ui,
        x + 30.0,
        y,
        PointerKind::Release(PointerButton::Primary),
    );
    assert_eq!(rect(&ui, &root, "files").width(), before);

    // Moving a floating frame: the panel follows the redescribed permission.
    controller.set_mode("files", ToolWindowMode::Floating)?;
    ui.flush(Duration::ZERO)?;
    let start = rect(&ui, &root, "files");
    let (x, y) = (start.x() + 24.0, start.y() + 8.0);
    pointer(&mut ui, x, y, PointerKind::Press(PointerButton::Primary));
    pointer(&mut ui, x + 30.0, y + 20.0, PointerKind::Move);
    assert_ne!(rect(&ui, &root, "files"), start);
    ui.reconcile_children(&parent, vec![describe(false, false)])?;
    ui.flush(Duration::ZERO)?;
    assert_eq!(rect(&ui, &root, "files"), start, "restored");
    pointer(&mut ui, x + 80.0, y + 70.0, PointerKind::Move);
    assert_eq!(rect(&ui, &root, "files"), start);
    Ok(())
}

#[test]
fn uncommitted_floating_and_split_drags_stay_out_of_workspace_capture() -> TestResult {
    let mut ui = Runtime::new();
    ui.set_viewport(Viewport::new(800.0, 600.0, 1.0)?)?;
    let controller = ToolWindowController::new();
    let root = ui.mount_tree(Element::new(
        "frame",
        ToolWindowLayout::new(button("main"))
            .edge(ToolEdge::Left, EdgeMode::Stripe)
            .window(window("files", ToolEdge::Left).expanded(true))
            .window(
                window("outline", ToolEdge::Left)
                    .group(StripeGroup::End)
                    .expanded(true),
            )
            .controller(&controller),
    ))?;
    ui.flush(Duration::ZERO)?;
    let before_split = ui.capture_workspace()?;
    let split = rect(&ui, &root, "split-left");
    let (x, y) = (
        split.x() + split.width() / 2.0,
        split.y() + split.height() / 2.0,
    );
    let initial_height = rect(&ui, &root, "files").height();
    pointer(&mut ui, x, y, PointerKind::Press(PointerButton::Primary));
    pointer(&mut ui, x, y + 40.0, PointerKind::Move);
    assert!(rect(&ui, &root, "files").height() > initial_height);
    assert_eq!(
        ui.capture_workspace()?,
        before_split,
        "uncommitted split drag must not appear in workspace capture"
    );
    ui.key_input(KeyCode::Escape, KeyAction::Press)?;
    ui.flush(Duration::ZERO)?;
    pointer(
        &mut ui,
        x,
        y + 40.0,
        PointerKind::Release(PointerButton::Primary),
    );
    assert_eq!(rect(&ui, &root, "files").height(), initial_height);

    // Floating frame move preview stays out of capture until release.
    controller.set_mode("files", ToolWindowMode::Floating)?;
    ui.flush(Duration::ZERO)?;
    let before_float = ui.capture_workspace()?;
    let frame = rect(&ui, &root, "files");
    let (fx, fy) = (frame.x() + 24.0, frame.y() + 8.0);
    pointer(&mut ui, fx, fy, PointerKind::Press(PointerButton::Primary));
    pointer(&mut ui, fx + 30.0, fy + 20.0, PointerKind::Move);
    assert_ne!(rect(&ui, &root, "files"), frame);
    assert_eq!(
        ui.capture_workspace()?,
        before_float,
        "uncommitted floating drag must not appear in workspace capture"
    );
    pointer(
        &mut ui,
        fx + 30.0,
        fy + 20.0,
        PointerKind::Release(PointerButton::Primary),
    );
    assert_ne!(
        ui.capture_workspace()?,
        before_float,
        "committed floating drag is captured after release"
    );
    Ok(())
}

#[test]
fn a_held_divider_cancels_when_a_replacement_panel_expands() -> TestResult {
    let mut ui = Runtime::new();
    ui.set_viewport(Viewport::new(800.0, 600.0, 1.0)?)?;
    let controller = ToolWindowController::new();
    let root = ui.mount_tree(Element::new(
        "frame",
        ToolWindowLayout::new(button("main"))
            .edge(ToolEdge::Left, EdgeMode::Stripe)
            .window(
                window("files", ToolEdge::Left)
                    .extent(Length::new(160.0)?)
                    .expanded(true),
            )
            .window(window("search", ToolEdge::Left).extent(Length::new(220.0)?))
            .controller(&controller),
    ))?;
    ui.flush(Duration::ZERO)?;
    let divider = rect(&ui, &root, "divider-left");
    let (x, y) = (
        divider.x() + divider.width() / 2.0,
        divider.y() + divider.height() / 2.0,
    );
    pointer(&mut ui, x, y, PointerKind::Press(PointerButton::Primary));
    pointer(&mut ui, x + 30.0, y, PointerKind::Move);
    assert_eq!(rect(&ui, &root, "files").width(), 190.0);

    // Expanding another tool in the same group replaces the resized panel;
    // the held drag must cancel instead of retargeting `search`.
    controller.expand("search")?;
    ui.flush(Duration::ZERO)?;
    assert_eq!(rect(&ui, &root, "search").width(), 220.0);
    pointer(&mut ui, x + 80.0, y, PointerKind::Move);
    pointer(
        &mut ui,
        x + 80.0,
        y,
        PointerKind::Release(PointerButton::Primary),
    );
    assert_eq!(rect(&ui, &root, "search").width(), 220.0);
    assert_eq!(controller.extent("search")?, None);
    assert_eq!(controller.extent("files")?, None);
    Ok(())
}

#[test]
fn a_recreated_tool_window_rejects_a_stale_stripe_drag() -> TestResult {
    let mut ui = Runtime::new();
    ui.set_viewport(Viewport::new(800.0, 600.0, 1.0)?)?;
    let controller = ToolWindowController::new();
    let describe = |with_a: bool| {
        let mut layout = ToolWindowLayout::new(button("main"))
            .edge(ToolEdge::Left, EdgeMode::Stripe)
            .edge(ToolEdge::Right, EdgeMode::Stripe)
            .controller(&controller);
        if with_a {
            layout = layout.window(window("a", ToolEdge::Left));
        }
        layout = layout.window(window("b", ToolEdge::Right));
        Element::new("frame", layout)
    };
    let parent = ui.mount_tree(Element::new("stack", Column::new([describe(true)])))?;
    ui.flush(Duration::ZERO)?;
    let root = ui.find_descendant(&parent, "frame")?.unwrap();
    let left_stripe = rect(&ui, &root, "stripe-left");
    let right_stripe = rect(&ui, &root, "stripe-right");
    let (sx, sy) = (
        left_stripe.x() + left_stripe.width() / 2.0,
        left_stripe.y() + left_stripe.height() / 2.0,
    );
    pointer(&mut ui, sx, sy, PointerKind::Press(PointerButton::Primary));
    pointer(&mut ui, sx + 30.0, sy, PointerKind::Move);

    // Remove and recreate `a` while the drag session is active.
    ui.reconcile_children(&parent, vec![describe(false)])?;
    ui.flush(Duration::ZERO)?;
    ui.reconcile_children(&parent, vec![describe(true)])?;
    ui.flush(Duration::ZERO)?;

    let (dx, dy) = (
        right_stripe.x() + right_stripe.width() / 2.0,
        right_stripe.y() + right_stripe.height() / 2.0,
    );
    pointer(&mut ui, dx, dy, PointerKind::Move);
    pointer(
        &mut ui,
        dx,
        dy,
        PointerKind::Release(PointerButton::Primary),
    );
    assert_eq!(
        controller.placement("a")?.0,
        ToolEdge::Left,
        "stale drag payload must not move the recreated tool window"
    );

    // Positive control: a fresh drag of the recreated tool moves it to Right.
    pointer(&mut ui, sx, sy, PointerKind::Press(PointerButton::Primary));
    pointer(&mut ui, sx + 30.0, sy, PointerKind::Move);
    pointer(&mut ui, dx, dy, PointerKind::Move);
    pointer(
        &mut ui,
        dx,
        dy,
        PointerKind::Release(PointerButton::Primary),
    );
    assert_eq!(controller.placement("a")?.0, ToolEdge::Right);
    Ok(())
}

#[test]
fn batched_replacement_and_controller_write_do_not_strand_preview() -> TestResult {
    let mut ui = Runtime::new();
    ui.set_viewport(Viewport::new(800.0, 600.0, 1.0)?)?;
    let controller = ToolWindowController::new();
    let root = ui.mount_tree(Element::new(
        "frame",
        ToolWindowLayout::new(button("main"))
            .window(window("a", ToolEdge::Left).expanded(true))
            .window(window("b", ToolEdge::Left))
            .controller(&controller),
    ))?;
    ui.flush(Duration::ZERO)?;
    let (dx, dy) = center(rect(&ui, &root, "divider-left"));
    pointer(&mut ui, dx, dy, PointerKind::Press(PointerButton::Primary));
    pointer(&mut ui, dx + 60.0, dy, PointerKind::Move);
    assert!(
        controller.extent("a")?.is_some(),
        "drag established preview"
    );

    // Same batch before flush: expand replacement `b` (collapsing `a`) and
    // write `b`'s extent via the controller, ending the edge's resize.
    controller.expand("b")?;
    controller.set_extent("b", Length::new(260.0)?)?;
    ui.flush(Duration::ZERO)?;
    pointer(
        &mut ui,
        dx + 60.0,
        dy,
        PointerKind::Release(PointerButton::Primary),
    );

    // Reopening `a` must not see the stranded preview from the abandoned drag.
    controller.expand("a")?;
    ui.flush(Duration::ZERO)?;
    assert_eq!(
        controller.extent("a")?,
        None,
        "collapsed panel must not retain a stranded preview extent"
    );
    Ok(())
}

#[test]
fn armed_stripe_press_and_key_reject_recreated_tool_without_intervening_flush() -> TestResult {
    let mut ui = Runtime::new();
    ui.set_viewport(Viewport::new(800.0, 600.0, 1.0)?)?;
    let controller = ToolWindowController::new();
    let describe = |with_a: bool| {
        let mut layout = ToolWindowLayout::new(button("main"))
            .edge(ToolEdge::Left, EdgeMode::Stripe)
            .edge(ToolEdge::Right, EdgeMode::Stripe)
            .controller(&controller);
        if with_a {
            layout = layout.window(window("a", ToolEdge::Left));
        }
        layout = layout.window(window("b", ToolEdge::Right));
        Element::new("frame", layout)
    };
    let parent = ui.mount_tree(Element::new("stack", Column::new([describe(true)])))?;
    ui.flush(Duration::ZERO)?;
    let root = ui.find_descendant(&parent, "frame")?.unwrap();
    let left_stripe = rect(&ui, &root, "stripe-left");
    let (sx, sy) = (
        left_stripe.x() + left_stripe.width() / 2.0,
        left_stripe.y() + 14.0,
    );

    // Arm a pointer press, remove and recreate `a` without flushing in between,
    // then release: must not activate the recreated tool.
    pointer(&mut ui, sx, sy, PointerKind::Press(PointerButton::Primary));
    ui.reconcile_children(&parent, vec![describe(false)])?;
    ui.reconcile_children(&parent, vec![describe(true)])?;
    ui.pointer_input(PointerEvent::new(
        Point::new(sx, sy)?,
        PointerKind::Release(PointerButton::Primary),
    ))?;
    ui.flush(Duration::ZERO)?;
    assert!(
        !controller.is_expanded("a")?,
        "armed pointer release must not toggle recreated incarnation"
    );

    // Same for keyboard Enter press + recreate without flush + release.
    let stripe = ui.find_descendant(&root, "stripe-left")?.unwrap();
    ui.focus(&stripe)?;
    ui.flush(Duration::ZERO)?;
    ui.key_input(KeyCode::Enter, KeyAction::Press)?;
    ui.reconcile_children(&parent, vec![describe(false)])?;
    ui.reconcile_children(&parent, vec![describe(true)])?;
    ui.key_input(KeyCode::Enter, KeyAction::Release)?;
    ui.flush(Duration::ZERO)?;
    assert!(
        !controller.is_expanded("a")?,
        "armed keyboard release must not toggle recreated incarnation"
    );
    Ok(())
}

#[test]
fn split_divider_drag_cancels_when_pair_switches_layer() -> TestResult {
    let mut ui = Runtime::new();
    ui.set_viewport(Viewport::new(800.0, 600.0, 1.0)?)?;
    let controller = ToolWindowController::new();
    let root = ui.mount_tree(Element::new(
        "frame",
        ToolWindowLayout::new(button("main"))
            .window(window("a", ToolEdge::Left).expanded(true))
            .window(
                window("b", ToolEdge::Left)
                    .group(StripeGroup::End)
                    .expanded(true),
            )
            .controller(&controller),
    ))?;
    ui.flush(Duration::ZERO)?;
    let (dx, dy) = center(rect(&ui, &root, "split-left"));
    pointer(&mut ui, dx, dy, PointerKind::Press(PointerButton::Primary));
    pointer(&mut ui, dx, dy + 40.0, PointerKind::Move);
    assert!(controller.group_split(ToolEdge::Left)?.is_some());

    // Switch both panels to overlay before flush: keys & incarnations match,
    // but the presentation layer changed, so the held split drag must cancel.
    controller.set_overlay("a", true)?;
    controller.set_overlay("b", true)?;
    ui.flush(Duration::ZERO)?;
    pointer(
        &mut ui,
        dx,
        dy + 80.0,
        PointerKind::Release(PointerButton::Primary),
    );
    assert_eq!(
        controller.group_split(ToolEdge::Left)?,
        None,
        "layer change must cancel held split drag instead of committing"
    );
    Ok(())
}

#[test]
fn a_no_op_reorder_keeps_the_persisted_global_order() -> TestResult {
    let mut ui = Runtime::new();
    ui.set_viewport(Viewport::new(800.0, 600.0, 1.0)?)?;
    let controller = ToolWindowController::new();
    ui.mount_tree(Element::new(
        "frame",
        ToolWindowLayout::new(button("main"))
            .edge(ToolEdge::Left, EdgeMode::Stripe)
            .edge(ToolEdge::Right, EdgeMode::Stripe)
            .window(window("a", ToolEdge::Left))
            .window(window("b", ToolEdge::Right))
            .window(window("c", ToolEdge::Left))
            .controller(&controller),
    ))?;
    ui.flush(Duration::ZERO)?;
    let before = ui.capture_workspace()?;
    assert!(!controller.reorder("a", 0)?);
    ui.flush(Duration::ZERO)?;
    assert_eq!(
        ui.capture_workspace()?,
        before,
        "a no-op reorder must not shift global persisted order"
    );
    Ok(())
}

#[test]
fn revoking_toggle_permission_during_a_press_cancels_activation_even_if_restored() -> TestResult {
    let mut ui = Runtime::new();
    ui.set_viewport(Viewport::new(800.0, 600.0, 1.0)?)?;
    let allow_toggle = ui.signal(true);
    let controller = ToolWindowController::new();
    let root = ui.mount_tree(Element::new(
        "frame",
        ToolWindowLayout::new(button("main"))
            .edge(ToolEdge::Left, EdgeMode::Stripe)
            .window(window("files", ToolEdge::Left))
            .toggles(allow_toggle.read_only())
            .controller(&controller),
    ))?;
    ui.flush(Duration::ZERO)?;
    let stripe = rect(&ui, &root, "stripe-left");
    let (x, y) = (stripe.x() + stripe.width() / 2.0, stripe.y() + 14.0);
    pointer(&mut ui, x, y, PointerKind::Press(PointerButton::Primary));
    // Revoke toggle while dragging remains allowed, then restore before release.
    allow_toggle.set(false)?;
    ui.flush(Duration::ZERO)?;
    allow_toggle.set(true)?;
    ui.flush(Duration::ZERO)?;
    pointer(&mut ui, x, y, PointerKind::Release(PointerButton::Primary));
    assert!(
        !controller.is_expanded("files")?,
        "a press whose toggle permission was revoked must not activate on release"
    );
    Ok(())
}

#[test]
fn restore_notifications_report_the_restored_geometry() -> TestResult {
    let mut ui = Runtime::new();
    ui.set_viewport(Viewport::new(800.0, 600.0, 1.0)?)?;
    let recorded = std::rc::Rc::new(std::cell::RefCell::new(Vec::<ToolWindowChange>::new()));
    let sink = recorded.clone();
    ui.mount_tree(Element::new(
        "frame",
        ToolWindowLayout::new(button("main"))
            .edge(ToolEdge::Left, EdgeMode::Stripe)
            .window(window("files", ToolEdge::Left).extent(Length::new(150.0)?))
            .on_change(move |_, change| {
                sink.borrow_mut().push(change.clone());
                Ok(())
            }),
    ))?;
    ui.flush(Duration::ZERO)?;
    recorded.borrow_mut().clear();

    let state = ViewState::new("tool-windows")?
        .with(
            "expanded",
            WorkspaceValue::map([("files".to_owned(), WorkspaceValue::flag(true))])?,
        )?
        .with(
            "extents",
            WorkspaceValue::map([("files".to_owned(), WorkspaceValue::number(240.0)?)])?,
        )?;
    assert!(
        ui.restore_workspace(&Workspace::new(
            WorkspaceSettings::default(),
            [(WorkspacePath::new(["frame"])?, state)]
        )?)?
        .is_complete()
    );
    ui.flush(Duration::ZERO)?;
    let expansion = recorded
        .borrow()
        .iter()
        .find(|change| change.kind == ToolWindowChangeKind::Expansion)
        .cloned()
        .expect("expansion change recorded");
    assert_eq!(
        expansion.extent,
        Some(240.0),
        "restore expansion notification must already carry the restored extent"
    );
    Ok(())
}

#[test]
fn an_armed_stripe_press_survives_a_same_edge_redescription() -> TestResult {
    let mut ui = Runtime::new();
    ui.set_viewport(Viewport::new(800.0, 600.0, 1.0)?)?;
    let controller = ToolWindowController::new();
    let describe = |title: &str| {
        Element::new(
            "frame",
            ToolWindowLayout::new(button("main"))
                .edge(ToolEdge::Left, EdgeMode::Stripe)
                .window(
                    ToolWindow::new("files", title, button("files-body"))
                        .icon(Icon::Folder)
                        .edge(ToolEdge::Left),
                )
                .controller(&controller),
        )
    };
    let parent = ui.mount_tree(Element::new("stack", Column::new([describe("Files")])))?;
    ui.flush(Duration::ZERO)?;
    let root = ui.find_descendant(&parent, "frame")?.unwrap();
    let stripe = rect(&ui, &root, "stripe-left");
    let (x, y) = (stripe.x() + stripe.width() / 2.0, stripe.y() + 14.0);
    pointer(&mut ui, x, y, PointerKind::Press(PointerButton::Primary));
    ui.reconcile_children(&parent, vec![describe("Files updated")])?;
    ui.flush(Duration::ZERO)?;
    pointer(&mut ui, x, y, PointerKind::Release(PointerButton::Primary));
    assert!(
        controller.is_expanded("files")?,
        "an armed press must still toggle after a same-edge redescription"
    );
    Ok(())
}
