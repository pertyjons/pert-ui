//! The application `run.mjs` drives in a real browser: two text fields, a
//! probe that logs pointer buttons, and commands that count their runs.

use pert_ui::component::{
    Component, EventContext, InputOutcome, MeasureContext, Painter, UpdateContext,
};
use pert_ui::host::{
    CommandKey, DrawError, KeyCode, Modifiers, PointerEvent, PointerKind, Runtime, WidgetId,
};
use pert_ui::prelude::*;
use pert_ui::{
    CommandScope, Constraints, FontData, FontSource, IntervalTimer, KeyChord, RuntimeError, Size,
};
use pert_ui_web::{RendererPreference, WebApp, WebSession};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};
use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;

/// The step of the probe that fails.
#[derive(Clone, Copy, PartialEq)]
enum Failing {
    Nothing,
    Update,
    Paint,
}

/// Logs each press and release it receives; its update or paint fails on request.
struct Probe {
    log: Rc<RefCell<Vec<String>>>,
    failing: ReadSignal<Failing>,
    fails: Failing,
    paints: Rc<Cell<[u32; 2]>>,
}
impl Probe {
    fn attempt(&self, step: Failing) -> Result<(), RuntimeError> {
        if self.fails != step {
            return Ok(());
        }
        let [failed, drawn] = self.paints.get();
        self.paints.set([failed + 1, drawn]);
        Err(RuntimeError::Hidden)
    }
}
impl Component for Probe {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.fails = cx.read(&self.failing)?;
        self.attempt(Failing::Update)?;
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(200.0, 60.0)?)
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        match event.kind() {
            PointerKind::Press(button) => {
                cx.capture_pointer()?;
                self.log.borrow_mut().push(format!("+{button:?}"));
            }
            PointerKind::Release(button) => self.log.borrow_mut().push(format!("-{button:?}")),
            _ => return Ok(InputOutcome::Ignored),
        }
        Ok(InputOutcome::Handled)
    }
    fn paint(&self, _: &mut Painter) -> Result<(), DrawError> {
        self.attempt(Failing::Paint)?;
        let [failed, drawn] = self.paints.get();
        self.paints.set([failed, drawn + 1]);
        Ok(())
    }
}

struct State {
    root: WidgetId,
    texts: [Signal<String>; 2],
    failing: Signal<Failing>,
    log: Rc<RefCell<Vec<String>>>,
    runs: Rc<Cell<u32>>,
    ahead: bool,
    ticks: Rc<Cell<u32>>,
    timer: Option<IntervalTimer>,
}

fn mount(ui: &mut Runtime, paints: Rc<Cell<[u32; 2]>>) -> Result<State, RuntimeError> {
    let texts = [ui.signal(String::new()), ui.signal(String::new())];
    let failing = ui.signal(Failing::Nothing);
    let log = Rc::new(RefCell::new(Vec::new()));
    let runs = Rc::new(Cell::new(0));
    let root = ui.mount_tree(Element::new(
        "root",
        Column::new([
            Element::new("first", TextField::new(texts[0].clone())),
            Element::new("second", TextField::new(texts[1].clone())),
            Element::new(
                "probe",
                Probe {
                    log: log.clone(),
                    failing: failing.read_only(),
                    fails: Failing::Nothing,
                    paints,
                },
            ),
        ]),
    ))?;
    let shifted_digit = Modifiers {
        shift: true,
        control: true,
        ..Modifiers::default()
    };
    for chord in [
        KeyChord::primary('j'),
        KeyChord::primary('v').shifted(),
        KeyChord::new(CommandKey::Character('1'), shifted_digit),
    ] {
        let runs = runs.clone();
        ui.register_command(
            format!("Count {:?}", chord.key()),
            CommandScope::Application,
            vec![chord],
            move |_, _| {
                runs.set(runs.get() + 1);
                Ok(())
            },
        )?;
    }
    let path = root.clone();
    ui.register_command(
        "Edit first",
        CommandScope::Application,
        vec![KeyChord::new(
            CommandKey::Character('k'),
            Modifiers::default(),
        )],
        move |ui, _| match ui.find(&path, &["first"])? {
            Some(first) => ui.focus(&first),
            None => Ok(()),
        },
    )?;
    Ok(State {
        root,
        texts,
        failing,
        log,
        runs,
        ahead: false,
        ticks: Rc::default(),
        timer: None,
    })
}

fn js_error(error: impl std::fmt::Display) -> JsValue {
    JsValue::from_str(&error.to_string())
}

/// What the page exposes to `run.mjs`.
#[wasm_bindgen]
pub struct Checks(WebSession<State>, Rc<Cell<[u32; 2]>>, Rc<Cell<[u32; 2]>>);

#[wasm_bindgen]
impl Checks {
    pub async fn start(
        canvas: HtmlCanvasElement,
        sans: Vec<u8>,
        mono: Vec<u8>,
    ) -> Result<Checks, JsValue> {
        let fonts = FontSource::fixed(FontData::from_owned(sans), FontData::from_owned(mono))
            .map_err(js_error)?;
        let paints = Rc::new(Cell::new([0; 2]));
        let probe = paints.clone();
        let presented = Rc::new(Cell::new([0; 2]));
        let size = presented.clone();
        WebApp::new("pert-ui browser checks", |ui| mount(ui, probe))
            .fonts(fonts)
            .renderer(RendererPreference::Cpu)
            .on_frame(|ui, state, _| {
                if state.ahead {
                    let later = ui.now() + Duration::from_millis(50);
                    if let Err(error) = ui.flush(later) {
                        web_sys::console::error_1(&js_error(error));
                    }
                }
            })
            .on_stats(move |stats| size.set([stats.width, stats.height]))
            .mount(canvas)
            .await
            .map(|session| Self(session, paints, presented))
            .map_err(js_error)
    }

    fn with<R>(
        &self,
        f: impl FnOnce(&mut Runtime, &mut State) -> Result<R, RuntimeError>,
    ) -> Result<R, JsValue> {
        self.0
            .with_app(f)
            .ok_or_else(|| JsValue::from_str("the session is busy"))?
            .map_err(js_error)
    }

    /// Both fields' text.
    pub fn texts(&self) -> Result<Vec<String>, JsValue> {
        self.with(|_, state| state.texts.iter().map(Signal::get).collect())
    }

    /// Key of the focused child, or empty.
    pub fn focused(&self) -> Result<String, JsValue> {
        self.with(|ui, state| {
            for key in ["first", "second"] {
                if ui.focused().is_some() && ui.focused() == ui.find(&state.root, &[key])? {
                    return Ok(key.to_owned());
                }
            }
            Ok(String::new())
        })
    }

    pub fn focus(&self, key: &str) -> Result<(), JsValue> {
        self.with(|ui, state| match ui.find(&state.root, &[key])? {
            Some(id) => ui.focus(&id),
            None => Err(RuntimeError::Unmounted),
        })?;
        self.0.request_frame();
        Ok(())
    }

    /// Center of a child in CSS pixels.
    pub fn center(&self, key: &str) -> Result<Vec<f32>, JsValue> {
        self.with(|ui, state| {
            let id = ui
                .find(&state.root, &[key])?
                .ok_or(RuntimeError::Unmounted)?;
            let [x, y, w, h] = ui.bounds(&id)?.ok_or(RuntimeError::Hidden)?.values();
            Ok(vec![x + w / 2.0, y + h / 2.0])
        })
    }

    pub fn log(&self) -> Result<Vec<String>, JsValue> {
        self.with(|_, state| Ok(state.log.borrow_mut().drain(..).collect()))
    }

    pub fn runs(&self) -> Result<u32, JsValue> {
        self.with(|_, state| Ok(state.runs.get()))
    }

    /// Makes the probe's `"update"` or `"paint"` fail, or neither.
    pub fn fail(&self, step: &str) -> Result<(), JsValue> {
        let failing = match step {
            "update" => Failing::Update,
            "paint" => Failing::Paint,
            _ => Failing::Nothing,
        };
        self.with(|_, state| state.failing.set(failing))
    }

    /// The probe's failed steps and finished paints, read without waking the host.
    pub fn paints(&self) -> Vec<u32> {
        self.1.get().to_vec()
    }

    /// Size of the last presented frame, read without waking the host.
    pub fn presented(&self) -> Vec<u32> {
        self.2.get().to_vec()
    }

    /// Counts ticks of a timer in `ticks`.
    pub fn start_ticks(&self) -> Result<(), JsValue> {
        self.with(|ui, state| {
            let ticks = state.ticks.clone();
            state.timer = Some(ui.start_interval(Duration::from_millis(50), move |_| {
                ticks.set(ticks.get() + 1);
                Ok(())
            })?);
            Ok(())
        })
    }

    pub fn ticks(&self) -> Result<u32, JsValue> {
        self.with(|_, state| Ok(state.ticks.get()))
    }

    /// Whether the runtime holds the J key down.
    pub fn holds_j(&self) -> Result<bool, JsValue> {
        self.with(|ui, _| Ok(ui.keyboard().is_pressed(KeyCode::KeyJ)))
    }

    /// Makes `on_frame` flush ahead of the host's clock.
    pub fn run_ahead(&self) -> Result<(), JsValue> {
        self.with(|_, state| {
            state.ahead = true;
            Ok(())
        })?;
        self.0.request_frame();
        Ok(())
    }

    pub fn sync_size(&self) {
        self.0.sync_size();
    }
}
