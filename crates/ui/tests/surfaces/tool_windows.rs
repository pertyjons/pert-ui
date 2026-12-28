//! Tool window layouts: optional edges and stripes, expansion with retained
//! state and size, focus, reveals (also nested), permissions from locked to
//! open, change origins, keyed identity and workspace persistence.
use crate::support;
use pert_ui::testing::HostIntegration;
use pert_ui::*;
use std::{cell::RefCell, rc::Rc, time::Duration};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn ui() -> Runtime {
    let ui = crate::support::noto_runtime();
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

fn shown(ui: &Runtime, key: &str) -> bool {
    ui.inspect()
        .components
        .iter()
        .any(|component| component.key == key && component.visible)
}

fn details(ui: &Runtime, key: &str) -> ComponentDetails {
    ui.inspect()
        .components
        .into_iter()
        .find(|component| component.key == key)
        .unwrap_or_else(|| panic!("no component keyed {key}"))
        .details
}

fn rect(ui: &Runtime, root: &WidgetId, key: &str) -> Rect {
    ui.bounds(&find(ui, root, key)).unwrap().unwrap()
}

fn press(ui: &mut Runtime, code: KeyCode) {
    ui.key_input(code, KeyAction::Press).unwrap();
    ui.key_input(code, KeyAction::Release).unwrap();
    flush(ui);
}

fn click(ui: &mut Runtime, x: f32, y: f32) {
    support::click_at(ui, Point::new(x, y).unwrap());
}

fn window(key: &str, edge: ToolEdge) -> ToolWindow {
    ToolWindow::new(key, format!("{key} title"), button(&format!("{key}-body")))
        .icon(Icon::Folder)
        .edge(edge)
}

/// A layout with a stripe on the left holding `files` and `search`, and a
/// stripe on the bottom holding `log`.
fn layout() -> ToolWindowLayout {
    ToolWindowLayout::new(button("main"))
        .edge(ToolEdge::Left, EdgeMode::Stripe)
        .edge(ToolEdge::Bottom, EdgeMode::Stripe)
        .window(window("files", ToolEdge::Left))
        .window(window("search", ToolEdge::Left))
        .window(window("log", ToolEdge::Bottom))
}

fn stripe_items(ui: &Runtime, key: &str) -> Vec<SemanticItem> {
    details(ui, key).semantics.unwrap().items
}

#[test]
fn edges_hold_nothing_by_default_and_the_center_fills() -> TestResult {
    let mut ui = ui();
    let root = ui.mount_tree(Element::new("frame", ToolWindowLayout::new(button("main"))))?;
    flush(&mut ui);
    assert_eq!(rect(&ui, &root, "main").width(), 800.0);
    assert_eq!(rect(&ui, &root, "main").height(), 600.0);
    for edge in ["left", "right", "top", "bottom"] {
        assert!(
            ui.find_descendant(&root, &format!("stripe-{edge}"))?
                .is_none()
        );
    }

    // Every edge with a stripe: stripes take the outer edges, the center the rest.
    let mut ui = self::ui();
    let mut all = ToolWindowLayout::new(button("main"));
    for (edge, key) in [
        (ToolEdge::Left, "l"),
        (ToolEdge::Right, "r"),
        (ToolEdge::Top, "t"),
        (ToolEdge::Bottom, "b"),
    ] {
        all = all
            .edge(edge, EdgeMode::Stripe)
            .window(window(key, edge).expanded(true));
    }
    let root = ui.mount_tree(Element::new("frame", all))?;
    flush(&mut ui);
    let left = rect(&ui, &root, "stripe-left");
    let right = rect(&ui, &root, "stripe-right");
    let top = rect(&ui, &root, "stripe-top");
    let bottom = rect(&ui, &root, "stripe-bottom");
    assert_eq!((left.x(), left.height()), (0.0, 600.0));
    assert_eq!((right.x() + right.width(), right.height()), (800.0, 600.0));
    assert_eq!(top.x(), left.width());
    assert_eq!(bottom.y() + bottom.height(), 600.0);
    let l = rect(&ui, &root, "l");
    let t = rect(&ui, &root, "t");
    let main = rect(&ui, &root, "main");
    assert_eq!(l.x(), left.width());
    assert!(
        t.x() >= l.x() + l.width(),
        "top panels sit between the side panels"
    );
    assert!(main.x() > l.x() + l.width() && main.y() > t.y() + t.height());

    // Panels without a stripe: no stripe, but the panel shows when expanded.
    let mut ui = self::ui();
    let root = ui.mount_tree(Element::new(
        "frame",
        ToolWindowLayout::new(button("main"))
            .edge(ToolEdge::Right, EdgeMode::Panels)
            .window(window("props", ToolEdge::Right).expanded(true)),
    ))?;
    flush(&mut ui);
    assert!(ui.find_descendant(&root, "stripe-right")?.is_none());
    assert!(shown(&ui, "props-body"));
    assert_eq!(
        rect(&ui, &root, "props").x() + rect(&ui, &root, "props").width(),
        800.0
    );
    Ok(())
}

#[test]
fn invalid_descriptions_are_rejected_before_mounting() {
    for (layout, expected) in [
        (
            // A tool window on an edge set to hold nothing.
            ToolWindowLayout::new(button("main"))
                .edge(ToolEdge::Left, EdgeMode::None)
                .window(window("files", ToolEdge::Left)),
            LayoutError::UnavailableEdge,
        ),
        (
            // A reserved key.
            ToolWindowLayout::new(button("main"))
                .edge(ToolEdge::Left, EdgeMode::Stripe)
                .window(window("center", ToolEdge::Left)),
            LayoutError::ReservedKey("center".into()),
        ),
        (
            // A blank key.
            ToolWindowLayout::new(button("main"))
                .edge(ToolEdge::Left, EdgeMode::Stripe)
                .window(window(" ", ToolEdge::Left)),
            LayoutError::BlankKey,
        ),
        (
            // Two tool windows sharing a key.
            ToolWindowLayout::new(button("main"))
                .edge(ToolEdge::Left, EdgeMode::Stripe)
                .window(window("files", ToolEdge::Left))
                .window(window("files", ToolEdge::Left)),
            LayoutError::DuplicateKey("files".into()),
        ),
        (
            // Content keyed like the header.
            ToolWindowLayout::new(button("main"))
                .edge(ToolEdge::Left, EdgeMode::Stripe)
                .window(ToolWindow::new("files", "Files", button("hide"))),
            LayoutError::ReservedKey("hide".into()),
        ),
    ] {
        let mut ui = ui();
        let result = ui.mount_tree(Element::new("frame", layout));
        assert_eq!(result.err(), Some(RuntimeError::Layout(expected)));
    }
}

#[test]
fn a_stripe_button_expands_and_collapses_keeping_state_and_size() -> TestResult {
    let mut ui = ui();
    let text = ui.signal(String::new());
    let root = ui.mount_tree(Element::new(
        "frame",
        ToolWindowLayout::new(button("main"))
            .edge(ToolEdge::Left, EdgeMode::Stripe)
            .window(
                ToolWindow::new(
                    "notes",
                    "Notes",
                    Element::new("editor", TextField::new(text.clone())),
                )
                .icon(Icon::Edit),
            ),
    ))?;
    flush(&mut ui);
    assert!(!shown(&ui, "editor"));
    let stripe = rect(&ui, &root, "stripe-left");
    let (x, y) = (stripe.x() + stripe.width() / 2.0, stripe.y() + 10.0);
    click(&mut ui, x, y);
    assert!(shown(&ui, "editor"));
    // Expanding from the stripe moves focus into the panel.
    let editor = find(&ui, &root, "editor");
    assert_eq!(ui.focused(), Some(editor.clone()));
    ui.text_input("draft")?;
    flush(&mut ui);

    // Resize through the divider, then collapse and expand again.
    let divider = rect(&ui, &root, "divider-left");
    let before = rect(&ui, &root, "notes").width();
    let (dx, dy) = support::xy(divider.center());
    support::drag_between(
        &mut ui,
        Point::new(dx, dy).unwrap(),
        Point::new(dx + 40.0, dy).unwrap(),
    );
    let resized = rect(&ui, &root, "notes").width();
    assert_eq!(resized, before + 40.0);

    click(&mut ui, x, y);
    assert!(!shown(&ui, "editor"));
    assert!(!shown(&ui, "divider-left"));
    assert_eq!(rect(&ui, &root, "main").x(), stripe.width());
    click(&mut ui, x, y);
    assert!(shown(&ui, "editor"));
    assert_eq!(
        find(&ui, &root, "editor"),
        editor,
        "the content kept its identity"
    );
    assert_eq!(rect(&ui, &root, "notes").width(), resized, "and its size");
    assert_eq!(
        details(&ui, "editor").properties.get("text"),
        Some(&InspectValue::Text("draft".into())),
        "and its draft"
    );
    Ok(())
}

#[test]
fn each_group_shows_one_tool_window_and_two_groups_share_the_edge() -> TestResult {
    let mut ui = ui();
    let controller = ToolWindowController::new();
    let root = ui.mount_tree(Element::new(
        "frame",
        ToolWindowLayout::new(button("main"))
            .edge(ToolEdge::Left, EdgeMode::Stripe)
            .window(window("a", ToolEdge::Left).expanded(true))
            .window(window("b", ToolEdge::Left).expanded(true))
            .window(window("c", ToolEdge::Left).group(StripeGroup::End))
            .controller(&controller),
    ))?;
    flush(&mut ui);
    // Two start-group windows described expanded: the first wins.
    assert!(shown(&ui, "a-body") && !shown(&ui, "b-body"));
    assert!(controller.expand("b")?);
    flush(&mut ui);
    assert!(!shown(&ui, "a-body") && shown(&ui, "b-body"));
    assert!(controller.expand("c")?);
    flush(&mut ui);
    let (b, c) = (rect(&ui, &root, "b"), rect(&ui, &root, "c"));
    assert_eq!(b.height(), c.height());
    let split = rect(&ui, &root, "split-left");
    assert_eq!(b.y() + b.height(), split.y());
    assert_eq!(
        split.y() + split.height(),
        c.y(),
        "the end group's panel sits below the divider between them"
    );
    // The end group's button sits at the end of the stripe.
    let stripe = rect(&ui, &root, "stripe-left");
    let items = stripe_items(&ui, "stripe-left");
    assert_eq!(items.len(), 3);
    assert_eq!(items[2].name.as_deref(), Some("c title"));
    assert!(stripe.height() == 600.0);
    assert!(!controller.toggle("c")?);
    assert!(matches!(
        controller.expand("unknown"),
        Err(RuntimeError::Layout(LayoutError::UnknownKey(key))) if key == "unknown"
    ));
    Ok(())
}

#[test]
fn stripe_arrows_wrap_past_either_end() -> TestResult {
    let mut ui = ui();
    let root = ui.mount_tree(Element::new("frame", layout()))?;
    flush(&mut ui);
    let stripe = find(&ui, &root, "stripe-left");
    ui.focus(&stripe)?;
    flush(&mut ui);
    press(&mut ui, KeyCode::Home);
    let selected = |ui: &Runtime| {
        stripe_items(ui, "stripe-left")
            .iter()
            .position(|item| item.selected)
    };
    let last = stripe_items(&ui, "stripe-left").len() - 1;
    assert!(last > 0, "the stripe has several buttons");
    assert_eq!(selected(&ui), Some(0));
    press(&mut ui, KeyCode::ArrowUp);
    assert_eq!(selected(&ui), Some(last), "Up from the first wraps");
    press(&mut ui, KeyCode::ArrowDown);
    assert_eq!(selected(&ui), Some(0), "Down from the last wraps");
    Ok(())
}

#[test]
fn stripe_keys_move_between_buttons_and_toggle() -> TestResult {
    let mut ui = ui();
    let root = ui.mount_tree(Element::new("frame", layout()))?;
    flush(&mut ui);
    let stripe = find(&ui, &root, "stripe-left");
    ui.focus(&stripe)?;
    flush(&mut ui);
    press(&mut ui, KeyCode::ArrowDown);
    let items = stripe_items(&ui, "stripe-left");
    assert!(items[1].selected && !items[0].selected);
    press(&mut ui, KeyCode::Enter);
    assert!(shown(&ui, "search-body"));
    // Focus moved into the panel; Escape returns it to the center.
    assert_eq!(ui.focused(), Some(find(&ui, &root, "search-body")));
    press(&mut ui, KeyCode::Escape);
    assert_eq!(ui.focused(), Some(find(&ui, &root, "main")));
    assert!(shown(&ui, "search-body"), "Escape does not collapse");
    ui.focus(&stripe)?;
    press(&mut ui, KeyCode::Home);
    press(&mut ui, KeyCode::Space);
    assert!(shown(&ui, "files-body") && !shown(&ui, "search-body"));
    Ok(())
}

#[test]
fn collapsing_a_focused_tool_window_returns_focus_to_the_center() -> TestResult {
    let mut ui = ui();
    let controller = ToolWindowController::new();
    let root = ui.mount_tree(Element::new("frame", layout().controller(&controller)))?;
    flush(&mut ui);
    // The hide button.
    controller.expand("files")?;
    flush(&mut ui);
    ui.focus(&find(&ui, &root, "files-body"))?;
    flush(&mut ui);
    let hide = find(&ui, &find(&ui, &root, "files"), "hide-button");
    ui.focus(&hide)?;
    press(&mut ui, KeyCode::Enter);
    assert!(!shown(&ui, "files-body"));
    assert_eq!(ui.focused(), Some(find(&ui, &root, "main")));

    // An application collapse.
    controller.expand("files")?;
    flush(&mut ui);
    ui.focus(&find(&ui, &root, "files-body"))?;
    flush(&mut ui);
    controller.collapse("files")?;
    flush(&mut ui);
    assert!(!shown(&ui, "files-body"));
    assert_eq!(ui.focused(), Some(find(&ui, &root, "main")));
    Ok(())
}

#[test]
fn revealing_into_a_collapsed_tool_window_expands_it_also_when_nested() -> TestResult {
    let mut ui = ui();
    let inner = ToolWindowLayout::new(button("inner-main"))
        .edge(ToolEdge::Left, EdgeMode::Stripe)
        .window(window("outline", ToolEdge::Left));
    let root = ui.mount_tree(Element::new(
        "frame",
        ToolWindowLayout::new(button("main"))
            .edge(ToolEdge::Right, EdgeMode::Stripe)
            .window(
                ToolWindow::new("structure", "Structure", Element::new("nested", inner))
                    .edge(ToolEdge::Right),
            ),
    ))?;
    flush(&mut ui);
    let target = find(&ui, &root, "outline-body");
    assert!(!shown(&ui, "outline-body"));
    assert!(matches!(
        ui.reveal_and_focus(&target)?,
        RevealOutcome::RevealedAndFocused { .. }
    ));
    flush(&mut ui);
    assert!(shown(&ui, "structure") && shown(&ui, "outline-body"));
    assert_eq!(ui.focused(), Some(target.clone()));
    // Escape in the inner tool window returns to the inner layout's center.
    press(&mut ui, KeyCode::Escape);
    assert_eq!(ui.focused(), Some(find(&ui, &root, "inner-main")));
    Ok(())
}

#[test]
fn locked_layouts_and_denied_permissions_restrict_only_the_user() -> TestResult {
    let mut ui = ui();
    let controller = ToolWindowController::new();
    let root = ui.mount_tree(Element::new(
        "frame",
        layout().locked().controller(&controller),
    ))?;
    flush(&mut ui);
    let stripe = find(&ui, &root, "stripe-left");
    assert!(ui.focus(&stripe).is_ok(), "explicit focus still works");
    let stripe_rect = rect(&ui, &root, "stripe-left");
    click(&mut ui, stripe_rect.x() + 10.0, stripe_rect.y() + 10.0);
    assert!(!shown(&ui, "files-body"), "a locked stripe does not toggle");
    assert!(
        stripe_items(&ui, "stripe-left")
            .iter()
            .all(|item| item.disabled)
    );
    // The application still can, and the panel offers no hide button.
    controller.expand("files")?;
    flush(&mut ui);
    assert!(shown(&ui, "files-body"));
    assert!(
        ui.find_descendant(&find(&ui, &root, "files"), "hide")?
            .is_none()
    );
    let divider = find(&ui, &root, "divider-left");
    assert_eq!(
        details(&ui, "divider-left").properties.get("resizable"),
        Some(&InspectValue::Bool(false))
    );
    let before = rect(&ui, &root, "files").width();
    let (dx, dy) = support::xy(ui.bounds(&divider)?.unwrap().center());
    support::drag_between(
        &mut ui,
        Point::new(dx, dy).unwrap(),
        Point::new(dx + 50.0, dy).unwrap(),
    );
    assert_eq!(rect(&ui, &root, "files").width(), before);

    // A tool window's own denial combines with an open layout.
    let mut ui = self::ui();
    let root = ui.mount_tree(Element::new(
        "frame",
        ToolWindowLayout::new(button("main"))
            .edge(ToolEdge::Left, EdgeMode::Stripe)
            .window(
                window("fixed", ToolEdge::Left)
                    .toggles(false)
                    .resizable(false)
                    .expanded(true),
            )
            .window(window("free", ToolEdge::Left)),
    ))?;
    flush(&mut ui);
    let items = stripe_items(&ui, "stripe-left");
    assert!(items[0].disabled && !items[1].disabled);
    assert_eq!(
        details(&ui, "divider-left").properties.get("resizable"),
        Some(&InspectValue::Bool(false))
    );
    assert!(
        ui.find_descendant(&find(&ui, &root, "fixed"), "hide")?
            .is_none()
    );
    Ok(())
}

#[test]
fn a_revoked_resize_permission_cancels_a_held_drag() -> TestResult {
    let mut ui = ui();
    let resizable = ui.signal(true);
    let root = ui.mount_tree(Element::new(
        "frame",
        layout().resizable(resizable.read_only()),
    ))?;
    flush(&mut ui);
    let stripe = rect(&ui, &root, "stripe-left");
    click(&mut ui, stripe.x() + 10.0, stripe.y() + 10.0);
    let before = rect(&ui, &root, "files").width();
    let (dx, dy) = support::xy(rect(&ui, &root, "divider-left").center());
    support::pointer(&mut ui, dx, dy, PointerKind::Press(PointerButton::Primary));
    support::pointer(&mut ui, dx + 30.0, dy, PointerKind::Move);
    assert_eq!(rect(&ui, &root, "files").width(), before + 30.0);
    resizable.set(false)?;
    flush(&mut ui);
    assert_eq!(rect(&ui, &root, "files").width(), before, "restored");
    support::pointer(&mut ui, dx + 60.0, dy, PointerKind::Move);
    support::pointer(
        &mut ui,
        dx + 60.0,
        dy,
        PointerKind::Release(PointerButton::Primary),
    );
    assert_eq!(rect(&ui, &root, "files").width(), before);
    resizable.set(true)?;
    flush(&mut ui);

    // Arrow keys on a focused divider resize; Escape restores.
    let divider = find(&ui, &root, "divider-left");
    ui.focus(&divider)?;
    ui.key_input(KeyCode::ArrowRight, KeyAction::Press)?;
    flush(&mut ui);
    assert_eq!(rect(&ui, &root, "files").width(), before + 8.0);
    press(&mut ui, KeyCode::Escape);
    ui.key_input(KeyCode::ArrowRight, KeyAction::Release)?;
    flush(&mut ui);
    assert_eq!(rect(&ui, &root, "files").width(), before);
    Ok(())
}

type Log = Rc<RefCell<Vec<(String, bool, ChangeOrigin)>>>;

fn logged(layout: ToolWindowLayout, log: &Log) -> ToolWindowLayout {
    let log = log.clone();
    layout.on_change(move |_, change| {
        log.borrow_mut()
            .push((change.key.clone(), change.expanded, change.origin));
        Ok(())
    })
}

#[test]
fn changes_report_their_origin() -> TestResult {
    let mut ui = ui();
    let seen: Log = Rc::default();
    let controller = ToolWindowController::new();
    let parent = ui.mount_tree(Element::new(
        "column",
        Column::new([Element::new(
            "frame",
            logged(layout().controller(&controller), &seen),
        )]),
    ))?;
    flush(&mut ui);
    let root = find(&ui, &parent, "frame");
    let saved = ui.capture_workspace()?;
    let stripe = rect(&ui, &root, "stripe-left");
    click(&mut ui, stripe.x() + 10.0, stripe.y() + 10.0);
    controller.expand("search")?;
    flush(&mut ui);
    let target = find(&ui, &root, "log-body");
    ui.reveal(&target)?;
    flush(&mut ui);
    assert!(ui.restore_workspace(&saved)?.is_complete());
    flush(&mut ui);
    assert_eq!(
        *seen.borrow(),
        [
            ("files".into(), true, ChangeOrigin::User),
            ("files".into(), false, ChangeOrigin::Application),
            ("search".into(), true, ChangeOrigin::Application),
            ("log".into(), true, ChangeOrigin::Reveal),
            ("log".into(), false, ChangeOrigin::Restore),
            ("search".into(), false, ChangeOrigin::Restore),
        ]
    );

    // A new description that moves an expanded tool window into a group that
    // already shows one collapses it.
    controller.expand("files")?;
    controller.expand("log")?;
    flush(&mut ui);
    seen.borrow_mut().clear();
    ui.reconcile_children(
        &parent,
        vec![Element::new(
            "frame",
            logged(
                ToolWindowLayout::new(button("main"))
                    .edge(ToolEdge::Left, EdgeMode::Stripe)
                    .edge(ToolEdge::Bottom, EdgeMode::Stripe)
                    .window(window("files", ToolEdge::Left))
                    .window(window("search", ToolEdge::Left))
                    .window(window("log", ToolEdge::Left))
                    .controller(&controller),
                &seen,
            ),
        )],
    )?;
    flush(&mut ui);
    assert_eq!(
        *seen.borrow(),
        [("log".into(), false, ChangeOrigin::Redescription)]
    );
    assert!(shown(&ui, "files-body") && !shown(&ui, "log-body"));
    Ok(())
}

#[test]
fn tool_windows_keep_their_state_by_key_under_redescription() -> TestResult {
    let mut ui = ui();
    let parent = ui.mount_tree(Element::new(
        "column",
        Column::new([Element::new("frame", layout())]),
    ))?;
    flush(&mut ui);
    let root = find(&ui, &parent, "frame");
    let stripe = rect(&ui, &root, "stripe-left");
    click(&mut ui, stripe.x() + 10.0, stripe.y() + 10.0);
    let files_body = find(&ui, &root, "files-body");
    // Reorder, retitle, add and remove tool windows.
    ui.reconcile_children(
        &parent,
        vec![Element::new(
            "frame",
            ToolWindowLayout::new(button("main"))
                .edge(ToolEdge::Left, EdgeMode::Stripe)
                .window(window("new", ToolEdge::Left).group(StripeGroup::End))
                .window(
                    ToolWindow::new("files", "Renamed files", button("files-body"))
                        .icon(Icon::Folder),
                )
                .window(window("search", ToolEdge::Left)),
        )],
    )?;
    flush(&mut ui);
    assert!(shown(&ui, "files-body"));
    assert_eq!(find(&ui, &root, "files-body"), files_body);
    let names: Vec<_> = stripe_items(&ui, "stripe-left")
        .into_iter()
        .map(|item| item.name.unwrap())
        .collect();
    assert_eq!(names, ["Renamed files", "search title", "new title"]);
    assert!(ui.find_descendant(&root, "log")?.is_none());
    assert!(ui.find_descendant(&root, "stripe-bottom")?.is_none());

    // The conformance check: a re-description is applied in place and looks
    // like a fresh mount of the new description.
    let mut check = self::ui();
    check_redescription(
        &mut check,
        Element::new("frame", layout()),
        Element::new("frame", layout().locked()),
        Element::new("frame", layout().locked()),
    )?;
    Ok(())
}

#[test]
fn workspace_round_trips_and_rejects_invalid_documents() -> TestResult {
    let mut ui = ui();
    let root = ui.mount_tree(Element::new("frame", layout().show_names(true)))?;
    flush(&mut ui);
    let stripe = rect(&ui, &root, "stripe-left");
    click(&mut ui, stripe.x() + 10.0, stripe.y() + 10.0);
    let (dx, dy) = support::xy(rect(&ui, &root, "divider-left").center());
    support::drag_between(
        &mut ui,
        Point::new(dx, dy).unwrap(),
        Point::new(dx + 20.5, dy).unwrap(),
    );
    let width = rect(&ui, &root, "files").width();
    let saved = ui.capture_workspace()?;
    let (path, state) = saved.entries().next().unwrap();
    assert_eq!(path.to_string(), "frame");
    assert_eq!(state.kind(), "tool-windows");
    assert_eq!(state.map("expanded")?.len(), 3);
    assert!(state.map("extents")?.contains_key("files"));
    assert!(state.flag("names")?);
    let encoded = Workspace::decode(&saved.encode())?;

    // Change everything, then restore.
    click(&mut ui, stripe.x() + 10.0, stripe.y() + 10.0);
    assert!(!shown(&ui, "files-body"));
    assert!(ui.restore_workspace(&encoded)?.is_complete());
    flush(&mut ui);
    assert!(shown(&ui, "files-body"));
    assert_eq!(rect(&ui, &root, "files").width(), width);
    let again = ui.capture_workspace()?;
    assert_eq!(
        again.encode(),
        saved.encode(),
        "restore then capture is exact"
    );

    let path = WorkspacePath::new(["frame"])?;
    // `expanded` and `extents` are required; a case that leaves one out
    // gets an empty map for it.
    let restore = |ui: &mut Runtime, mut state: ViewState| {
        for required in ["expanded", "extents"] {
            if state.get(required).is_none() {
                let empty = WorkspaceValue::map(Vec::<(String, WorkspaceValue)>::new()).unwrap();
                state = state.with(required, empty).unwrap();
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
    let flags = |entries: &[(&str, bool)]| {
        WorkspaceValue::map(
            entries
                .iter()
                .map(|(key, flag)| ((*key).to_owned(), WorkspaceValue::flag(*flag))),
        )
        .unwrap()
    };
    let base = || ViewState::new("tool-windows").unwrap();
    assert_eq!(
        restore(&mut ui, base().with("height", WorkspaceValue::flag(true))?),
        [RestoreRejection::UnknownValue("height".into())]
    );
    assert_eq!(
        restore(&mut ui, base().with("expanded", flags(&[("ghost", true)]))?),
        [RestoreRejection::Unresolved("ghost".into())]
    );
    assert_eq!(
        restore(
            &mut ui,
            base().with("expanded", flags(&[("files", true), ("search", true)]))?
        ),
        [RestoreRejection::Value("expanded".into())]
    );
    assert_eq!(
        restore(
            &mut ui,
            base().with(
                "extents",
                WorkspaceValue::map([("files".to_owned(), WorkspaceValue::number(-1.0)?)])?
            )?
        ),
        [RestoreRejection::OutOfRange("extents".into())]
    );
    assert_eq!(
        restore(
            &mut ui,
            base().with(
                "expanded",
                WorkspaceValue::map([("files".to_owned(), WorkspaceValue::integer(1))])?
            )?
        ),
        [RestoreRejection::Value("expanded".into())]
    );
    // Busy while a divider is held.
    let (dx, dy) = support::xy(rect(&ui, &root, "divider-left").center());
    support::pointer(&mut ui, dx, dy, PointerKind::Press(PointerButton::Primary));
    assert_eq!(
        restore(
            &mut ui,
            base().with("expanded", flags(&[("files", false)]))?
        ),
        [RestoreRejection::Busy]
    );
    support::pointer(
        &mut ui,
        dx,
        dy,
        PointerKind::Release(PointerButton::Primary),
    );
    assert!(
        shown(&ui, "files-body"),
        "rejected documents changed nothing"
    );

    // Opting out.
    let mut other = self::ui();
    other.mount_tree(Element::new("frame", layout().persist(false)))?;
    other.flush(Duration::ZERO)?;
    assert!(other.capture_workspace()?.is_empty());
    Ok(())
}

#[test]
fn the_controller_reads_bound_names_right_after_setting_them() -> TestResult {
    let mut ui = ui();
    let names = ui.signal(false);
    let controller = ToolWindowController::new();
    ui.mount_tree(Element::new(
        "frame",
        layout()
            .bind_show_names(names.clone())
            .controller(&controller),
    ))?;
    flush(&mut ui);
    assert!(controller.set_show_names(true)?);
    assert!(controller.shows_names()?, "before the next flush");
    assert!(names.get()?);
    flush(&mut ui);
    assert!(controller.shows_names()?);
    Ok(())
}

#[test]
fn names_follow_the_controller_or_the_application_binding() -> TestResult {
    let mut ui = ui();
    let controller = ToolWindowController::new();
    let root = ui.mount_tree(Element::new("frame", layout().controller(&controller)))?;
    flush(&mut ui);
    let narrow = rect(&ui, &root, "stripe-left").width();
    assert!(!controller.shows_names()?);
    assert!(controller.set_show_names(true)?);
    flush(&mut ui);
    assert!(rect(&ui, &root, "stripe-left").width() > narrow);
    assert_eq!(
        details(&ui, "stripe-left").properties.get("names"),
        Some(&InspectValue::Bool(true))
    );

    let mut ui = self::ui();
    let names = ui.signal(false);
    let controller = ToolWindowController::new();
    let root = ui.mount_tree(Element::new(
        "frame",
        layout()
            .bind_show_names(names.clone())
            .controller(&controller),
    ))?;
    flush(&mut ui);
    let narrow = rect(&ui, &root, "stripe-left").width();
    controller.set_show_names(true)?;
    assert!(names.get()?, "the controller writes the binding");
    flush(&mut ui);
    assert!(rect(&ui, &root, "stripe-left").width() > narrow);
    let saved = ui.capture_workspace()?;
    assert!(saved.entries().next().unwrap().1.get("names").is_none());
    assert!(matches!(
        ToolWindowController::new().shows_names(),
        Err(RuntimeError::Unmounted)
    ));
    Ok(())
}

#[test]
fn request_focus_within_focuses_the_first_focusable_descendant() -> TestResult {
    type Target = Rc<RefCell<Option<WidgetId>>>;
    struct Requester(Target);
    impl Component for Requester {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn focusable(&self) -> bool {
            true
        }
        fn keyboard_event(
            &mut self,
            cx: &mut EventContext,
            event: KeyEvent,
            _: &KeyboardState,
        ) -> Result<InputOutcome, RuntimeError> {
            if event.code == KeyCode::Enter && event.transition == KeyTransition::Pressed {
                if let Some(target) = self.0.borrow().as_ref() {
                    cx.request_focus_within(target)?;
                }
                return Ok(InputOutcome::Handled);
            }
            Ok(InputOutcome::Ignored)
        }
    }
    let mut ui = ui();
    let target: Target = Rc::default();
    let root = ui.mount_tree(Element::new(
        "column",
        Column::new([
            Element::new("requester", Requester(target.clone())),
            Element::new(
                "group",
                Column::new([
                    Element::new("caption", Label::new("Not focusable")),
                    button("first"),
                    button("second"),
                ]),
            ),
            button("after"),
        ]),
    ))?;
    flush(&mut ui);
    *target.borrow_mut() = Some(find(&ui, &root, "group"));
    ui.focus(&find(&ui, &root, "requester"))?;
    press(&mut ui, KeyCode::Enter);
    assert_eq!(ui.focused(), Some(find(&ui, &root, "first")));

    // A focusable target takes focus itself.
    *target.borrow_mut() = Some(find(&ui, &root, "second"));
    ui.focus(&find(&ui, &root, "requester"))?;
    press(&mut ui, KeyCode::Enter);
    assert_eq!(ui.focused(), Some(find(&ui, &root, "second")));

    // A target with nothing focusable inside changes nothing.
    *target.borrow_mut() = Some(find(&ui, &root, "caption"));
    ui.focus(&find(&ui, &root, "requester"))?;
    press(&mut ui, KeyCode::Enter);
    assert_eq!(ui.focused(), Some(find(&ui, &root, "requester")));
    Ok(())
}

#[test]
fn an_invalid_redescription_keeps_the_mounted_layout() -> TestResult {
    let mut ui = ui();
    let controller = ToolWindowController::new();
    let parent = ui.mount_tree(Element::new(
        "column",
        Column::new([Element::new("frame", layout().controller(&controller))]),
    ))?;
    flush(&mut ui);
    controller.expand("files")?;
    flush(&mut ui);
    let root = find(&ui, &parent, "frame");
    let stripe = find(&ui, &root, "stripe-left");
    let panel = find(&ui, &root, "files");
    let body = find(&ui, &root, "files-body");
    let search = find(&ui, &root, "search");
    // The left edge now holds nothing, although its tool windows stay there.
    let invalid = || {
        ToolWindowLayout::new(button("main"))
            .edge(ToolEdge::Left, EdgeMode::None)
            .edge(ToolEdge::Bottom, EdgeMode::Stripe)
            .window(window("files", ToolEdge::Left))
            .window(window("search", ToolEdge::Left))
            .window(window("log", ToolEdge::Bottom))
            .controller(&controller)
    };
    // The description is rejected before anything changes.
    assert!(matches!(
        ui.reconcile_children(&parent, vec![Element::new("frame", invalid())]),
        Err(RuntimeError::Layout(LayoutError::UnavailableEdge))
    ));
    flush(&mut ui);
    // An invalid description that also leaves out a tool window removes it
    // neither: `search` keeps its identity.
    let leaving_out = ToolWindowLayout::new(button("main"))
        .edge(ToolEdge::Left, EdgeMode::None)
        .window(window("files", ToolEdge::Left))
        .controller(&controller);
    assert!(matches!(
        ui.reconcile_children(&parent, vec![Element::new("frame", leaving_out)]),
        Err(RuntimeError::Layout(LayoutError::UnavailableEdge))
    ));
    flush(&mut ui);
    assert_eq!(find(&ui, &root, "search"), search, "nothing was unmounted");
    assert_eq!(find(&ui, &root, "stripe-left"), stripe, "the stripe stays");
    assert_eq!(find(&ui, &root, "files"), panel);
    assert_eq!(find(&ui, &root, "files-body"), body);
    assert!(shown(&ui, "stripe-left") && shown(&ui, "files-body"));
    assert!(controller.is_expanded("files")?);
    // A valid description again recovers, keeping the state.
    ui.reconcile_children(
        &parent,
        vec![Element::new("frame", layout().controller(&controller))],
    )?;
    flush(&mut ui);
    assert_eq!(find(&ui, &root, "files-body"), body);
    assert!(shown(&ui, "files-body"));
    Ok(())
}

#[test]
fn a_hidden_nested_panel_gives_up_focus_ownership() -> TestResult {
    let mut ui = ui();
    let outer = ToolWindowController::new();
    let inner_controller = ToolWindowController::new();
    let inner = ToolWindowLayout::new(button("inner-main"))
        .edge(ToolEdge::Left, EdgeMode::Stripe)
        .window(window("outline", ToolEdge::Left))
        .controller(&inner_controller);
    let root = ui.mount_tree(Element::new(
        "frame",
        ToolWindowLayout::new(button("main"))
            .edge(ToolEdge::Right, EdgeMode::Stripe)
            .window(
                ToolWindow::new("structure", "Structure", Element::new("nested", inner))
                    .edge(ToolEdge::Right),
            )
            .controller(&outer),
    ))?;
    flush(&mut ui);
    outer.expand("structure")?;
    flush(&mut ui);
    inner_controller.expand("outline")?;
    flush(&mut ui);
    ui.focus(&find(&ui, &root, "outline-body"))?;
    flush(&mut ui);
    // Collapsing the outer tool window hides the inner panel that held focus.
    outer.collapse("structure")?;
    flush(&mut ui);
    assert_eq!(ui.focused(), Some(find(&ui, &root, "main")));
    outer.expand("structure")?;
    flush(&mut ui);
    // Collapsing the inner one now must not move focus out of the center.
    inner_controller.collapse("outline")?;
    flush(&mut ui);
    assert_eq!(ui.focused(), Some(find(&ui, &root, "main")));
    Ok(())
}

#[test]
fn a_replaced_or_removed_controller_detaches() -> TestResult {
    let mut ui = ui();
    let first = ToolWindowController::new();
    let second = ToolWindowController::new();
    let parent = ui.mount_tree(Element::new(
        "column",
        Column::new([Element::new("frame", layout().controller(&first))]),
    ))?;
    flush(&mut ui);
    assert!(first.expand("files")?);
    ui.reconcile_children(
        &parent,
        vec![Element::new("frame", layout().controller(&second))],
    )?;
    flush(&mut ui);
    assert!(matches!(
        first.collapse("files"),
        Err(RuntimeError::Unmounted)
    ));
    assert!(second.collapse("files")?);
    ui.reconcile_children(&parent, vec![Element::new("frame", layout())])?;
    flush(&mut ui);
    assert!(matches!(
        second.expand("files"),
        Err(RuntimeError::Unmounted)
    ));
    // Describing the same controller again keeps it attached.
    ui.reconcile_children(
        &parent,
        vec![Element::new("frame", layout().controller(&first))],
    )?;
    flush(&mut ui);
    ui.reconcile_children(
        &parent,
        vec![Element::new("frame", layout().controller(&first))],
    )?;
    flush(&mut ui);
    assert!(first.expand("files")?);
    Ok(())
}

/// A left edge holding `files` and an expanded end-group overlay, restored to
/// fractional extents, with its captured workspace.
fn overlay_fixture() -> Result<(Runtime, WidgetId, Workspace), Box<dyn std::error::Error>> {
    let mut ui = ui();
    let root = ui.mount_tree(Element::new(
        "frame",
        ToolWindowLayout::new(button("main"))
            .edge(ToolEdge::Left, EdgeMode::Stripe)
            .window(window("files", ToolEdge::Left).expanded(true))
            .window(
                window("overlay", ToolEdge::Left)
                    .group(StripeGroup::End)
                    .overlay(true)
                    .expanded(true),
            ),
    ))?;
    flush(&mut ui);
    let state = ViewState::new("tool-windows")?
        .with(
            "expanded",
            WorkspaceValue::map([
                ("files".to_owned(), WorkspaceValue::flag(true)),
                ("overlay".to_owned(), WorkspaceValue::flag(true)),
            ])?,
        )?
        .with(
            "extents",
            WorkspaceValue::map([
                ("files".to_owned(), WorkspaceValue::number(100.00000001)?),
                ("overlay".to_owned(), WorkspaceValue::number(80.00000001)?),
            ])?,
        )?;
    assert!(
        ui.restore_workspace(&Workspace::new(
            WorkspaceSettings::default(),
            [(WorkspacePath::new(["frame"])?, state)]
        )?)?
        .is_complete()
    );
    flush(&mut ui);
    let saved = ui.capture_workspace()?;
    Ok((ui, root, saved))
}

#[test]
fn cancelling_an_edge_resize_preserves_overlay_and_exact_restored_preferences() -> TestResult {
    let (mut ui, root, saved) = overlay_fixture()?;
    let divider = find(&ui, &root, "divider-left");
    ui.focus(&divider)?;
    flush(&mut ui);
    ui.key_input(KeyCode::ArrowRight, KeyAction::Press)?;
    flush(&mut ui);
    assert!(rect(&ui, &root, "files").width() > 100.0);
    assert_eq!(
        ui.capture_workspace()?,
        saved,
        "an uncommitted resize does not leak into workspace capture"
    );
    press(&mut ui, KeyCode::Escape);
    ui.key_input(KeyCode::ArrowRight, KeyAction::Release)?;
    flush(&mut ui);
    assert_eq!(rect(&ui, &root, "files").width(), 100.0);
    assert_eq!(ui.capture_workspace()?, saved);
    Ok(())
}

#[test]
fn cancelling_an_edge_resize_drag_with_escape_preserves_the_overlay() -> TestResult {
    // TW-11's original reproduction: a pointer drag, then Escape.
    let (mut ui, root, saved) = overlay_fixture()?;
    let (x, y) = support::xy(rect(&ui, &root, "divider-left").center());
    support::pointer(&mut ui, x, y, PointerKind::Move);
    support::pointer(&mut ui, x, y, PointerKind::Press(PointerButton::Primary));
    support::pointer(&mut ui, x + 40.0, y, PointerKind::Move);
    assert!(
        rect(&ui, &root, "files").width() > 100.0,
        "the drag resizes"
    );
    assert_eq!(
        ui.capture_workspace()?,
        saved,
        "an uncommitted drag does not leak into workspace capture"
    );
    press(&mut ui, KeyCode::Escape);
    support::pointer(
        &mut ui,
        x + 40.0,
        y,
        PointerKind::Release(PointerButton::Primary),
    );
    assert_eq!(rect(&ui, &root, "files").width(), 100.0);
    assert_eq!(
        ui.capture_workspace()?,
        saved,
        "Escape restores both extents"
    );
    Ok(())
}

/// The parts a panel's header shows, as its inspection lists them.
fn header_parts(ui: &Runtime, panel: &str) -> String {
    match details(ui, panel).properties.get("header") {
        Some(InspectValue::Text(parts)) => parts.clone(),
        other => panic!("header is {other:?}"),
    }
}

#[test]
fn a_narrow_header_gives_up_parts_in_order_and_never_overlaps_them() -> TestResult {
    let mut widest = String::new();
    let mut seen = Vec::new();
    let mut prev_stage: Option<String> = None;
    // What the header shows of the title at the previous, narrower width.
    let mut title = 0usize;
    for width in 64..=240 {
        let mut ui = ui();
        let controller = ToolWindowController::new();
        let root = ui.mount_tree(Element::new(
            "frame",
            ToolWindowLayout::new(button("main"))
                .edge(ToolEdge::Left, EdgeMode::Stripe)
                .window(
                    ToolWindow::new("files", "Files and folders", button("files-body"))
                        .icon(Icon::Folder)
                        .actions(Element::new(
                            "refresh",
                            Button::icon(Icon::Search, "Refresh", |_| Ok(())).frameless(),
                        ))
                        .extent(Length::new(width as f32)?),
                )
                .controller(&controller),
        ))?;
        flush(&mut ui);
        controller.expand("files")?;
        flush(&mut ui);
        let panel = rect(&ui, &root, "files");
        assert_eq!(panel.width(), width as f32);
        let parts = header_parts(&ui, "files");
        if seen.last() != Some(&parts) {
            seen.push(parts.clone());
        }
        widest = parts.clone();
        // Once options and icon fit, the title is shown even while actions are
        // dropped to keep the header readable.
        let properties = details(&ui, "files").properties;
        let cut = properties.get("truncated") == Some(&InspectValue::Bool(true));
        let shows = match properties.get("shown") {
            Some(InspectValue::Text(shown)) => shown.chars().count(),
            _ if cut => panic!("{width}: a cut title reports what it shows"),
            _ => "Files and folders".chars().count(),
        };
        if parts.is_empty() || parts == "options" {
            assert_eq!(
                shows, 0,
                "{width}: a title beside missing icon or options ({parts:?})"
            );
        }
        // Within each stage (before and after actions return), title length never shrinks.
        if prev_stage.as_deref() != Some(parts.as_str()) {
            title = 0;
            prev_stage = Some(parts.clone());
        }
        assert!(
            shows >= title,
            "{width}: the title shrank from {title} to {shows} within stage {parts:?}"
        );
        title = shows;
        // The parts that show lie inside the panel, in order, without
        // touching: icon, then the title's room, then the controls.
        let files = find(&ui, &root, "files");
        let mut boxes: Vec<(&str, Rect)> = Vec::new();
        for part in ["actions", "options", "hide"] {
            let child = ui
                .children(&files)?
                .into_iter()
                .find(|child| ui.key(child).unwrap() == part)
                .unwrap_or_else(|| panic!("the panel has no {part}"));
            if part == "hide" || parts.split(' ').any(|shown| shown == part) {
                boxes.push((part, ui.bounds(&child)?.unwrap()));
            } else {
                // A part given up has nothing visible: its clip is empty,
                // so it takes no pointer and is no Tab stop.
                let clip = details(&ui, part).validation.clip;
                assert!(
                    clip.is_some_and(|[_, _, width, height]| width == 0.0 || height == 0.0),
                    "{width}: {part} is given up with the clip {clip:?}"
                );
            }
        }
        let metrics = ThemeMetrics::for_density(Density::Standard);
        let padding = metrics.metric(MetricRole::ControlPaddingX);
        let mut end = panel.x();
        if parts.starts_with("icon") {
            end = panel.x() + padding + metrics.metric(MetricRole::IconSize);
        }
        for (part, bounds) in &boxes {
            assert!(
                bounds.x() >= end - 0.01,
                "{width}: {part} at {} starts before {end} ({parts:?})",
                bounds.x()
            );
            end = bounds.x() + bounds.width();
        }
        assert!(
            end <= panel.x() + panel.width() + 0.01,
            "{width}: the controls end at {end}, past the panel"
        );
        assert!(
            ui.validation_report().issues.is_empty(),
            "{width}: {:?}",
            ui.validation_report().issues
        );
    }
    assert_eq!(widest, "icon actions options", "a wide header shows all");
    assert_eq!(
        seen,
        ["", "options", "icon options", "icon actions options"],
        "from narrow to wide: options return first, then icon + title, then actions once readable title fits"
    );
    Ok(())
}

#[test]
fn hidden_tall_header_actions_do_not_inflate_header_height() -> TestResult {
    struct TallAction;
    impl Component for TallAction {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
            Ok(Size::new(180.0, 90.0)?)
        }
    }

    let mut ui = ui();
    let controller = ToolWindowController::new();
    let root = ui.mount_tree(Element::new(
        "frame",
        ToolWindowLayout::new(button("main"))
            .edge(ToolEdge::Left, EdgeMode::Panels)
            .window(
                ToolWindow::new("files", "Files", button("files-body"))
                    .icon(Icon::Folder)
                    .actions(Element::new("tall", TallAction))
                    .extent(Length::new(140.0)?)
                    .expanded(true),
            )
            .controller(&controller),
    ))?;
    flush(&mut ui);
    // Compare against an action-free header of the same width: the dropped
    // 90 px tall action must add zero pixels to header height.
    let mut baseline_ui = self::ui();
    let baseline_root = baseline_ui.mount_tree(Element::new(
        "frame",
        ToolWindowLayout::new(button("main"))
            .edge(ToolEdge::Left, EdgeMode::Panels)
            .window(
                ToolWindow::new("files", "Files", button("files-body"))
                    .icon(Icon::Folder)
                    .extent(Length::new(140.0)?)
                    .expanded(true),
            ),
    ))?;
    flush(&mut baseline_ui);
    let baseline_h = rect(&baseline_ui, &baseline_root, "files-body").y()
        - rect(&baseline_ui, &baseline_root, "files").y();
    assert_eq!(header_parts(&ui, "files"), "icon options");
    let panel = rect(&ui, &root, "files");
    let body = rect(&ui, &root, "files-body");
    let header_h = body.y() - panel.y();
    assert!(
        (header_h - baseline_h).abs() <= 0.5,
        "hidden tall action must not inflate header height: {header_h} vs baseline {baseline_h}"
    );
    Ok(())
}

#[test]
fn docked_panel_header_paints_distinct_surface_in_dark_and_light_themes() -> TestResult {
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        let mut ui = ui();
        ui.theme().set_mode(mode)?;
        let root = ui.mount_tree(Element::new(
            "frame",
            ToolWindowLayout::new(button("main"))
                .edge(ToolEdge::Left, EdgeMode::Panels)
                .window(
                    ToolWindow::new("files", "Files", button("files-body"))
                        .icon(Icon::Folder)
                        .extent(Length::new(200.0)?)
                        .expanded(true),
                ),
        ))?;
        flush(&mut ui);
        let scene = ui.paint()?;
        let panel = rect(&ui, &root, "files");
        let body = rect(&ui, &root, "files-body");
        let header_h = body.y() - panel.y();
        let palette = ui.theme().palette(mode)?;
        let expected_header = palette.color(ColorRole::SurfaceContainer);
        let expected_body = palette.color(ColorRole::Surface);
        assert_ne!(expected_header, expected_body);
        let header_painted = scene.commands().iter().any(|cmd| match cmd {
            DrawCommand::FillRect { rect, color } => {
                *color == expected_header
                    && (rect.x() - panel.x()).abs() < 1.0
                    && (rect.y() - panel.y()).abs() < 1.0
                    && (rect.height() - header_h).abs() < 1.0
            }
            _ => false,
        });
        assert!(
            header_painted,
            "{mode:?}: docked header should paint with SurfaceContainer"
        );
    }
    Ok(())
}

#[test]
fn a_header_control_given_up_keeps_focus_and_tab_leaves_it() -> TestResult {
    let mut ui = ui();
    let controller = ToolWindowController::new();
    let root = ui.mount_tree(Element::new(
        "frame",
        ToolWindowLayout::new(button("main"))
            .edge(ToolEdge::Left, EdgeMode::Stripe)
            .window(
                ToolWindow::new("files", "Files", button("files-body"))
                    .icon(Icon::Folder)
                    .extent(Length::new(240.0)?),
            )
            .controller(&controller),
    ))?;
    flush(&mut ui);
    controller.expand("files")?;
    flush(&mut ui);
    let files = find(&ui, &root, "files");
    let trigger = find(&ui, &find(&ui, &files, "options"), "button");
    ui.focus(&trigger)?;
    flush(&mut ui);
    assert_eq!(ui.focused(), Some(trigger.clone()));
    // The window narrows until the options menu has no room, while its
    // trigger holds focus.
    ui.set_viewport(Viewport::new(120.0, 600.0, 1.0)?)?;
    flush(&mut ui);
    assert_eq!(header_parts(&ui, "files"), "");
    assert_eq!(ui.focused(), Some(trigger.clone()), "it keeps focus");
    press(&mut ui, KeyCode::Tab);
    let focused = ui.focused().expect("focus moved on");
    assert_ne!(focused, trigger);
    // Tab does not return to it while it is given up.
    for _ in 0..12 {
        press(&mut ui, KeyCode::Tab);
        assert_ne!(ui.focused(), Some(trigger.clone()));
    }
    Ok(())
}

fn item_rect([x, y, width, height]: [f32; 4]) -> Rect {
    Rect::new(x, y, width, height).unwrap()
}

/// Lets the help delay pass.
fn wait_for_help(ui: &mut Runtime) {
    let now = ui.now();
    ui.flush(now).unwrap();
    ui.flush(now + Duration::from_millis(500)).unwrap();
}

fn text_property(ui: &Runtime, key: &str, name: &str) -> String {
    match details(ui, key).properties.get(name) {
        Some(InspectValue::Text(text)) => text.clone(),
        other => panic!("{key}.{name} is {other:?}"),
    }
}

fn help_open(ui: &Runtime, key: &str) -> bool {
    matches!(
        details(ui, key).properties.get("help_open"),
        Some(InspectValue::Bool(true))
    )
}

#[test]
fn an_icon_only_stripe_button_is_named_by_help_beside_it() -> TestResult {
    let mut ui = ui();
    let root = ui.mount_tree(Element::new("frame", layout()))?;
    flush(&mut ui);
    let stripe = rect(&ui, &root, "stripe-left");
    let items = stripe_items(&ui, "stripe-left");
    let second = items[1].bounds.map(item_rect).unwrap();
    assert!(!help_open(&ui, "stripe-left"));

    // Hover: the title shows beside the button under the pointer, not beside
    // the stripe as a whole. From the button's middle it goes north of it.
    let (x, y) = support::xy(second.center());
    support::pointer(&mut ui, x, y, PointerKind::Move);
    wait_for_help(&mut ui);
    assert!(help_open(&ui, "stripe-left"));
    assert_eq!(
        text_property(&ui, "stripe-left", "help_text"),
        "search title"
    );
    let gap = ThemeMetrics::for_density(Density::Standard).metric(MetricRole::TooltipGap);
    let help = rect(&ui, &find(&ui, &root, "stripe-left"), "help");
    assert_eq!(help.y() + help.height(), second.y() - gap, "{help:?}");
    // From the button's right third it goes east, level with the button.
    support::pointer(&mut ui, 400.0, 300.0, PointerKind::Move);
    support::pointer(
        &mut ui,
        second.x() + second.width() - 2.0,
        y,
        PointerKind::Move,
    );
    wait_for_help(&mut ui);
    let help = rect(&ui, &find(&ui, &root, "stripe-left"), "help");
    assert_eq!(help.x(), stripe.x() + stripe.width() + gap, "{help:?}");
    assert!((help.y() + help.height() / 2.0 - y).abs() < 0.5, "{help:?}");

    // Another button: the help restarts and names it.
    let first = items[0].bounds.map(item_rect).unwrap();
    let (x, y) = support::xy(first.center());
    support::pointer(&mut ui, x, y, PointerKind::Move);
    assert!(!help_open(&ui, "stripe-left"));
    wait_for_help(&mut ui);
    assert_eq!(
        text_property(&ui, "stripe-left", "help_text"),
        "files title"
    );

    // Leaving hides it; keyboard focus shows the current button's.
    support::pointer(&mut ui, 400.0, 300.0, PointerKind::Move);
    assert!(!help_open(&ui, "stripe-left"));
    ui.focus(&find(&ui, &root, "stripe-left"))?;
    flush(&mut ui);
    wait_for_help(&mut ui);
    assert!(help_open(&ui, "stripe-left"));
    assert_eq!(
        text_property(&ui, "stripe-left", "help_text"),
        "files title"
    );
    press(&mut ui, KeyCode::ArrowDown);
    assert!(!help_open(&ui, "stripe-left"), "another button restarts it");
    wait_for_help(&mut ui);
    assert_eq!(
        text_property(&ui, "stripe-left", "help_text"),
        "search title"
    );
    Ok(())
}

#[test]
fn a_stripe_button_that_shows_its_whole_name_has_no_help() -> TestResult {
    let mut ui = ui();
    let layout = ToolWindowLayout::new(button("main"))
        .edge(ToolEdge::Left, EdgeMode::Stripe)
        .edge(ToolEdge::Bottom, EdgeMode::Stripe)
        .show_names(true)
        .window(ToolWindow::new("files", "Files", button("files-body")).edge(ToolEdge::Left))
        .window(
            ToolWindow::new(
                "search",
                "A search title far too long for a stripe button",
                button("search-body"),
            )
            .icon(Icon::Folder)
            .edge(ToolEdge::Left),
        )
        .window(ToolWindow::new("log", "Log", button("log-body")).edge(ToolEdge::Bottom));
    ui.mount_tree(Element::new("frame", layout))?;
    flush(&mut ui);
    let items = stripe_items(&ui, "stripe-left");
    let (x, y) = support::xy(items[0].bounds.map(item_rect).unwrap().center());
    support::pointer(&mut ui, x, y, PointerKind::Move);
    wait_for_help(&mut ui);
    assert!(!help_open(&ui, "stripe-left"), "Files names itself");
    // The cut name gets help with the whole title.
    let (x, y) = support::xy(items[1].bounds.map(item_rect).unwrap().center());
    support::pointer(&mut ui, x, y, PointerKind::Move);
    wait_for_help(&mut ui);
    assert!(help_open(&ui, "stripe-left"));
    assert_eq!(
        text_property(&ui, "stripe-left", "help_text"),
        "A search title far too long for a stripe button"
    );
    // A horizontal stripe shows whole names.
    let items = stripe_items(&ui, "stripe-bottom");
    let (x, y) = support::xy(items[0].bounds.map(item_rect).unwrap().center());
    support::pointer(&mut ui, x, y, PointerKind::Move);
    wait_for_help(&mut ui);
    assert!(!help_open(&ui, "stripe-bottom"));
    Ok(())
}

#[test]
fn the_buttons_of_a_stripe_are_equally_wide_and_stay_inside_it() -> TestResult {
    let mut ui = ui();
    let layout = ToolWindowLayout::new(button("main"))
        .edge(ToolEdge::Left, EdgeMode::Stripe)
        .edge(ToolEdge::Bottom, EdgeMode::Stripe)
        .show_names(true)
        .window(window("a", ToolEdge::Left))
        .window(
            ToolWindow::new("b", "A much longer name", button("b-body"))
                .icon(Icon::Folder)
                .edge(ToolEdge::Left),
        )
        .window(ToolWindow::new("c", "C", button("c-body")).edge(ToolEdge::Left))
        .window(window("log", ToolEdge::Bottom))
        .window(ToolWindow::new("out", "Output", button("out-body")).edge(ToolEdge::Bottom));
    let root = ui.mount_tree(Element::new("frame", layout))?;
    flush(&mut ui);
    let stripe = rect(&ui, &root, "stripe-left");
    let items = stripe_items(&ui, "stripe-left");
    assert_eq!(items.len(), 3);
    for item in &items {
        let bounds = item.bounds.map(item_rect).unwrap();
        assert_eq!(bounds.x(), stripe.x());
        assert_eq!(bounds.width(), stripe.width(), "{:?}", item.name);
        assert!(bounds.y() >= stripe.y());
        assert!(bounds.y() + bounds.height() <= stripe.y() + stripe.height());
    }
    // A horizontal stripe's buttons are equally tall and as wide as needed.
    let stripe = rect(&ui, &root, "stripe-bottom");
    for item in stripe_items(&ui, "stripe-bottom") {
        let bounds = item.bounds.map(item_rect).unwrap();
        assert_eq!(bounds.y(), stripe.y());
        assert_eq!(bounds.height(), stripe.height(), "{:?}", item.name);
        assert!(bounds.x() >= stripe.x());
        assert!(bounds.x() + bounds.width() <= stripe.x() + stripe.width());
    }
    Ok(())
}

#[test]
fn stripe_fills_leave_the_rule_and_the_neighbouring_stripe_alone() -> TestResult {
    let mut ui = ui();
    let controller = ToolWindowController::new();
    let root = ui.mount_tree(Element::new("frame", layout().controller(&controller)))?;
    flush(&mut ui);
    controller.expand("files")?;
    flush(&mut ui);
    let stripe = rect(&ui, &root, "stripe-left");
    let cell = stripe_items(&ui, "stripe-left")[0]
        .bounds
        .map(item_rect)
        .unwrap();
    let selected = Palette::dark().color(ColorRole::TabSelected);
    let scene = ui.paint()?;
    let fills: Vec<Rect> = scene
        .commands()
        .iter()
        .filter(|command| {
            matches!(command, DrawCommand::DrawShape { fill: Some(fill), .. }
                if *fill == Paint::Solid(selected))
        })
        .map(|command| crate::support::extent(command).unwrap())
        .collect();
    assert_eq!(fills.len(), 1, "one expanded button");
    let inset = ThemeMetrics::for_density(Density::Standard).metric(MetricRole::FocusWidth);
    assert!(inset > ThemeMetrics::for_density(Density::Standard).metric(MetricRole::BorderWidth));
    assert_eq!(fills[0].x(), cell.x() + inset);
    assert_eq!(fills[0].y(), cell.y() + inset);
    assert_eq!(cell.x() + cell.width(), stripe.x() + stripe.width());
    Ok(())
}

#[test]
fn the_hide_button_is_named_by_help() -> TestResult {
    let mut ui = ui();
    let controller = ToolWindowController::new();
    let root = ui.mount_tree(Element::new("frame", layout().controller(&controller)))?;
    flush(&mut ui);
    controller.expand("files")?;
    flush(&mut ui);
    let panel = find(&ui, &root, "files");
    let hide = rect(&ui, &panel, "hide-button");
    assert!(!shown(&ui, "popup"));
    let (x, y) = support::xy(hide.center());
    support::pointer(&mut ui, x, y, PointerKind::Move);
    wait_for_help(&mut ui);
    let popup = find(&ui, &find(&ui, &panel, "hide-help"), "popup");
    assert!(ui.bounds(&popup)?.is_some(), "the help is laid out");
    assert_eq!(
        ui.inspect()
            .components
            .iter()
            .find(|component| component.key == "help" && component.visible)
            .and_then(|component| component.details.semantics.clone())
            .and_then(|semantics| semantics.name),
        Some("Hide files title".to_owned())
    );
    Ok(())
}

#[test]
fn a_click_on_a_stripe_button_does_not_bring_its_help_back() -> TestResult {
    let mut ui = ui();
    let root = ui.mount_tree(Element::new("frame", layout()))?;
    flush(&mut ui);
    let first = stripe_items(&ui, "stripe-left")[0]
        .bounds
        .map(item_rect)
        .unwrap();
    let (x, y) = support::xy(first.center());
    support::pointer(&mut ui, x, y, PointerKind::Move);
    wait_for_help(&mut ui);
    assert!(help_open(&ui, "stripe-left"));
    // Expanding by a click hides the help, and the still pointer does not
    // bring it back; neither does the click that collapses it again, after
    // which the stripe holds focus.
    click(&mut ui, x, y);
    assert!(!help_open(&ui, "stripe-left"));
    wait_for_help(&mut ui);
    assert!(!help_open(&ui, "stripe-left"), "after the expanding click");
    click(&mut ui, x, y);
    wait_for_help(&mut ui);
    assert!(!help_open(&ui, "stripe-left"), "after the collapsing click");
    // Leaving and coming back shows it again.
    support::pointer(&mut ui, 400.0, 300.0, PointerKind::Move);
    ui.focus(&find(&ui, &root, "main"))?;
    flush(&mut ui);
    support::pointer(&mut ui, x, y, PointerKind::Move);
    wait_for_help(&mut ui);
    assert!(help_open(&ui, "stripe-left"));
    // Escape hides it, and Space on the focused stripe keeps it away.
    press(&mut ui, KeyCode::Escape);
    assert!(!help_open(&ui, "stripe-left"));
    wait_for_help(&mut ui);
    assert!(!help_open(&ui, "stripe-left"));
    Ok(())
}

#[test]
fn stripe_help_follows_whether_the_button_shows_its_name() -> TestResult {
    let mut ui = ui();
    let controller = ToolWindowController::new();
    let root = ui.mount_tree(Element::new("frame", layout().controller(&controller)))?;
    flush(&mut ui);
    ui.focus(&find(&ui, &root, "stripe-left"))?;
    flush(&mut ui);
    wait_for_help(&mut ui);
    assert!(help_open(&ui, "stripe-left"));
    // Names turn on: the button names itself and the help goes.
    controller.set_show_names(true)?;
    flush(&mut ui);
    assert!(!help_open(&ui, "stripe-left"));
    wait_for_help(&mut ui);
    assert!(!help_open(&ui, "stripe-left"));
    // Names turn off again: the icon-only button gets its help back.
    controller.set_show_names(false)?;
    flush(&mut ui);
    wait_for_help(&mut ui);
    assert!(help_open(&ui, "stripe-left"));
    assert_eq!(
        text_property(&ui, "stripe-left", "help_text"),
        "files title"
    );
    Ok(())
}

#[test]
fn controlled_inline_toggle_follows_workspace_restore_clicks_and_reset() -> TestResult {
    let mut ui = ui();
    let tools = ToolWindowController::new();
    let open = tools.expanded_binding(&ui, "files")?;
    let build = || {
        let controller = tools.clone();
        let toggle = Dynamic::new(open.clone(), move |_, &expanded| {
            let tools = controller.clone();
            InlineToggle::controlled(expanded, "Files", move |_, next| {
                if next {
                    tools.expand("files")?;
                } else {
                    tools.collapse("files")?;
                }
                Ok(())
            })
            .icon(Icon::Folder)
            .key("show-files")
        });
        ToolWindowLayout::new(toggle.key("toolbar"))
            .window(window("files", ToolEdge::Left).expanded(true))
            .controller(&tools)
            .key("frame")
    };
    let check = |ui: &Runtime, expanded| {
        assert_eq!(shown(ui, "files-body"), expanded);
        assert_eq!(
            details(ui, "show-files").properties.get("checked"),
            Some(&InspectValue::Bool(expanded))
        );
    };
    let root = ui.mount_tree(build())?;
    flush(&mut ui);
    check(&ui, true);
    let defaults = ui.capture_workspace()?;
    tools.collapse("files")?;
    flush(&mut ui);
    let collapsed = ui.capture_workspace()?;
    tools.expand("files")?;
    flush(&mut ui);
    check(&ui, true);

    let root = ui.replace_root(&root, build())?;
    assert!(ui.restore_workspace(&collapsed)?.is_complete());
    flush(&mut ui);
    check(&ui, false);
    let toggle = find(&ui, &root, "show-files");
    testing::Driver::new(&mut ui).click(&toggle)?;
    check(&ui, true);
    testing::Driver::new(&mut ui).click(&toggle)?;
    check(&ui, false);
    assert!(ui.restore_workspace(&defaults)?.is_complete());
    flush(&mut ui);
    check(&ui, true);
    Ok(())
}

#[test]
fn expanded_binding_reflects_pre_flush_workspace_restore_and_root_replacement() -> TestResult {
    // Collapse Keyboard, capture workspace, replace_root + restore_workspace
    // before the first flush, and verify the reactive binding reads false right away,
    // opens on the first toggle, and reads true after a layout reset.
    let mut ui = ui();
    let controller = ToolWindowController::new();
    let keyboard_open = controller.expanded_binding(&ui, "keyboard")?;
    let history_open = controller.expanded_binding(&ui, "history")?;
    let unknown_open = controller.expanded_binding(&ui, "missing")?;
    assert!(!keyboard_open.get()?);
    assert!(!unknown_open.get()?);

    let build_root = |ctrl: &ToolWindowController| {
        let open = keyboard_open.clone();
        let label = open
            .map(|on| if *on { "kb:open" } else { "kb:closed" }.to_owned())
            .unwrap();
        Element::new(
            "root",
            Column::new([
                Element::new("status", Label::new(label)),
                Element::new(
                    "frame",
                    ToolWindowLayout::new(button("main"))
                        .edge(ToolEdge::Bottom, EdgeMode::Panels)
                        .window(window("keyboard", ToolEdge::Bottom).expanded(true))
                        .window(
                            window("history", ToolEdge::Bottom)
                                .group(StripeGroup::End)
                                .expanded(true),
                        )
                        .controller(ctrl),
                ),
            ]),
        )
    };

    let root = ui.mount_tree(build_root(&controller))?;
    flush(&mut ui);
    let defaults = ui.capture_workspace()?;
    assert!(keyboard_open.get()?);
    assert!(history_open.get()?);
    assert!(!unknown_open.get()?);
    assert_eq!(
        details(&ui, "status")
            .semantics
            .and_then(|s| s.name)
            .as_deref(),
        Some("kb:open")
    );

    // Collapse Keyboard and capture the workspace, then re-expand Keyboard so
    // the binding reads `true` before root replacement (proving pre-flush
    // restore genuinely transitions true -> false rather than keeping stale false).
    controller.collapse("keyboard")?;
    flush(&mut ui);
    assert!(!keyboard_open.get()?);
    let collapsed_ws = ui.capture_workspace()?;
    controller.expand("keyboard")?;
    flush(&mut ui);
    assert!(keyboard_open.get()?);

    // Also verify observer FIFO ordering: inside `on_change`, `expanded_binding`
    // has already been synchronized to the layout's current state.
    let seen_in_callback = Rc::new(RefCell::new(Vec::new()));
    let check_binding = keyboard_open.clone();
    let check_log = seen_in_callback.clone();
    let build_observed = |ctrl: &ToolWindowController| {
        let label = keyboard_open
            .map(|on| if *on { "kb:open" } else { "kb:closed" }.to_owned())
            .unwrap();
        let cb_binding = check_binding.clone();
        let cb_log = check_log.clone();
        Element::new(
            "root",
            Column::new([
                Element::new("status", Label::new(label)),
                Element::new(
                    "frame",
                    ToolWindowLayout::new(button("main"))
                        .edge(ToolEdge::Bottom, EdgeMode::Panels)
                        .window(window("keyboard", ToolEdge::Bottom).expanded(true))
                        .window(
                            window("history", ToolEdge::Bottom)
                                .group(StripeGroup::End)
                                .expanded(true),
                        )
                        .controller(ctrl)
                        .on_change(move |_, change| {
                            if change.key == "keyboard" {
                                cb_log
                                    .borrow_mut()
                                    .push((change.expanded, cb_binding.get()?));
                            }
                            Ok(())
                        }),
                ),
            ]),
        )
    };

    // Replace root (where Keyboard is described expanded=true) and restore
    // collapsed_ws BEFORE the first flush.
    let _new_root = ui.replace_root(&root, build_observed(&controller))?;
    assert!(ui.restore_workspace(&collapsed_ws)?.is_complete());
    flush(&mut ui);
    assert!(
        !keyboard_open.get()?,
        "binding must reflect restored false state after initial flush"
    );
    assert!(history_open.get()?);
    assert_eq!(
        details(&ui, "status")
            .semantics
            .and_then(|s| s.name)
            .as_deref(),
        Some("kb:closed")
    );
    // Pre-flush restore precedes initial `started`, so `on_change` does not
    // fire for the initial state (that is why `expanded_binding` exists); on
    // every subsequent change, `expanded_binding` synchronizes before `on_change`.
    assert!(seen_in_callback.borrow().is_empty());

    // First interaction opens Keyboard; then queue two changes before one flush
    // to verify FIFO delivery and latest-snapshot visibility inside `on_change`.
    assert!(controller.expand("keyboard")?);
    flush(&mut ui);
    assert!(keyboard_open.get()?);
    controller.collapse("keyboard")?;
    controller.expand("keyboard")?;
    flush(&mut ui);
    assert!(keyboard_open.get()?);
    controller.collapse("keyboard")?;
    flush(&mut ui);
    assert!(!keyboard_open.get()?);

    assert!(ui.restore_workspace(&defaults)?.is_complete());
    flush(&mut ui);
    assert!(keyboard_open.get()?);
    assert!(history_open.get()?);
    assert_eq!(
        *seen_in_callback.borrow(),
        [
            (true, true),
            (false, true),
            (true, true),
            (false, false),
            (true, true),
        ],
        "expanded_binding publishes the latest snapshot before queued on_change events drain in FIFO order"
    );
    Ok(())
}

#[test]
fn expanded_binding_checks_foreign_runtime_and_preserves_window_mode_and_late_bind() -> TestResult {
    let mut ui = ui();
    let other = crate::support::noto_runtime();
    let foreign_ctrl = ToolWindowController::new();
    let _foreign_sig = foreign_ctrl.expanded_binding(&other, "files")?;
    // Asking for a second binding on a different runtime fails immediately.
    assert_eq!(
        foreign_ctrl.expanded_binding(&ui, "files").unwrap_err(),
        RuntimeError::ForeignRuntime
    );
    // Mounting a layout with a controller whose observer belongs to another runtime fails update.
    ui.mount_tree(Element::new(
        "bad",
        ToolWindowLayout::new(button("main"))
            .window(window("files", ToolEdge::Left))
            .controller(&foreign_ctrl),
    ))?;
    assert_eq!(
        ui.flush(ui.now()).unwrap_err(),
        RuntimeError::ForeignRuntime
    );

    // Late registration after mount initializes immediately from live model state,
    // and a tool window in Window mode still reads true.
    let mut ui = self::ui();
    let controller = ToolWindowController::new();
    ui.mount_tree(Element::new(
        "frame",
        ToolWindowLayout::new(button("main"))
            .window(window("files", ToolEdge::Left).expanded(true))
            .controller(&controller),
    ))?;
    flush(&mut ui);
    let open = controller.expanded_binding(&ui, "files")?;
    assert!(open.get()?, "late binding initializes from attached layout");
    controller.set_mode("files", ToolWindowMode::Window)?;
    flush(&mut ui);
    let requests = ui.take_presentation_requests()?;
    assert_eq!(requests.len(), 1);
    let request = requests.into_iter().next().unwrap();
    let PresentationAction::Detach { view, options } = request.action() else {
        panic!("expected Detach");
    };
    let prepared = ui.prepare_detach(view, options.clone())?;
    let detached = ui.commit_detach(prepared)?;
    request.complete(PresentationStatus::Presented(detached))?;
    flush(&mut ui);
    assert!(
        open.get()?,
        "genuinely detached window-mode tool remains expanded"
    );
    Ok(())
}

#[test]
fn horizontal_stripe_content_places_between_groups_validates_and_isolates_workspace_slots()
-> TestResult {
    // Rejects Panels or None in any builder order.
    for invalid in [
        ToolWindowLayout::new(button("main"))
            .edge(ToolEdge::Bottom, EdgeMode::Panels)
            .bottom_stripe_content(Element::new("status", Label::new("Ready"))),
        ToolWindowLayout::new(button("main"))
            .bottom_stripe_content(Element::new("status", Label::new("Ready")))
            .edge(ToolEdge::Bottom, EdgeMode::Panels),
        ToolWindowLayout::new(button("main"))
            .edge(ToolEdge::Top, EdgeMode::None)
            .top_stripe_content(Element::new("status", Label::new("Top"))),
    ] {
        let mut ui = ui();
        assert_eq!(
            ui.mount_tree(Element::new("frame", invalid)),
            Err(RuntimeError::Layout(LayoutError::UnavailableEdge))
        );
    }

    // Measure a content-free horizontal stripe as height baseline.
    let mut plain_ui = self::ui();
    let plain_root = plain_ui.mount_tree(Element::new(
        "frame",
        ToolWindowLayout::new(button("main"))
            .window(window("keyboard", ToolEdge::Bottom))
            .window(window("history", ToolEdge::Bottom).group(StripeGroup::End)),
    ))?;
    flush(&mut plain_ui);
    let baseline_stripe_h = rect(&plain_ui, &plain_root, "stripe-bottom").height();

    // Identical persistable child keys in top stripe, bottom stripe, center, and
    // a tool window literally named `bottom-stripe-content` stay distinct under
    // the reserved `stripe-top` / `stripe-bottom` workspace segments.
    let mut ui = self::ui();
    let controller = ToolWindowController::new();
    let clicked = ui.signal(false);
    let mark = clicked.clone();
    let root = ui.mount_tree(Element::new(
        "frame",
        ToolWindowLayout::new(Element::new(
            "status",
            Collapsible::new("Center", button("c")),
        ))
        .top_stripe_content(Element::new("status", Collapsible::new("Top", button("t"))))
        .bottom_stripe_content(Element::new(
            "bar",
            Row::new([
                Element::new("status", Collapsible::new("Bottom", button("b"))),
                Element::new("ping", Button::new("Ping", move |_| mark.set(true))),
            ]),
        ))
        .window(window("left-tool", ToolEdge::Left))
        .window(ToolWindow::new(
            "bottom-stripe-content",
            "Compat",
            Element::new("status", Collapsible::new("Panel", button("p"))),
        ))
        .window(window("keyboard", ToolEdge::Bottom))
        .window(window("history", ToolEdge::Bottom).group(StripeGroup::End))
        .controller(&controller),
    ))?;
    flush(&mut ui);

    // Bottom stripe content sits between start and end buttons without inflating height.
    let stripe_id = find(&ui, &root, "stripe-bottom");
    let stripe = ui.bounds(&stripe_id)?.unwrap();
    let slot_id = find(&ui, &stripe_id, "bottom-stripe-content");
    let slot = ui.bounds(&slot_id)?.unwrap();
    let items = stripe_items(&ui, "stripe-bottom");
    assert_eq!(items.len(), 2);
    let start_btn = item_rect(items[0].bounds.unwrap());
    let end_btn = item_rect(items[1].bounds.unwrap());
    assert!(slot.x() >= start_btn.x() + start_btn.width());
    assert!(slot.x() + slot.width() <= end_btn.x() + 0.01);
    assert!(
        (stripe.height() - baseline_stripe_h).abs() <= 0.5,
        "stripe content must not inflate stripe thickness: {} vs baseline {}",
        stripe.height(),
        baseline_stripe_h
    );
    assert!(
        ui.validation_report().issues.is_empty(),
        "no UnexpectedOverlap or validation issues: {:?}",
        ui.validation_report().issues
    );

    // Workspace capture & restore succeed with zero DuplicatePath collisions.
    let saved = ui.capture_workspace()?;
    let paths: Vec<String> = saved
        .entries()
        .map(|(path, _)| path.segments().collect::<Vec<_>>().join("/"))
        .collect();
    assert!(paths.iter().any(|p| p == "frame/status"));
    assert!(
        paths
            .iter()
            .any(|p| p == "frame/bottom-stripe-content/status")
    );
    assert!(paths.iter().any(|p| p == "frame/stripe-top/status"));
    assert!(paths.iter().any(|p| p == "frame/stripe-bottom/bar/status"));
    assert!(ui.restore_workspace(&saved)?.is_complete());
    flush(&mut ui);

    // A direct persistable center child literally named `bottom-stripe-content`
    // also stays isolated from `bottom_stripe_content` (under `stripe-bottom`).
    let mut center_compat_ui = self::ui();
    center_compat_ui.mount_tree(Element::new(
        "frame",
        ToolWindowLayout::new(Element::new(
            "bottom-stripe-content",
            Collapsible::new("Center", button("c")),
        ))
        .bottom_stripe_content(Element::new(
            "bottom-stripe-content",
            Collapsible::new("Bottom", button("b")),
        )),
    ))?;
    flush(&mut center_compat_ui);
    let compat_saved = center_compat_ui.capture_workspace()?;
    let compat_paths: Vec<String> = compat_saved
        .entries()
        .map(|(path, _)| path.segments().collect::<Vec<_>>().join("/"))
        .collect();
    assert!(
        compat_paths
            .iter()
            .any(|p| p == "frame/bottom-stripe-content")
    );
    assert!(
        compat_paths
            .iter()
            .any(|p| p == "frame/stripe-bottom/bottom-stripe-content")
    );
    assert!(
        center_compat_ui
            .restore_workspace(&compat_saved)?
            .is_complete()
    );

    // Backward compatibility: a layout WITHOUT stripe content whose persistable
    // center element is named `stripe-bottom` or `stripe-top` must keep working
    // with zero DuplicatePath collisions.
    for key_name in ["stripe-bottom", "stripe-top"] {
        let mut legacy_ui = self::ui();
        legacy_ui.mount_tree(Element::new(
            "frame",
            ToolWindowLayout::new(Element::new(
                key_name,
                Collapsible::new("Center", button("c")),
            ))
            .window(window("keyboard", ToolEdge::Bottom))
            .window(window("problems", ToolEdge::Top)),
        ))?;
        flush(&mut legacy_ui);
        let legacy_saved = legacy_ui.capture_workspace()?;
        assert!(legacy_ui.restore_workspace(&legacy_saved)?.is_complete());
    }

    // Clicking inside bottom stripe content genuinely invokes the child button.
    let (bx, by) = support::xy(rect(&ui, &root, "ping").center());
    click(&mut ui, bx, by);
    assert!(
        clicked.get()?,
        "click must reach button in bottom_stripe_content"
    );

    // Tab order: stripe-bottom button group -> status Collapsible -> ping Button.
    let bottom_stripe = find(&ui, &root, "stripe-bottom");
    let status_in_stripe = find(&ui, &bottom_stripe, "status");
    let ping_in_stripe = find(&ui, &bottom_stripe, "ping");
    ui.focus(&bottom_stripe)?;
    flush(&mut ui);
    press(&mut ui, KeyCode::Tab);
    assert_eq!(
        ui.focused(),
        Some(status_in_stripe),
        "Tab from stripe-bottom enters first control in bottom_stripe_content"
    );
    press(&mut ui, KeyCode::Tab);
    assert_eq!(
        ui.focused(),
        Some(ping_in_stripe),
        "second Tab advances to next control in bottom_stripe_content"
    );

    // Dragging a left stripe button and dropping it over the bottom stripe's
    // content gap moves the tool to the bottom stripe.
    let left_items = stripe_items(&ui, "stripe-left");
    let (lx, ly) = support::xy(item_rect(left_items[0].bounds.unwrap()).center());
    let (drop_x, drop_y) = support::xy(slot.center());
    support::pointer(&mut ui, lx, ly, PointerKind::Press(PointerButton::Primary));
    support::pointer(&mut ui, lx + 30.0, ly, PointerKind::Move);
    support::pointer(&mut ui, drop_x, drop_y, PointerKind::Move);
    support::pointer(
        &mut ui,
        drop_x,
        drop_y,
        PointerKind::Release(PointerButton::Primary),
    );
    assert_eq!(
        controller.placement("left-tool")?.0,
        ToolEdge::Bottom,
        "dropping a stripe button over stripe_content must reach the stripe"
    );

    // Overflow: when buttons exceed the stripe width, stripe content clips to zero width.
    ui.set_viewport(Viewport::new(80.0, 400.0, 1.0)?)?;
    flush(&mut ui);
    let slot_inspect_id = ui.inspection_id(&slot_id)?;
    let content_clip = ui
        .inspect()
        .components
        .into_iter()
        .find(|c| c.id == slot_inspect_id)
        .unwrap()
        .details
        .validation
        .clip;
    assert!(
        content_clip.is_some_and(|[_, _, w, _]| w == 0.0),
        "overflowing buttons must clip stripe content to zero width: {content_clip:?}"
    );
    Ok(())
}

#[test]
fn focus_in_stripe_content_dismisses_overlays_and_toggles_denied_keeps_options_focusable()
-> TestResult {
    let mut ui = ui();
    let controller = ToolWindowController::new();
    let root = ui.mount_tree(Element::new(
        "frame",
        ToolWindowLayout::new(button("main"))
            .window(window("notes", ToolEdge::Left).overlay(true).expanded(true))
            .bottom_stripe_content(button("status-action"))
            .window(window("keyboard", ToolEdge::Bottom))
            .controller(&controller),
    ))?;
    flush(&mut ui);

    // Focus enters overlay, then moves into bottom_stripe_content: overlay dismisses.
    ui.focus(&find(&ui, &root, "notes-body"))?;
    flush(&mut ui);
    assert!(controller.is_expanded("notes")?);
    ui.focus(&find(&ui, &root, "status-action"))?;
    flush(&mut ui);
    assert!(
        !controller.is_expanded("notes")?,
        "focus inside stripe content must not pin overlays open"
    );

    // A stripe whose buttons deny toggles but still allow options remains
    // keyboard-focusable so ContextMenu/Shift+F10 opens the options menu.
    let mut ui = self::ui();
    let root = ui.mount_tree(Element::new(
        "frame",
        ToolWindowLayout::new(button("main"))
            .toggles(false)
            .window(window("files", ToolEdge::Left)),
    ))?;
    flush(&mut ui);
    let stripe = find(&ui, &root, "stripe-left");
    ui.focus(&stripe)?;
    flush(&mut ui);
    assert_eq!(ui.focused(), Some(stripe.clone()));
    press(&mut ui, KeyCode::ContextMenu);
    assert_ne!(
        ui.focused(),
        Some(stripe),
        "ContextMenu must open the stripe button's options menu even when toggles are denied"
    );
    let menu_items = ui
        .inspect()
        .components
        .into_iter()
        .find(|c| {
            c.details
                .semantics
                .as_ref()
                .is_some_and(|s| s.role == SemanticRole::Menu && !s.items.is_empty())
        })
        .expect("options menu opened with actionable items");
    assert!(
        menu_items
            .details
            .semantics
            .unwrap()
            .items
            .iter()
            .any(|item| !item.disabled),
        "opened options menu must expose at least one enabled item"
    );
    Ok(())
}

#[test]
fn header_actions_and_body_have_independent_workspace_paths() -> TestResult {
    let mount = |body_key: &str, body_open: bool| -> Result<Runtime, RuntimeError> {
        let mut ui = ui();
        let body = Element::new(
            body_key,
            Collapsible::new("Body", button("item")).expanded(body_open),
        );
        let header = Element::new(
            "details",
            Collapsible::new("Header", button("item")).expanded(!body_open),
        );
        ui.mount_tree(Element::new(
            "frame",
            ToolWindowLayout::new(button("editor"))
                .window(ToolWindow::new("files", "Files", body).actions(header)),
        ))?;
        flush(&mut ui);
        Ok(ui)
    };
    let source = mount("details", true)?;
    let saved = source.capture_workspace()?;
    let flags: std::collections::BTreeMap<_, _> = saved
        .entries()
        .filter(|(_, state)| state.kind() == "collapsible")
        .map(|(path, state)| (path.to_string(), state.flag("expanded").unwrap()))
        .collect();
    assert!(flags["frame/files/details"]);
    assert!(!flags["frame/files/actions/details"]);
    let mut target = mount("details", false)?;
    assert!(
        target
            .restore_workspace(&Workspace::decode(&saved.encode())?)?
            .is_complete()
    );
    flush(&mut target);
    assert_eq!(target.capture_workspace()?, saved);

    // Existing layouts with distinct keys still accept the original header path.
    let mut legacy_target = mount("body", true)?;
    let legacy = Workspace::decode(
        "pert-ui-workspace 2\nentry \"frame/files/details\" collapsible expanded=true\n",
    )?;
    assert!(legacy_target.restore_workspace(&legacy)?.is_complete());
    flush(&mut legacy_target);
    assert!(
        legacy_target
            .capture_workspace()?
            .entries()
            .any(|(path, state)| path.to_string() == "frame/files/details"
                && state.flag("expanded") == Ok(true))
    );
    Ok(())
}

#[test]
fn nested_actions_keep_their_revision_two_addresses() -> TestResult {
    let mut ui = ui();
    let inner = Element::new(
        "actions",
        Collapsible::new("Inner", button("item")).expanded(false),
    );
    let outer = Element::new("actions", Collapsible::new("Outer", inner).expanded(true));
    ui.mount_tree(Element::new(
        "frame",
        ToolWindowLayout::new(button("editor"))
            .window(ToolWindow::new("files", "Files", button("body")).actions(outer)),
    ))?;
    flush(&mut ui);
    let legacy = Workspace::decode(concat!(
        "pert-ui-workspace 2\n",
        "entry \"frame/files/actions\" collapsible expanded=false\n",
        "entry \"frame/files/actions/actions\" collapsible expanded=true\n"
    ))?;
    assert!(ui.restore_workspace(&legacy)?.is_complete());
    flush(&mut ui);
    let saved = ui.capture_workspace()?;
    for (path, state) in legacy.entries() {
        assert!(saved.entries().any(|entry| entry == (path, state)));
    }
    Ok(())
}

#[test]
fn explicit_header_slots_and_distinct_descendants_keep_old_addresses() -> TestResult {
    let mut ui = ui();
    let inner = Element::new(
        "actions",
        Collapsible::new("Inner", button("item")).expanded(false),
    );
    let outer =
        Element::new("filter", Collapsible::new("Outer", inner).expanded(true)).slot("actions");
    let group = |key: &str| {
        Element::new(
            "group",
            Column::new([
                Element::new(key, Collapsible::new(key, button("child"))),
                Element::new("same", Collapsible::new("Same", button("child"))),
            ]),
        )
    };
    ui.mount_tree(Element::new(
        "frame",
        ToolWindowLayout::new(button("editor"))
            .window(ToolWindow::new("files", "Files", button("filter")).actions(outer))
            .window(ToolWindow::new("tools", "Tools", group("body")).actions(group("header"))),
    ))?;
    flush(&mut ui);
    let document = Workspace::decode(concat!(
        "pert-ui-workspace 2\n",
        "entry \"frame/files/actions\" collapsible expanded=false\n",
        "entry \"frame/files/actions/actions\" collapsible expanded=true\n",
        "entry \"frame/tools/group/body\" collapsible expanded=true\n",
        "entry \"frame/tools/group/header\" collapsible expanded=false\n",
        "entry \"frame/tools/group/same\" collapsible expanded=false\n",
        "entry \"frame/tools/actions/group/same\" collapsible expanded=true\n"
    ))?;
    assert!(ui.restore_workspace(&document)?.is_complete());
    flush(&mut ui);
    let saved = ui.capture_workspace()?;
    for (path, state) in document.entries() {
        assert!(
            saved.entries().any(|entry| entry == (path, state)),
            "{path}"
        );
    }
    Ok(())
}

#[test]
fn late_mount_restores_both_colliding_controls() -> TestResult {
    let mut ui = ui();
    let document = Workspace::decode(concat!(
        "pert-ui-workspace 2\n",
        "entry \"frame/files/details\" collapsible expanded=false\n",
        "entry \"frame/files/actions/details\" collapsible expanded=true\n"
    ))?;
    assert_eq!(ui.restore_workspace(&document)?.pending().count(), 2);
    let details = |open| {
        Element::new(
            "details",
            Collapsible::new("Details", button("item")).expanded(open),
        )
    };
    ui.mount_tree(Element::new(
        "frame",
        ToolWindowLayout::new(button("editor"))
            .window(ToolWindow::new("files", "Files", details(true)).actions(details(false))),
    ))?;
    flush(&mut ui);
    assert!(ui.workspace_report().is_complete());
    let saved = ui.capture_workspace()?;
    for (path, state) in document.entries() {
        assert!(
            saved.entries().any(|entry| entry == (path, state)),
            "{path}"
        );
    }
    Ok(())
}

#[test]
fn changing_the_body_key_recomputes_the_header_slot() -> TestResult {
    let mut ui = ui();
    let frame = |key: &str| {
        Element::new(
            "frame",
            ToolWindowLayout::new(button("editor")).window(
                ToolWindow::new("files", "Files", button(key)).actions(Element::new(
                    "filter",
                    Collapsible::new("Header", button("item")),
                )),
            ),
        )
    };
    let parent = ui.mount_tree(Element::new("column", Column::new([frame("body")])))?;
    flush(&mut ui);
    for (key, expected) in [
        ("filter", "column/frame/files/actions/filter"),
        ("body", "column/frame/files/filter"),
    ] {
        ui.reconcile_children(&parent, vec![frame(key)])?;
        flush(&mut ui);
        assert!(
            ui.capture_workspace()?
                .entries()
                .any(|(path, _)| path.to_string() == expected)
        );
    }
    Ok(())
}

#[test]
fn inspection_preserves_tool_keys_with_summary_delimiters() -> TestResult {
    let mut ui = ui();
    let controller = ToolWindowController::new();
    let key = "one,two:three";
    ui.mount_tree(Element::new(
        "frame",
        ToolWindowLayout::new(button("editor"))
            .window(window(key, ToolEdge::Left).expanded(true))
            .window(window("one", ToolEdge::Right))
            .controller(&controller),
    ))?;
    flush(&mut ui);
    controller.set_extent(key, Length::from(180))?;
    flush(&mut ui);
    let observed = details(&ui, "frame");
    let InspectValue::Object(panels) = &observed.properties["panels"] else {
        panic!("expected a panel map")
    };
    let InspectValue::Object(fields) = &panels[key] else {
        panic!("expected panel properties")
    };
    assert_eq!(panels.len(), 2);
    assert_eq!(fields["expanded"], InspectValue::Bool(true));
    assert_eq!(fields["edge"], InspectValue::Text("left".into()));
    assert_eq!(fields["extent"], InspectValue::Number(180.));
    assert_eq!(
        observed.properties["expanded"],
        InspectValue::Text(key.into())
    );
    Ok(())
}

#[test]
fn hidden_header_actions_leave_the_title_their_space() -> TestResult {
    // What a title too long for its panel shows, with and without actions.
    let title = |actions: Option<bool>| -> Result<InspectValue, Box<dyn std::error::Error>> {
        let mut ui = ui();
        let text = "A tool window title that is far longer than its panel is wide";
        let mut files = ToolWindow::new("files", text, button("body"))
            .edge(ToolEdge::Left)
            .extent(Length::from(300))
            .expanded(true);
        if let Some(shown) = actions {
            let shown = ui.signal(shown);
            files = files.actions(Element::new(
                "action",
                View::new(button("run")).visible_signal(shown),
            ));
        }
        let layout = ToolWindowLayout::new(button("main"))
            .edge(ToolEdge::Left, EdgeMode::Stripe)
            .window(files);
        ui.mount_tree(Element::new("frame", layout))?;
        flush(&mut ui);
        ui.inspect()
            .components
            .into_iter()
            .find_map(|component| {
                component
                    .details
                    .properties
                    .get("shown")
                    .filter(|shown| {
                        matches!(shown, InspectValue::Text(shown) if shown.starts_with("A tool"))
                    })
                    .cloned()
            })
            .ok_or_else(|| "no shortened title".into())
    };
    let alone = title(None)?;
    assert_eq!(title(Some(false))?, alone);
    assert_ne!(title(Some(true))?, alone);
    Ok(())
}
