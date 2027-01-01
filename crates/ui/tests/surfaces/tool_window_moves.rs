//! Tool window layouts, second slice: moving tool windows between edges and
//! groups through the panel's options menu and by dragging stripe buttons,
//! reordering within a stripe, overlay mode, their permissions, change
//! reports, re-description and workspace persistence.
use super::tool_window_helpers::*;
use crate::support;
use pert_ui::*;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn click(ui: &mut Runtime, x: f32, y: f32) {
    support::click_at(ui, Point::new(x, y).unwrap());
}

/// Drags from one point to another in steps, releasing at the end.
fn drag(ui: &mut Runtime, from: (f32, f32), to: (f32, f32)) {
    let point = |(x, y)| Point::new(x, y).unwrap();
    support::drag_between(ui, point(from), point(to));
}

/// Left and right stripes, panels at the bottom; `files` and `search` on
/// the left, `outline` on the right, `log` at the bottom.
fn layout() -> ToolWindowLayout {
    ToolWindowLayout::new(button("main"))
        .edge(ToolEdge::Left, EdgeMode::Stripe)
        .edge(ToolEdge::Right, EdgeMode::Stripe)
        .edge(ToolEdge::Bottom, EdgeMode::Panels)
        .window(window("files", ToolEdge::Left))
        .window(window("search", ToolEdge::Left))
        .window(window("outline", ToolEdge::Right))
        .window(window("log", ToolEdge::Bottom))
}

/// The center of the `index`-th button of a vertical stripe of square
/// icon-only buttons, counted from the start.
fn button_at(ui: &Runtime, root: &WidgetId, stripe: &str, index: usize) -> (f32, f32) {
    let stripe = child_rect(ui, root, stripe);
    let side = stripe.width();
    (
        stripe.x() + side / 2.0,
        stripe.y() + side * (index as f32 + 0.5),
    )
}

fn placement(ui: &Runtime) -> String {
    match property(ui, "frame", "placement") {
        InspectValue::Text(text) => text,
        other => panic!("placement is {other:?}"),
    }
}

/// The names of each visible menu list's items and whether each is enabled,
/// the top level first and an open submenu after it.
fn menu_lists(ui: &Runtime) -> Vec<Vec<(String, bool)>> {
    ui.inspect()
        .components
        .into_iter()
        .filter(|c| c.key == "items" && c.visible)
        .filter_map(|c| c.details.semantics)
        .map(|semantics| {
            semantics
                .items
                .into_iter()
                .filter_map(|item| Some((item.name?, !item.disabled)))
                .filter(|(name, _)| !name.is_empty())
                .collect()
        })
        .collect()
}

/// The top level of the visible menu.
fn menu_items(ui: &Runtime) -> Vec<(String, bool)> {
    menu_lists(ui).into_iter().next().unwrap_or_default()
}

/// Opens the visible options menu's Move submenu from the keyboard and
/// returns its items.
fn open_moves(ui: &mut Runtime) -> Vec<(String, bool)> {
    assert_eq!(menu_items(ui)[0], ("Move".to_owned(), true));
    press(ui, KeyCode::ArrowRight);
    let lists = menu_lists(ui);
    assert_eq!(lists.len(), 2, "the submenu is open: {lists:?}");
    lists.into_iter().nth(1).unwrap()
}

/// Chooses an item of the open menu by name with arrow keys and Enter,
/// opening the Move submenu for an item that lives there.
fn choose(ui: &mut Runtime, name: &str) {
    let enabled = |items: Vec<(String, bool)>| -> Vec<String> {
        items
            .into_iter()
            .filter(|(_, enabled)| *enabled)
            .map(|(name, _)| name)
            .collect()
    };
    let mut rows = enabled(menu_items(ui));
    if !rows.iter().any(|item| item == name) {
        rows = enabled(open_moves(ui));
    }
    let steps = rows
        .iter()
        .position(|item| item == name)
        .unwrap_or_else(|| panic!("{name} is not an enabled item of {rows:?}"));
    for _ in 0..steps {
        press(ui, KeyCode::ArrowDown);
    }
    press(ui, KeyCode::Enter);
}

#[test]
fn the_options_menu_moves_reorders_and_switches_modes() -> TestResult {
    let mut ui = ui();
    let log = Log::default();
    let controller = ToolWindowController::new();
    let root = ui.mount_tree(Element::new(
        "frame",
        logged(layout(), &log).controller(&controller),
    ))?;
    flush(&mut ui);
    controller.expand("files")?;
    flush(&mut ui);
    log.borrow_mut().clear();

    open_options(&mut ui, &root, "files");
    let items = menu_items(&ui);
    assert_eq!(
        items,
        [
            ("Move".to_owned(), true),
            ("Overlay".to_owned(), true),
            ("Dock".to_owned(), false),
            ("Float".to_owned(), true),
            ("Open in window".to_owned(), true),
        ],
        "the submenu and the modes; the current mode is disabled"
    );
    let moves = open_moves(&mut ui);
    let names: Vec<&str> = moves.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(
        names,
        [
            "Left edge",
            "Right edge",
            "Bottom edge",
            "Top of stripe",
            "Bottom of stripe",
            "Up",
            "Down",
        ],
        "every edge that holds panels, both groups and reordering"
    );
    let enabled: Vec<bool> = moves.iter().map(|(_, enabled)| *enabled).collect();
    assert_eq!(
        enabled,
        [false, true, true, false, true, false, true],
        "the current edge and group, and moving the first one earlier, are disabled"
    );
    press(&mut ui, KeyCode::Escape);
    press(&mut ui, KeyCode::Escape);
    open_options(&mut ui, &root, "files");
    choose(&mut ui, "Down");
    assert_eq!(
        controller.placement("files")?,
        (ToolEdge::Left, StripeGroup::Start, 1)
    );
    assert!(placement(&ui).starts_with("search:left:start,files:left:start"));

    open_options(&mut ui, &root, "files");
    choose(&mut ui, "Right edge");
    assert_eq!(
        controller.placement("files")?,
        (ToolEdge::Right, StripeGroup::Start, 1)
    );
    assert!(
        controller.is_expanded("files")?,
        "it stays expanded where it lands"
    );
    assert!(shown(&ui, "files-body"));
    let panel = rect(&ui, &root, "files");
    assert!(
        panel.x() > 400.0,
        "the panel is on the right now: {panel:?}"
    );

    open_options(&mut ui, &root, "files");
    choose(&mut ui, "Bottom of stripe");
    assert_eq!(controller.placement("files")?.1, StripeGroup::End);

    open_options(&mut ui, &root, "files");
    choose(&mut ui, "Overlay");
    assert!(controller.is_overlay("files")?);

    let kinds: Vec<(ToolWindowChangeKind, ChangeOrigin)> =
        log.borrow().iter().map(|c| (c.kind, c.origin)).collect();
    assert_eq!(
        kinds,
        [
            (ToolWindowChangeKind::Placement, ChangeOrigin::User),
            (ToolWindowChangeKind::Placement, ChangeOrigin::User),
            (ToolWindowChangeKind::Placement, ChangeOrigin::User),
            (ToolWindowChangeKind::Mode, ChangeOrigin::User),
        ]
    );
    let last = log.borrow().last().cloned().unwrap();
    assert_eq!(
        (last.edge, last.group, last.overlay, last.expanded),
        (ToolEdge::Right, StripeGroup::End, true, true)
    );
    Ok(())
}

#[test]
fn the_header_places_its_options_menu_beside_the_hide_button() -> TestResult {
    let mut ui = ui();
    let controller = ToolWindowController::new();
    let root = ui.mount_tree(Element::new("frame", layout().controller(&controller)))?;
    flush(&mut ui);
    controller.expand("files")?;
    flush(&mut ui);
    let panel = find(&ui, &root, "files");
    let options = ui.bounds(&find(&ui, &panel, "options"))?.unwrap();
    let hide = ui.bounds(&find(&ui, &panel, "hide"))?.unwrap();
    assert!(options.width() > 0.0, "{options:?}");
    assert!(
        options.x() + options.width() <= hide.x(),
        "options {options:?} must end before hide {hide:?}"
    );
    assert!(
        ui.validation_report().issues.is_empty(),
        "{:?}",
        ui.validation_report().issues
    );
    Ok(())
}

#[test]
fn moving_an_expanded_tool_window_collapses_the_one_in_its_new_group() -> TestResult {
    let mut ui = ui();
    let log = Log::default();
    let controller = ToolWindowController::new();
    ui.mount_tree(Element::new(
        "frame",
        logged(layout(), &log).controller(&controller),
    ))?;
    flush(&mut ui);
    controller.expand("files")?;
    controller.expand("outline")?;
    flush(&mut ui);
    log.borrow_mut().clear();
    assert!(controller.move_to("files", ToolEdge::Right, StripeGroup::Start)?);
    flush(&mut ui);
    assert!(controller.is_expanded("files")?);
    assert!(!controller.is_expanded("outline")?);
    let changes: Vec<(String, ToolWindowChangeKind, ChangeOrigin)> = log
        .borrow()
        .iter()
        .map(|c| (c.key.clone(), c.kind, c.origin))
        .collect();
    assert_eq!(
        changes,
        [
            (
                "outline".into(),
                ToolWindowChangeKind::Expansion,
                ChangeOrigin::Application
            ),
            (
                "files".into(),
                ToolWindowChangeKind::Placement,
                ChangeOrigin::Application
            ),
        ]
    );
    // An edge without panels is refused; moving nowhere changes nothing.
    assert_eq!(
        controller
            .move_to("files", ToolEdge::Top, StripeGroup::Start)
            .err(),
        Some(RuntimeError::Layout(LayoutError::UnavailableEdge))
    );
    assert_eq!(
        controller
            .move_to("missing", ToolEdge::Right, StripeGroup::Start)
            .err(),
        Some(RuntimeError::Layout(LayoutError::UnknownKey(
            "missing".into()
        )))
    );
    assert!(!controller.move_to("files", ToolEdge::Right, StripeGroup::Start)?);
    assert!(controller.reorder("search", 9)?.eq(&false));
    assert!(controller.reorder("files", 0)?);
    assert_eq!(
        controller.placement("files")?,
        (ToolEdge::Right, StripeGroup::Start, 0)
    );
    Ok(())
}

#[test]
fn stripe_drag_starts_at_the_threshold() -> TestResult {
    let mut ui = ui();
    let root = ui.mount_tree(Element::new("frame", layout()))?;
    flush(&mut ui);
    let (x, y) = button_at(&ui, &root, "stripe-left", 0);
    support::pointer(&mut ui, x, y, PointerKind::Press(PointerButton::Primary));
    support::pointer(&mut ui, x + DRAG_THRESHOLD - 0.5, y, PointerKind::Move);
    assert!(ui.inspect().drag.is_none());
    support::pointer(&mut ui, x + DRAG_THRESHOLD, y, PointerKind::Move);
    assert!(ui.inspect().drag.is_some());
    press(&mut ui, KeyCode::Escape);
    Ok(())
}

#[test]
fn dragging_a_stripe_button_moves_and_reorders() -> TestResult {
    let mut ui = ui();
    let log = Log::default();
    let controller = ToolWindowController::new();
    let root = ui.mount_tree(Element::new(
        "frame",
        logged(layout(), &log).controller(&controller),
    ))?;
    flush(&mut ui);

    // Within the left stripe: drop `files` below `search`.
    let files = button_at(&ui, &root, "stripe-left", 0);
    let below = button_at(&ui, &root, "stripe-left", 1);
    drag(&mut ui, files, (below.0, below.1 + 6.0));
    assert_eq!(
        controller.placement("files")?,
        (ToolEdge::Left, StripeGroup::Start, 1)
    );
    assert!(!controller.is_expanded("files")?, "a drag is not a click");

    // To the right stripe, before `outline`.
    let files = button_at(&ui, &root, "stripe-left", 1);
    let outline = button_at(&ui, &root, "stripe-right", 0);
    drag(&mut ui, files, (outline.0, outline.1 - 6.0));
    assert_eq!(
        controller.placement("files")?,
        (ToolEdge::Right, StripeGroup::Start, 0)
    );

    // Far down the right stripe lands in its end group.
    let files = button_at(&ui, &root, "stripe-right", 0);
    let stripe = rect(&ui, &root, "stripe-right");
    drag(
        &mut ui,
        files,
        (
            stripe.x() + stripe.width() / 2.0,
            stripe.y() + stripe.height() - 4.0,
        ),
    );
    assert_eq!(
        controller.placement("files")?,
        (ToolEdge::Right, StripeGroup::End, 0)
    );
    assert!(
        log.borrow()
            .iter()
            .all(|c| c.kind == ToolWindowChangeKind::Placement && c.origin == ChangeOrigin::User)
    );
    assert_eq!(log.borrow().len(), 3);
    Ok(())
}

#[test]
fn escape_cancels_a_drag_and_another_layout_rejects_it() -> TestResult {
    let mut ui = ui();
    let controller = ToolWindowController::new();
    let inner_controller = ToolWindowController::new();
    let inner = ToolWindowLayout::new(button("inner-main"))
        .edge(ToolEdge::Left, EdgeMode::Stripe)
        .window(window("inner-files", ToolEdge::Left))
        .controller(&inner_controller);
    let outer = ToolWindowLayout::new(Element::new("inner", inner))
        .edge(ToolEdge::Left, EdgeMode::Stripe)
        .edge(ToolEdge::Right, EdgeMode::Stripe)
        .window(window("files", ToolEdge::Left))
        .window(window("outline", ToolEdge::Right))
        .controller(&controller);
    let root = ui.mount_tree(Element::new("frame", outer))?;
    flush(&mut ui);

    let files = button_at(&ui, &root, "stripe-left", 0);
    let outline = button_at(&ui, &root, "stripe-right", 0);
    support::pointer(
        &mut ui,
        files.0,
        files.1,
        PointerKind::Press(PointerButton::Primary),
    );
    support::pointer(&mut ui, files.0 + 8.0, files.1 + 8.0, PointerKind::Move);
    support::pointer(&mut ui, outline.0, outline.1, PointerKind::Move);
    assert!(ui.inspect().drag.is_some(), "a drag session is running");
    press(&mut ui, KeyCode::Escape);
    support::pointer(
        &mut ui,
        outline.0,
        outline.1,
        PointerKind::Release(PointerButton::Primary),
    );
    assert_eq!(
        controller.placement("files")?,
        (ToolEdge::Left, StripeGroup::Start, 0)
    );

    // The nested layout's stripe belongs to another layout.
    let inner_root = find(&ui, &root, "inner");
    let inner_stripe = find(&ui, &inner_root, "stripe-left");
    let target = ui.bounds(&inner_stripe)?.unwrap();
    drag(
        &mut ui,
        files,
        (target.x() + target.width() / 2.0, target.y() + 40.0),
    );
    assert_eq!(
        controller.placement("files")?,
        (ToolEdge::Left, StripeGroup::Start, 0)
    );
    assert_eq!(
        inner_controller.placement("inner-files")?,
        (ToolEdge::Left, StripeGroup::Start, 0)
    );
    Ok(())
}

#[test]
fn an_overlay_panel_lies_over_the_center_and_hides_when_focus_leaves() -> TestResult {
    let mut ui = ui();
    let log = Log::default();
    let controller = ToolWindowController::new();
    let root = ui.mount_tree(Element::new(
        "frame",
        logged(
            layout().window(
                window("notes", ToolEdge::Left)
                    .group(StripeGroup::End)
                    .overlay(true),
            ),
            &log,
        )
        .controller(&controller),
    ))?;
    flush(&mut ui);
    let center_before = rect(&ui, &root, "main");
    assert!(controller.is_overlay("notes")?);

    // Expanding from the stripe moves focus in; the center keeps its size.
    let notes = button_at(&ui, &root, "stripe-left", 2);
    let stripe = rect(&ui, &root, "stripe-left");
    let notes = (notes.0, stripe.y() + stripe.height() - stripe.width() / 2.0);
    click(&mut ui, notes.0, notes.1);
    assert!(shown(&ui, "notes-body"));
    assert_eq!(rect(&ui, &root, "main"), center_before);
    let panel = rect(&ui, &root, "notes");
    assert!(panel.x() < center_before.x() + 10.0 && panel.x() + panel.width() > center_before.x());
    assert_eq!(property(&ui, "notes", "overlay"), InspectValue::Bool(true));

    // Focus moving to the center hides it.
    ui.focus(&find(&ui, &root, "main"))?;
    flush(&mut ui);
    assert!(!shown(&ui, "notes-body"));
    assert_eq!(
        log.borrow().last().map(|c| (c.kind, c.expanded, c.origin)),
        Some((ToolWindowChangeKind::Expansion, false, ChangeOrigin::User))
    );

    // A click on its stripe button while it holds focus collapses it once:
    // the press hides it as focus leaves, and the release does not reopen it.
    click(&mut ui, notes.0, notes.1);
    assert!(shown(&ui, "notes-body"));
    click(&mut ui, notes.0, notes.1);
    assert!(!shown(&ui, "notes-body"));

    // Focus moving from the panel to the stripe keeps it open; focus then
    // leaving the stripe for the center hides it.
    controller.expand("notes")?;
    flush(&mut ui);
    ui.focus(&find(&ui, &root, "notes-body"))?;
    flush(&mut ui);
    ui.focus(&find(&ui, &root, "stripe-left"))?;
    flush(&mut ui);
    assert!(shown(&ui, "notes-body"));
    ui.focus(&find(&ui, &root, "main"))?;
    flush(&mut ui);
    assert!(!shown(&ui, "notes-body"));
    // Expanded by the application without focus, it stays open.
    controller.expand("notes")?;
    flush(&mut ui);
    ui.focus(&find(&ui, &root, "main"))?;
    flush(&mut ui);
    assert!(shown(&ui, "notes-body"));
    controller.collapse("notes")?;

    // Switching to docked gives it space from the center.
    controller.set_overlay("notes", false)?;
    controller.expand("notes")?;
    flush(&mut ui);
    assert!(rect(&ui, &root, "main").x() > center_before.x());
    Ok(())
}

#[test]
fn an_overlay_panel_stays_open_while_its_options_menu_is_used() -> TestResult {
    let mut ui = ui();
    let controller = ToolWindowController::new();
    let root = ui.mount_tree(Element::new(
        "frame",
        layout()
            .window(
                window("notes", ToolEdge::Left)
                    .group(StripeGroup::End)
                    .overlay(true),
            )
            .controller(&controller),
    ))?;
    flush(&mut ui);
    controller.expand("notes")?;
    flush(&mut ui);
    ui.focus(&find(&ui, &root, "notes-body"))?;
    flush(&mut ui);
    open_options(&mut ui, &root, "notes");
    assert!(
        shown(&ui, "notes-body"),
        "opening the panel's own menu keeps it open"
    );
    choose(&mut ui, "Overlay");
    assert!(!controller.is_overlay("notes")?);
    assert!(controller.is_expanded("notes")?);
    Ok(())
}

#[test]
fn locked_and_denied_permissions_restrict_moving_reordering_dragging_and_modes() -> TestResult {
    let mut ui = ui();
    let controller = ToolWindowController::new();
    let root = ui.mount_tree(Element::new(
        "frame",
        layout().locked().controller(&controller),
    ))?;
    flush(&mut ui);
    controller.expand("files")?;
    flush(&mut ui);
    let panel = find(&ui, &root, "files");
    assert!(
        ui.find_descendant(&panel, "options")?.is_none(),
        "a locked layout has no options menu"
    );
    let files = button_at(&ui, &root, "stripe-left", 0);
    let outline = button_at(&ui, &root, "stripe-right", 0);
    drag(&mut ui, files, outline);
    assert_eq!(
        controller.placement("files")?,
        (ToolEdge::Left, StripeGroup::Start, 0)
    );
    // The application still moves it.
    assert!(controller.move_to("files", ToolEdge::Right, StripeGroup::Start)?);
    ui.unmount(&root)?;

    // Bound permissions, each denied in turn.
    let movable = ui.signal(false);
    let reorderable = ui.signal(true);
    let overlayable = ui.signal(false);
    let draggable = ui.signal(true);
    let controller = ToolWindowController::new();
    let root = ui.mount_tree(Element::new(
        "frame",
        layout()
            .movable(movable.read_only())
            .reorderable(reorderable.read_only())
            .overlayable(overlayable.read_only())
            .draggable(draggable.read_only())
            .floatable(false)
            .detachable(false)
            .controller(&controller),
    ))?;
    flush(&mut ui);
    controller.expand("files")?;
    flush(&mut ui);
    open_options(&mut ui, &root, "files");
    let enabled = |items: Vec<(String, bool)>| -> Vec<String> {
        items
            .into_iter()
            .filter(|(_, enabled)| *enabled)
            .map(|(name, _)| name)
            .collect()
    };
    assert_eq!(enabled(menu_items(&ui)), ["Move"], "only the submenu opens");
    assert_eq!(
        enabled(open_moves(&mut ui)),
        ["Down"],
        "only reordering is allowed"
    );
    press(&mut ui, KeyCode::Escape);
    press(&mut ui, KeyCode::Escape);

    // A drag to another stripe is forbidden while moving is denied, but a
    // drag within the stripe reorders.
    let files = button_at(&ui, &root, "stripe-left", 0);
    drag(&mut ui, files, outline);
    assert_eq!(controller.placement("files")?.0, ToolEdge::Left);
    let below = button_at(&ui, &root, "stripe-left", 1);
    drag(&mut ui, files, (below.0, below.1 + 6.0));
    assert_eq!(
        controller.placement("files")?,
        (ToolEdge::Left, StripeGroup::Start, 1)
    );

    // Granting moving at run time allows the drag; denying dragging stops it.
    movable.set(true)?;
    flush(&mut ui);
    let files = button_at(&ui, &root, "stripe-left", 1);
    drag(&mut ui, files, outline);
    assert_eq!(controller.placement("files")?.0, ToolEdge::Right);
    draggable.set(false)?;
    flush(&mut ui);
    let outline_files = button_at(&ui, &root, "stripe-right", 0);
    let left = button_at(&ui, &root, "stripe-left", 0);
    drag(&mut ui, outline_files, left);
    assert_eq!(controller.placement("files")?.0, ToolEdge::Right);

    // A tool window's own permission is stricter than the layout's.
    ui.unmount(&root)?;
    let controller = ToolWindowController::new();
    let root = ui.mount_tree(Element::new(
        "frame",
        ToolWindowLayout::new(button("main"))
            .edge(ToolEdge::Left, EdgeMode::Stripe)
            .edge(ToolEdge::Right, EdgeMode::Stripe)
            .window(window("files", ToolEdge::Left).movable(false))
            .window(window("outline", ToolEdge::Right))
            .controller(&controller),
    ))?;
    flush(&mut ui);
    let files = button_at(&ui, &root, "stripe-left", 0);
    let outline = button_at(&ui, &root, "stripe-right", 0);
    drag(&mut ui, files, outline);
    assert_eq!(controller.placement("files")?.0, ToolEdge::Left);
    Ok(())
}

#[test]
fn placement_survives_redescription_until_the_edge_goes_away() -> TestResult {
    let mut ui = ui();
    let controller = ToolWindowController::new();
    let root = ui.mount_tree(Element::new(
        "column",
        Column::new([Element::new("frame", layout().controller(&controller))]),
    ))?;
    flush(&mut ui);
    controller.move_to("files", ToolEdge::Right, StripeGroup::Start)?;
    controller.set_overlay("search", true)?;
    controller.reorder("outline", 0)?;
    flush(&mut ui);

    // Re-described with a new tool window and a new edge for `log`, which
    // the user never moved.
    let next = || {
        ToolWindowLayout::new(button("main"))
            .edge(ToolEdge::Left, EdgeMode::Stripe)
            .edge(ToolEdge::Right, EdgeMode::Stripe)
            .edge(ToolEdge::Bottom, EdgeMode::Panels)
            .window(window("files", ToolEdge::Left))
            .window(window("search", ToolEdge::Left))
            .window(window("outline", ToolEdge::Right))
            .window(window("log", ToolEdge::Right))
            .window(window("tasks", ToolEdge::Left))
            .controller(&controller)
    };
    ui.reconcile_children(&root, vec![Element::new("frame", next())])?;
    flush(&mut ui);
    assert_eq!(
        controller.placement("files")?.0,
        ToolEdge::Right,
        "a move survives"
    );
    assert_eq!(
        controller.placement("outline")?,
        (ToolEdge::Right, StripeGroup::Start, 0)
    );
    assert_eq!(
        controller.placement("log")?.0,
        ToolEdge::Right,
        "an unmoved one follows"
    );
    assert!(controller.is_overlay("search")?, "a chosen mode survives");
    assert_eq!(controller.placement("tasks")?.0, ToolEdge::Left);

    // When the right edge stops holding panels, the move falls back.
    ui.reconcile_children(
        &root,
        vec![Element::new(
            "frame",
            ToolWindowLayout::new(button("main"))
                .edge(ToolEdge::Left, EdgeMode::Stripe)
                .window(window("files", ToolEdge::Left))
                .controller(&controller),
        )],
    )?;
    flush(&mut ui);
    assert_eq!(controller.placement("files")?.0, ToolEdge::Left);
    Ok(())
}

#[test]
fn workspace_round_trips_placement_order_and_modes() -> TestResult {
    let mut ui = ui();
    let log = Log::default();
    let controller = ToolWindowController::new();
    let root = ui.mount_tree(Element::new(
        "frame",
        logged(layout(), &log).controller(&controller),
    ))?;
    flush(&mut ui);
    controller.move_to("files", ToolEdge::Right, StripeGroup::End)?;
    controller.reorder("outline", 0)?;
    controller.set_overlay("search", true)?;
    flush(&mut ui);
    let saved = ui.capture_workspace()?;
    let (_, state) = saved.entries().next().unwrap();
    assert_eq!(
        state
            .map("edges")?
            .get("files")
            .and_then(WorkspaceValue::as_text),
        Some("right")
    );
    assert_eq!(
        state
            .map("groups")?
            .get("files")
            .and_then(WorkspaceValue::as_text),
        Some("end")
    );
    assert_eq!(state.map("order")?.len(), 4);
    assert_eq!(
        state
            .map("overlay")?
            .get("search")
            .and_then(WorkspaceValue::as_flag),
        Some(true)
    );

    // Change it back, then restore.
    controller.move_to("files", ToolEdge::Left, StripeGroup::Start)?;
    controller.set_overlay("search", false)?;
    flush(&mut ui);
    log.borrow_mut().clear();
    let encoded = Workspace::decode(&saved.encode())?;
    assert!(ui.restore_workspace(&encoded)?.is_complete());
    flush(&mut ui);
    assert_eq!(
        controller.placement("files")?,
        (ToolEdge::Right, StripeGroup::End, 0)
    );
    assert!(controller.is_overlay("search")?);
    assert_eq!(ui.capture_workspace()?.encode(), saved.encode());
    assert!(
        log.borrow()
            .iter()
            .all(|c| c.origin == ChangeOrigin::Restore)
    );
    assert!(
        log.borrow()
            .iter()
            .any(|c| c.kind == ToolWindowChangeKind::Placement && c.key == "files")
    );

    // A document from before placement existed still restores: the tool
    // windows return to their described places and modes, and the ones it
    // leaves out of `expanded` collapse.
    let path = WorkspacePath::new(["frame"])?;
    let old = ViewState::new("tool-windows")?
        .with(
            "expanded",
            WorkspaceValue::map([("log".to_owned(), WorkspaceValue::flag(true))])?,
        )?
        .with(
            "extents",
            WorkspaceValue::map(Vec::<(String, WorkspaceValue)>::new())?,
        )?;
    assert!(
        ui.restore_workspace(&Workspace::new(
            WorkspaceSettings::default(),
            [(path.clone(), old)]
        )?)?
        .is_complete()
    );
    flush(&mut ui);
    assert!(controller.is_expanded("log")?);
    assert_eq!(
        controller.placement("files")?,
        (ToolEdge::Left, StripeGroup::Start, 0)
    );
    assert!(!controller.is_overlay("search")?);
    // Back to the saved arrangement for the rejection checks below.
    assert!(ui.restore_workspace(&encoded)?.is_complete());
    flush(&mut ui);

    // `expanded` and `extents` are required.
    let partial = ViewState::new("tool-windows")?.with(
        "extents",
        WorkspaceValue::map(Vec::<(String, WorkspaceValue)>::new())?,
    )?;
    assert_eq!(
        ui.restore_workspace(&Workspace::new(
            WorkspaceSettings::default(),
            [(path.clone(), partial)]
        )?)?
        .rejected()
        .map(|(_, reason)| reason.clone())
        .collect::<Vec<_>>(),
        [RestoreRejection::Value("expanded".into())]
    );

    let restore = |ui: &mut Runtime, field: &str, value: WorkspaceValue| {
        let empty = || WorkspaceValue::map(Vec::<(String, WorkspaceValue)>::new()).unwrap();
        let mut state = ViewState::new("tool-windows")
            .unwrap()
            .with(field, value)
            .unwrap();
        for required in ["expanded", "extents"] {
            if field != required {
                state = state.with(required, empty()).unwrap();
            }
        }
        ui.restore_workspace(
            &Workspace::new(WorkspaceSettings::default(), [(path.clone(), state)]).unwrap(),
        )
        .unwrap()
        .rejected()
        .map(|(_, reason)| reason.clone())
        .collect::<Vec<_>>()
    };
    let texts = |entries: &[(&str, &str)]| {
        WorkspaceValue::map(
            entries
                .iter()
                .map(|(key, text)| ((*key).to_owned(), WorkspaceValue::text(*text).unwrap())),
        )
        .unwrap()
    };
    assert_eq!(
        restore(&mut ui, "edges", texts(&[("files", "middle")])),
        [RestoreRejection::Value("edges".into())]
    );
    assert_eq!(
        restore(&mut ui, "edges", texts(&[("files", "top")])),
        [RestoreRejection::OutOfRange("edges".into())],
        "the top edge holds no panels"
    );
    assert_eq!(
        restore(&mut ui, "groups", texts(&[("files", "middle")])),
        [RestoreRejection::Value("groups".into())]
    );
    assert_eq!(
        restore(&mut ui, "edges", texts(&[("ghost", "left")])),
        [RestoreRejection::Unresolved("ghost".into())]
    );
    let positions = |entries: &[(&str, i64)]| {
        WorkspaceValue::map(
            entries
                .iter()
                .map(|(key, position)| ((*key).to_owned(), WorkspaceValue::integer(*position))),
        )
        .unwrap()
    };
    assert_eq!(
        restore(&mut ui, "order", positions(&[("files", 0), ("search", 0)])),
        [RestoreRejection::OutOfRange("order".into())]
    );
    assert_eq!(
        restore(&mut ui, "order", positions(&[("files", -1)])),
        [RestoreRejection::OutOfRange("order".into())]
    );
    assert_eq!(
        restore(
            &mut ui,
            "overlay",
            WorkspaceValue::map([("search".to_owned(), WorkspaceValue::integer(1))])?
        ),
        [RestoreRejection::Value("overlay".into())]
    );
    // A tiny negative extent is negative, not -0.0.
    assert_eq!(
        restore(
            &mut ui,
            "extents",
            WorkspaceValue::map([("files".to_owned(), WorkspaceValue::number(-1e-50)?)])?
        ),
        [RestoreRejection::OutOfRange("extents".into())]
    );
    // A rejected document changed nothing.
    assert_eq!(
        controller.placement("files")?,
        (ToolEdge::Right, StripeGroup::End, 0)
    );
    let _ = root;
    Ok(())
}

#[test]
fn an_overlay_hides_after_the_stripe_that_held_focus_is_removed() -> TestResult {
    let mut ui = ui();
    let controller = ToolWindowController::new();
    let parent = ui.mount_tree(Element::new(
        "column",
        Column::new([Element::new("frame", layout().controller(&controller))]),
    ))?;
    flush(&mut ui);
    let root = find(&ui, &parent, "frame");
    controller.set_overlay("files", true)?;
    controller.expand("files")?;
    flush(&mut ui);
    ui.focus(&find(&ui, &root, "files-body"))?;
    flush(&mut ui);
    ui.focus(&find(&ui, &root, "stripe-left"))?;
    flush(&mut ui);
    assert!(controller.is_expanded("files")?, "a stripe keeps it open");
    // The left edge loses its stripe while the stripe holds focus.
    let panels = ToolWindowLayout::new(button("main"))
        .edge(ToolEdge::Left, EdgeMode::Panels)
        .edge(ToolEdge::Right, EdgeMode::Stripe)
        .edge(ToolEdge::Bottom, EdgeMode::Panels)
        .window(window("files", ToolEdge::Left))
        .window(window("search", ToolEdge::Left))
        .window(window("outline", ToolEdge::Right))
        .window(window("log", ToolEdge::Bottom))
        .controller(&controller);
    ui.reconcile_children(&parent, vec![Element::new("frame", panels)])?;
    flush(&mut ui);
    ui.focus(&find(&ui, &root, "main"))?;
    flush(&mut ui);
    assert!(
        !controller.is_expanded("files")?,
        "focus is in neither the overlay nor a stripe"
    );
    Ok(())
}

#[test]
fn revoking_the_drag_permission_during_a_drag_forbids_the_drop() -> TestResult {
    let mut ui = ui();
    let draggable = ui.signal(true);
    let controller = ToolWindowController::new();
    let root = ui.mount_tree(Element::new(
        "frame",
        layout()
            .draggable(draggable.read_only())
            .controller(&controller),
    ))?;
    flush(&mut ui);
    let files = button_at(&ui, &root, "stripe-left", 0);
    let outline = button_at(&ui, &root, "stripe-right", 1);
    support::pointer(
        &mut ui,
        files.0,
        files.1,
        PointerKind::Press(PointerButton::Primary),
    );
    support::pointer(&mut ui, files.0 + 6.0, files.1 + 6.0, PointerKind::Move);
    support::pointer(&mut ui, files.0 + 30.0, files.1 + 30.0, PointerKind::Move);
    draggable.set(false)?;
    flush(&mut ui);
    support::pointer(&mut ui, outline.0, outline.1, PointerKind::Move);
    support::pointer(
        &mut ui,
        outline.0,
        outline.1,
        PointerKind::Release(PointerButton::Primary),
    );
    assert_eq!(controller.placement("files")?.0, ToolEdge::Left);
    Ok(())
}

#[test]
fn a_restored_order_keeps_omitted_tool_windows_in_their_described_slots() -> TestResult {
    let mut ui = ui();
    let log = Log::default();
    let controller = ToolWindowController::new();
    ui.mount_tree(Element::new(
        "frame",
        logged(layout(), &log).controller(&controller),
    ))?;
    flush(&mut ui);
    let path = WorkspacePath::new(["frame"])?;
    let restore = |ui: &mut Runtime, order: &[(&str, i64)]| {
        let empty = || WorkspaceValue::map(Vec::<(String, WorkspaceValue)>::new()).unwrap();
        let state = ViewState::new("tool-windows")
            .unwrap()
            .with("expanded", empty())
            .unwrap()
            .with("extents", empty())
            .unwrap()
            .with(
                "order",
                WorkspaceValue::map(order.iter().map(|(key, position)| {
                    ((*key).to_owned(), WorkspaceValue::integer(*position))
                }))
                .unwrap(),
            )
            .unwrap();
        ui.restore_workspace(
            &Workspace::new(WorkspaceSettings::default(), [(path.clone(), state)]).unwrap(),
        )
        .unwrap()
        .rejected()
        .map(|(_, reason)| reason.clone())
        .collect::<Vec<_>>()
    };
    // `files` takes the third slot; the others fill the rest in described
    // order.
    assert!(restore(&mut ui, &[("files", 2)]).is_empty());
    flush(&mut ui);
    assert_eq!(
        placement(&ui),
        "search:left:start,outline:right:start,files:left:start,log:bottom:start"
    );
    // An order-only change within one group is reported as a placement.
    log.borrow_mut().clear();
    assert!(restore(&mut ui, &[("search", 0), ("files", 1)]).is_empty());
    flush(&mut ui);
    assert!(placement(&ui).starts_with("search:left:start,files:left:start"));
    let placed: Vec<(String, ChangeOrigin)> = log
        .borrow()
        .iter()
        .filter(|c| c.kind == ToolWindowChangeKind::Placement)
        .map(|c| (c.key.clone(), c.origin))
        .collect();
    assert!(
        placed.contains(&("files".to_owned(), ChangeOrigin::Restore)),
        "{placed:?}"
    );
    // A position outside the layout is refused.
    assert_eq!(
        restore(&mut ui, &[("files", 99)]),
        [RestoreRejection::OutOfRange("order".into())]
    );
    Ok(())
}

#[test]
fn every_top_level_options_row_is_reachable_by_pointer() -> TestResult {
    let mut ui = ui();
    let controller = ToolWindowController::new();
    let root = ui.mount_tree(Element::new(
        "frame",
        ToolWindowLayout::new(button("main"))
            .edge(ToolEdge::Left, EdgeMode::Stripe)
            .edge(ToolEdge::Right, EdgeMode::Stripe)
            .edge(ToolEdge::Bottom, EdgeMode::Stripe)
            .window(window("files", ToolEdge::Left))
            .window(window("search", ToolEdge::Left))
            .window(window("outline", ToolEdge::Right))
            .window(window("log", ToolEdge::Bottom))
            .controller(&controller),
    ))?;
    flush(&mut ui);
    controller.expand("files")?;
    flush(&mut ui);
    let options = find(&ui, &find(&ui, &root, "files"), "options");
    let trigger = ui.bounds(&find(&ui, &options, "button"))?.unwrap();
    let click = |ui: &mut Runtime, x: f32, y: f32| {
        support::pointer(ui, x, y, PointerKind::Move);
        support::click_at(ui, Point::new(x, y).unwrap());
    };
    let (x, y) = support::xy(trigger.center());
    click(&mut ui, x, y);
    let list = ui
        .inspect()
        .components
        .into_iter()
        .find(|c| c.key == "items" && c.visible)
        .expect("the options menu is open");
    assert_eq!(
        list.details.properties.get("scroll_maximum"),
        Some(&InspectValue::Number(0.0)),
        "the top level shows whole"
    );
    let [_, top, _, height] = list.details.box_model.border_box.unwrap();
    let rows: Vec<(String, [f32; 4])> = list
        .details
        .semantics
        .unwrap()
        .items
        .into_iter()
        .filter_map(|item| Some((item.name?, item.bounds?)))
        .collect();
    let names: Vec<&str> = rows.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(
        names,
        ["Move", "Overlay", "Dock", "Float", "Open in window"]
    );
    for (name, [_, y, _, h]) in &rows {
        assert!(
            *h > 0.0 && *y >= top && y + h <= top + height + 0.5,
            "{name} lies inside the list: {y}+{h} in {top}+{height}"
        );
    }
    let [x, y, w, h] = rows[3].1;
    click(&mut ui, x + w / 2.0, y + h / 2.0);
    assert_eq!(controller.mode("files")?, ToolWindowMode::Floating);
    Ok(())
}

#[test]
fn the_move_submenu_follows_whether_any_of_its_rows_is_enabled() -> TestResult {
    let top = |ui: &Runtime| -> Vec<(String, bool)> { menu_items(ui) };
    let move_row = |ui: &Runtime| top(ui)[0].clone();

    // Moving and reordering fixed-denied: the row can never open.
    let mut ui = ui();
    let controller = ToolWindowController::new();
    let root = ui.mount_tree(Element::new(
        "frame",
        layout()
            .movable(false)
            .reorderable(false)
            .controller(&controller),
    ))?;
    flush(&mut ui);
    controller.expand("files")?;
    flush(&mut ui);
    open_options(&mut ui, &root, "files");
    assert_eq!(move_row(&ui), ("Move".to_owned(), false));
    press(&mut ui, KeyCode::Escape);

    // Bound permissions: the row follows them while the menu stays built.
    let mut ui = self::ui();
    let (movable, reorderable) = (ui.signal(true), ui.signal(true));
    let controller = ToolWindowController::new();
    let root = ui.mount_tree(Element::new(
        "frame",
        layout()
            .movable(movable.read_only())
            .reorderable(reorderable.read_only())
            .controller(&controller),
    ))?;
    flush(&mut ui);
    controller.expand("files")?;
    flush(&mut ui);
    open_options(&mut ui, &root, "files");
    assert_eq!(move_row(&ui), ("Move".to_owned(), true));
    movable.set(false)?;
    flush(&mut ui);
    assert_eq!(
        move_row(&ui),
        ("Move".to_owned(), true),
        "reordering is still allowed"
    );
    reorderable.set(false)?;
    flush(&mut ui);
    assert_eq!(move_row(&ui), ("Move".to_owned(), false));
    reorderable.set(true)?;
    flush(&mut ui);
    assert_eq!(move_row(&ui), ("Move".to_owned(), true));
    Ok(())
}

#[test]
fn the_move_rows_are_worded_for_the_stripe_the_tool_window_is_on() -> TestResult {
    let mut ui = ui();
    let controller = ToolWindowController::new();
    let root = ui.mount_tree(Element::new("frame", layout().controller(&controller)))?;
    flush(&mut ui);
    controller.expand("files")?;
    flush(&mut ui);
    open_options(&mut ui, &root, "files");
    let names = |rows: Vec<(String, bool)>| -> Vec<String> {
        rows.into_iter().map(|(name, _)| name).collect()
    };
    assert_eq!(
        names(open_moves(&mut ui)),
        [
            "Left edge",
            "Right edge",
            "Bottom edge",
            "Top of stripe",
            "Bottom of stripe",
            "Up",
            "Down"
        ]
    );
    // Moved to the bottom edge, the same menu names its rows for a stripe
    // that runs left to right, without being built again.
    press(&mut ui, KeyCode::Escape);
    press(&mut ui, KeyCode::Escape);
    let trigger = ui.focused();
    controller.move_to("files", ToolEdge::Bottom, StripeGroup::Start)?;
    flush(&mut ui);
    assert_eq!(ui.focused(), trigger, "the trigger is the same component");
    open_options(&mut ui, &root, "files");
    assert_eq!(
        names(open_moves(&mut ui)),
        [
            "Left edge",
            "Right edge",
            "Bottom edge",
            "Left end of stripe",
            "Right end of stripe",
            "Left",
            "Right"
        ]
    );
    Ok(())
}

#[test]
fn a_stripe_button_s_context_menu_has_the_options_of_its_tool_window() -> TestResult {
    let mut ui = ui();
    let controller = ToolWindowController::new();
    let root = ui.mount_tree(Element::new("frame", layout().controller(&controller)))?;
    flush(&mut ui);
    assert!(menu_lists(&ui).is_empty());
    // A secondary press on the button of a collapsed tool window.
    let search = button_at(&ui, &root, "stripe-left", 1);
    support::pointer(
        &mut ui,
        search.0,
        search.1,
        PointerKind::Press(PointerButton::Secondary),
    );
    support::pointer(
        &mut ui,
        search.0,
        search.1,
        PointerKind::Release(PointerButton::Secondary),
    );
    let top: Vec<String> = menu_items(&ui).into_iter().map(|(name, _)| name).collect();
    assert_eq!(top, ["Move", "Overlay", "Dock", "Float", "Open in window"]);
    assert!(!controller.is_expanded("search")?, "it stays collapsed");
    // Its rows act on that tool window: move it up within its group.
    choose(&mut ui, "Up");
    assert!(menu_lists(&ui).is_empty(), "choosing closes the menu");
    assert_eq!(
        controller.placement("search")?,
        (ToolEdge::Left, StripeGroup::Start, 0)
    );
    // The header's menu of the same tool window lists the same rows.
    controller.expand("search")?;
    flush(&mut ui);
    open_options(&mut ui, &root, "search");
    let header: Vec<String> = menu_items(&ui).into_iter().map(|(name, _)| name).collect();
    assert_eq!(header, top);
    press(&mut ui, KeyCode::Escape);

    // The next opening is for the button it is opened on.
    let second = button_at(&ui, &root, "stripe-left", 1);
    support::pointer(
        &mut ui,
        second.0,
        second.1,
        PointerKind::Press(PointerButton::Secondary),
    );
    choose(&mut ui, "Right edge");
    assert_eq!(controller.placement("files")?.0, ToolEdge::Right);
    assert_eq!(controller.placement("search")?.0, ToolEdge::Left);

    // Escape closes it without a change.
    let first = button_at(&ui, &root, "stripe-left", 0);
    support::pointer(
        &mut ui,
        first.0,
        first.1,
        PointerKind::Press(PointerButton::Secondary),
    );
    assert!(!menu_lists(&ui).is_empty());
    press(&mut ui, KeyCode::Escape);
    assert!(menu_lists(&ui).is_empty());
    Ok(())
}

#[test]
fn the_context_menu_key_opens_the_current_button_s_options() -> TestResult {
    let mut ui = ui();
    let controller = ToolWindowController::new();
    let root = ui.mount_tree(Element::new("frame", layout().controller(&controller)))?;
    flush(&mut ui);
    ui.focus(&find(&ui, &root, "stripe-left"))?;
    flush(&mut ui);
    press(&mut ui, KeyCode::ArrowDown);
    press(&mut ui, KeyCode::ContextMenu);
    assert!(!menu_lists(&ui).is_empty());
    choose(&mut ui, "Float");
    assert_eq!(controller.mode("search")?, ToolWindowMode::Floating);
    assert_eq!(controller.mode("files")?, ToolWindowMode::Docked);
    Ok(())
}

#[test]
fn no_context_menu_opens_on_empty_stripe_space_or_a_locked_tool_window() -> TestResult {
    let secondary = |ui: &mut Runtime, x: f32, y: f32| {
        support::pointer(ui, x, y, PointerKind::Press(PointerButton::Secondary));
        support::pointer(ui, x, y, PointerKind::Release(PointerButton::Secondary));
    };
    let mut ui = ui();
    let root = ui.mount_tree(Element::new("frame", layout()))?;
    flush(&mut ui);
    let stripe = rect(&ui, &root, "stripe-left");
    let (x, y) = support::xy(stripe.center());
    secondary(&mut ui, x, y);
    assert!(menu_lists(&ui).is_empty(), "empty stripe space");

    // Every capability fixed-denied.
    let mut ui = self::ui();
    let root = ui.mount_tree(Element::new("frame", layout().locked()))?;
    flush(&mut ui);
    let first = button_at(&ui, &root, "stripe-left", 0);
    secondary(&mut ui, first.0, first.1);
    assert!(menu_lists(&ui).is_empty(), "a locked layout");
    Ok(())
}

/// The center of the visible menu row named `name`, in any open list.
fn row_center(ui: &Runtime, name: &str) -> (f32, f32) {
    ui.inspect()
        .components
        .into_iter()
        .filter(|c| c.key == "items" && c.visible)
        .filter_map(|c| c.details.semantics)
        .flat_map(|semantics| semantics.items)
        .find(|item| item.name.as_deref() == Some(name))
        .and_then(|item| item.bounds)
        .map(|[x, y, w, h]| (x + w / 2.0, y + h / 2.0))
        .unwrap_or_else(|| panic!("no row {name}"))
}

fn secondary(ui: &mut Runtime, at: (f32, f32)) {
    support::pointer(ui, at.0, at.1, PointerKind::Press(PointerButton::Secondary));
    support::pointer(
        ui,
        at.0,
        at.1,
        PointerKind::Release(PointerButton::Secondary),
    );
}

#[test]
fn the_pointer_chooses_rows_of_a_stripe_button_s_context_menu() -> TestResult {
    let mut ui = ui();
    let controller = ToolWindowController::new();
    let root = ui.mount_tree(Element::new("frame", layout().controller(&controller)))?;
    flush(&mut ui);
    // A top-level row.
    let search = button_at(&ui, &root, "stripe-left", 1);
    secondary(&mut ui, search);
    let float = row_center(&ui, "Float");
    click(&mut ui, float.0, float.1);
    assert!(menu_lists(&ui).is_empty(), "the click closed the menu");
    assert_eq!(controller.mode("search")?, ToolWindowMode::Floating);

    // A row of the Move submenu, opened by a click on its row.
    let files = button_at(&ui, &root, "stripe-left", 0);
    secondary(&mut ui, files);
    let moves = row_center(&ui, "Move");
    support::pointer(&mut ui, moves.0, moves.1, PointerKind::Move);
    click(&mut ui, moves.0, moves.1);
    assert_eq!(menu_lists(&ui).len(), 2, "the submenu opened");
    let right = row_center(&ui, "Right edge");
    support::pointer(&mut ui, right.0, right.1, PointerKind::Move);
    click(&mut ui, right.0, right.1);
    assert!(menu_lists(&ui).is_empty());
    assert_eq!(controller.placement("files")?.0, ToolEdge::Right);

    // A press outside closes the menu without a change.
    let outline = button_at(&ui, &root, "stripe-right", 0);
    secondary(&mut ui, outline);
    assert!(!menu_lists(&ui).is_empty());
    let main = rect(&ui, &root, "main");
    let (x, y) = support::xy(main.center());
    click(&mut ui, x, y);
    assert!(menu_lists(&ui).is_empty());
    assert_eq!(controller.placement("outline")?.0, ToolEdge::Right);
    Ok(())
}

#[test]
fn shift_f10_opens_the_menu_and_a_button_without_options_has_none() -> TestResult {
    let mut ui = ui();
    let root = ui.mount_tree(Element::new("frame", layout()))?;
    flush(&mut ui);
    ui.focus(&find(&ui, &root, "stripe-left"))?;
    flush(&mut ui);
    ui.key_input(KeyCode::ShiftLeft, KeyAction::Press)?;
    ui.key_input(KeyCode::F10, KeyAction::Press)?;
    ui.key_input(KeyCode::F10, KeyAction::Release)?;
    ui.key_input(KeyCode::ShiftLeft, KeyAction::Release)?;
    flush(&mut ui);
    assert!(!menu_lists(&ui).is_empty());
    press(&mut ui, KeyCode::Escape);
    assert!(menu_lists(&ui).is_empty());

    // The stripe still toggles, so it takes focus, but no option is left.
    let mut ui = self::ui();
    let root = ui.mount_tree(Element::new(
        "frame",
        layout()
            .movable(false)
            .reorderable(false)
            .overlayable(false)
            .floatable(false)
            .detachable(false),
    ))?;
    flush(&mut ui);
    ui.focus(&find(&ui, &root, "stripe-left"))?;
    flush(&mut ui);
    press(&mut ui, KeyCode::ContextMenu);
    assert!(menu_lists(&ui).is_empty(), "the key");
    let first = button_at(&ui, &root, "stripe-left", 0);
    secondary(&mut ui, first);
    assert!(menu_lists(&ui).is_empty(), "the pointer");
    Ok(())
}

#[test]
fn an_open_context_menu_keeps_its_overlay_and_ends_with_its_subject() -> TestResult {
    let mut ui = ui();
    let controller = ToolWindowController::new();
    let described = || {
        ToolWindowLayout::new(button("main"))
            .edge(ToolEdge::Left, EdgeMode::Stripe)
            .edge(ToolEdge::Right, EdgeMode::Stripe)
            .window(window("files", ToolEdge::Left).overlay(true))
            .window(window("search", ToolEdge::Left).group(StripeGroup::End))
    };
    let root = ui.mount_tree(Element::new(
        "host",
        Container::new(Element::new("frame", described().controller(&controller))),
    ))?;
    flush(&mut ui);
    controller.expand("files")?;
    flush(&mut ui);
    ui.focus(&find(&ui, &root, "files-body"))?;
    flush(&mut ui);
    // The menu takes focus; the overlay it was opened beside stays.
    let stripe = rect(&ui, &root, "stripe-left");
    let files = (
        stripe.x() + stripe.width() / 2.0,
        stripe.y() + stripe.width() / 2.0,
    );
    secondary(&mut ui, files);
    assert!(!menu_lists(&ui).is_empty());
    assert!(controller.is_expanded("files")?, "the overlay stays open");
    press(&mut ui, KeyCode::Escape);
    assert!(menu_lists(&ui).is_empty());

    // The application moves the subject to another stripe: the menu ends,
    // and does not come back with it.
    secondary(&mut ui, files);
    assert!(!menu_lists(&ui).is_empty());
    controller.move_to("files", ToolEdge::Right, StripeGroup::Start)?;
    flush(&mut ui);
    assert!(menu_lists(&ui).is_empty(), "the subject left the stripe");
    controller.move_to("files", ToolEdge::Left, StripeGroup::Start)?;
    flush(&mut ui);
    assert!(menu_lists(&ui).is_empty(), "and its menu stays closed");

    // A re-description that denies every option ends it too.
    secondary(&mut ui, files);
    assert!(!menu_lists(&ui).is_empty());
    ui.reconcile_children(
        &root,
        vec![Element::new(
            "frame",
            described().locked().controller(&controller),
        )],
    )?;
    flush(&mut ui);
    assert!(menu_lists(&ui).is_empty(), "nothing is left to choose");
    Ok(())
}

#[test]
fn a_bound_locked_stripe_context_menu_stays_open_across_pointer_motion() -> TestResult {
    let mut ui = ui();
    let allowed = ui.signal(false);
    let controller = ToolWindowController::new();
    let permission = || Permission::from(allowed.read_only());
    let root = ui.mount_tree(Element::new(
        "root",
        Column::new([
            button("outside"),
            Element::new(
                "frame",
                layout()
                    .toggles(permission())
                    .resizable(permission())
                    .movable(permission())
                    .reorderable(permission())
                    .draggable(permission())
                    .overlayable(permission())
                    .floatable(permission())
                    .detachable(permission())
                    .controller(&controller),
            ),
        ]),
    ))?;
    flush(&mut ui);
    let outside = find(&ui, &root, "outside");
    let frame = find(&ui, &root, "frame");
    ui.focus(&outside)?;
    flush(&mut ui);

    let search = button_at(&ui, &frame, "stripe-left", 1);
    secondary(&mut ui, search);
    assert_eq!(menu_lists(&ui).len(), 1, "bound-locked menu opens");
    let float = row_center(&ui, "Float");
    // Moving the pointer over the menu and outside it must not dismiss it.
    support::pointer(&mut ui, float.0, float.1, PointerKind::Move);
    support::pointer(&mut ui, float.0 + 12.0, float.1 + 4.0, PointerKind::Move);
    assert_eq!(
        menu_lists(&ui).len(),
        1,
        "pointer motion keeps an all-disabled stripe context menu open"
    );
    // Clicking a disabled row neither activates it nor closes the menu.
    click(&mut ui, float.0, float.1);
    assert_eq!(menu_lists(&ui).len(), 1, "disabled row press keeps it open");
    assert_eq!(controller.mode("search")?, ToolWindowMode::Docked);

    // Escape closes it and restores focus to the opener.
    press(&mut ui, KeyCode::Escape);
    assert!(menu_lists(&ui).is_empty());
    assert_eq!(ui.focused(), Some(outside));

    // Re-enabling while open lets the user choose immediately.
    secondary(&mut ui, search);
    assert_eq!(menu_lists(&ui).len(), 1);
    allowed.set(true)?;
    flush(&mut ui);
    let float = row_center(&ui, "Float");
    click(&mut ui, float.0, float.1);
    assert!(menu_lists(&ui).is_empty());
    assert_eq!(controller.mode("search")?, ToolWindowMode::Floating);
    Ok(())
}

/// Focus that visited a panel while it was docked or floating says nothing
/// about the overlay it becomes: only leaving the overlay hides it.
#[test]
fn a_tool_window_focus_has_visited_shows_as_an_overlay_until_focus_leaves_it() -> TestResult {
    type Become = fn(&mut Runtime, &ToolWindowController, &WidgetId) -> TestResult;
    let described = |overlay: bool, controller: &ToolWindowController| {
        let files = window("files", ToolEdge::Left).overlay(overlay);
        ToolWindowLayout::new(button("main"))
            .edge(ToolEdge::Left, EdgeMode::Stripe)
            .window(files)
            .controller(controller)
    };
    let cases: [(&str, ToolWindowMode, bool, Become); 4] = [
        (
            "controller",
            ToolWindowMode::Docked,
            false,
            |_, tools, _| {
                assert!(tools.set_overlay("files", true)?);
                Ok(())
            },
        ),
        (
            "docked again",
            ToolWindowMode::Floating,
            true,
            |_, tools, _| {
                assert!(tools.set_mode("files", ToolWindowMode::Docked)?);
                Ok(())
            },
        ),
        (
            "restored",
            ToolWindowMode::Docked,
            false,
            |ui, tools, root| {
                // Saved as an overlay, and docked and visited before the restore.
                tools.set_overlay("files", true)?;
                let saved = ui.capture_workspace()?;
                tools.set_overlay("files", false)?;
                for key in ["files-body", "main"] {
                    ui.focus(&find(ui, root, key))?;
                    flush(ui);
                }
                assert!(ui.restore_workspace(&saved)?.is_complete());
                Ok(())
            },
        ),
        ("described", ToolWindowMode::Docked, false, |_, _, _| Ok(())),
    ];
    for (name, mode, overlay, become_overlay) in cases {
        let mut ui = ui();
        let controller = ToolWindowController::new();
        let root = ui.mount_tree(Element::new(
            "column",
            Column::new([Element::new("frame", described(overlay, &controller))]),
        ))?;
        flush(&mut ui);
        controller.set_mode("files", mode)?;
        controller.expand("files")?;
        flush(&mut ui);
        ui.focus(&find(&ui, &root, "files-body"))?;
        flush(&mut ui);
        ui.focus(&find(&ui, &root, "main"))?;
        flush(&mut ui);
        assert!(shown(&ui, "files-body"), "{name}: before");
        become_overlay(&mut ui, &controller, &root)?;
        if name == "described" {
            let next = Element::new("frame", described(true, &controller));
            ui.reconcile_children(&root, vec![next])?;
        }
        flush(&mut ui);
        assert!(controller.is_overlay("files")?, "{name}");
        assert!(shown(&ui, "files-body"), "{name}: hid at once");
        // From now on it is an overlay like any other.
        ui.focus(&find(&ui, &root, "files-body"))?;
        flush(&mut ui);
        ui.focus(&find(&ui, &root, "main"))?;
        flush(&mut ui);
        assert!(!shown(&ui, "files-body"), "{name}: stayed");
    }
    Ok(())
}

#[test]
fn a_tool_window_made_an_overlay_while_it_has_focus_hides_when_focus_leaves() -> TestResult {
    let mut ui = ui();
    let controller = ToolWindowController::new();
    let root = ui.mount_tree(Element::new("frame", layout().controller(&controller)))?;
    flush(&mut ui);
    controller.expand("files")?;
    flush(&mut ui);
    ui.focus(&find(&ui, &root, "files-body"))?;
    flush(&mut ui);
    controller.set_overlay("files", true)?;
    flush(&mut ui);
    assert!(shown(&ui, "files-body"));
    ui.focus(&find(&ui, &root, "main"))?;
    flush(&mut ui);
    assert!(!shown(&ui, "files-body"));
    Ok(())
}
