//! `Runtime::inspection_id` names a mounted component's snapshot entry.
use pert_ui::*;

fn entry_key(ui: &Runtime, id: u64) -> Option<String> {
    ui.inspect()
        .components
        .iter()
        .find(|c| c.id == id)
        .map(|c| c.key.clone())
}

#[test]
fn inspection_ids_name_one_incarnation() -> Result<(), Box<dyn std::error::Error>> {
    let mut ui = crate::support::noto_runtime();
    let shown = ui.signal(true);
    // Two descendants share a key; the id tells their entries apart.
    let root = ui.mount_tree(Element::new(
        "root",
        Column::new([
            Element::new("left", Row::new([Element::new("apply", Label::new("A"))])),
            Element::new(
                "right",
                Show::new(&shown, |_| {
                    Element::new("row", Row::new([Element::new("apply", Label::new("B"))]))
                }),
            ),
        ]),
    ))?;
    ui.flush(std::time::Duration::ZERO)?;
    let right = ui.find_descendant(&root, "right")?.ok_or("right")?;
    let apply = ui.find_descendant(&right, "apply")?.ok_or("apply")?;
    let id = ui.inspection_id(&apply)?;
    let snapshot = ui.inspect();
    let entry = snapshot
        .components
        .iter()
        .find(|c| c.id == id)
        .ok_or("entry")?;
    assert_eq!(entry.key, "apply");
    assert_eq!(
        entry.details.properties["text"],
        InspectValue::Text("B".into())
    );

    // Unmounting ends the id; mounting again under the same key gives a new one.
    shown.set(false)?;
    ui.flush(std::time::Duration::ZERO)?;
    assert_eq!(ui.inspection_id(&apply), Err(RuntimeError::Unmounted));
    assert_eq!(entry_key(&ui, id), None);
    shown.set(true)?;
    ui.flush(std::time::Duration::ZERO)?;
    let again = ui.find_descendant(&right, "apply")?.ok_or("apply")?;
    let new = ui.inspection_id(&again)?;
    assert_ne!(new, id);
    assert_eq!(entry_key(&ui, new).as_deref(), Some("apply"));

    // An id of another runtime is refused.
    let other = crate::support::noto_runtime();
    assert_eq!(
        other.inspection_id(&again),
        Err(RuntimeError::ForeignRuntime)
    );
    Ok(())
}

/// Panics once mounted, after it took an id, so its mount is rolled back.
struct Panics;
impl Component for Panics {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn mounted(&mut self) {
        panic!("rolled back");
    }
}

#[test]
fn a_rolled_back_mount_does_not_reuse_inspection_ids() -> Result<(), Box<dyn std::error::Error>> {
    let mut ui = crate::support::noto_runtime();
    let first = ui.mount_tree(Element::new("first", Label::new("1")))?;
    let first = ui.inspection_id(&first)?;
    let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        ui.mount_tree(Element::new(
            "failed",
            Column::new([
                Element::new("ok", Label::new("ok")),
                Element::new("panics", Panics),
            ]),
        ))
    }));
    assert!(failed.is_err());
    let ids: Vec<u64> = ui.inspect().components.iter().map(|c| c.id).collect();
    assert_eq!(ids, vec![first]);
    let second = ui.mount_tree(Element::new("second", Label::new("2")))?;
    let second = ui.inspection_id(&second)?;
    // The failed tree's root took the id after `first`; it is not given out again.
    assert!(second > first + 1, "{second} after {first}");
    assert_eq!(entry_key(&ui, second).as_deref(), Some("second"));
    Ok(())
}

/// Starts a drag with a preview when it is pressed.
struct Source;
impl Component for Source {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(100.0, 40.0)?)
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        if event.kind() == PointerKind::Press(PointerButton::Primary) {
            let preview = Element::new("preview", Label::new("Dragged"));
            let preview = DragPreview::element(preview);
            cx.start_drag(DragPayload::new(1_u32), DropOperations::MOVE, preview)?;
        }
        Ok(InputOutcome::Handled)
    }
}

#[test]
fn an_inspected_number_leads_to_its_component() -> Result<(), Box<dyn std::error::Error>> {
    let mut ui = crate::support::noto_runtime();
    ui.set_viewport(Viewport::new(300.0, 200.0, 1.0)?)?;
    let id_of = |ui: &Runtime, key: &str| {
        let components = ui.inspect().components;
        let found = components.iter().find(|entry| entry.key == key);
        found.map(|entry| entry.id).ok_or("not mounted")
    };
    let page = |label: &str| {
        Element::new(
            "page",
            Column::new([Element::new("text", Label::new(label.to_owned()))]),
        )
    };
    let first = ui.mount_tree(page("1"))?;
    let second = ui.mount_tree(Element::new("source", Source))?;
    ui.flush(std::time::Duration::ZERO)?;
    assert_eq!(
        ui.find_inspected(id_of(&ui, "source")?),
        Some(second.clone())
    );
    let text = id_of(&ui, "text")?;
    let label = ui.find_descendant(&first, "text")?;
    assert_eq!(ui.find_inspected(text), label);
    ui.set_visible(&first, false)?;
    ui.flush(std::time::Duration::ZERO)?;
    assert_eq!(ui.find_inspected(text), label);

    let next = ui.replace_root(&first, page("2"))?;
    assert_eq!(ui.find_inspected(text), None);
    assert_eq!(ui.find_inspected(id_of(&ui, "page")?), Some(next.clone()));
    assert_eq!(ui.find_inspected(u64::MAX), None);

    // A drag preview is inspected, but nobody may keep a hold of it.
    ui.unmount(&next)?;
    ui.flush(std::time::Duration::ZERO)?;
    let press = PointerKind::Press(PointerButton::Primary);
    ui.pointer_input(PointerEvent::new(Point::new(10.0, 10.0)?, press))?;
    ui.flush(std::time::Duration::ZERO)?;
    assert!(ui.drag_active());
    assert_eq!(ui.find_inspected(id_of(&ui, "preview")?), None);

    let source = id_of(&ui, "source")?;
    assert_eq!(ui.find_inspected(source), Some(second));
    ui.shutdown();
    assert_eq!(ui.find_inspected(source), None);
    Ok(())
}
