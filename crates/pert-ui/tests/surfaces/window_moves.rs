//! What a window keeps about a view that moves to another window, and moves
//! inside a window that is not selected.
use pert_ui::testing::HostIntegration;
use pert_ui::*;
use std::{cell::Cell, rc::Rc};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

struct Item {
    focusable: bool,
    surface: Option<Rc<Popup>>,
}
#[derive(Default)]
struct Popup {
    open: Cell<bool>,
    fail: Cell<bool>,
    dismissals: Cell<usize>,
    request_focus: Cell<bool>,
}
impl Component for Item {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn focusable(&self) -> bool {
        self.focusable
    }
    fn stacks_children(&self) -> bool {
        true
    }
    fn child_visible(&self, key: &str) -> bool {
        key != "popup" || self.surface.as_ref().is_some_and(|popup| popup.open.get())
    }
    fn child_surface(&self, key: &str) -> Option<SurfaceKind> {
        (key == "popup").then_some(SurfaceKind::ContextMenu)
    }
    fn dismiss_surface(
        &mut self,
        cx: &mut EventContext,
        _: SurfaceDismissal,
    ) -> Result<(), RuntimeError> {
        if let Some(popup) = &self.surface {
            if popup.fail.replace(false) {
                return Err(RuntimeError::EmptyCommandName);
            }
            popup.dismissals.set(popup.dismissals.get() + 1);
            popup.open.set(false);
            if popup.request_focus.get() {
                cx.request_focus();
            }
        }
        Ok(())
    }
}
fn item(key: &str, focusable: bool) -> Element {
    Element::new(
        key,
        Item {
            focusable,
            surface: None,
        },
    )
}
fn runtime() -> TestResult<Runtime> {
    let ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(800.0, 600.0, 1.0)?)?;
    Ok(ui)
}
fn field(ui: &Runtime, key: &str) -> (Element, Signal<String>) {
    let text = ui.signal(String::new());
    (Element::new(key, TextField::new(text.clone())), text)
}
fn find(ui: &Runtime, root: &WidgetId, keys: &[&str]) -> TestResult<WidgetId> {
    Ok(ui.find(root, keys)?.ok_or("not mounted")?)
}
fn detach(ui: &mut Runtime, view: &WidgetId) -> TestResult<NativeWindowId> {
    let prepared = ui.prepare_detach(view, NativeWindowOptions::new("View")?)?;
    let window = ui.commit_detach(prepared)?;
    ui.set_viewport(Viewport::new(640.0, 480.0, 1.0)?)?;
    Ok(window)
}

#[test]
fn detaching_a_view_with_an_open_popover_leaves_no_focus_in_the_source_window() -> TestResult {
    let mut ui = runtime()?;
    let open = ui.signal(false);
    let (opener, text) = field(&ui, "opener");
    let (inside, _) = field(&ui, "inside");
    let (other, _) = field(&ui, "other");
    let root = ui.mount_tree(Element::new(
        "root",
        Column::new([
            Element::new(
                "view",
                Column::new([Element::new(
                    "popover",
                    Popover::new(open.clone(), opener, inside),
                )]),
            ),
            other,
        ]),
    ))?;
    ui.flush(ui.now())?;
    let view = find(&ui, &root, &["view"])?;
    let opener = find(&ui, &root, &["view", "popover", "opener"])?;
    ui.focus(&opener)?;
    open.set(true)?;
    ui.flush(ui.now())?;
    assert_ne!(ui.focused(), Some(opener));

    let primary = ui.primary_window();
    let _ = detach(&mut ui, &view)?;
    ui.flush_windows(ui.now())?;
    ui.select_window(&primary)?;
    assert_eq!(ui.focused(), None);
    ui.text_input("typed")?;
    assert_eq!(text.get()?, "");
    Ok(())
}

/// A view whose component owns an open popup, beside a focusable `aside`.
fn popup_stage(popup: &Rc<Popup>) -> TestResult<(Runtime, WidgetId)> {
    let mut ui = runtime()?;
    let owner = Item {
        focusable: true,
        surface: Some(popup.clone()),
    };
    let root = ui.mount_tree(
        item("root", false).children([
            item("view", false)
                .children([Element::new("owner", owner).children([item("popup", true)])]),
            item("aside", true),
        ]),
    )?;
    ui.flush(ui.now())?;
    Ok((ui, root))
}

#[test]
fn a_surface_that_asks_for_focus_when_a_detach_ends_it_gets_none_in_the_source() -> TestResult {
    let popup = Rc::new(Popup::default());
    popup.open.set(true);
    popup.request_focus.set(true);
    let (mut ui, root) = popup_stage(&popup)?;
    let view = find(&ui, &root, &["view"])?;
    let primary = ui.primary_window();
    let detached = detach(&mut ui, &view)?;
    ui.select_window(&primary)?;
    ui.flush(ui.now())?;
    assert_eq!(ui.current_window(), primary);
    ui.select_window(&detached)?;
    assert_eq!(ui.focused(), None);
    Ok(())
}

#[test]
fn an_opener_that_stays_behind_gets_focus_back_after_a_detach() -> TestResult {
    let mut ui = runtime()?;
    let open = ui.signal(false);
    let (anchor, _) = field(&ui, "anchor");
    let (inside, _) = field(&ui, "inside");
    let (other, _) = field(&ui, "other");
    let popover = Popover::new(open.clone(), anchor, inside);
    let root = ui.mount_tree(Element::new(
        "root",
        Column::new([
            Element::new("view", Column::new([Element::new("popover", popover)])),
            other,
        ]),
    ))?;
    ui.flush(ui.now())?;
    let view = find(&ui, &root, &["view"])?;
    let other = find(&ui, &root, &["other"])?;
    ui.focus(&other)?;
    open.set(true)?;
    ui.flush(ui.now())?;
    assert_ne!(ui.focused(), Some(other.clone()));
    let primary = ui.primary_window();
    let _ = detach(&mut ui, &view)?;
    ui.select_window(&primary)?;
    ui.flush(ui.now())?;
    assert_eq!(ui.focused(), Some(other));
    Ok(())
}

#[test]
fn an_opener_already_detached_gets_no_focus_when_its_surface_is_detached_too() -> TestResult {
    let mut ui = runtime()?;
    let open = ui.signal(false);
    let (opener, text) = field(&ui, "opener");
    let (anchor, _) = field(&ui, "anchor");
    let (inside, _) = field(&ui, "inside");
    let popover = Popover::new(open.clone(), anchor, inside);
    let root = ui.mount_tree(Element::new(
        "root",
        Column::new([
            Element::new("first", Column::new([opener])),
            Element::new("second", Column::new([Element::new("popover", popover)])),
        ]),
    ))?;
    ui.flush(ui.now())?;
    let first = find(&ui, &root, &["first"])?;
    let second = find(&ui, &root, &["second"])?;
    let opener = find(&ui, &root, &["first", "opener"])?;
    ui.focus(&opener)?;
    open.set(true)?;
    ui.flush(ui.now())?;
    let primary = ui.primary_window();
    let _ = detach(&mut ui, &first)?;
    ui.select_window(&primary)?;
    let _ = detach(&mut ui, &second)?;
    ui.select_window(&primary)?;
    ui.text_input("typed")?;
    assert_eq!(ui.current_window(), primary);
    assert_eq!(text.get()?, "");
    Ok(())
}

#[test]
fn a_detached_view_is_not_the_source_windows_focus_fallback() -> TestResult {
    let mut ui = runtime()?;
    let root = ui.mount_tree(item("root", false).children([
        item("view", true).children([item("child", true)]),
        item("aside", false),
    ]))?;
    ui.flush(ui.now())?;
    let view = find(&ui, &root, &["view"])?;
    let child = find(&ui, &root, &["view", "child"])?;
    ui.focus(&child)?;
    ui.set_visible(&child, false)?;

    let primary = ui.primary_window();
    let detached = detach(&mut ui, &view)?;
    ui.select_window(&primary)?;
    ui.flush(ui.now())?;
    assert_eq!(ui.current_window(), primary);
    assert_eq!(ui.focused(), None);
    ui.select_window(&detached)?;
    assert_eq!(ui.focused(), None);
    Ok(())
}

#[test]
fn a_dismissal_waiting_for_retry_does_not_follow_a_detached_view() -> TestResult {
    let mut ui = runtime()?;
    let popup = Rc::new(Popup::default());
    popup.open.set(true);
    let root = ui.mount_tree(
        item("root", false).children([item("view", false).children([Element::new(
            "owner",
            Item {
                focusable: true,
                surface: Some(popup.clone()),
            },
        )
        .children([item("popup", true)])])]),
    )?;
    ui.flush(ui.now())?;
    let view = find(&ui, &root, &["view"])?;
    popup.fail.set(true);
    ui.clear_focus();

    let primary = ui.primary_window();
    let detached = detach(&mut ui, &view)?;
    popup.open.set(true);
    let dismissals = popup.dismissals.get();
    ui.select_window(&primary)?;
    // The failure itself is still reported, by the window it happened in.
    assert_eq!(ui.flush(ui.now()), Err(RuntimeError::EmptyCommandName));
    ui.flush(ui.now())?;
    assert_eq!(popup.dismissals.get(), dismissals);
    assert!(popup.open.get());
    assert!(ui.contains_window(&detached));
    Ok(())
}

#[test]
fn redock_focuses_what_was_focused_last_in_the_detached_window() -> TestResult {
    // Focused until the redock; released first, as a window's closing does; or
    // hidden and shown again without a flush.
    for case in 0..3 {
        let mut ui = runtime()?;
        let (first, _) = field(&ui, "first");
        let (second, _) = field(&ui, "second");
        let root = ui.mount_tree(Element::new(
            "root",
            Column::new([Element::new("view", Column::new([first, second]))]),
        ))?;
        ui.flush(ui.now())?;
        let view = find(&ui, &root, &["view"])?;
        let first = find(&ui, &root, &["view", "first"])?;
        let second = find(&ui, &root, &["view", "second"])?;
        ui.focus(&first)?;
        let detached = detach(&mut ui, &view)?;
        ui.flush(ui.now())?;
        ui.focus(&second)?;
        match case {
            1 => ui.clear_focus(),
            2 => {
                ui.set_visible(&second, false)?;
                ui.set_visible(&second, true)?;
            }
            _ => {}
        }
        ui.redock(&detached)?;
        ui.flush(ui.now())?;
        assert_eq!(ui.focused(), Some(second), "case {case}");
    }
    Ok(())
}

#[test]
fn moving_a_field_under_a_hidden_parent_clears_focus_in_its_own_window() -> TestResult {
    for select_primary in [true, false] {
        let mut ui = runtime()?;
        let root = ui.mount_tree(item("root", false).children([
            item("view", false).children([
                item("from", false).children([item("field", true)]),
                item("to", false).children([item("child", false)]),
            ]),
            item("aside", true),
        ]))?;
        ui.flush(ui.now())?;
        let view = find(&ui, &root, &["view"])?;
        let field = find(&ui, &root, &["view", "from", "field"])?;
        let to = find(&ui, &root, &["view", "to"])?;
        let aside = find(&ui, &root, &["aside"])?;
        let primary = ui.primary_window();
        let detached = detach(&mut ui, &view)?;
        ui.set_visible(&to, false)?;
        ui.flush_windows(ui.now())?;
        ui.select_window(&primary)?;
        ui.focus(&aside)?;
        ui.focus(&field)?;
        let selected = if select_primary { &primary } else { &detached };
        ui.select_window(selected)?;
        ui.reparent(&field, &to, 0)?;
        assert_eq!(ui.current_window(), *selected);
        ui.select_window(&detached)?;
        assert_eq!(ui.focused(), None);
        ui.select_window(&primary)?;
        assert_eq!(ui.focused(), Some(aside));
    }
    Ok(())
}
