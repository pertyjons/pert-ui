//! What the adapter needs from `pert-ui`, written with the public facade only.
//!
//! A tool thread knows components by the numbers that inspection reports. The
//! helpers here take such a number, find the component on the UI thread and
//! operate it, and each test holds one assumption the adapter builds on.
use pert_ui::host::HostIntegration;
use pert_ui::{
    Capacity, Mailbox, ModalScope, PressTarget, SendError, UiSender, inspection::*, parameter::*,
    prelude::*, testing::*,
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU8, Ordering},
        mpsc,
    },
    time::Duration,
};

type Checked<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// The interface a tool operates, and the application values behind it.
struct Fixture {
    ui: Runtime,
    root: WidgetId,
    level: Parameter<f32>,
    saves: Signal<u32>,
    generation: Signal<u32>,
    dialog: DialogController,
    _host: ParameterHost<f32>,
}

impl Fixture {
    fn new() -> Checked<Self> {
        let mut ui = Runtime::with_fonts(FontSource::fixed(
            FontData::from_static(pert_ui_noto::SANS),
            FontData::from_static(pert_ui_noto::SANS_MONO),
        )?);
        ui.set_viewport(Viewport::new(400.0, 300.0, 1.0)?)?;
        ui.set_capture_support(true);
        let (level, host) = ui.parameter(
            ParameterId::new(1, 1, "level")?,
            ParameterSpec::new("Level", 0.0_f32, 1.0, 0.5)?,
        )?;
        let saves = ui.signal(0);
        let generation = ui.signal(0);
        let mode = ui.signal(0);
        let count = saves.clone();
        let save = Button::new("Save", move |_| count.update(|saves| *saves += 1));
        let dialog = DialogController::new(&ui);
        let page = Column::new([
            Element::new("level", Slider::new(level.clone())),
            Element::new("save", save),
            Element::new("locked", Button::new("Locked", |_| Ok(())).enabled(false)),
            Element::new(
                "mode",
                Select::new(&ui, mode, [Choice::new(0, "Slow"), Choice::new(1, "Fast")])?,
            ),
            Element::new(
                "replaced",
                // Leaving a key out and describing it again mounts it anew.
                Dynamic::new(generation.read_only(), |_, generation| {
                    let key = if generation % 2 == 0 { "item" } else { "other" };
                    Element::new(key, Label::new("Item"))
                }),
            ),
            Element::new(
                "space",
                Container::new(Element::new("note", Label::new("Note")))
                    .preferred_size(Size::new(100.0, 400.0)?),
            ),
            Element::new("below", Button::new("Below", |_| Ok(()))),
        ]);
        let page = Dialog::new(
            dialog.clone(),
            Element::new("scroll", ScrollArea::new(Element::new("page", page))),
            Element::new("question", Label::new("Continue?")),
        );
        let root = ui.mount_tree(Element::new("main", page))?;
        Driver::new(&mut ui).settle()?;
        Ok(Self {
            ui,
            root,
            level,
            saves,
            generation,
            dialog,
            _host: host,
        })
    }
}

/// The records `selector` finds, with geometry and semantics.
fn records(ui: &Runtime, selector: Selector) -> Vec<ComponentInspection> {
    let query = InspectionQuery::components(selector).detail(Detail::Semantics);
    ui.query(&query).components
}

/// The one record with this role and name.
fn record(ui: &Runtime, role: SemanticRole, name: Option<&str>) -> Checked<ComponentInspection> {
    let mut found = records(ui, Selector::semantic(role, name));
    match (found.pop(), found.is_empty()) {
        (Some(record), true) => Ok(record),
        _ => Err(format!("not exactly one {role:?} named {name:?}").into()),
    }
}

/// `id` and its logical ancestors, from the component up to its root. Empty
/// for a component that is not mounted.
fn ancestry(ui: &Runtime, id: u64) -> Vec<u64> {
    let mut chain = Vec::new();
    let mut next = Some(id);
    while let Some(id) = next {
        let query = InspectionQuery::components(Selector::id(id)).detail(Detail::Identity);
        let Some(record) = ui.query(&query).components.pop() else {
            break;
        };
        chain.push(id);
        next = record.parent;
    }
    chain
}

/// The handle of the component that inspection reports as `id`, looked up
/// below `root` along its ancestors. A number whose component has been
/// replaced finds nothing.
fn resolve(ui: &Runtime, root: &WidgetId, id: u64) -> Checked<Option<WidgetId>> {
    let mut chain = ancestry(ui, id);
    if chain.pop() != Some(ui.inspection_id(root)?) {
        return Ok(None);
    }
    let mut found = root.clone();
    while let Some(id) = chain.pop() {
        let mut child = None;
        for candidate in ui.children(&found)? {
            if ui.inspection_id(&candidate)? == id {
                child = Some(candidate);
                break;
            }
        }
        let Some(child) = child else {
            return Ok(None);
        };
        found = child;
    }
    Ok(Some(found))
}

/// The point at `fraction` of the width of a record's visible area.
fn visible_point(record: &ComponentInspection, fraction: f32) -> Checked<Point> {
    let [x, y, width, height] = record.details.validation.clip.ok_or("not laid out")?;
    if width <= 0.0 || height <= 0.0 {
        return Err("no visible area".into());
    }
    Ok(Point::new(x + width * fraction, y + height / 2.0)?)
}

/// Why a press was refused before any input was sent.
#[derive(Debug, PartialEq)]
enum Refusal {
    Gone,
    Disabled,
    Blocked,
    Elsewhere,
}

/// Selects the window of `id` and returns the points at `fractions` of its
/// visible width, if a press at the first would reach `id` or a part of it.
fn aim(ui: &mut Runtime, id: u64, fractions: &[f32]) -> Checked<Result<Vec<Point>, Refusal>> {
    ui.flush(ui.now())?;
    let Some(record) = records(ui, Selector::id(id)).pop() else {
        return Ok(Err(Refusal::Gone));
    };
    if record
        .details
        .semantics
        .as_ref()
        .is_some_and(|it| it.disabled)
    {
        return Ok(Err(Refusal::Disabled));
    }
    let windows = ui.native_windows();
    let window = windows.iter().find(|window| window.id() == record.window);
    let window = window.ok_or("the window has closed")?;
    let points: Vec<Point> = fractions
        .iter()
        .map(|&fraction| visible_point(&record, fraction))
        .collect::<Checked<_>>()?;
    match ui.press_target(window, points[0])? {
        PressTarget::Component(hit) if ancestry(ui, ui.inspection_id(&hit)?).contains(&id) => {
            ui.select_window(window)?;
            Ok(Ok(points))
        }
        PressTarget::Blocked { .. } | PressTarget::Dismisses(_) => Ok(Err(Refusal::Blocked)),
        _ => Ok(Err(Refusal::Elsewhere)),
    }
}

/// Presses the first point, moves through the rest and releases at the last.
fn press_through(ui: &mut Runtime, points: &[Point]) -> Result<(), RuntimeError> {
    let (Some(&first), Some(&last)) = (points.first(), points.last()) else {
        return Ok(());
    };
    ui.pointer_input(PointerEvent::new(
        first,
        PointerKind::Press(PointerButton::Primary),
    ))?;
    for &point in &points[1..] {
        ui.pointer_input(PointerEvent::new(point, PointerKind::Move))?;
    }
    ui.pointer_input(PointerEvent::new(
        last,
        PointerKind::Release(PointerButton::Primary),
    ))?;
    Ok(())
}

fn number(record: &ComponentInspection) -> Checked<f64> {
    match record
        .details
        .semantics
        .as_ref()
        .and_then(|it| it.value.as_ref())
    {
        Some(&SemanticValue::Number { value, .. }) => Ok(value),
        other => Err(format!("not a number: {other:?}").into()),
    }
}

/// Every component is reached from its number, also the parts that have no key
/// path, such as the visible part of a `Select`.
#[test]
fn a_number_from_inspection_leads_to_the_component() -> Checked {
    let mut f = Fixture::new()?;
    for record in f.ui.inspect().components {
        let found = resolve(&f.ui, &f.root, record.id)?.ok_or("not found")?;
        assert_eq!(f.ui.inspection_id(&found)?, record.id);
    }
    let part = record(&f.ui, SemanticRole::ComboBox, None)?;
    assert_eq!(part.path, None);
    let part = resolve(&f.ui, &f.root, part.id)?.ok_or("not found")?;
    f.ui.focus(&part)?;
    assert_eq!(f.ui.focused(), Some(part));

    let below = record(&f.ui, SemanticRole::Button, Some("Below"))?;
    assert!(visible_point(&below, 0.5).is_err());
    let handle = resolve(&f.ui, &f.root, below.id)?.ok_or("not found")?;
    f.ui.reveal(&handle)?;
    f.ui.flush(f.ui.now())?;
    let below = record(&f.ui, SemanticRole::Button, Some("Below"))?;
    assert!(visible_point(&below, 0.5).is_ok());
    Ok(())
}

/// A component mounted under the key of an earlier one has another number.
#[test]
fn a_replaced_component_is_not_found_by_its_old_number() -> Checked {
    let mut f = Fixture::new()?;
    let old = record(&f.ui, SemanticRole::Label, Some("Item"))?;
    for generation in [1, 2] {
        f.generation.set(generation)?;
        f.ui.flush(f.ui.now())?;
    }
    let new = record(&f.ui, SemanticRole::Label, Some("Item"))?;
    assert_eq!(new.path, old.path);
    assert_ne!(new.id, old.id);
    assert_eq!(resolve(&f.ui, &f.root, old.id)?, None);
    assert_eq!(aim(&mut f.ui, old.id, &[0.5])?, Err(Refusal::Gone));
    Ok(())
}

/// A press is refused before it is sent, and nothing changes.
#[test]
fn a_press_that_would_go_elsewhere_is_refused() -> Checked {
    let mut f = Fixture::new()?;
    let locked = record(&f.ui, SemanticRole::Button, Some("Locked"))?;
    assert_eq!(aim(&mut f.ui, locked.id, &[0.5])?, Err(Refusal::Disabled));

    let part = record(&f.ui, SemanticRole::ComboBox, None)?;
    let select = part.parent.ok_or("a part has a parent")?;
    assert!(aim(&mut f.ui, select, &[0.5])?.is_ok(), "through its part");

    let save = record(&f.ui, SemanticRole::Button, Some("Save"))?;
    assert!(aim(&mut f.ui, save.id, &[0.5])?.is_ok());
    f.dialog.open()?;
    f.ui.flush(f.ui.now())?;
    assert_eq!(aim(&mut f.ui, save.id, &[0.5])?, Err(Refusal::Blocked));
    let main = f.ui.primary_window();
    let target = f.ui.press_target(&main, visible_point(&save, 0.5)?)?;
    assert!(matches!(
        target,
        PressTarget::Blocked {
            scope: ModalScope::Window,
            ..
        }
    ));
    assert_eq!(f.saves.get()?, 0);
    Ok(())
}

/// What a tool thread asks the UI thread to do.
enum Action {
    /// Presses and releases in the middle.
    Click(u64),
    /// Drags from one fraction of the width to another.
    Drag(u64, f32, f32),
    /// Presses and moves, and returns with the button held.
    Hold(u64, f32, f32),
    /// Ends the session.
    Close,
}

type Reply = Result<Vec<ComponentInspection>, String>;

/// An action that either starts or is cancelled, never both.
struct Command {
    action: Action,
    state: Arc<AtomicU8>,
    reply: mpsc::Sender<Reply>,
}
const QUEUED: u8 = 0;
const STARTED: u8 = 1;
const CANCELLED: u8 = 2;

fn advance(state: &AtomicU8, to: u8) -> bool {
    state
        .compare_exchange(QUEUED, to, Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
}

/// A session's UI-thread end: `revoked` stops it at once, also while the queue
/// is full, and the handler then lets go of input the session holds.
fn session(ui: &Runtime, revoked: &Arc<AtomicBool>) -> Checked<Mailbox<Command>> {
    let revoked = revoked.clone();
    let mut held: Option<NativeWindowId> = None;
    Ok(ui.mailbox(Capacity::new(2)?, move |ui, command: Command| {
        if revoked.load(Ordering::Acquire) || matches!(command.action, Action::Close) {
            if let Some(window) = held.take()
                && ui.contains_window(&window)
            {
                ui.select_window(&window)?;
                ui.cancel_input()?;
            }
            return Ok(());
        }
        if !advance(&command.state, STARTED) {
            return Ok(());
        }
        // Refusals go to the tool; they do not fail the host's flush.
        let reply = act(ui, &command.action, &mut held).map_err(|error| error.to_string());
        let _ = command.reply.send(reply);
        Ok(())
    })?)
}

fn act(
    ui: &mut Runtime,
    action: &Action,
    held: &mut Option<NativeWindowId>,
) -> Checked<Vec<ComponentInspection>> {
    let (id, fractions) = match *action {
        Action::Click(id) => (id, vec![0.5]),
        Action::Drag(id, from, to) | Action::Hold(id, from, to) => {
            (id, vec![from, (from + to) / 2.0, to])
        }
        Action::Close => return Ok(Vec::new()),
    };
    let points = aim(ui, id, &fractions)?.map_err(|refusal| format!("{refusal:?}"))?;
    if matches!(action, Action::Hold(..)) {
        *held = Some(ui.current_window());
        ui.pointer_input(PointerEvent::new(
            points[0],
            PointerKind::Press(PointerButton::Primary),
        ))?;
        for &point in &points[1..] {
            ui.pointer_input(PointerEvent::new(point, PointerKind::Move))?;
        }
    } else {
        press_through(ui, &points)?;
    }
    ui.flush(ui.now())?;
    Ok(records(ui, Selector::id(id)))
}

/// The tool's end of a session.
struct Tool {
    sender: UiSender<Command>,
}
impl Tool {
    /// Queues an action, or gives it back when the queue is full.
    fn send(&self, action: Action) -> Result<(Arc<AtomicU8>, mpsc::Receiver<Reply>), Action> {
        let state = Arc::new(AtomicU8::new(QUEUED));
        let (reply, answer) = mpsc::channel();
        let command = Command {
            action,
            state: state.clone(),
            reply,
        };
        match self.sender.send(command) {
            Ok(()) => Ok((state, answer)),
            Err(SendError::Full(command) | SendError::Closed(command)) => Err(command.action),
        }
    }
}

/// A tool on another thread finds a slider by name, drags it, reads the value
/// it got and an image of it, all through owned messages.
#[test]
fn a_tool_thread_drags_a_slider_and_captures_it() -> Checked {
    type Failure = Box<dyn std::error::Error + Send + Sync>;
    let limit = Duration::from_secs(20);
    let mut f = Fixture::new()?;
    let service = f.ui.inspection_service(Capacity::new(4)?)?;
    let client = service.client();
    let mailbox = session(&f.ui, &Arc::default())?;
    let tool = Tool {
        sender: mailbox.sender(),
    };
    let thread = std::thread::spawn(move || -> Result<(String, usize), Failure> {
        let slider = Selector::semantic(SemanticRole::Slider, Some("Level"));
        let query = InspectionQuery::components(slider).detail(Detail::Semantics);
        let found = client.query(query)?.wait_timeout(limit)?;
        let json = serde_json::to_string(&found.value)?;
        let id = found.value.components[0].id;
        let (_, answer) = tool
            .send(Action::Drag(id, 0.5, 0.9))
            .map_err(|_| "refused")?;
        let after = answer.recv_timeout(limit)??;
        let target = CaptureTarget::Component(after[0].id);
        let capture = client.capture(CaptureRequest::new(target))?;
        let capture = capture.wait_timeout(limit)?.value?;
        assert_eq!((capture.image.width(), capture.image.height()), (192, 32));
        Ok((json, capture.image.encode_png().len()))
    });
    let mut renderer = CpuRenderer::new();
    while !thread.is_finished() {
        if f.ui.next_deadline().is_some() {
            f.ui.flush(f.ui.now())?;
            renderer.serve_captures(&mut f.ui);
        }
        std::thread::yield_now();
    }
    let finished = thread.join().map_err(|_| "the tool thread panicked")?;
    let (json, png) = finished.map_err(|error| error.to_string())?;
    let decoded: QueryResult = serde_json::from_str(&json)?;
    assert_eq!(number(&decoded.components[0])?, 0.5);
    assert!(png > 0);
    assert!(f.level.snapshot().get()?.base > 0.8);
    let slider = record(&f.ui, SemanticRole::Slider, Some("Level"))?;
    assert!(number(&slider)? > 0.8);
    Ok(())
}

/// An action that expired in the queue never runs, and a full queue refuses
/// the next one without waiting.
#[test]
fn an_expired_action_never_runs() -> Checked {
    let mut f = Fixture::new()?;
    let mailbox = session(&f.ui, &Arc::default())?;
    let tool = Tool {
        sender: mailbox.sender(),
    };
    let save = record(&f.ui, SemanticRole::Button, Some("Save"))?.id;
    let (expired, expired_answer) = tool.send(Action::Click(save)).map_err(|_| "refused")?;
    let (kept, kept_answer) = tool.send(Action::Click(save)).map_err(|_| "refused")?;
    assert!(tool.send(Action::Click(save)).is_err(), "the queue is full");
    assert!(advance(&expired, CANCELLED));
    f.ui.flush(f.ui.now())?;
    assert_eq!(f.saves.get()?, 1);
    assert!(expired_answer.try_recv().is_err());
    assert!(kept_answer.try_recv()?.is_ok());
    assert!(!advance(&kept, CANCELLED), "it had started");

    let locked = record(&f.ui, SemanticRole::Button, Some("Locked"))?.id;
    let (_, refused) = tool.send(Action::Click(locked)).map_err(|_| "refused")?;
    f.ui.flush(f.ui.now())?;
    assert_eq!(refused.try_recv()?, Err("Disabled".to_owned()));
    Ok(())
}

/// Ending a session lets go of a held drag without committing it, also when
/// its queue is full, and the next press works.
#[test]
fn ending_a_session_cancels_a_held_drag() -> Checked {
    for full in [false, true] {
        let mut f = Fixture::new()?;
        let revoked = Arc::new(AtomicBool::new(false));
        let mailbox = session(&f.ui, &revoked)?;
        let tool = Tool {
            sender: mailbox.sender(),
        };
        let slider = record(&f.ui, SemanticRole::Slider, Some("Level"))?.id;
        let save = record(&f.ui, SemanticRole::Button, Some("Save"))?.id;
        let (_, held) = tool
            .send(Action::Hold(slider, 0.5, 0.9))
            .map_err(|_| "refused")?;
        f.ui.flush(f.ui.now())?;
        assert!(held.try_recv()?.is_ok());
        assert!(f.level.snapshot().get()?.preview.is_some());

        if full {
            // The queued work wakes the handler, so the refused message that
            // would end the session is not needed.
            for _ in 0..2 {
                tool.send(Action::Click(save)).map_err(|_| "refused")?;
            }
            assert!(tool.send(Action::Close).is_err());
        }
        revoked.store(true, Ordering::Release);
        if !full {
            tool.send(Action::Close).map_err(|_| "refused")?;
        }
        f.ui.flush(f.ui.now())?;
        let level = f.level.snapshot().get()?;
        assert_eq!((level.base, level.preview), (0.5, None));
        assert_eq!(f.saves.get()?, 0);

        let points = aim(&mut f.ui, save, &[0.5])?.map_err(|_| "refused")?;
        press_through(&mut f.ui, &points)?;
        assert_eq!(f.saves.get()?, 1);
        assert_eq!(f.level.snapshot().get()?.base, 0.5);
    }
    Ok(())
}
