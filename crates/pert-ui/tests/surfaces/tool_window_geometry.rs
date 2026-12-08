//! The controller's geometry calls, extents, floating frames and the group
//! split, and the edges a description makes available without declaring
//! them.
use pert_ui::*;
use std::{cell::RefCell, rc::Rc};

type TestResult = Result<(), Box<dyn std::error::Error>>;
type Log = Rc<RefCell<Vec<ToolWindowChange>>>;

fn ui() -> Runtime {
    let ui = Runtime::new();
    ui.set_viewport(Viewport::new(800.0, 600.0, 1.0).unwrap())
        .unwrap();
    ui
}

fn flush(ui: &mut Runtime) {
    let now = ui.now();
    ui.flush(now).unwrap();
}

fn button(key: &str) -> Element {
    Element::new(key, Button::new(key, |_| Ok(())))
}

fn find(ui: &Runtime, root: &WidgetId, key: &str) -> WidgetId {
    ui.find_descendant(root, key)
        .unwrap()
        .unwrap_or_else(|| panic!("{key} is not mounted"))
}

fn rect(ui: &Runtime, root: &WidgetId, key: &str) -> Rect {
    ui.bounds(&find(ui, root, key)).unwrap().unwrap()
}

fn pointer(ui: &mut Runtime, x: f32, y: f32, kind: PointerKind) {
    ui.pointer_input(PointerEvent::new(Point::new(x, y).unwrap(), kind))
        .unwrap();
    flush(ui);
}

fn center(rect: Rect) -> (f32, f32) {
    (
        rect.x() + rect.width() / 2.0,
        rect.y() + rect.height() / 2.0,
    )
}

fn window(key: &str, edge: ToolEdge) -> ToolWindow {
    ToolWindow::new(key, format!("{key} title"), button(&format!("{key}-body")))
        .icon(Icon::Folder)
        .edge(edge)
}

/// `files` in the left start group, `notes` in the left end group and
/// `outline` on the right; no edge is declared.
fn layout() -> ToolWindowLayout {
    ToolWindowLayout::new(button("main"))
        .window(window("files", ToolEdge::Left))
        .window(window("notes", ToolEdge::Left).group(StripeGroup::End))
        .window(window("outline", ToolEdge::Right))
}

fn mounted(layout: ToolWindowLayout) -> (Runtime, WidgetId, ToolWindowController, Log) {
    let mut ui = ui();
    let log = Log::default();
    let controller = ToolWindowController::new();
    let sink = log.clone();
    let root = ui
        .mount_tree(Element::new(
            "frame",
            layout
                .on_change(move |_, change| {
                    sink.borrow_mut().push(change.clone());
                    Ok(())
                })
                .controller(&controller),
        ))
        .unwrap();
    flush(&mut ui);
    (ui, root, controller, log)
}

/// The keys of the logged geometry changes, each with its origin checked.
fn geometry(log: &Log) -> Vec<String> {
    let mut keys: Vec<String> = log
        .borrow()
        .iter()
        .map(|change| {
            assert_eq!(change.kind, ToolWindowChangeKind::Geometry);
            assert_eq!(change.origin, ChangeOrigin::Application);
            change.key.clone()
        })
        .collect();
    keys.sort();
    keys
}

#[test]
fn an_edge_holds_a_stripe_while_a_tool_window_is_described_on_it() -> TestResult {
    let (mut ui, root, controller, _) = mounted(layout());
    assert!(ui.find_descendant(&root, "stripe-left")?.is_some());
    assert!(ui.find_descendant(&root, "stripe-right")?.is_some());
    assert!(ui.find_descendant(&root, "stripe-top")?.is_none());
    // An edge nothing is described on is not available to move to.
    assert_eq!(
        controller
            .move_to("files", ToolEdge::Top, StripeGroup::Start)
            .err(),
        Some(RuntimeError::Layout(LayoutError::UnavailableEdge))
    );
    controller.move_to("files", ToolEdge::Right, StripeGroup::Start)?;
    flush(&mut ui);
    assert_eq!(controller.placement("files")?.0, ToolEdge::Right);

    // An explicit `None` still refuses a tool window described there, in
    // either order of the two calls.
    for described in [
        ToolWindowLayout::new(button("main"))
            .edge(ToolEdge::Left, EdgeMode::None)
            .window(window("files", ToolEdge::Left)),
        ToolWindowLayout::new(button("main"))
            .window(window("files", ToolEdge::Left))
            .edge(ToolEdge::Left, EdgeMode::None),
    ] {
        let mut ui = self::ui();
        assert_eq!(
            ui.mount_tree(Element::new("frame", described)).err(),
            Some(RuntimeError::Layout(LayoutError::UnavailableEdge))
        );
    }
    // An explicit mode is kept as set.
    let mut ui = self::ui();
    let root = ui.mount_tree(Element::new(
        "frame",
        ToolWindowLayout::new(button("main"))
            .edge(ToolEdge::Left, EdgeMode::Panels)
            .window(window("files", ToolEdge::Left).expanded(true)),
    ))?;
    flush(&mut ui);
    assert!(ui.find_descendant(&root, "stripe-left")?.is_none());
    assert!(rect(&ui, &root, "files").width() > 0.0);
    Ok(())
}

#[test]
fn an_undeclared_edge_goes_away_with_its_last_described_tool_window() -> TestResult {
    let describe = |outline: bool, declared: bool| {
        let mut described = ToolWindowLayout::new(button("main"))
            .window(window("files", ToolEdge::Left))
            .window(window("notes", ToolEdge::Left).group(StripeGroup::End));
        if outline {
            described = described.window(window("outline", ToolEdge::Right));
        }
        if declared {
            described = described.edge(ToolEdge::Right, EdgeMode::Stripe);
        }
        described
    };
    for declared in [false, true] {
        let mut ui = ui();
        let controller = ToolWindowController::new();
        let root = ui.mount_tree(Element::new(
            "host",
            Container::new(Element::new(
                "frame",
                describe(true, declared).controller(&controller),
            )),
        ))?;
        flush(&mut ui);
        controller.move_to("files", ToolEdge::Right, StripeGroup::End)?;
        flush(&mut ui);
        ui.reconcile_children(
            &root,
            vec![Element::new(
                "frame",
                describe(false, declared).controller(&controller),
            )],
        )?;
        flush(&mut ui);
        let stripe = ui.find_descendant(&root, "stripe-right")?;
        let (edge, _, _) = controller.placement("files")?;
        if declared {
            assert!(stripe.is_some(), "a declared edge stays");
            assert_eq!(edge, ToolEdge::Right);
        } else {
            assert!(stripe.is_none(), "an undeclared edge goes away");
            assert_eq!(edge, ToolEdge::Left, "back on its described edge");
        }
    }
    Ok(())
}

#[test]
fn an_extent_is_set_read_and_reset() -> TestResult {
    let (mut ui, root, controller, log) = mounted(layout());
    assert_eq!(controller.extent("files")?, None);
    // A collapsed tool window changes only itself.
    assert!(controller.set_extent("files", Length::new(260.0)?)?);
    assert!(!controller.set_extent("files", Length::new(260.0)?)?);
    assert_eq!(controller.extent("files")?, Some(Length::new(260.0)?));
    assert_eq!(controller.extent("notes")?, None);
    flush(&mut ui);
    assert_eq!(geometry(&log), ["files"]);
    assert_eq!(log.borrow()[0].extent, Some(260.0));
    controller.expand("files")?;
    flush(&mut ui);
    assert_eq!(rect(&ui, &root, "files").width(), 260.0);

    // Expanded beside its sibling, both share the extent and both report.
    controller.expand("notes")?;
    flush(&mut ui);
    log.borrow_mut().clear();
    assert!(controller.set_extent("notes", Length::new(300.0)?)?);
    flush(&mut ui);
    assert_eq!(geometry(&log), ["files", "notes"]);
    assert_eq!(controller.extent("files")?, Some(Length::new(300.0)?));
    assert_eq!(rect(&ui, &root, "files").width(), 300.0);
    assert_eq!(rect(&ui, &root, "notes").width(), 300.0);

    // Reset returns the default; zero is accepted and kept to the room.
    log.borrow_mut().clear();
    assert!(controller.reset_extent("files")?);
    flush(&mut ui);
    assert_eq!(geometry(&log), ["files", "notes"]);
    assert_eq!(controller.extent("notes")?, None);
    assert!(controller.set_extent("files", Length::new(0.0)?)?);
    flush(&mut ui);
    assert!(rect(&ui, &root, "files").width() > 0.0);

    assert_eq!(
        controller.set_extent("nobody", Length::new(10.0)?).err(),
        Some(RuntimeError::Layout(LayoutError::UnknownKey(
            "nobody".into()
        )))
    );
    assert_eq!(
        ToolWindowController::new().extent("files").err(),
        Some(RuntimeError::Unmounted)
    );
    Ok(())
}

#[test]
fn an_extent_call_ends_a_held_resize_and_wins() -> TestResult {
    let (mut ui, root, controller, log) = mounted(layout());
    controller.expand("files")?;
    flush(&mut ui);
    log.borrow_mut().clear();
    let before = rect(&ui, &root, "files").width();
    let (x, y) = center(rect(&ui, &root, "divider-left"));
    pointer(&mut ui, x, y, PointerKind::Press(PointerButton::Primary));
    pointer(&mut ui, x + 40.0, y, PointerKind::Move);
    assert_eq!(rect(&ui, &root, "files").width(), before + 40.0);
    assert_eq!(
        controller.extent("files")?,
        Some(Length::new(before + 40.0)?)
    );
    assert!(controller.set_extent("files", Length::new(210.0)?)?);
    flush(&mut ui);
    assert_eq!(rect(&ui, &root, "files").width(), 210.0);
    // The rest of the gesture moves nothing, and its end reports nothing.
    pointer(&mut ui, x + 90.0, y, PointerKind::Move);
    pointer(
        &mut ui,
        x + 90.0,
        y,
        PointerKind::Release(PointerButton::Primary),
    );
    assert_eq!(rect(&ui, &root, "files").width(), 210.0);
    assert_eq!(geometry(&log), ["files"]);
    // The layout is no longer busy, and the divider takes a new drag.
    let saved = ui.capture_workspace()?;
    assert!(ui.restore_workspace(&saved)?.is_complete());
    let (x, y) = center(rect(&ui, &root, "divider-left"));
    pointer(&mut ui, x, y, PointerKind::Press(PointerButton::Primary));
    pointer(&mut ui, x + 10.0, y, PointerKind::Move);
    pointer(
        &mut ui,
        x + 10.0,
        y,
        PointerKind::Release(PointerButton::Primary),
    );
    assert_eq!(rect(&ui, &root, "files").width(), 220.0);

    // A call with the extent the gesture reached still ends and commits it.
    log.borrow_mut().clear();
    let (x, y) = center(rect(&ui, &root, "divider-left"));
    pointer(&mut ui, x, y, PointerKind::Press(PointerButton::Primary));
    pointer(&mut ui, x + 30.0, y, PointerKind::Move);
    assert!(controller.set_extent("files", Length::new(250.0)?)?);
    flush(&mut ui);
    pointer(&mut ui, x + 80.0, y, PointerKind::Move);
    assert_eq!(rect(&ui, &root, "files").width(), 250.0);
    assert_eq!(geometry(&log), ["files"]);
    pointer(
        &mut ui,
        x + 80.0,
        y,
        PointerKind::Release(PointerButton::Primary),
    );
    Ok(())
}

#[test]
fn a_floating_frame_is_set_read_and_reset() -> TestResult {
    let (mut ui, root, controller, log) = mounted(layout());
    assert_eq!(controller.floating_frame("files")?, None);
    let frame = Rect::new(100.0, 80.0, 300.0, 240.0)?;
    // Set while docked, it applies once the tool window floats.
    assert!(controller.set_floating_frame("files", frame)?);
    assert!(!controller.set_floating_frame("files", frame)?);
    assert_eq!(controller.floating_frame("files")?, Some(frame));
    flush(&mut ui);
    assert_eq!(geometry(&log), ["files"]);
    assert_eq!(log.borrow()[0].floating, Some(frame));
    controller.set_mode("files", ToolWindowMode::Floating)?;
    controller.expand("files")?;
    flush(&mut ui);
    assert_eq!(rect(&ui, &root, "files"), frame);

    // A frame with a zero side is refused and changes nothing.
    for empty in [
        Rect::new(10.0, 10.0, 0.0, 200.0)?,
        Rect::new(10.0, 10.0, 200.0, 0.0)?,
    ] {
        assert_eq!(
            controller.set_floating_frame("files", empty).err(),
            Some(RuntimeError::Geometry(GeometryError::Empty))
        );
    }
    assert_eq!(controller.floating_frame("files")?, Some(frame));

    // A held move ends with the call, which wins.
    log.borrow_mut().clear();
    let (x, y) = (frame.x() + 60.0, frame.y() + 8.0);
    pointer(&mut ui, x, y, PointerKind::Press(PointerButton::Primary));
    pointer(&mut ui, x + 50.0, y + 50.0, PointerKind::Move);
    assert_ne!(rect(&ui, &root, "files"), frame);
    let placed = Rect::new(200.0, 120.0, 320.0, 260.0)?;
    assert!(controller.set_floating_frame("files", placed)?);
    flush(&mut ui);
    pointer(&mut ui, x + 90.0, y + 90.0, PointerKind::Move);
    pointer(
        &mut ui,
        x + 90.0,
        y + 90.0,
        PointerKind::Release(PointerButton::Primary),
    );
    assert_eq!(rect(&ui, &root, "files"), placed);
    assert_eq!(geometry(&log), ["files"]);
    let saved = ui.capture_workspace()?;
    assert!(ui.restore_workspace(&saved)?.is_complete());

    // Reset returns the default frame.
    assert!(controller.reset_floating_frame("files")?);
    flush(&mut ui);
    assert_eq!(controller.floating_frame("files")?, None);
    assert_ne!(rect(&ui, &root, "files"), placed);
    Ok(())
}

#[test]
fn the_group_split_is_set_read_and_reset() -> TestResult {
    let (mut ui, root, controller, log) = mounted(layout());
    assert_eq!(controller.group_split(ToolEdge::Left)?, None);
    let third = NormalizedValue::try_from(0.25)?;
    // With nothing expanded on the edge the split is kept and not reported.
    assert!(controller.set_group_split(ToolEdge::Left, third)?);
    assert!(!controller.set_group_split(ToolEdge::Left, third)?);
    flush(&mut ui);
    assert!(log.borrow().is_empty());
    assert_eq!(controller.group_split(ToolEdge::Left)?, Some(third));
    controller.expand("files")?;
    controller.expand("notes")?;
    flush(&mut ui);
    let (files, notes) = (rect(&ui, &root, "files"), rect(&ui, &root, "notes"));
    assert!(files.height() < notes.height() / 2.0, "{files:?} {notes:?}");

    // Reset returns the equal split and reports it on both.
    log.borrow_mut().clear();
    assert!(controller.reset_group_split(ToolEdge::Left)?);
    flush(&mut ui);
    assert_eq!(geometry(&log), ["files", "notes"]);
    assert!(
        log.borrow()
            .iter()
            .all(|change| change.group_split.is_none())
    );
    assert_eq!(
        rect(&ui, &root, "files").height(),
        rect(&ui, &root, "notes").height()
    );

    // A held move of the divider ends with the call, which wins.
    log.borrow_mut().clear();
    let (x, y) = center(rect(&ui, &root, "split-left"));
    pointer(&mut ui, x, y, PointerKind::Press(PointerButton::Primary));
    pointer(&mut ui, x, y + 60.0, PointerKind::Move);
    assert!(controller.set_group_split(ToolEdge::Left, third)?);
    flush(&mut ui);
    let set = rect(&ui, &root, "files");
    pointer(&mut ui, x, y + 120.0, PointerKind::Move);
    pointer(
        &mut ui,
        x,
        y + 120.0,
        PointerKind::Release(PointerButton::Primary),
    );
    assert_eq!(rect(&ui, &root, "files"), set);
    assert_eq!(geometry(&log), ["files", "notes"]);
    assert!(
        log.borrow()
            .iter()
            .all(|change| change.group_split == Some(third))
    );

    // An edge without panels has no split.
    for result in [
        controller.set_group_split(ToolEdge::Top, third).map(drop),
        controller.reset_group_split(ToolEdge::Top).map(drop),
        controller.group_split(ToolEdge::Top).map(drop),
    ] {
        assert_eq!(
            result.err(),
            Some(RuntimeError::Layout(LayoutError::UnavailableEdge))
        );
    }
    Ok(())
}

fn press(ui: &mut Runtime, code: KeyCode) {
    ui.key_input(code, KeyAction::Press).unwrap();
    flush(ui);
}

fn release(ui: &mut Runtime, code: KeyCode) {
    ui.key_input(code, KeyAction::Release).unwrap();
    flush(ui);
}

#[test]
fn a_call_s_value_stays_when_the_held_gesture_ends_another_way() -> TestResult {
    // The divider hides in the same turn as the call, before it updates.
    let (mut ui, root, controller, _) = mounted(layout());
    controller.expand("files")?;
    flush(&mut ui);
    let (x, y) = center(rect(&ui, &root, "divider-left"));
    pointer(&mut ui, x, y, PointerKind::Press(PointerButton::Primary));
    pointer(&mut ui, x + 40.0, y, PointerKind::Move);
    controller.set_extent("files", Length::new(300.0)?)?;
    controller.collapse("files")?;
    flush(&mut ui);
    assert_eq!(controller.extent("files")?, Some(Length::new(300.0)?));
    pointer(
        &mut ui,
        x + 40.0,
        y,
        PointerKind::Release(PointerButton::Primary),
    );
    assert_eq!(controller.extent("files")?, Some(Length::new(300.0)?));

    // Focus leaves a divider resized with held keys before it updates.
    controller.expand("files")?;
    flush(&mut ui);
    ui.focus(&find(&ui, &root, "divider-left"))?;
    flush(&mut ui);
    press(&mut ui, KeyCode::ArrowRight);
    assert_eq!(controller.extent("files")?, Some(Length::new(308.0)?));
    controller.set_extent("files", Length::new(240.0)?)?;
    ui.focus(&find(&ui, &root, "main"))?;
    flush(&mut ui);
    assert_eq!(controller.extent("files")?, Some(Length::new(240.0)?));
    release(&mut ui, KeyCode::ArrowRight);
    assert_eq!(rect(&ui, &root, "files").width(), 240.0);

    // A floating frame collapsed in the same turn as the call.
    controller.set_mode("files", ToolWindowMode::Floating)?;
    flush(&mut ui);
    let frame = rect(&ui, &root, "files");
    let (x, y) = (frame.x() + 60.0, frame.y() + 8.0);
    pointer(&mut ui, x, y, PointerKind::Press(PointerButton::Primary));
    pointer(&mut ui, x + 30.0, y + 30.0, PointerKind::Move);
    let placed = Rect::new(50.0, 60.0, 300.0, 220.0)?;
    controller.set_floating_frame("files", placed)?;
    controller.collapse("files")?;
    flush(&mut ui);
    pointer(
        &mut ui,
        x + 30.0,
        y + 30.0,
        PointerKind::Release(PointerButton::Primary),
    );
    assert_eq!(controller.floating_frame("files")?, Some(placed));
    Ok(())
}

#[test]
fn a_call_ends_a_resize_held_with_keys() -> TestResult {
    let (mut ui, root, controller, log) = mounted(layout());
    controller.expand("files")?;
    flush(&mut ui);
    log.borrow_mut().clear();
    let before = rect(&ui, &root, "files").width();
    ui.focus(&find(&ui, &root, "divider-left"))?;
    flush(&mut ui);
    press(&mut ui, KeyCode::ArrowRight);
    assert_eq!(rect(&ui, &root, "files").width(), before + 8.0);
    controller.set_extent("files", Length::new(260.0)?)?;
    flush(&mut ui);
    // The held key no longer resizes, and its release reports nothing.
    ui.key_input(KeyCode::ArrowRight, KeyAction::Repeat)?;
    flush(&mut ui);
    release(&mut ui, KeyCode::ArrowRight);
    assert_eq!(rect(&ui, &root, "files").width(), 260.0);
    assert_eq!(geometry(&log), ["files"]);
    // A new press resizes again.
    press(&mut ui, KeyCode::ArrowRight);
    release(&mut ui, KeyCode::ArrowRight);
    assert_eq!(rect(&ui, &root, "files").width(), 268.0);
    Ok(())
}

#[test]
fn an_extent_is_shared_within_a_layer_only() -> TestResult {
    // An overlay pair shares; the docked panel on the same edge does not.
    let (mut ui, root, controller, log) = mounted(
        ToolWindowLayout::new(button("main"))
            .window(window("files", ToolEdge::Left).overlay(true))
            .window(
                window("notes", ToolEdge::Left)
                    .group(StripeGroup::End)
                    .overlay(true),
            )
            .window(window("outline", ToolEdge::Right))
            .window(
                window("log", ToolEdge::Right)
                    .group(StripeGroup::End)
                    .overlay(true),
            ),
    );
    for key in ["files", "notes", "outline", "log"] {
        controller.expand(key)?;
    }
    flush(&mut ui);
    log.borrow_mut().clear();
    controller.set_extent("files", Length::new(280.0)?)?;
    flush(&mut ui);
    assert_eq!(geometry(&log), ["files", "notes"]);
    assert_eq!(rect(&ui, &root, "notes").width(), 280.0);
    log.borrow_mut().clear();
    // A docked panel beside an overlay: each keeps its own, and a held
    // resize of the docked one goes on.
    let before = rect(&ui, &root, "outline").width();
    let (x, y) = center(rect(&ui, &root, "divider-right"));
    pointer(&mut ui, x, y, PointerKind::Press(PointerButton::Primary));
    pointer(&mut ui, x - 20.0, y, PointerKind::Move);
    controller.set_extent("log", Length::new(300.0)?)?;
    flush(&mut ui);
    assert_eq!(geometry(&log), ["log"]);
    pointer(&mut ui, x - 50.0, y, PointerKind::Move);
    pointer(
        &mut ui,
        x - 50.0,
        y,
        PointerKind::Release(PointerButton::Primary),
    );
    assert_eq!(rect(&ui, &root, "outline").width(), before + 50.0);
    assert_eq!(controller.extent("log")?, Some(Length::new(300.0)?));

    // A floating tool window changes only itself, though it is expanded.
    controller.set_mode("files", ToolWindowMode::Floating)?;
    flush(&mut ui);
    log.borrow_mut().clear();
    controller.set_extent("files", Length::new(200.0)?)?;
    flush(&mut ui);
    assert_eq!(geometry(&log), ["files"]);
    assert_eq!(controller.extent("notes")?, Some(Length::new(280.0)?));
    Ok(())
}

#[test]
fn a_split_reports_on_what_is_expanded_and_a_reset_ends_a_held_move() -> TestResult {
    let third = NormalizedValue::try_from(0.25)?;
    // One expanded tool window reports alone.
    let (mut ui, _, controller, log) = mounted(layout());
    controller.expand("files")?;
    flush(&mut ui);
    log.borrow_mut().clear();
    controller.set_group_split(ToolEdge::Left, third)?;
    flush(&mut ui);
    assert_eq!(geometry(&log), ["files"]);

    // An overlay pair reports both, and a reset ends a held move.
    let (mut ui, root, controller, log) = mounted(
        ToolWindowLayout::new(button("main"))
            .window(window("files", ToolEdge::Left).overlay(true))
            .window(
                window("notes", ToolEdge::Left)
                    .group(StripeGroup::End)
                    .overlay(true),
            ),
    );
    controller.expand("files")?;
    controller.expand("notes")?;
    flush(&mut ui);
    log.borrow_mut().clear();
    controller.set_group_split(ToolEdge::Left, third)?;
    flush(&mut ui);
    assert_eq!(geometry(&log), ["files", "notes"]);
    log.borrow_mut().clear();
    let (x, y) = center(rect(&ui, &root, "split-left"));
    pointer(&mut ui, x, y, PointerKind::Press(PointerButton::Primary));
    pointer(&mut ui, x, y + 70.0, PointerKind::Move);
    assert!(controller.reset_group_split(ToolEdge::Left)?);
    flush(&mut ui);
    pointer(&mut ui, x, y + 140.0, PointerKind::Move);
    pointer(
        &mut ui,
        x,
        y + 140.0,
        PointerKind::Release(PointerButton::Primary),
    );
    assert_eq!(controller.group_split(ToolEdge::Left)?, None);
    assert_eq!(
        rect(&ui, &root, "files").height(),
        rect(&ui, &root, "notes").height()
    );
    assert_eq!(geometry(&log), ["files", "notes"]);
    Ok(())
}

#[test]
fn a_frame_call_ends_a_held_grip_resize() -> TestResult {
    let (mut ui, root, controller, log) = mounted(layout());
    controller.set_mode("files", ToolWindowMode::Floating)?;
    controller.expand("files")?;
    flush(&mut ui);
    log.borrow_mut().clear();
    let frame = rect(&ui, &root, "files");
    let (x, y) = (
        frame.x() + frame.width() - 3.0,
        frame.y() + frame.height() - 3.0,
    );
    pointer(&mut ui, x, y, PointerKind::Press(PointerButton::Primary));
    pointer(&mut ui, x + 40.0, y + 40.0, PointerKind::Move);
    assert!(controller.reset_floating_frame("files")?);
    flush(&mut ui);
    pointer(&mut ui, x + 80.0, y + 80.0, PointerKind::Move);
    pointer(
        &mut ui,
        x + 80.0,
        y + 80.0,
        PointerKind::Release(PointerButton::Primary),
    );
    assert_eq!(controller.floating_frame("files")?, None);
    assert_eq!(rect(&ui, &root, "files"), frame);
    assert_eq!(geometry(&log), ["files"]);
    Ok(())
}

#[test]
fn an_edge_s_mode_holds_whichever_way_round_it_is_described() -> TestResult {
    for described in [
        ToolWindowLayout::new(button("main"))
            .edge(ToolEdge::Left, EdgeMode::Panels)
            .window(window("files", ToolEdge::Left).expanded(true)),
        ToolWindowLayout::new(button("main"))
            .window(window("files", ToolEdge::Left).expanded(true))
            .edge(ToolEdge::Left, EdgeMode::Panels),
        ToolWindowLayout::new(button("main"))
            .windows([window("files", ToolEdge::Left).expanded(true)])
            .edge(ToolEdge::Left, EdgeMode::Panels),
    ] {
        let mut ui = ui();
        let root = ui.mount_tree(Element::new("frame", described))?;
        flush(&mut ui);
        assert!(ui.find_descendant(&root, "stripe-left")?.is_none());
        assert!(rect(&ui, &root, "files").width() > 0.0);
    }
    Ok(())
}
