//! Input to targets that trade places while it is on its way: the next one in
//! the same place must not get what was meant for another.
use pert_ui::{Viewport, component::*, prelude::*};
use pert_ui_mcp::{HostKind, ToolError, ToolGrants, ToolHost, ToolOptions, ToolSession};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

type Checked<T = ()> = Result<T, Box<dyn std::error::Error>>;
type Log = Rc<RefCell<Vec<String>>>;

fn described(role: SemanticRole, name: &str) -> Semantics {
    Semantics::new(role)
        .name(name)
        .action(SemanticAction::Activate)
}

fn details(semantics: Semantics) -> ComponentDetails {
    ComponentDetails {
        semantics: Some(semantics),
        ..ComponentDetails::default()
    }
}

/// Starts a drag at the first move after a press, or only takes the press.
struct Chip {
    drags: bool,
    pressed: bool,
}
impl Component for Chip {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::from([80, 20]))
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        match event.kind() {
            PointerKind::Press(_) if !self.drags => {}
            PointerKind::Press(_) => {
                cx.capture_pointer()?;
                self.pressed = true;
            }
            PointerKind::Move if self.pressed => {
                self.pressed = false;
                let preview = DragPreview::element(Element::new("chip", Label::new("Chip")));
                cx.start_drag(DragPayload::new(()), DropOperations::MOVE, preview)?;
            }
            _ => return Ok(InputOutcome::Ignored),
        }
        Ok(InputOutcome::Handled)
    }
    fn inspect(&self) -> ComponentDetails {
        let name = if self.drags { "Chip" } else { "Loose" };
        details(described(SemanticRole::Button, name))
    }
}

/// Takes every drop and every release, and makes the slots trade places when the
/// pointer comes in with something, if the test wants it.
struct Slot {
    name: String,
    log: Log,
    order: Signal<Vec<String>>,
    trades: Signal<bool>,
    opens: Signal<bool>,
    open: Signal<bool>,
}
impl Slot {
    fn trade(&self) -> Result<(), RuntimeError> {
        if self.name == "B" && self.trades.get()? {
            self.order.set(vec!["C".into(), "B".into()])?;
            self.open.set(self.opens.get()?)?;
        }
        Ok(())
    }
}
impl Component for Slot {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::from([80, 20]))
    }
    fn pointer_input(
        &mut self,
        _: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        match event.kind() {
            PointerKind::Move => self.trade()?,
            PointerKind::Release(_) => self.log.borrow_mut().push(self.name.clone()),
            _ => return Ok(InputOutcome::Ignored),
        }
        Ok(InputOutcome::Handled)
    }
    fn drag_event(
        &mut self,
        _: &mut EventContext,
        event: &DragEvent<'_>,
    ) -> Result<DropResponse, RuntimeError> {
        match event.phase() {
            DragPhase::Enter => self.trade()?,
            DragPhase::Drop => self.log.borrow_mut().push(self.name.clone()),
            _ => {}
        }
        Ok(DropResponse::Accepted(event.preferred()))
    }
    fn inspect(&self) -> ComponentDetails {
        details(described(SemanticRole::Button, &self.name))
    }
}

/// Draws its rows itself. A click takes the row away.
struct Rows {
    rows: Vec<&'static str>,
    log: Log,
}
impl Component for Rows {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::from([80, 60]))
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        if !matches!(event.kind(), PointerKind::Press(_)) {
            return Ok(InputOutcome::Ignored);
        }
        let row = (cx.to_local(event.position()).map_or(f32::MAX, Point::y) / 20.0) as usize;
        if row < self.rows.len() {
            let row = self.rows.remove(row);
            self.log.borrow_mut().push(row.into());
            cx.invalidate(Invalidation::Paint);
        }
        Ok(InputOutcome::Handled)
    }
    fn inspect(&self) -> ComponentDetails {
        let rows = self.rows.iter().zip([0.0, 20.0, 40.0]);
        let rows = rows.filter_map(|(row, y)| {
            let bounds = Rect::new(0.0, y, 80.0, 20.0).ok()?;
            let row = SemanticItem::new(*row).action(SemanticAction::Activate);
            Some(row.local_bounds(bounds))
        });
        details(described(SemanticRole::ListBox, "Rows").items(rows))
    }
}

struct Fixture {
    ui: Runtime,
    session: ToolSession,
    log: Log,
    trades: Signal<bool>,
    opens: Signal<bool>,
    started: Instant,
    _tools: ToolHost,
}

impl Fixture {
    fn new() -> Checked<Self> {
        let mut ui = Runtime::with_fonts(FontSource::fixed(
            FontData::from_static(pert_ui_noto::SANS),
            FontData::from_static(pert_ui_noto::SANS_MONO),
        )?);
        ui.set_viewport(Viewport::new(400.0, 300.0, 1.0)?)?;
        let log = Log::default();
        let order = ui.signal(vec!["B".to_owned(), "C".to_owned()]);
        let [trades, opens, open] = [(); 3].map(|()| ui.signal(false));
        let popover = Popover::new(
            open.clone(),
            Element::new("anchor", Label::new("Anchor")),
            Element::new("more", Label::new("More")),
        );
        let slots = {
            let (log, slots_of) = (log.clone(), order.clone());
            let (trades, opens) = (trades.clone(), opens.clone());
            Each::new(&slots_of, String::clone, move |_, name| Slot {
                name: name.clone(),
                log: log.clone(),
                order: order.clone(),
                trades: trades.clone(),
                opens: opens.clone(),
                open: open.clone(),
            })
        };
        let rows = Rows {
            rows: vec!["Archive", "Delete", "Rename"],
            log: log.clone(),
        };
        let chip = |drags| Chip {
            drags,
            pressed: false,
        };
        let page = Column::new([
            Element::new("chip", chip(true)),
            Element::new("loose", chip(false)),
            Element::new("slots", slots),
            Element::new("rows", rows),
            Element::new("popover", popover),
        ]);
        let root = ui.mount_tree(Element::new("page", page))?;
        ui.flush(ui.now())?;
        let options = ToolOptions::new("Test", HostKind::Headless)
            .grants(ToolGrants::new().input(true))
            .call_timeout(Duration::from_secs(10));
        let tools = ToolHost::attach(&mut ui, &root, options)?;
        let session = tools.client().open_session(tools.client().grants())?;
        Ok(Self {
            ui,
            session,
            log,
            trades,
            opens,
            started: Instant::now(),
            _tools: tools,
        })
    }

    fn ask(&mut self, tool: &str, arguments: Value) -> Checked<Result<Value, ToolError>> {
        let mut call = self.session.call(tool, arguments);
        loop {
            self.ui.flush(self.started.elapsed())?;
            if let Some(result) = call.try_result() {
                return Ok(result.map(|output| output.structured));
            }
            std::thread::sleep(Duration::from_micros(200));
        }
    }

    fn step(&mut self, step: Value) -> Checked<Result<Value, ToolError>> {
        self.ask("ui_input", json!({ "steps": [step] }))
    }

    fn id(&mut self, name: &str) -> Checked<Value> {
        let mut found = self.ask("ui_inspect", json!({ "name": name }))??;
        assert_eq!(found["matched"], 1, "{name}");
        Ok(found["components"][0]["id"].take())
    }

    fn log(&self) -> Vec<String> {
        std::mem::take(&mut self.log.borrow_mut())
    }
}

fn stopped(result: Result<Value, ToolError>) -> Checked<&'static str> {
    match result {
        Err(ToolError::InputStopped { refusal, .. }) => Ok(refusal.code()),
        other => Err(format!("not stopped: {other:?}").into()),
    }
}

#[test]
fn a_drop_does_not_go_to_what_took_the_place() -> Checked {
    // Also when nothing has taken the pointer, so that it is a mere release.
    a_drop_from("Chip", false)?;
    a_drop_from("Loose", false)?;
    // Something that opens hides what the release would reach.
    a_drop_from("Loose", true)
}

fn a_drop_from(source: &str, opens: bool) -> Checked {
    let mut f = Fixture::new()?;
    let (chip, b) = (f.id(source)?, f.id("B")?);
    let drag = json!({ "do": "drag", "id": chip, "to_id": b });
    f.step(drag.clone())??;
    assert_eq!(f.log(), ["B"]);
    f.trades.set(true)?;
    f.opens.set(opens)?;
    assert_eq!(stopped(f.step(drag)?)?, "covered");
    assert!(f.log().is_empty());
    assert_eq!(f.id("B")?, b, "it is still there, beside the pointer");
    Ok(())
}

#[test]
fn a_double_click_does_not_go_on_in_the_next_row() -> Checked {
    let mut f = Fixture::new()?;
    let rows = f.id("Rows")?;
    let click = |by: Value| {
        let mut click = json!({ "do": "click", "id": rows, "count": 2 });
        for (name, value) in by.as_object().into_iter().flatten() {
            click[name] = value.clone();
        }
        click
    };
    let named = f.step(click(json!({ "item_name": "Archive" })))?;
    assert_eq!(stopped(named)?, "no_such_item");
    assert_eq!(f.log(), ["Archive"]);
    // A place in the list is what the caller asked for.
    f.step(click(json!({ "item": 0 })))??;
    assert_eq!(f.log(), ["Delete", "Rename"]);
    Ok(())
}
