//! DOM listeners and their translation into runtime input.

use crate::{
    WebAppError,
    dom::log_error,
    frame::{handle_resize, request_raf, schedule_if_needed},
    ime::FocusMove,
    keyboard,
    session::SessionState,
};
use pert_ui::host::{
    CommandKey, CommandKeyInput, HostIntegration, KeyAction, KeyCode, Modifiers, Point,
    PointerButton, PointerEvent, PointerKind,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use wasm_bindgen::{JsCast, closure::Closure};
use web_sys::{
    ClipboardEvent, CompositionEvent, EventTarget, FocusEvent, HtmlCanvasElement, InputEvent,
    KeyboardEvent, PointerEvent as DomPointerEvent, WheelEvent,
};

/// Owns one DOM event listener and removes it when dropped.
pub(crate) struct ListenerGuard {
    target: EventTarget,
    event_type: &'static str,
    _drop_handle: Box<dyn std::any::Any>,
    function: js_sys::Function,
}

impl Drop for ListenerGuard {
    fn drop(&mut self) {
        let _ = self
            .target
            .remove_event_listener_with_callback(self.event_type, &self.function);
    }
}

fn add_listener<E>(
    target: &EventTarget,
    event_type: &'static str,
    mut handler: impl FnMut(E) + 'static,
) -> Result<ListenerGuard, WebAppError>
where
    E: wasm_bindgen::convert::FromWasmAbi + 'static,
{
    let closure = Closure::wrap(Box::new(move |event: E| handler(event)) as Box<dyn FnMut(E)>);
    let function: js_sys::Function = closure.as_ref().unchecked_ref::<js_sys::Function>().clone();
    target
        .add_event_listener_with_callback(event_type, &function)
        .map_err(|error| {
            WebAppError::Environment(format!("failed to attach {event_type}: {error:?}"))
        })?;
    Ok(ListenerGuard {
        target: target.clone(),
        event_type,
        _drop_handle: Box::new(closure),
        function,
    })
}

pub(crate) fn attach_listeners<S: 'static>(
    canvas: &HtmlCanvasElement,
    ime_input: Option<&web_sys::HtmlTextAreaElement>,
    window: &web_sys::Window,
    pointer_captured: &Rc<Cell<bool>>,
    state: &Rc<RefCell<SessionState<S>>>,
) -> Result<Vec<ListenerGuard>, WebAppError> {
    let canvas_target: EventTarget = canvas.clone().into();
    let window_target: EventTarget = window.clone().into();
    let mut guards = Vec::new();

    // Pointer move
    {
        let weak = Rc::downgrade(state);
        guards.push(add_listener::<DomPointerEvent>(
            &canvas_target,
            "pointermove",
            move |event| {
                let Some(state) = weak.upgrade() else { return };
                on_pointer_move(&state, &event);
            },
        )?);
    }

    // Pointer down
    {
        let weak = Rc::downgrade(state);
        let canvas = canvas.clone();
        let captured = pointer_captured.clone();
        guards.push(add_listener::<DomPointerEvent>(
            &canvas_target,
            "pointerdown",
            move |event| {
                let Some(state) = weak.upgrade() else { return };
                on_pointer_button(&state, &canvas, &captured, &event, true);
            },
        )?);
    }

    // Pointer up
    {
        let weak = Rc::downgrade(state);
        let canvas = canvas.clone();
        let captured = pointer_captured.clone();
        guards.push(add_listener::<DomPointerEvent>(
            &canvas_target,
            "pointerup",
            move |event| {
                let Some(state) = weak.upgrade() else { return };
                on_pointer_button(&state, &canvas, &captured, &event, false);
            },
        )?);
    }

    // Pointer leave
    {
        let weak = Rc::downgrade(state);
        guards.push(add_listener::<DomPointerEvent>(
            &canvas_target,
            "pointerleave",
            move |event| {
                if !event.is_primary() {
                    return;
                }
                let Some(state) = weak.upgrade() else { return };
                on_pointer_leave(&state);
            },
        )?);
    }

    // Pointer cancel aborts active gestures cleanly.
    {
        let weak = Rc::downgrade(state);
        let captured = pointer_captured.clone();
        guards.push(add_listener::<DomPointerEvent>(
            &canvas_target,
            "pointercancel",
            move |event| {
                if !event.is_primary() {
                    return;
                }
                captured.set(false);
                let Some(state) = weak.upgrade() else { return };
                cancel_session_input(&state);
            },
        )?);
    }

    // Browsers emit `lostpointercapture` after every normal `pointerup`
    // release; only cancel runtime input on UNEXPECTED capture loss while a
    // drag/press is still active.
    {
        let weak = Rc::downgrade(state);
        let captured = pointer_captured.clone();
        guards.push(add_listener::<DomPointerEvent>(
            &canvas_target,
            "lostpointercapture",
            move |event| {
                if !event.is_primary() {
                    return;
                }
                if !captured.replace(false) {
                    return;
                }
                let Some(state) = weak.upgrade() else { return };
                cancel_session_input(&state);
            },
        )?);
    }

    // Suppress browser context menu on right-click so pert-ui menus open.
    {
        guards.push(add_listener::<web_sys::MouseEvent>(
            &canvas_target,
            "contextmenu",
            move |event| {
                event.prevent_default();
            },
        )?);
    }

    // Mouse wheel / trackpad scroll & Ctrl+wheel zoom
    {
        let weak = Rc::downgrade(state);
        guards.push(add_listener::<WheelEvent>(
            &canvas_target,
            "wheel",
            move |event| {
                let Some(state) = weak.upgrade() else { return };
                on_wheel(&state, &event);
            },
        )?);
    }

    // Keyboard events on canvas AND on the hidden IME textarea so shortcuts and
    // navigation work regardless of which element currently holds DOM focus.
    let mut key_targets = vec![canvas_target.clone()];
    if let Some(input) = ime_input {
        key_targets.push(input.clone().into());
    }
    for target in &key_targets {
        let weak_down = Rc::downgrade(state);
        guards.push(add_listener::<KeyboardEvent>(
            target,
            "keydown",
            move |event| {
                let Some(state) = weak_down.upgrade() else {
                    return;
                };
                on_key(&state, &event, true);
            },
        )?);
        let weak_up = Rc::downgrade(state);
        guards.push(add_listener::<KeyboardEvent>(
            target,
            "keyup",
            move |event| {
                let Some(state) = weak_up.upgrade() else {
                    return;
                };
                on_key(&state, &event, false);
            },
        )?);
    }

    // External clipboard paste via browser `paste` event on window when focus
    // is inside the canvas or hidden IME textarea.
    {
        let weak = Rc::downgrade(state);
        let canvas_node: web_sys::Node = canvas.clone().into();
        let ime_node: Option<web_sys::Node> = ime_input.map(|el| el.clone().into());
        guards.push(add_listener::<ClipboardEvent>(
            &window_target,
            "paste",
            move |event| {
                let Some(state) = weak.upgrade() else { return };
                on_paste(&state, &canvas_node, ime_node.as_ref(), &event);
            },
        )?);
    }

    // Hidden IME textarea composition and mobile fallback input listeners.
    if let Some(input) = ime_input {
        let ime_target: EventTarget = input.clone().into();
        {
            let weak = Rc::downgrade(state);
            guards.push(add_listener::<CompositionEvent>(
                &ime_target,
                "compositionstart",
                move |_event| {
                    let Some(state) = weak.upgrade() else { return };
                    on_composition_start(&state);
                },
            )?);
        }
        {
            let weak = Rc::downgrade(state);
            guards.push(add_listener::<CompositionEvent>(
                &ime_target,
                "compositionupdate",
                move |event| {
                    let Some(state) = weak.upgrade() else { return };
                    on_composition_update(&state, &event.data().unwrap_or_default());
                },
            )?);
        }
        {
            let weak = Rc::downgrade(state);
            guards.push(add_listener::<CompositionEvent>(
                &ime_target,
                "compositionend",
                move |event| {
                    let Some(state) = weak.upgrade() else { return };
                    on_composition_end(&state, &event.data().unwrap_or_default());
                },
            )?);
        }
        {
            let weak = Rc::downgrade(state);
            guards.push(add_listener::<InputEvent>(
                &ime_target,
                "input",
                move |event| {
                    let Some(state) = weak.upgrade() else { return };
                    let composed = matches!(
                        event.input_type().as_str(),
                        "insertCompositionText" | "insertFromComposition"
                    );
                    on_ime_fallback_input(&state, composed);
                },
            )?);
        }
    }

    // Focus leaving both canvas and hidden IME textarea (or window blur) runs
    // the runtime's normal focus-loss path (`clear_focus`) so editors invoke
    // `focus_lost` and save drafts, while ignoring internal canvas <-> IME hops.
    {
        let weak = Rc::downgrade(state);
        let canvas_node: web_sys::Node = canvas.clone().into();
        let ime_node: Option<web_sys::Node> = ime_input.map(|el| el.clone().into());
        for target in &key_targets {
            let weak = weak.clone();
            let canvas_node = canvas_node.clone();
            let ime_node = ime_node.clone();
            guards.push(add_listener::<FocusEvent>(target, "blur", move |event| {
                if let Some(related) = event.related_target()
                    && let Ok(next_node) = related.dyn_into::<web_sys::Node>()
                    && (next_node.is_same_node(Some(&canvas_node))
                        || ime_node
                            .as_ref()
                            .is_some_and(|ime| next_node.is_same_node(Some(ime))))
                {
                    return;
                }
                let Some(state) = weak.upgrade() else { return };
                blur_session_focus(&state);
            })?);
        }
    }
    {
        let weak = Rc::downgrade(state);
        guards.push(add_listener::<FocusEvent>(
            &window_target,
            "blur",
            move |_event| {
                let Some(state) = weak.upgrade() else { return };
                blur_session_focus(&state);
            },
        )?);
    }

    // Window resize
    {
        let weak = Rc::downgrade(state);
        guards.push(add_listener::<web_sys::Event>(
            &window_target,
            "resize",
            move |_event| {
                let Some(state) = weak.upgrade() else { return };
                handle_resize(&state);
            },
        )?);
    }

    // Tab visibility changes pause and resume presentation work
    if let Some(document) = window.document() {
        let doc_target: EventTarget = document.clone().into();
        let weak = Rc::downgrade(state);
        guards.push(add_listener::<web_sys::Event>(
            &doc_target,
            "visibilitychange",
            move |_event| {
                let Some(state) = weak.upgrade() else { return };
                let visible = !document.hidden();
                if let Ok(mut session) = state.try_borrow_mut()
                    && !session.shutdown
                {
                    session.visible = visible;
                    if let Err(error) = session.runtime.set_window_visible(visible) {
                        log_error("set_window_visible", &error);
                    }
                }
                if visible {
                    request_raf(&state);
                }
            },
        )?);
    }

    Ok(guards)
}

/// Makes the DOM focus change `reconcile` asked for. The caller must hold no
/// session borrow, because the browser sends focus and composition events
/// from within it.
pub(crate) fn apply_focus_move<S: 'static>(
    state: &Rc<RefCell<SessionState<S>>>,
    focus_move: FocusMove,
) {
    let mut focus_move = focus_move;
    if let FocusMove::Interrupt(canvas, input) = &focus_move {
        // The canvas takes the focus, since a blur to outside the session
        // would end the runtime's own focus.
        let _ = canvas.focus();
        input.set_value("");
        let Ok(mut session) = state.try_borrow_mut() else {
            return;
        };
        session.ime.end_interruption();
        if session.shutdown {
            return;
        }
        let next = session.sync_ime();
        drop(session);
        focus_move = next;
    }
    if let FocusMove::Focus(element) = focus_move {
        let _ = element.focus();
    }
}

fn blur_session_focus<S: 'static>(state: &Rc<RefCell<SessionState<S>>>) {
    {
        let Ok(mut session) = state.try_borrow_mut() else {
            return;
        };
        if session.shutdown {
            return;
        }
        session.ime.reset();
        session.pointer_captured.set(false);
        let now = session.runtime_now();
        if let Err(error) = session.runtime.flush_windows(now) {
            log_error("flush_windows (blur)", &error);
        }
        session.runtime.clear_focus();
        session.sync_cursor();
    }
    schedule_if_needed(state);
}

fn cancel_session_input<S: 'static>(state: &Rc<RefCell<SessionState<S>>>) {
    {
        let Ok(mut session) = state.try_borrow_mut() else {
            return;
        };
        if session.shutdown {
            return;
        }
        session.ime.reset();
        if let Err(error) = session.runtime.cancel_input() {
            log_error("cancel_input", &error);
        }
        session.sync_cursor();
    }
    schedule_if_needed(state);
}

fn pointer_position(canvas: &HtmlCanvasElement, event: &web_sys::MouseEvent) -> Option<Point> {
    let rect = canvas.get_bounding_client_rect();
    let x = (f64::from(event.client_x()) - rect.left()) as f32;
    let y = (f64::from(event.client_y()) - rect.top()) as f32;
    Point::new(x, y).ok()
}

fn on_pointer_move<S: 'static>(state: &Rc<RefCell<SessionState<S>>>, event: &DomPointerEvent) {
    if !event.is_primary() {
        return;
    }
    let focus_target = {
        let Ok(mut session) = state.try_borrow_mut() else {
            return;
        };
        if session.shutdown {
            return;
        }
        let now = session.runtime_now();
        if let Err(error) = session.runtime.flush_windows(now) {
            log_error("flush_windows (pointermove)", &error);
        }
        let is_mac = session.is_mac;
        let mouse: &web_sys::MouseEvent = event.as_ref();
        if let Err(error) = session
            .runtime
            .native_modifiers(keyboard::pointer_modifiers(mouse, is_mac))
        {
            log_error("native_modifiers", &error);
        }
        let Some(pos) = pointer_position(&session.canvas, mouse) else {
            return;
        };
        session.last_pointer = pos;
        if let Err(error) = session
            .runtime
            .pointer_input(PointerEvent::new(pos, PointerKind::Move))
        {
            log_error("pointer_input (move)", &error);
        }
        session.sync_cursor();
        session.sync_ime()
    };
    apply_focus_move(state, focus_target);
    schedule_if_needed(state);
}

fn on_pointer_button<S: 'static>(
    state: &Rc<RefCell<SessionState<S>>>,
    canvas: &HtmlCanvasElement,
    pointer_captured: &Rc<Cell<bool>>,
    event: &DomPointerEvent,
    pressed: bool,
) {
    if !event.is_primary() {
        return;
    }
    // Check whether the hidden IME textarea currently owns DOM focus without
    // holding a mutable borrow across DOM focus/capture calls.
    let ime_focused = state
        .try_borrow()
        .is_ok_and(|session| session.ime.has_dom_focus());
    if pressed {
        if !ime_focused {
            let _ = canvas.focus();
        }
        if canvas.set_pointer_capture(event.pointer_id()).is_ok() {
            pointer_captured.set(true);
        }
    } else if event.buttons() == 0 {
        // Clear before releasing so the resulting `lostpointercapture` event
        // is recognized as expected rather than an unexpected interruption.
        pointer_captured.set(false);
        let _ = canvas.release_pointer_capture(event.pointer_id());
    }
    let focus_target = {
        let Ok(mut session) = state.try_borrow_mut() else {
            return;
        };
        if session.shutdown {
            return;
        }
        let now = session.runtime_now();
        if let Err(error) = session.runtime.flush_windows(now) {
            log_error("flush_windows (pointerbutton)", &error);
        }
        let is_mac = session.is_mac;
        let mouse: &web_sys::MouseEvent = event.as_ref();
        if let Err(error) = session
            .runtime
            .native_modifiers(keyboard::pointer_modifiers(mouse, is_mac))
        {
            log_error("native_modifiers", &error);
        }
        let pos = pointer_position(&session.canvas, mouse).unwrap_or(session.last_pointer);
        session.last_pointer = pos;
        let button = match mouse.button() {
            0 => PointerButton::Primary,
            1 => PointerButton::Middle,
            2 => PointerButton::Secondary,
            3 => PointerButton::Back,
            4 => PointerButton::Forward,
            other => PointerButton::Other(other.max(0) as u16),
        };
        let kind = if pressed {
            PointerKind::Press(button)
        } else {
            PointerKind::Release(button)
        };
        if let Err(error) = session.runtime.pointer_input(PointerEvent::new(pos, kind)) {
            log_error("pointer_input", &error);
        }
        session.sync_cursor();
        session.sync_ime()
    };
    apply_focus_move(state, focus_target);
    schedule_if_needed(state);
}

fn on_pointer_leave<S: 'static>(state: &Rc<RefCell<SessionState<S>>>) {
    {
        let Ok(mut session) = state.try_borrow_mut() else {
            return;
        };
        if session.shutdown {
            return;
        }
        let now = session.runtime_now();
        if let Err(error) = session.runtime.flush_windows(now) {
            log_error("flush_windows (pointerleave)", &error);
        }
        let pos = session.last_pointer;
        if let Err(error) = session
            .runtime
            .pointer_input(PointerEvent::new(pos, PointerKind::Leave))
        {
            log_error("pointer_input (leave)", &error);
        }
        session.sync_cursor();
    }
    schedule_if_needed(state);
}

fn on_wheel<S: 'static>(state: &Rc<RefCell<SessionState<S>>>, event: &WheelEvent) {
    event.prevent_default();
    {
        let Ok(mut session) = state.try_borrow_mut() else {
            return;
        };
        if session.shutdown {
            return;
        }
        let now = session.runtime_now();
        if let Err(error) = session.runtime.flush_windows(now) {
            log_error("flush_windows (wheel)", &error);
        }
        let is_mac = session.is_mac;
        let mouse: &web_sys::MouseEvent = event.as_ref();
        if let Err(error) = session
            .runtime
            .native_modifiers(keyboard::pointer_modifiers(mouse, is_mac))
        {
            log_error("native_modifiers", &error);
        }
        let pos = pointer_position(&session.canvas, mouse).unwrap_or(session.last_pointer);
        session.last_pointer = pos;
        let factor = match event.delta_mode() {
            1 => 40.0,
            2 => 400.0,
            _ => 1.0,
        };
        let dx = (event.delta_x() * factor) as f32;
        let dy = (event.delta_y() * factor) as f32;
        if let Ok(delta) = Point::new(dx, dy)
            && let Err(error) = session
                .runtime
                .pointer_input(PointerEvent::new(pos, PointerKind::Scroll(delta)))
        {
            log_error("pointer_input (scroll)", &error);
        }
        session.sync_cursor();
    }
    schedule_if_needed(state);
}

fn on_key<S: 'static>(state: &Rc<RefCell<SessionState<S>>>, event: &KeyboardEvent, pressed: bool) {
    let focus_target = {
        let Ok(mut session) = state.try_borrow_mut() else {
            return;
        };
        if session.shutdown {
            return;
        }
        let is_mac = session.is_mac;
        // Let the browser's `paste` event handle Primary+V so external system
        // clipboard contents are loaded into `WebClipboard` before dispatch.
        if pressed && !session.ime.composing && keyboard::is_primary_paste(event, is_mac) {
            return;
        }
        if pressed && !session.ime.composing && keyboard::should_prevent_default(event, is_mac) {
            event.prevent_default();
        }
        let now = session.runtime_now();
        if let Err(error) = session.runtime.flush_windows(now) {
            log_error("flush_windows (key)", &error);
        }
        let mods = keyboard::modifiers(event, is_mac);
        if let Err(error) = session.runtime.native_modifiers(mods) {
            log_error("native_modifiers", &error);
        }
        let action = if pressed {
            if event.repeat() {
                KeyAction::Repeat
            } else {
                KeyAction::Press
            }
        } else {
            KeyAction::Release
        };
        let input = keyboard::command_input(event, action, mods, session.ime.composing);
        session.ime.keydown_delivered_text = false;
        match session.runtime.command_key_input(input) {
            Ok(dispatch) => {
                if let Some(text) =
                    keyboard::admitted_text(&dispatch, pressed, session.ime.composing, event)
                {
                    session.ime.keydown_delivered_text = true;
                    if let Err(error) = session.runtime.text_input(&text) {
                        log_error("text_input", &error);
                    }
                }
            }
            Err(error) => log_error("command_key_input", &error),
        }
        session.sync_cursor();
        session.sync_ime()
    };
    apply_focus_move(state, focus_target);
    schedule_if_needed(state);
}

fn on_paste<S: 'static>(
    state: &Rc<RefCell<SessionState<S>>>,
    canvas_node: &web_sys::Node,
    ime_node: Option<&web_sys::Node>,
    event: &ClipboardEvent,
) {
    // Only intercept paste when DOM focus belongs to this web session.
    let active_in_session = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.active_element())
        .is_some_and(|active| {
            active.is_same_node(Some(canvas_node))
                || ime_node.is_some_and(|ime| active.is_same_node(Some(ime)))
        });
    if !active_in_session {
        return;
    }
    event.prevent_default();
    let pasted = event
        .clipboard_data()
        .and_then(|data| data.get_data("text/plain").ok())
        .filter(|text| !text.is_empty());
    let focus_target = {
        let Ok(mut session) = state.try_borrow_mut() else {
            return;
        };
        if session.shutdown {
            return;
        }
        if let Some(text) = pasted {
            session.clipboard.set_from_paste(text);
        }
        let now = session.runtime_now();
        if let Err(error) = session.runtime.flush_windows(now) {
            log_error("flush_windows (paste)", &error);
        }
        // Synthesize `Primary+V` press+release so every focused widget
        // (TextField, TextArea, Document, Table, etc.) runs its own paste path.
        let prev_mods = session.runtime.keyboard().modifiers();
        let paste_mods = Modifiers {
            control: true,
            ..Modifiers::default()
        };
        if let Err(error) = session.runtime.native_modifiers(paste_mods) {
            log_error("native_modifiers (paste)", &error);
        }
        let press = CommandKeyInput {
            physical: KeyCode::KeyV,
            action: KeyAction::Press,
            base: Some(CommandKey::Character('v')),
            logical: Some(CommandKey::Character('v')),
            has_text: false,
            composing: false,
        };
        let release = CommandKeyInput {
            action: KeyAction::Release,
            ..press
        };
        if let Err(error) = session.runtime.command_key_input(press) {
            log_error("command_key_input (paste press)", &error);
        }
        if let Err(error) = session.runtime.command_key_input(release) {
            log_error("command_key_input (paste release)", &error);
        }
        if let Err(error) = session.runtime.native_modifiers(prev_mods) {
            log_error("native_modifiers (paste restore)", &error);
        }
        session.sync_cursor();
        session.sync_ime()
    };
    apply_focus_move(state, focus_target);
    schedule_if_needed(state);
}

fn on_composition_start<S: 'static>(state: &Rc<RefCell<SessionState<S>>>) {
    if let Ok(mut session) = state.try_borrow_mut()
        && !session.shutdown
    {
        let SessionState { runtime, ime, .. } = &mut *session;
        ime.composition_start(runtime);
    }
}

fn on_composition_update<S: 'static>(state: &Rc<RefCell<SessionState<S>>>, data: &str) {
    {
        let Ok(mut session) = state.try_borrow_mut() else {
            return;
        };
        if session.shutdown {
            return;
        }
        let now = session.runtime_now();
        if let Err(error) = session.runtime.flush_windows(now) {
            log_error("flush_windows (compositionupdate)", &error);
        }
        let SessionState { runtime, ime, .. } = &mut *session;
        if let Err(error) = ime.composition_update(runtime, data) {
            log_error("ime.composition_update", &error);
        }
    }
    schedule_if_needed(state);
}

fn on_composition_end<S: 'static>(state: &Rc<RefCell<SessionState<S>>>, data: &str) {
    let focus_target = {
        let Ok(mut session) = state.try_borrow_mut() else {
            return;
        };
        if session.shutdown {
            return;
        }
        let now = session.runtime_now();
        if let Err(error) = session.runtime.flush_windows(now) {
            log_error("flush_windows (compositionend)", &error);
        }
        let SessionState { runtime, ime, .. } = &mut *session;
        if let Err(error) = ime.composition_end(runtime, data) {
            log_error("ime.composition_end", &error);
        }
        session.sync_ime()
    };
    apply_focus_move(state, focus_target);
    schedule_if_needed(state);
}

fn on_ime_fallback_input<S: 'static>(state: &Rc<RefCell<SessionState<S>>>, composed: bool) {
    let focus_target = {
        let Ok(mut session) = state.try_borrow_mut() else {
            return;
        };
        if session.shutdown {
            return;
        }
        let now = session.runtime_now();
        if let Err(error) = session.runtime.flush_windows(now) {
            log_error("flush_windows (input)", &error);
        }
        let SessionState { runtime, ime, .. } = &mut *session;
        if let Err(error) = ime.fallback_input(runtime, composed) {
            log_error("ime.fallback_input", &error);
        }
        session.sync_ime()
    };
    apply_focus_move(state, focus_target);
    schedule_if_needed(state);
}
