use super::*;
use crate::{
    Column, Component, Constraints, Element, MeasureContext, ReadSignal, Size, TextField,
    UpdateContext, Viewport,
};
use std::{cell::Cell, rc::Rc};

/// Counts its updates; reading `tick` makes a write to it pending work.
struct Counted {
    tick: ReadSignal<u32>,
    updates: Rc<Cell<u32>>,
}
impl Component for Counted {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        cx.read(&self.tick)?;
        self.updates.set(self.updates.get() + 1);
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::from([20, 20]))
    }
}

struct Form {
    runtime: Runtime,
    field: WidgetId,
    text: crate::Signal<String>,
    tick: crate::Signal<u32>,
    updates: Rc<Cell<u32>>,
}
/// A drafting field holding "draft" with focus, and an update pending.
fn form() -> Result<Form, RuntimeError> {
    let mut runtime = crate::noto_runtime();
    runtime.set_viewport(Viewport::new(300.0, 200.0, 1.0)?)?;
    let text = runtime.signal(String::new());
    let tick = runtime.signal(0_u32);
    let updates = Rc::new(Cell::new(0));
    let root = runtime.mount_tree(Element::new(
        "form",
        Column::new([
            Element::new("field", TextField::new(text.clone()).max_length(Some(50))),
            Element::new(
                "counted",
                Counted {
                    tick: tick.read_only(),
                    updates: updates.clone(),
                },
            ),
        ]),
    ))?;
    runtime.flush(Duration::ZERO)?;
    let field = runtime
        .find(&root, &["field"])?
        .ok_or(RuntimeError::Unmounted)?;
    runtime.focus(&field)?;
    runtime.text_input("draft")?;
    tick.set(1)?;
    Ok(Form {
        runtime,
        field,
        text,
        tick,
        updates,
    })
}

/// While a window backs off, admission releases focus, so drafts are
/// saved, but flushes nothing, and a kept window gets nothing back:
/// focusing could flush too.
#[test]
fn without_settling_admission_flushes_and_restores_nothing() -> Result<(), RuntimeError> {
    let Form {
        mut runtime,
        text,
        updates,
        ..
    } = form()?;
    let before = (updates.get(), runtime.now());
    let affected = affected_roots(&runtime, &runtime.primary_window());
    let released = prepare_close(&mut runtime, &affected, false, Duration::from_secs(1))?;
    assert_eq!(text.get()?, "draft");
    assert_eq!(runtime.focused(), None);
    restore_focus(&mut runtime, released)?;
    assert_eq!(runtime.focused(), None);
    assert_eq!((updates.get(), runtime.now()), before, "nothing flushed");
    Ok(())
}

/// Settled, the same admission flushes and a kept window gets its
/// editor's focus back.
#[test]
fn settling_admission_flushes_and_restores_the_editor() -> Result<(), RuntimeError> {
    let Form {
        mut runtime,
        field,
        text,
        tick,
        updates,
    } = form()?;
    let before = updates.get();
    let affected = affected_roots(&runtime, &runtime.primary_window());
    let released = prepare_close(&mut runtime, &affected, true, Duration::from_secs(1))?;
    assert_eq!(text.get()?, "draft");
    assert_eq!(updates.get(), before + 1);
    assert_eq!(runtime.now(), Duration::from_secs(1));
    // The policy's own change is applied before the focus comes back.
    tick.set(2)?;
    restore_focus(&mut runtime, released)?;
    assert_eq!(updates.get(), before + 2);
    assert_eq!(runtime.focused(), Some(field));
    Ok(())
}

/// A policy that flushes at a later time does not make restoration flush
/// at admission's earlier time, which the runtime would reject.
#[test]
fn restoration_after_a_policy_that_advanced_the_clock_still_restores() -> Result<(), RuntimeError> {
    let Form {
        mut runtime, field, ..
    } = form()?;
    let affected = affected_roots(&runtime, &runtime.primary_window());
    let released = prepare_close(&mut runtime, &affected, true, Duration::from_secs(1))?;
    runtime.flush(Duration::from_secs(2))?;
    restore_focus(&mut runtime, released)?;
    assert_eq!(runtime.focused(), Some(field));
    assert_eq!(runtime.now(), Duration::from_secs(2));
    Ok(())
}
