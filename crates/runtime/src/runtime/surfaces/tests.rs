use super::*;
use crate::{ArrangeContext, Component, Element, Rect, UpdateContext, Viewport};
use std::cell::Cell;

struct Focusable;
impl Component for Focusable {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn focusable(&self) -> bool {
        true
    }
}

struct ChangingSurface {
    kind: Rc<Cell<SurfaceKind>>,
    shown: Rc<Cell<bool>>,
    children: Vec<Element>,
}
impl Component for ChangingSurface {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.children)
    }
    fn child_visible(&self, key: &str) -> bool {
        key != "popup" || self.shown.get()
    }
    fn child_surface(&self, key: &str) -> Option<SurfaceKind> {
        (key == "popup").then(|| self.kind.get())
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, _: crate::Size) -> Result<(), RuntimeError> {
        cx.place(0, Rect::new(0.0, 0.0, 80.0, 32.0)?)?;
        if cx.len() > 1 {
            cx.place(1, Rect::new(100.0, 50.0, 100.0, 80.0)?)?;
        }
        Ok(())
    }
    fn dismiss_surface(
        &mut self,
        cx: &mut EventContext,
        _: SurfaceDismissal,
    ) -> Result<(), RuntimeError> {
        self.shown.set(false);
        cx.invalidate(Invalidation::Layout);
        Ok(())
    }
}
fn fixture(
    kind: SurfaceKind,
) -> (
    Runtime,
    WidgetId,
    WidgetId,
    Rc<Cell<SurfaceKind>>,
    Rc<Cell<bool>>,
) {
    let mut ui = crate::text::fonts::test_runtime();
    ui.set_viewport(Viewport::new(400.0, 300.0, 1.0).unwrap())
        .unwrap();
    let kind = Rc::new(Cell::new(kind));
    let shown = Rc::new(Cell::new(false));
    let root = ui
        .mount_tree(Element::new(
            "owner",
            ChangingSurface {
                kind: kind.clone(),
                shown: shown.clone(),
                children: vec![
                    Element::new("opener", Focusable),
                    Element::new("popup", Focusable),
                ],
            },
        ))
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    let opener = ui.children(&root).unwrap()[0].clone();
    ui.focus(&opener).unwrap();
    shown.set(true);
    root.0.invalidate(Invalidation::Layout);
    ui.flush(Duration::ZERO).unwrap();
    (ui, root, opener, kind, shown)
}
#[test]
fn changed_modal_kind_after_early_error_blocks_and_retries_admission() {
    let (mut ui, root, opener, kind, shown) = fixture(SurfaceKind::ContextMenu);
    kind.set(SurfaceKind::Dialog);
    ui.window.surface_error = Some(crate::ApplicationError::from("deferred failure").into());
    assert!(ui.sync_surfaces().is_err());
    assert_eq!(ui.window.surfaces.len(), 1);
    assert_eq!(ui.window.surfaces[0].kind, SurfaceKind::Dialog);
    assert!(!ui.window.surfaces[0].admitted);
    assert_eq!(ui.window.surfaces[0].opener, Some(opener.clone()));
    assert_eq!(ui.focus(&opener), Err(RuntimeError::ModalBlocked));
    ui.sync_surfaces().unwrap();
    assert!(ui.window.surfaces[0].admitted);
    assert_eq!(ui.window.surfaces[0].opener, Some(opener.clone()));
    shown.set(false);
    root.0.invalidate(Invalidation::Layout);
    ui.flush(Duration::ZERO).unwrap();
    assert_eq!(ui.focused(), Some(opener));
}
#[test]
fn changed_nonmodal_kind_after_early_error_releases_and_retries_admission() {
    let (mut ui, _, opener, kind, _) = fixture(SurfaceKind::Dialog);
    kind.set(SurfaceKind::ContextMenu);
    ui.window.surface_error = Some(crate::ApplicationError::from("deferred failure").into());
    assert!(ui.sync_surfaces().is_err());
    assert_eq!(ui.window.surfaces[0].kind, SurfaceKind::ContextMenu);
    assert!(!ui.window.surfaces[0].admitted);
    assert_eq!(ui.window.surfaces[0].opener, Some(opener.clone()));
    ui.focus(&opener).unwrap();
    ui.sync_surfaces().unwrap();
    assert!(ui.window.surfaces[0].admitted);
    assert_eq!(ui.window.surfaces[0].opener, Some(opener));
}
#[test]
fn pending_application_dialog_blocks_other_windows_before_admission() {
    let (mut ui, _, opener, kind, _) = fixture(SurfaceKind::ContextMenu);
    let primary = ui.primary_window();
    let view = ui.mount_tree(Element::new("other", Focusable)).unwrap();
    let prepared = ui
        .prepare_detach(&view, crate::NativeWindowOptions::new("Other").unwrap())
        .unwrap();
    let other = ui.commit_detach(prepared).unwrap();
    ui.select_window(&other).unwrap();
    ui.flush(Duration::ZERO).unwrap();
    ui.select_window(&primary).unwrap();
    kind.set(SurfaceKind::ApplicationDialog);
    ui.window.surface_error = Some(crate::ApplicationError::from("deferred failure").into());
    assert!(ui.sync_surfaces().is_err());
    assert!(!ui.window.surfaces[0].admitted);
    assert_eq!(ui.focus(&opener), Err(RuntimeError::ModalBlocked));
    ui.select_window(&other).unwrap();
    assert_eq!(ui.focus(&view), Err(RuntimeError::ModalBlocked));
    // Queries do not flush pending admission. A command without a content
    // target or focused recipient must still report globally blocked.
    let command = ui
        .register_command(
            "Application",
            crate::CommandScope::Application,
            vec![],
            |_, _| Ok(()),
        )
        .unwrap();
    let mut context = ui.command_context(crate::CommandSource::Programmatic);
    context.target = None;
    context.focused = None;
    assert!(!ui.command_info(&command, &context).unwrap().enabled);
    ui.select_window(&primary).unwrap();
    ui.sync_surfaces().unwrap();
    assert!(ui.window.surfaces[0].admitted);
    ui.select_window(&other).unwrap();
    assert_eq!(ui.focus(&view), Err(RuntimeError::ModalBlocked));
    ui.select_window(&primary).unwrap();
    kind.set(SurfaceKind::ContextMenu);
    ui.sync_surfaces().unwrap();
    ui.select_window(&other).unwrap();
    ui.focus(&view).unwrap();
}
// Public input cannot observe the first two states: a press flushes the
// pending layout, which synchronizes again before its focus walk.
#[test]
fn only_a_current_interactive_admission_keeps_press_focus() {
    let (mut ui, root, _, kind, _) = fixture(SurfaceKind::ContextMenu);
    let popup = ui.children(&root).unwrap()[1].0.serial;
    assert!(ui.admitted_interactive_surface(popup));
    assert!(!ui.admitted_interactive_surface(root.0.serial));
    // The owner declares another kind than the one admitted.
    kind.set(SurfaceKind::Popover);
    assert!(!ui.admitted_interactive_surface(popup));
    // A failed synchronization records that kind as awaiting admission.
    ui.window.surface_error = Some(crate::ApplicationError::from("deferred failure").into());
    assert!(ui.sync_surfaces().is_err());
    assert_eq!(ui.window.surfaces[0].kind, SurfaceKind::Popover);
    assert!(!ui.admitted_interactive_surface(popup));
    ui.sync_surfaces().unwrap();
    assert!(ui.admitted_interactive_surface(popup));
    // A notification is admitted but not interactive.
    kind.set(SurfaceKind::Notification);
    ui.sync_surfaces().unwrap();
    assert!(ui.window.surfaces[0].admitted);
    assert!(!ui.admitted_interactive_surface(popup));
}
#[test]
fn application_dialog_downgrade_releases_application_blocker() {
    let (mut ui, root, opener, kind, _) = fixture(SurfaceKind::ApplicationDialog);
    assert!(ui.shared.application_modal.get().is_some());
    kind.set(SurfaceKind::ContextMenu);
    root.0.invalidate(Invalidation::Layout);
    ui.flush(Duration::ZERO).unwrap();
    assert_eq!(ui.shared.application_modal.get(), None);
    assert_eq!(ui.window.surfaces[0].kind, SurfaceKind::ContextMenu);
    ui.focus(&opener).unwrap();
}

/// The release a dismissing press waits for never comes once input is
/// cancelled or a drag has taken it, so the button's next release is its own.
#[test]
fn a_cancelled_or_dragged_release_does_not_swallow_the_next_one() {
    use crate::{Point, PointerButton, PointerEvent, PointerKind};
    let (mut ui, ..) = fixture(SurfaceKind::ContextMenu);
    ui.window.dismissed_buttons.insert(PointerButton::Primary);
    ui.cancel_input().unwrap();
    assert!(ui.window.dismissed_buttons.is_empty());
    ui.window.dismissed_buttons.insert(PointerButton::Secondary);
    let release = PointerKind::Release(PointerButton::Secondary);
    ui.drag_pointer(PointerEvent::new(Point::default(), release))
        .unwrap();
    assert!(ui.window.dismissed_buttons.is_empty());
}
#[test]
fn a_focus_search_asks_no_component_after_the_one_it_takes() {
    let (ui, root, opener, _, _) = fixture(SurfaceKind::ContextMenu);
    let asked = std::cell::RefCell::new(Vec::new());
    let found = ui.focus_target_in(root.0.serial, |id| {
        asked.borrow_mut().push(id);
        id != root.0.serial
    });
    assert_eq!(found, Some(opener.0.serial));
    assert_eq!(asked.take(), [root.0.serial, opener.0.serial]);
}
