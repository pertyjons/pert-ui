//! Hidden `<textarea>` IME and virtual-keyboard bridge for `pert-ui-web`.
//!
//! Tracks the focused editable widget's `(WidgetId, session)` pair reported by
//! [`pert_ui::host::HostIntegration::text_input_state`], moves a visually
//! hidden `<textarea>` to the caret so browser IME candidate popups anchor at
//! the right spot, and routes `compositionstart`/`compositionupdate`/
//! `compositionend` and fallback `input` events into
//! [`HostIntegration::text_preedit_to`] and [`HostIntegration::text_input_to`].

use pert_ui::host::{HostIntegration, Runtime, TextPreedit, WidgetId};
use pert_ui::{RuntimeError, TextEditError, TextField};
use wasm_bindgen::JsCast;
use web_sys::{HtmlCanvasElement, HtmlTextAreaElement, Window};

/// Browser IME coordinator owned by one [`crate::WebSession`].
pub(crate) struct WebIme {
    input: Option<HtmlTextAreaElement>,
    target: Option<(WidgetId, u64)>,
    /// The editor and session the browser's composition started in; `None`
    /// once the tracked editor changed.
    composition: Option<(WidgetId, u64)>,
    pub(crate) composing: bool,
    /// Set while a [`FocusMove::Interrupt`] is being applied.
    interrupting: bool,
    /// The last `keydown`'s text, which the runtime already inserted or refused,
    /// until the DOM `input` event that repeats it on the hidden `<textarea>`.
    pub(crate) settled_text: Option<String>,
}

/// The DOM focus change [`WebIme::reconcile`] asks for, made by
/// `events::apply_focus_move` once no session borrow is held.
#[must_use = "the browser keeps its old focus and composition until this is applied"]
pub(crate) enum FocusMove {
    Keep,
    Focus(web_sys::HtmlElement),
    /// End the browser's composition, whose editor is no longer the tracked
    /// one, by moving focus from the hidden `<textarea>` to the canvas. Until
    /// [`WebIme::end_interruption`] the session ignores composition and input
    /// events, which the browser may send while it does so.
    Interrupt(HtmlCanvasElement, HtmlTextAreaElement),
}

impl WebIme {
    /// Creates an offscreen `<textarea>` mounted alongside `canvas` (or inside
    /// `document.body`) when a DOM document is available.
    pub(crate) fn new(window: &Window, canvas: &HtmlCanvasElement) -> Self {
        let input = create_hidden_textarea(window, canvas);
        Self {
            input,
            target: None,
            composition: None,
            composing: false,
            interrupting: false,
            settled_text: None,
        }
    }

    /// The hidden `<textarea>` element, if created.
    pub(crate) fn element(&self) -> Option<&HtmlTextAreaElement> {
        self.input.as_ref()
    }

    /// Whether the hidden `<textarea>` currently holds DOM focus.
    pub(crate) fn has_dom_focus(&self) -> bool {
        self.input
            .as_ref()
            .is_some_and(|input| is_active_element(input))
    }

    /// Synchronizes hidden `<textarea>` focus and caret placement with the
    /// runtime's current [`HostIntegration::text_input_state`].
    ///
    /// Returns the DOM focus change to make *outside* any held `RefCell` borrow
    /// so synchronous DOM focus/blur events cannot re-enter `SessionState`.
    /// It also ends a composition whose editor is no longer the tracked one.
    /// When an editor is active and the browser moved DOM focus onto `canvas`
    /// (for example on a click inside the same editor), focus is returned to
    /// the hidden `<textarea>` even when the editor session did not change.
    pub(crate) fn reconcile(&mut self, ui: &mut Runtime, canvas: &HtmlCanvasElement) -> FocusMove {
        if self.interrupting {
            return FocusMove::Keep;
        }
        let mut target = Self::reported(ui);
        let changed = target != self.target;
        if changed {
            if let Some((id, session)) = self.composition.take()
                && let Ok(empty) = TextPreedit::new("", None)
            {
                // Its flush can move focus once more.
                let _ = ui.text_preedit_to(&id, session, &empty);
                target = Self::reported(ui);
            }
            self.target = target;
            let composing = std::mem::take(&mut self.composing);
            if let Some(input) = &self.input {
                // Writing the value can end a composition at once, in an event
                // this session cannot receive now, so that waits as well.
                if composing && is_active_element(input) {
                    self.interrupting = true;
                    return FocusMove::Interrupt(canvas.clone(), input.clone());
                }
                input.set_value("");
            }
        }

        let Some(input) = &self.input else {
            return FocusMove::Keep;
        };
        let element: &web_sys::HtmlElement = if let Some((_, state)) = ui.text_input_state() {
            position_textarea(input, canvas, state.caret);
            // Re-focus the hidden textarea when DOM focus sits on the canvas
            // (e.g. clicking again inside an already-focused editor) or, for a
            // new target, nowhere. Another control of the page keeps it; the
            // editor gets it when focus returns to the canvas.
            if is_active_element(input)
                || !(is_active_element(canvas) || changed && nothing_active(canvas))
            {
                return FocusMove::Keep;
            }
            input
        } else if is_active_element(input) {
            canvas
        } else {
            return FocusMove::Keep;
        };
        FocusMove::Focus(element.clone())
    }

    /// Accepts browser events again after a [`FocusMove::Interrupt`]. The
    /// caller reconciles next, since focus may have moved meanwhile.
    pub(crate) fn end_interruption(&mut self) {
        self.interrupting = false;
        self.composing = false;
    }

    /// Marks the start of an IME composition session, which belongs to the
    /// editor tracked now for as long as it lasts.
    pub(crate) fn composition_start(&mut self, ui: &Runtime) {
        self.composing = true;
        self.composition = self.current_target(ui);
    }

    /// Updates the uncommitted IME preedit text in `ui`.
    pub(crate) fn composition_update(
        &mut self,
        ui: &mut Runtime,
        data: &str,
    ) -> Result<(), RuntimeError> {
        // Empty text does not end it: only `compositionend` does.
        let Some((id, session)) = &self.composition else {
            return Ok(());
        };
        ui.text_preedit_to(id, *session, &sanitized_preedit(data)?)?;
        Ok(())
    }

    /// Commits finished IME composition text into the editor it started in,
    /// and nowhere when that editor has lost focus or cancelled it.
    pub(crate) fn composition_end(
        &mut self,
        ui: &mut Runtime,
        data: &str,
    ) -> Result<(), RuntimeError> {
        if self.interrupting {
            return Ok(());
        }
        self.composing = false;
        if let Some(input) = &self.input {
            input.set_value("");
        }
        let Some((id, session)) = self.composition.take() else {
            return Ok(());
        };
        ui.text_preedit_to(&id, session, &TextPreedit::new("", None)?)?;
        if let Some(committed) = sanitized_commit(data) {
            ui.text_input_to(&id, session, &committed)?;
        }
        Ok(())
    }

    /// Handles fallback `input` events from mobile virtual keyboards or voice
    /// dictation, whose `keydown` carries no text. Some browsers
    /// report a composition's text once more after its end; `composed` marks
    /// that event, whose text `composition_end` has already handled.
    pub(crate) fn fallback_input(
        &mut self,
        ui: &mut Runtime,
        composed: bool,
    ) -> Result<(), RuntimeError> {
        if self.composing || self.interrupting {
            return Ok(());
        }
        let value = match &self.input {
            Some(input) => {
                let text = input.value();
                input.set_value("");
                text
            }
            None => return Ok(()),
        };
        let settled = self.settled_text.take();
        if composed || settled.is_some_and(|text| text == value) {
            return Ok(());
        }
        let Some((id, session)) = self.current_target(ui) else {
            return Ok(());
        };
        if let Some(committed) = sanitized_commit(&value) {
            ui.text_input_to(&id, session, &committed)?;
        }
        Ok(())
    }

    /// Cancels any active composition state (for example on blur).
    pub(crate) fn reset(&mut self) {
        self.composing = false;
        self.composition = None;
        self.settled_text = None;
        if let Some(input) = &self.input {
            input.set_value("");
        }
    }

    /// Removes the hidden `<textarea>` from the DOM.
    pub(crate) fn detach(&mut self) {
        if let Some(input) = self.input.take() {
            input.remove();
        }
    }

    /// The tracked editor and session while the runtime still reports them.
    fn current_target(&self, ui: &Runtime) -> Option<(WidgetId, u64)> {
        self.target
            .clone()
            .filter(|_| self.target == Self::reported(ui))
    }

    fn reported(ui: &Runtime) -> Option<(WidgetId, u64)> {
        ui.text_input_state().map(|(id, state)| (id, state.session))
    }
}

impl Drop for WebIme {
    fn drop(&mut self) {
        self.detach();
    }
}

fn create_hidden_textarea(
    window: &Window,
    canvas: &HtmlCanvasElement,
) -> Option<HtmlTextAreaElement> {
    let document = window.document()?;
    let element = document.create_element("textarea").ok()?;
    let textarea = element.dyn_into::<HtmlTextAreaElement>().ok()?;
    let _ = textarea.set_attribute("aria-hidden", "true");
    let _ = textarea.set_attribute("tabindex", "-1");
    let _ = textarea.set_attribute("autocomplete", "off");
    let _ = textarea.set_attribute("autocorrect", "off");
    let _ = textarea.set_attribute("autocapitalize", "off");
    let _ = textarea.set_attribute("spellcheck", "false");
    let _ = textarea.set_attribute(
        "style",
        "position:fixed;left:0;top:0;width:1px;height:1px;opacity:0;pointer-events:none;border:0;padding:0;margin:0;resize:none;overflow:hidden;z-index:-1;",
    );
    if let Some(parent) = canvas.parent_node() {
        let _ = parent.append_child(&textarea);
    } else if let Some(body) = document.body() {
        let _ = body.append_child(&textarea);
    }
    Some(textarea)
}

fn position_textarea(
    input: &HtmlTextAreaElement,
    canvas: &HtmlCanvasElement,
    caret: pert_ui::Rect,
) {
    let rect = canvas.get_bounding_client_rect();
    let [x, y, _, h] = caret.values();
    let left = rect.left() + f64::from(x);
    let top = rect.top() + f64::from(y);
    let height = f64::from(h).max(16.0);
    let style = input.style();
    let _ = style.set_property("left", &format!("{left:.1}px"));
    let _ = style.set_property("top", &format!("{top:.1}px"));
    let _ = style.set_property("height", &format!("{height:.1}px"));
}

pub(crate) fn is_active_element(element: &web_sys::Element) -> bool {
    active_element(element).is_some_and(|active| active.is_same_node(Some(element)))
}

/// Whether no element beside `element` has DOM focus.
fn nothing_active(element: &web_sys::Element) -> bool {
    // A shadow root reports none while the page around it has focus.
    active_element(element).is_none()
        && element
            .owner_document()
            .and_then(|document| document.active_element())
            .is_none_or(|active| active.tag_name().eq_ignore_ascii_case("body"))
        || active_element(element)
            .is_some_and(|active| active.tag_name().eq_ignore_ascii_case("body"))
}

/// The focused element of the document or shadow root `element` is in.
fn active_element(element: &web_sys::Element) -> Option<web_sys::Element> {
    js_sys::Reflect::get(&element.get_root_node(), &"activeElement".into())
        .ok()?
        .dyn_into()
        .ok()
}

fn sanitized_preedit(text: &str) -> Result<TextPreedit, RuntimeError> {
    let end = text.len();
    if TextField::check(text).is_ok()
        && let Ok(preedit) = TextPreedit::new(text, Some(end..end))
    {
        return Ok(preedit);
    }
    Ok(TextPreedit::new("", None)?)
}

fn sanitized_commit(text: &str) -> Option<String> {
    let cleaned: String = text.chars().filter(|c| !c.is_control()).collect();
    (!cleaned.is_empty() && cleaned.len() <= TextEditError::MAX_TEXT_BYTES).then_some(cleaned)
}
