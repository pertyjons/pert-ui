//! When a modal session in one window blocks or refuses another window's.
use pert_ui::testing::HostIntegration;
use pert_ui::*;
use std::{cell::Cell, rc::Rc};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

struct Stage {
    ui: Runtime,
    main: DialogController,
    view: DialogController,
    main_field: WidgetId,
    primary: NativeWindowId,
    detached: NativeWindowId,
}
fn dialog(ui: &Runtime, controller: &DialogController, application: bool) -> Dialog {
    let field = |key| Element::new(key, TextField::new(ui.signal(String::new())));
    let dialog = Dialog::new(controller.clone(), field("anchor"), field("answer"));
    if application {
        dialog.application_modal()
    } else {
        dialog
    }
}
/// A dialog in the main window and one in a detached window, both closed.
fn stage(main_application: bool, view_application: bool) -> TestResult<Stage> {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(800.0, 600.0, 1.0)?)?;
    let main = DialogController::new(&ui);
    let view = DialogController::new(&ui);
    let root = ui.mount_tree(Element::new(
        "root",
        Column::new([
            Element::new("main", dialog(&ui, &main, main_application)),
            Element::new(
                "view",
                Column::new([Element::new("dialog", dialog(&ui, &view, view_application))]),
            ),
        ]),
    ))?;
    ui.flush(ui.now())?;
    let moved = ui.find(&root, &["view"])?.ok_or("not mounted")?;
    let main_field = ui.find(&root, &["main", "anchor"])?.ok_or("not mounted")?;
    let primary = ui.primary_window();
    let prepared = ui.prepare_detach(&moved, NativeWindowOptions::new("View")?)?;
    let detached = ui.commit_detach(prepared)?;
    ui.set_viewport(Viewport::new(640.0, 480.0, 1.0)?)?;
    ui.flush_windows(ui.now())?;
    Ok(Stage {
        ui,
        main,
        view,
        main_field,
        primary,
        detached,
    })
}

#[test]
fn a_dialog_opens_when_the_one_in_another_window_closed_in_the_same_turn() -> TestResult {
    for (main, view) in [(true, true), (true, false), (false, true), (false, false)] {
        for main_first in [true, false] {
            let mut s = stage(main, view)?;
            s.view.open()?;
            s.ui.flush_windows(s.ui.now())?;
            s.view.accept()?;
            s.main.open()?;
            let order = if main_first {
                [&s.primary, &s.detached]
            } else {
                [&s.detached, &s.primary]
            };
            for window in order {
                s.ui.select_window(window)?;
                s.ui.flush(s.ui.now())?;
            }
            assert_eq!(
                s.main.status().get()?,
                DialogStatus::Open,
                "application modal: main {main}, view {view}; main first: {main_first}"
            );
        }
    }
    Ok(())
}

#[test]
fn a_dialog_closed_in_a_hidden_window_stops_blocking_other_windows() -> TestResult {
    for view in [true, false] {
        let mut s = stage(true, view)?;
        s.view.open()?;
        s.ui.flush_windows(s.ui.now())?;
        s.ui.select_window(&s.detached)?;
        s.ui.set_window_visible(false)?;
        s.ui.flush_windows(s.ui.now())?;
        s.ui.select_window(&s.primary)?;
        // An open application dialog keeps blocking while its window is hidden.
        assert_eq!(s.ui.can_focus(&s.main_field)?, !view);

        s.view.cancel()?;
        assert!(s.ui.can_focus(&s.main_field)?);
        s.ui.focus(&s.main_field)?;
        s.main.open()?;
        s.ui.flush_windows(s.ui.now())?;
        assert_eq!(s.main.status().get()?, DialogStatus::Open);

        s.main.accept()?;
        s.main.take_outcome()?;
        s.view.take_outcome()?;
        s.ui.select_window(&s.detached)?;
        s.ui.set_window_visible(true)?;
        s.ui.flush_windows(s.ui.now())?;
        s.view.open()?;
        s.ui.flush_windows(s.ui.now())?;
        assert_eq!(s.view.status().get()?, DialogStatus::Open);
    }
    Ok(())
}

#[test]
fn an_open_dialog_in_another_window_still_refuses_an_application_dialog() -> TestResult {
    for hidden in [false, true] {
        let mut s = stage(true, false)?;
        s.view.open()?;
        s.ui.flush_windows(s.ui.now())?;
        if hidden {
            s.ui.select_window(&s.detached)?;
            s.ui.set_window_visible(false)?;
            s.ui.flush(s.ui.now())?;
        }
        s.ui.select_window(&s.primary)?;
        s.main.open()?;
        assert_eq!(s.ui.flush(s.ui.now()), Err(RuntimeError::ModalConflict));
        assert_eq!(
            s.main.status().get()?,
            DialogStatus::Finished(DialogOutcome::Failed(SurfaceDismissal::ModalConflict))
        );
    }
    Ok(())
}

#[test]
fn an_application_dialog_opens_when_a_picker_in_another_window_closed() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(800.0, 600.0, 1.0)?)?;
    let main = DialogController::new(&ui);
    let picker = QuickPickController::new(&ui);
    let root = ui.mount_tree(Element::new(
        "root",
        Column::new([
            Element::new("main", dialog(&ui, &main, true)),
            Element::new(
                "view",
                Column::new([Element::new(
                    "picker",
                    QuickPick::new(
                        picker.clone(),
                        Element::new("content", Label::new("Content")),
                        |_, _| Ok(PickChoice::Done),
                    ),
                )]),
            ),
        ]),
    ))?;
    ui.flush(ui.now())?;
    let view = ui.find(&root, &["view"])?.ok_or("not mounted")?;
    let primary = ui.primary_window();
    let prepared = ui.prepare_detach(&view, NativeWindowOptions::new("View")?)?;
    let detached = ui.commit_detach(prepared)?;
    ui.set_viewport(Viewport::new(640.0, 480.0, 1.0)?)?;
    picker.open(vec![PickItem::new("one", "One")])?;
    ui.flush_windows(ui.now())?;

    picker.close()?;
    main.open()?;
    ui.select_window(&primary)?;
    ui.flush(ui.now())?;
    ui.flush_windows(ui.now())?;
    assert_eq!(main.status().get()?, DialogStatus::Open);

    // Reopened before its window saw it close, it is a new session.
    main.accept()?;
    main.take_outcome()?;
    ui.flush_windows(ui.now())?;
    picker.open(vec![PickItem::new("one", "One")])?;
    ui.flush_windows(ui.now())?;
    picker.close()?;
    main.open()?;
    ui.select_window(&primary)?;
    ui.flush(ui.now())?;
    picker.open(vec![PickItem::new("one", "One")])?;
    ui.select_window(&detached)?;
    assert_eq!(ui.flush(ui.now()), Err(RuntimeError::ModalConflict));
    ui.flush_windows(ui.now())?;
    assert_eq!(picker.status()?, PickStatus::Closed);
    assert_eq!(main.status().get()?, DialogStatus::Open);
    Ok(())
}

#[test]
fn a_closed_application_dialog_blocks_its_own_window_until_it_observes_that() -> TestResult {
    let mut s = stage(true, false)?;
    let command = s.ui.register_command(
        "Window",
        CommandScope::Window(s.primary.clone()),
        vec![],
        |_, _| Ok(()),
    )?;
    s.ui.select_window(&s.primary)?;
    let mut context = s.ui.command_context(CommandSource::Programmatic);
    context.target = Some(s.main_field.clone());
    s.main.open()?;
    s.ui.flush_windows(s.ui.now())?;
    s.main.accept()?;
    assert!(!s.ui.command_info(&command, &context)?.enabled);
    assert!(!s.ui.can_focus(&s.main_field)?);
    s.ui.flush_windows(s.ui.now())?;
    assert!(s.ui.command_info(&command, &context)?.enabled);
    assert!(s.ui.can_focus(&s.main_field)?);
    Ok(())
}

#[test]
fn an_outer_application_dialog_keeps_blocking_when_the_inner_one_closes() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(800.0, 600.0, 1.0)?)?;
    let outer = DialogController::new(&ui);
    let inner = DialogController::new(&ui);
    let label = |key| Element::new(key, Label::new("Text"));
    let content = Element::new("inner", dialog(&ui, &inner, true));
    let field = Element::new("field", TextField::new(ui.signal(String::new())));
    let root = ui.mount_tree(Element::new(
        "root",
        Column::new([
            Element::new(
                "outer",
                Dialog::new(outer.clone(), label("anchor"), content).application_modal(),
            ),
            Element::new("view", Column::new([field])),
        ]),
    ))?;
    ui.flush(ui.now())?;
    let view = ui.find(&root, &["view"])?.ok_or("not mounted")?;
    let field = ui.find(&root, &["view", "field"])?.ok_or("not mounted")?;
    let primary = ui.primary_window();
    let prepared = ui.prepare_detach(&view, NativeWindowOptions::new("View")?)?;
    let _ = ui.commit_detach(prepared)?;
    ui.set_viewport(Viewport::new(640.0, 480.0, 1.0)?)?;
    ui.select_window(&primary)?;
    outer.open()?;
    ui.flush_windows(ui.now())?;
    inner.open()?;
    ui.flush_windows(ui.now())?;
    assert!(!ui.can_focus(&field)?);
    // Hiding the window suspends both; showing it admits them again.
    ui.select_window(&primary)?;
    ui.set_window_visible(false)?;
    ui.flush(ui.now())?;
    assert!(!ui.can_focus(&field)?);
    ui.set_window_visible(true)?;
    ui.flush_windows(ui.now())?;
    assert_eq!(outer.status().get()?, DialogStatus::Open);
    assert_eq!(inner.status().get()?, DialogStatus::Open);
    let answer = ui.find(&root, &["outer", "dialog", "inner", "dialog", "answer"])?;
    assert!(answer.is_some());
    assert_eq!(ui.focused(), answer);
    inner.accept()?;
    assert!(!ui.can_focus(&field)?);
    ui.flush_windows(ui.now())?;
    assert_eq!(outer.status().get()?, DialogStatus::Open);
    assert!(!ui.can_focus(&field)?);
    outer.accept()?;
    assert!(ui.can_focus(&field)?);
    Ok(())
}

#[test]
fn a_dialog_opens_in_the_turn_a_picker_elsewhere_got_a_successful_pending_choice() -> TestResult {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(800.0, 600.0, 1.0)?)?;
    let main = DialogController::new(&ui);
    let picker = QuickPickController::new(&ui);
    let saved = ui.signal(false);
    let (opened, saving) = (main.clone(), saved.clone());
    let root = ui.mount_tree(Element::new(
        "root",
        Column::new([
            Element::new("main", dialog(&ui, &main, true)),
            Element::new(
                "view",
                Column::new([Element::new(
                    "picker",
                    QuickPick::new(
                        picker.clone(),
                        Element::new("content", Label::new("Content")),
                        move |_, _| {
                            saving.set(true)?;
                            opened.open()?;
                            Ok(PickChoice::Pending(PickPending::new(&saving, |saved| {
                                saved.then_some(Ok(()))
                            })))
                        },
                    ),
                )]),
            ),
        ]),
    ))?;
    ui.flush(ui.now())?;
    let view = ui.find(&root, &["view"])?.ok_or("not mounted")?;
    let primary = ui.primary_window();
    let prepared = ui.prepare_detach(&view, NativeWindowOptions::new("View")?)?;
    let _ = ui.commit_detach(prepared)?;
    ui.set_viewport(Viewport::new(640.0, 480.0, 1.0)?)?;
    picker.open(vec![PickItem::new("one", "One")])?;
    ui.flush_windows(ui.now())?;
    ui.key_input(KeyCode::Enter, KeyAction::Press)?;
    assert!(saved.get()?);
    ui.select_window(&primary)?;
    ui.flush(ui.now())?;
    ui.flush_windows(ui.now())?;
    assert_eq!(main.status().get()?, DialogStatus::Open);
    Ok(())
}

#[test]
fn an_open_dialog_keeps_its_place_before_a_new_sibling_painted_earlier() -> TestResult {
    for application in [true, false] {
        for hidden in [false, true] {
            let mut ui = crate::support::noto_runtime();
            ui.set_viewport(Viewport::new(800.0, 600.0, 1.0)?)?;
            let first = DialogController::new(&ui);
            let second = DialogController::new(&ui);
            let _root = ui.mount_tree(Element::new(
                "root",
                Column::new([
                    Element::new("first", dialog(&ui, &first, false)),
                    Element::new("second", dialog(&ui, &second, application)),
                ]),
            ))?;
            ui.flush(ui.now())?;
            second.open()?;
            ui.flush(ui.now())?;
            if hidden {
                ui.set_window_visible(false)?;
                ui.flush(ui.now())?;
                ui.set_window_visible(true)?;
            }
            first.open()?;
            assert_eq!(ui.flush(ui.now()), Err(RuntimeError::ModalConflict));
            ui.flush(ui.now())?;
            let case = format!("application {application}, hidden {hidden}");
            assert_eq!(second.status().get()?, DialogStatus::Open, "{case}");
            assert_eq!(
                first.status().get()?,
                DialogStatus::Finished(DialogOutcome::Failed(SurfaceDismissal::ModalConflict)),
                "{case}"
            );
        }
    }
    Ok(())
}

/// Owns a modal popup whose visibility the test sets directly.
struct Owner {
    open: Rc<Cell<bool>>,
    kind: Rc<Cell<SurfaceKind>>,
    dismissed: Rc<Cell<bool>>,
}
impl Component for Owner {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(50.0, 20.0)?)
    }
    fn child_visible(&self, _: &str) -> bool {
        self.open.get()
    }
    fn child_surface(&self, _: &str) -> Option<SurfaceKind> {
        Some(self.kind.get())
    }
    fn dismiss_surface(
        &mut self,
        _: &mut EventContext,
        reason: SurfaceDismissal,
    ) -> Result<(), RuntimeError> {
        if reason == SurfaceDismissal::ModalConflict {
            self.dismissed.set(true);
            self.open.set(false);
        }
        Ok(())
    }
}
struct Body;
impl Component for Body {
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(50.0, 20.0)?)
    }
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
}
struct OwnerStage {
    ui: Runtime,
    main: DialogController,
    open: Rc<Cell<bool>>,
    kind: Rc<Cell<SurfaceKind>>,
    dismissed: Rc<Cell<bool>>,
    owner: WidgetId,
    primary: NativeWindowId,
    detached: NativeWindowId,
}
/// `main` in the main window and an open custom popup in a detached one.
fn owner_stage(kind: SurfaceKind, application: bool) -> TestResult<OwnerStage> {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(800.0, 600.0, 1.0)?)?;
    let main = DialogController::new(&ui);
    let (open, dismissed) = (Rc::new(Cell::new(false)), Rc::new(Cell::new(false)));
    let kind = Rc::new(Cell::new(kind));
    let owner = Owner {
        open: open.clone(),
        kind: kind.clone(),
        dismissed: dismissed.clone(),
    };
    let root = ui.mount_tree(Element::new(
        "root",
        Column::new([
            Element::new("main", dialog(&ui, &main, application)),
            Element::new(
                "view",
                Column::new([
                    Element::new("text", Label::new("Text")),
                    Element::new("owner", owner).children([Element::new("popup", Body)]),
                ]),
            ),
        ]),
    ))?;
    ui.flush(ui.now())?;
    let view = ui.find(&root, &["view"])?.ok_or("not mounted")?;
    let owner = ui.find(&root, &["view", "owner"])?.ok_or("not mounted")?;
    let primary = ui.primary_window();
    let prepared = ui.prepare_detach(&view, NativeWindowOptions::new("View")?)?;
    let detached = ui.commit_detach(prepared)?;
    ui.set_viewport(Viewport::new(640.0, 480.0, 1.0)?)?;
    open.set(true);
    ui.invalidate(&owner, Invalidation::Layout)?;
    ui.flush_windows(ui.now())?;
    Ok(OwnerStage {
        ui,
        main,
        open,
        kind,
        dismissed,
        owner,
        primary,
        detached,
    })
}

#[test]
fn a_reopened_application_dialog_yields_to_one_admitted_meanwhile() -> TestResult {
    let mut s = owner_stage(SurfaceKind::ApplicationDialog, false)?;
    s.ui.select_window(&s.detached)?;
    s.ui.set_window_visible(false)?;
    s.ui.flush(s.ui.now())?;
    s.open.set(false);
    s.main.open()?;
    s.ui.select_window(&s.primary)?;
    s.ui.flush(s.ui.now())?;
    s.open.set(true);
    s.ui.set_viewport(Viewport::new(700.0, 500.0, 1.0)?)?;
    s.ui.flush(s.ui.now())?;
    assert_eq!(s.main.status().get()?, DialogStatus::Open);
    // Nor does it block the dialog admitted meanwhile, while it stays hidden.
    let answer = s.ui.focused().ok_or("no focus in the dialog")?;
    assert!(s.ui.can_focus(&answer)?);
    s.ui.select_window(&s.detached)?;
    s.ui.set_window_visible(true)?;
    s.ui.invalidate(&s.owner, Invalidation::Layout)?;
    assert_eq!(s.ui.flush(s.ui.now()), Err(RuntimeError::ModalConflict));
    assert!(s.dismissed.get());
    assert_eq!(s.main.status().get()?, DialogStatus::Open);
    Ok(())
}

#[test]
fn a_surface_made_modal_just_before_its_window_hides_keeps_its_conflicts() -> TestResult {
    let mut s = owner_stage(SurfaceKind::ContextMenu, true)?;
    assert!(s.open.get() && !s.dismissed.get());
    s.kind.set(SurfaceKind::Dialog);
    s.ui.select_window(&s.detached)?;
    s.ui.set_window_visible(false)?;
    s.ui.flush(s.ui.now())?;
    s.ui.select_window(&s.primary)?;
    s.main.open()?;
    assert_eq!(s.ui.flush(s.ui.now()), Err(RuntimeError::ModalConflict));
    assert!(!s.dismissed.get());
    Ok(())
}

#[test]
fn a_shown_window_focuses_what_had_focus_in_its_suspended_dialog() -> TestResult {
    for flush_hidden in [false, true] {
        for inactive in [false, true] {
            let mut ui = crate::support::noto_runtime();
            ui.set_viewport(Viewport::new(800.0, 600.0, 1.0)?)?;
            let controller = DialogController::new(&ui);
            let field = |key| Element::new(key, TextField::new(ui.signal(String::new())));
            let content = Element::new("form", Column::new([field("one"), field("two")]));
            let root = ui.mount_tree(Element::new(
                "root",
                Dialog::new(controller.clone(), field("anchor"), content),
            ))?;
            ui.flush(ui.now())?;
            controller.open()?;
            ui.flush(ui.now())?;
            let two = ui.find(&root, &["dialog", "form", "two"])?;
            let two = two.ok_or("not mounted")?;
            ui.focus(&two)?;
            // A host reports the lost focus before the hidden window.
            ui.clear_focus();
            ui.set_window_visible(false)?;
            ui.flush_windows(ui.now())?;
            if flush_hidden {
                ui.flush(ui.now())?;
            }
            ui.set_window_visible(true)?;
            if inactive {
                ui.clear_focus();
            }
            ui.flush_windows(ui.now())?;
            assert_eq!(controller.status().get()?, DialogStatus::Open);
            assert_eq!(
                ui.focused(),
                (!inactive).then_some(two),
                "flushed while hidden: {flush_hidden}, shown inactive: {inactive}"
            );
        }
    }
    Ok(())
}
