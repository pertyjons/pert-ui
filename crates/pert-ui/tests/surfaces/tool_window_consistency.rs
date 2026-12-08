//! Tool window layouts keep their state and their presented parts in step:
//! an application change made outside a flush, a workspace restore, a reveal
//! and a redescription never leave a layout that cannot be laid out.
use pert_ui::*;
use std::time::Duration;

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
