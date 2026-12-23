//! DOM listeners and their translation into runtime input.

use crate::{
    WebAppError,
    dom::log_error,
    frame::{handle_resize, request_raf, schedule_if_needed},
    ime::{FocusMove, is_active_element},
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
        guards.push(add_listener::<DomPointerEvent>(
            &canvas_target,
            "pointerdown",
            move |event| {
                let Some(state) = weak.upgrade() else { return };
                on_pointer_button(&state, &canvas, &event, true);
            },
        )?);
    }

    // Pointer up
    {
        let weak = Rc::downgrade(state);
        let canvas = canvas.clone();
        guards.push(add_listener::<DomPointerEvent>(
            &canvas_target,
            "pointerup",
            move |event| {
                let Some(state) = weak.upgrade() else { return };
                on_pointer_button(&state, &canvas, &event, false);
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
                let Some(state) = weak.upgrade() else { return };
                if follows_pointer(&state, &event) {
                    on_pointer_leave(&state);
                }
            },
        )?);
    }

    // Pointer cancel aborts active gestures cleanly.
    {
        let weak = Rc::downgrade(state);
        guards.push(add_listener::<DomPointerEvent>(
            &canvas_target,
            "pointercancel",
            move |event| {
                let Some(state) = weak.upgrade() else { return };
                if follows_pointer(&state, &event) {
                    cancel_session_input(&state);
                }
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
                let Some(state) = weak.upgrade() else { return };
                if follows_pointer(&state, &event) && captured.replace(false) {
                    cancel_session_input(&state);
                }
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
    // Focus coming back restores the widget that had it.
    {
        let weak = Rc::downgrade(state);
        let canvas_node: web_sys::Node = canvas.clone().into();
        let ime_node: Option<web_sys::Node> = ime_input.map(|el| el.clone().into());
        for target in &key_targets {
            for (name, handle) in [
                (
                    "blur",
                    blur_session_focus::<S> as fn(&Rc<RefCell<SessionState<S>>>),
                ),
                ("focus", restore_session_focus::<S>),
            ] {
                let weak = weak.clone();
                let canvas_node = canvas_node.clone();
                let ime_node = ime_node.clone();
                guards.push(add_listener::<FocusEvent>(target, name, move |event| {
                    if let Some(related) = event.related_target()
                        && let Ok(other_node) = related.dyn_into::<web_sys::Node>()
                        && (other_node.is_same_node(Some(&canvas_node))
                            || ime_node
                                .as_ref()
                                .is_some_and(|ime| other_node.is_same_node(Some(ime))))
                    {
                        return;
                    }
                    let Some(state) = weak.upgrade() else { return };
                    handle(&state);
                })?);
            }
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
                let mut focused = false;
                if let Ok(mut session) = state.try_borrow_mut()
                    && !session.shutdown
                {
                    session.visible = visible;
                    if !visible {
                        // A hidden page gets no animation frame, and its timers
                        // follow the application's work only.
                        session.cancel_frame();
                        session.cancel_timeout();
                        session.release_focus();
                    }
                    if let Err(error) = session.runtime.set_window_visible(visible) {
                        log_error("set_window_visible", &error);
                    }
                    // The page may have had its focus back before this.
                    focused = visible
                        && document.has_focus().unwrap_or(false)
                        && (session.ime.has_dom_focus() || is_active_element(&session.canvas));
                    if visible && !focused {
                        session.runtime.forget_suspended_focus();
                    }
                }
                if visible {
                    if focused {
                        restore_session_focus(&state);
                    }
                    request_raf(&state);
                } else {
                    schedule_if_needed(&state);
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
        let now = session.runtime_now();
        if let Err(error) = session.runtime.flush_windows(now) {
            log_error("flush_windows (blur)", &error);
        }
        session.release_focus();
        session.sync_cursor();
    }
    schedule_if_needed(state);
}

/// Gives a widget back the focus it had when the page lost it.
fn restore_session_focus<S: 'static>(state: &Rc<RefCell<SessionState<S>>>) {
    let focus_move = {
        let Ok(mut session) = state.try_borrow_mut() else {
            return;
        };
        if session.shutdown || !session.visible {
            return;
        }
        if let Err(error) = session.restore_focus() {
            log_error("restore_focus", &error);
        }
        session.sync_ime()
    };
    apply_focus_move(state, focus_move);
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
        session.end_gesture();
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

/// Whether `event` is of the pointer the runtime follows: the one holding
/// buttons, else the primary one of any device.
fn follows_pointer<S>(state: &Rc<RefCell<SessionState<S>>>, event: &DomPointerEvent) -> bool {
    state
        .try_borrow()
        .is_ok_and(|session| match session.gesture {
            Some(pointer) => pointer == event.pointer_id(),
            None => event.is_primary(),
        })
}

fn on_pointer_move<S: 'static>(state: &Rc<RefCell<SessionState<S>>>, event: &DomPointerEvent) {
    if !follows_pointer(state, event) {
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
        // While one button is held, others change in `pointermove` events.
        if !deliver_buttons(&mut session, event, pos)
            && let Err(error) = session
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

/// Delivers the presses and releases since the last pointer event, found from
/// `buttons`, and returns whether there were any. Only the button the event
/// names counts as pressed: one pressed outside the canvas is not.
fn deliver_buttons<S>(session: &mut SessionState<S>, event: &DomPointerEvent, pos: Point) -> bool {
    let now = event.buttons();
    let released = session.held_buttons & !now;
    let pressed = button_bit(event.button()) & now & !session.held_buttons;
    session.held_buttons = (session.held_buttons & now) | pressed;
    // Capture lasts from the first press to the last release.
    let pointer = event.pointer_id();
    if session.held_buttons == 0 {
        // Clear before releasing so the resulting `lostpointercapture` event
        // is recognized as expected rather than an unexpected interruption.
        session.end_gesture();
        let _ = session.canvas.release_pointer_capture(pointer);
    } else if session.gesture.is_none() {
        session.gesture = Some(pointer);
        let captured = session.canvas.set_pointer_capture(pointer).is_ok();
        session.pointer_captured.set(captured);
    }
    for (bits, kind) in [
        (released, PointerKind::Release as fn(PointerButton) -> _),
        (pressed, PointerKind::Press),
    ] {
        for bit in (0..u16::BITS as u16).filter(|bit| bits & (1 << bit) != 0) {
            let button = match bit {
                0 => PointerButton::Primary,
                1 => PointerButton::Secondary,
                2 => PointerButton::Middle,
                3 => PointerButton::Back,
                4 => PointerButton::Forward,
                other => PointerButton::Other(other),
            };
            let input = PointerEvent::new(pos, kind(button));
            if let Err(error) = session.runtime.pointer_input(input) {
                log_error("pointer_input", &error);
            }
        }
    }
    released | pressed != 0
}

/// The `buttons` bit of a DOM `button` number, which orders the middle and
/// secondary buttons the other way; none for -1, no change.
fn button_bit(button: i16) -> u16 {
    let bit = match button {
        1 => 2,
        2 => 1,
        other => other,
    };
    u32::try_from(bit)
        .ok()
        .and_then(|bit| 1_u16.checked_shl(bit))
        .unwrap_or(0)
}

fn on_pointer_button<S: 'static>(
    state: &Rc<RefCell<SessionState<S>>>,
    canvas: &HtmlCanvasElement,
    event: &DomPointerEvent,
    pressed: bool,
) {
    if !follows_pointer(state, event) {
        return;
    }
    if pressed {
        // Focus moves outside the borrow. The press chooses what it focuses, so
        // the widget the page's focus loss left behind is not restored first.
        let ime_focused = state.try_borrow_mut().is_ok_and(|mut session| {
            let focused = session.ime.has_dom_focus();
            if !focused && !is_active_element(canvas) {
                session.restore_focus = None;
            }
            focused
        });
        if !ime_focused {
            let _ = canvas.focus();
        }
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
        deliver_buttons(&mut session, event, pos);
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

/// Tracks held keys and releases those whose `keyup` the browser never sent.
/// macOS browsers send none for a key released while Command is held, and no
/// browser does for one released outside the page.
fn release_unreported_keys<S>(session: &mut SessionState<S>, input: CommandKeyInput) {
    let command = matches!(input.physical, KeyCode::SuperLeft | KeyCode::SuperRight);
    let commands_end = session.is_mac
        && command
        && input.action == KeyAction::Release
        && !session.runtime.keyboard().modifiers().control;
    let (released, held) = std::mem::take(&mut session.held_keys)
        .into_iter()
        .partition::<Vec<_>, _>(|key| match input.action {
            // A held key repeats; a second press means it was released.
            KeyAction::Press => key.physical == input.physical,
            // Whether one held before Command still is cannot be known; ending
            // its action early is better than never.
            _ => commands_end && key.physical != input.physical && !is_modifier(key.physical),
        });
    session.held_keys = held;
    for key in released {
        // Cancelled input ended it already.
        if !session.runtime.keyboard().is_pressed(key.physical) {
            continue;
        }
        let release = CommandKeyInput {
            action: KeyAction::Release,
            ..key
        };
        if let Err(error) = session.runtime.command_key_input(release) {
            log_error("command_key_input (missing keyup)", &error);
        }
    }
    match input.action {
        KeyAction::Press => session.held_keys.push(input),
        KeyAction::Release => session
            .held_keys
            .retain(|key| key.physical != input.physical),
        KeyAction::Repeat => {}
    }
}

fn is_modifier(key: KeyCode) -> bool {
    matches!(
        key,
        KeyCode::ShiftLeft
            | KeyCode::ShiftRight
            | KeyCode::ControlLeft
            | KeyCode::ControlRight
            | KeyCode::AltLeft
            | KeyCode::AltRight
            | KeyCode::SuperLeft
            | KeyCode::SuperRight
            | KeyCode::CapsLock
    )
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
            session.pasted_key = true;
            return;
        }
        // The paste already pressed and released it.
        if event.code() == "KeyV" && std::mem::take(&mut session.pasted_key) && !pressed {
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
        release_unreported_keys(&mut session, input);
        session.ime.settled_text = (pressed
            && !session.ime.composing
            && !event.default_prevented()
            && keyboard::types_text(event, mods))
        .then(|| event.key());
        match session.runtime.command_key_input(input) {
            Ok(dispatch) => {
                if let Some(text) =
                    keyboard::admitted_text(&dispatch, pressed, session.ime.composing, event)
                    && let Err(error) = session.runtime.text_input(&text)
                {
                    log_error("text_input", &error);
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
    // `None` when the browser's clipboard is empty: text copied here may not
    // have been allowed there, so it stays.
    let pasted = event
        .clipboard_data()
        .filter(|data| data.types().length() > 0)
        .map(|data| {
            data.get_data("text/plain")
                .ok()
                .filter(|text| !text.is_empty())
        });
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
        release_unreported_keys(&mut session, press);
        if let Err(error) = session.runtime.command_key_input(press) {
            log_error("command_key_input (paste press)", &error);
        }
        release_unreported_keys(&mut session, release);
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
