//! Public elapsed-time profiling contracts, independent of desktop/GPU features.
use pert_ui::*;
use std::time::Duration;

#[test]
fn input_callbacks_layout_and_parameters_are_attributed_and_pause_is_idle() {
    let mut ui = Runtime::new();
    ui.set_viewport(Viewport::new(320.0, 100.0, 1.0).unwrap())
        .unwrap();
    let value = ui.signal("Initial".to_owned());
    let write = value.clone();
    let root = ui
        .mount_tree(Element::new(
            "row",
            Row::new([
                Element::new(
                    "action",
                    Button::new("Action", move |_| write.set("Changed".into())),
                ),
                Element::new("label", Label::new(value.read_only())),
            ]),
        ))
        .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    ui.paint().unwrap();
    assert!(ui.profile().stats.is_empty());
    ui.set_profiling(true).unwrap();
    let button = ui.children(&root).unwrap()[0].clone();
    for kind in [
        PointerKind::Move,
        PointerKind::Press(PointerButton::Primary),
        PointerKind::Release(PointerButton::Primary),
    ] {
        ui.pointer_input(PointerEvent::new(Point::new(20.0, 15.0).unwrap(), kind))
            .unwrap();
    }
    ui.flush(Duration::ZERO).unwrap();
    ui.paint().unwrap();
    assert_eq!(value.get().unwrap(), "Changed");
    let (parameter, _host) = ui
        .parameter(
            ParameterId::new(20, 1, "profiled").unwrap(),
            ParameterSpec::new("Value", 0.0, 1.0, 0.0).unwrap(),
        )
        .unwrap();
    ui.try_event(&button, |cx| {
        let edit = parameter.begin_edit(cx, parameter.snapshot().get()?.revision)?;
        edit.update(0.5)?;
        edit.commit(0.5)
    })
    .unwrap()
    .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    let profile = ui.profile();
    for operation in [
        ProfileOperation::PointerMove,
        ProfileOperation::PointerButton,
        ProfileOperation::Focus,
        ProfileOperation::Update,
        ProfileOperation::Measure,
        ProfileOperation::Arrange,
        ProfileOperation::Paint,
        ProfileOperation::Text,
        ProfileOperation::Application,
        ProfileOperation::EditBegin,
        ProfileOperation::EditPreview,
        ProfileOperation::EditCommit,
    ] {
        assert!(
            profile.stats.iter().any(|s| s.operation == operation),
            "{operation:?}"
        );
    }
    assert!(
        profile
            .stats
            .iter()
            .filter(|s| s.component.is_some())
            .all(|s| !s.key.is_empty())
    );
    assert!(
        profile
            .stats
            .iter()
            .all(|s| s.self_time <= s.total && s.maximum <= s.total)
    );
    ui.set_profiling(false).unwrap();
    let paused = ui.profile();
    ui.focus(&button).unwrap();
    ui.key_input(KeyCode::Enter, KeyAction::Press).unwrap();
    ui.key_input(KeyCode::Enter, KeyAction::Release).unwrap();
    ui.flush(Duration::ZERO).unwrap();
    assert_eq!(ui.profile(), paused);
    assert!(ui.next_deadline().is_none());
    fn owned<T: Send + Sync>(_: &T) {}
    owned(&profile);
}
#[test]
fn a_button_event_is_attributed_to_the_components_that_were_given_it() {
    use std::{cell::RefCell, rc::Rc};
    type Log = Rc<RefCell<Vec<&'static str>>>;
    /// Logs the button events it is given, beside the profiler.
    struct Pane {
        name: &'static str,
        outcome: InputOutcome,
        log: Log,
        children: Vec<Element>,
    }
    impl Component for Pane {
        fn take_children(&mut self) -> Vec<Element> {
            std::mem::take(&mut self.children)
        }
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn arrange(&self, cx: &mut ArrangeContext<'_>, _: Size) -> Result<(), RuntimeError> {
            for index in 0..cx.len() {
                cx.place(index, Rect::new(index as f32 * 50.0, 0.0, 40.0, 40.0)?)?;
            }
            Ok(())
        }
        fn hit_test(&self, _: Point) -> bool {
            self.name != "root"
        }
        fn pointer_input(
            &mut self,
            cx: &mut EventContext,
            event: PointerEvent,
        ) -> Result<InputOutcome, RuntimeError> {
            match event.kind() {
                PointerKind::Press(_) if self.outcome == InputOutcome::Handled => {
                    cx.capture_pointer()?;
                }
                PointerKind::Press(_) | PointerKind::Release(_) => {}
                _ => return Ok(InputOutcome::Ignored),
            }
            self.log.borrow_mut().push(self.name);
            Ok(self.outcome)
        }
    }
    let press = PointerKind::Press(PointerButton::Primary);
    let release = PointerKind::Release(PointerButton::Primary);
    for (outcome, steps) in [
        // Captured: the release over the other pane goes to the first.
        (
            InputOutcome::Handled,
            vec![(20.0, press, vec!["hit"]), (70.0, release, vec!["hit"])],
        ),
        // Ignored: each event bubbles from the pane under the pointer.
        (
            InputOutcome::Ignored,
            vec![
                (20.0, press, vec!["hit", "root"]),
                (70.0, release, vec!["other", "root"]),
            ],
        ),
        // Nothing there.
        (
            InputOutcome::Handled,
            vec![(200.0, press, vec![]), (200.0, release, vec![])],
        ),
    ] {
        let log = Log::default();
        let pane = |name, children| {
            let log = log.clone();
            Element::new(
                name,
                Pane {
                    name,
                    outcome,
                    log,
                    children,
                },
            )
        };
        let mut ui = Runtime::new();
        ui.set_viewport(Viewport::new(320.0, 100.0, 1.0).unwrap())
            .unwrap();
        let panes = vec![pane("hit", vec![]), pane("other", vec![])];
        let root = ui.mount_tree(pane("root", panes)).unwrap();
        let children = ui.children(&root).unwrap();
        ui.flush(Duration::ZERO).unwrap();
        ui.set_profiling(true).unwrap();
        for (x, kind, expected) in steps {
            ui.clear_profile().unwrap();
            log.borrow_mut().clear();
            ui.pointer_input(PointerEvent::new(Point::new(x, 20.0).unwrap(), kind))
                .unwrap();
            assert_eq!(*log.borrow(), expected);
            let stats = ui.profile().stats;
            let buttons = || {
                stats
                    .iter()
                    .filter(|s| s.operation == ProfileOperation::PointerButton)
            };
            let mut attributed: Vec<_> = buttons().filter_map(|s| s.component).collect();
            attributed.sort_unstable();
            let mut given: Vec<_> = expected
                .iter()
                .map(|name| {
                    let id = if *name == "root" {
                        &root
                    } else {
                        &children[usize::from(*name == "other")]
                    };
                    ui.inspection_id(id).unwrap()
                })
                .collect();
            given.sort_unstable();
            assert_eq!(attributed, given);
            let whole: Vec<_> = buttons().filter(|s| s.component.is_none()).collect();
            assert!(whole.len() == 1 && whole[0].calls == 1);
        }
    }
}
#[test]
fn rejected_foreign_ids_are_never_attributed_to_same_numbered_local_components() {
    let mut local = Runtime::new();
    let mut foreign = Runtime::new();
    local
        .mount_tree(Element::new("local", Label::new("Local")))
        .unwrap();
    let other = foreign
        .mount_tree(Element::new("foreign", Label::new("Foreign")))
        .unwrap();
    local.set_profiling(true).unwrap();
    assert_eq!(
        local.event(&other, |_| ()),
        Err(RuntimeError::ForeignRuntime)
    );
    assert!(local.profile().stats.iter().all(|s| s.component.is_none()));
}
#[test]
fn event_controls_can_clear_and_pause_the_current_scope() {
    let mut ui = Runtime::new();
    let id = ui
        .mount_tree(Element::new("label", Label::new("Content")))
        .unwrap();
    ui.set_profiling(true).unwrap();
    ui.event(&id, |cx| {
        cx.clear_profile().unwrap();
        cx.set_profiling(false).unwrap();
    })
    .unwrap();
    let profile = ui.profile();
    assert!(!profile.enabled);
    assert!(profile.stats.is_empty() && profile.recent.is_empty());
}
