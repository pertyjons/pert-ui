//! Hidden `<textarea>` IME and virtual-keyboard bridge for `pert-ui-web`.
//!
//! Tracks the focused editable widget's `(WidgetId, session)` pair reported by
//! [`pert_ui::host::HostIntegration::text_input_state`], moves a visually
//! hidden `<textarea>` to the caret so browser IME candidate popups anchor at
//! the right spot, and routes `compositionstart`/`compositionupdate`/
//! `compositionend` and fallback `input` events into [`Runtime::text_preedit`]
//! and [`Runtime::text_input`].

use pert_ui::host::{HostIntegration, Runtime, TextPreedit, WidgetId};
use pert_ui::{RuntimeError, TextEditError, TextField};
use wasm_bindgen::JsCast;
use web_sys::{HtmlCanvasElement, HtmlTextAreaElement, Window};

/// Browser IME coordinator owned by one [`crate::WebSession`].
pub(crate) struct WebIme {
    input: Option<HtmlTextAreaElement>,
    target: Option<(WidgetId, u64)>,
    pub(crate) composing: bool,
    /// Set when `keydown` already delivered committed text on this turn so a
    /// subsequent DOM `input` event on the hidden `<textarea>` does not insert
    /// the same character twice.
    pub(crate) keydown_delivered_text: bool,
}

impl WebIme {
    /// Creates an offscreen `<textarea>` mounted alongside `canvas` (or inside
    /// `document.body`) when a DOM document is available.
    pub(crate) fn new(window: &Window, canvas: &HtmlCanvasElement) -> Self {
        let input = create_hidden_textarea(window, canvas);
        Self {
            input,
            target: None,
            composing: false,
            keydown_delivered_text: false,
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
    /// Returns a DOM element to focus *outside* any held `RefCell` borrow so
    /// synchronous DOM focus/blur events cannot re-enter `SessionState`.
    /// When an editor is active and the browser moved DOM focus onto `canvas`
    /// (for example on a click inside the same editor), focus is returned to
    /// the hidden `<textarea>` even when the editor session did not change.
    pub(crate) fn reconcile(
        &mut self,
        ui: &mut Runtime,
        canvas: &HtmlCanvasElement,
    ) -> Option<web_sys::HtmlElement> {
        let next_target = ui.text_input_state().map(|(id, state)| (id, state.session));
        let changed = next_target != self.target;

        if changed {
            if self.composing {
                self.composing = false;
                if let Ok(empty) = TextPreedit::new("", None) {
                    let _ = ui.text_preedit(&empty);
                }
            }
            if let Some(input) = &self.input {
                input.set_value("");
            }
            self.target = next_target;
        }

        if let Some((_, state)) = ui.text_input_state() {
            if let Some(input) = &self.input {
                position_textarea(input, canvas, state.caret);
                // Re-focus the hidden textarea whenever the target changed OR
                // when DOM focus sits on the canvas (e.g. clicking again inside
                // an already-focused editor), without stealing focus from
                // unrelated controls outside the app.
                if (changed || is_active_element(canvas)) && !is_active_element(input) {
                    return input.clone().dyn_into::<web_sys::HtmlElement>().ok();
                }
            }
        } else if changed
            && let Some(input) = &self.input
            && is_active_element(input)
        {
            return canvas.clone().dyn_into::<web_sys::HtmlElement>().ok();
        }
        None
    }

    /// Marks the start of an IME composition session.
    pub(crate) fn composition_start(&mut self, ui: &Runtime) {
        if self.target_matches(ui) {
            self.composing = true;
        }
    }

    /// Updates the uncommitted IME preedit text in `ui`.
    pub(crate) fn composition_update(
        &mut self,
        ui: &mut Runtime,
        data: &str,
    ) -> Result<(), RuntimeError> {
        if !self.target_matches(ui) {
            return Ok(());
        }
        self.composing = !data.is_empty();
        let preedit = sanitized_preedit(data)?;
        ui.text_preedit(&preedit)
    }

    /// Commits finished IME composition text into `ui`.
    pub(crate) fn composition_end(
        &mut self,
        ui: &mut Runtime,
        data: &str,
    ) -> Result<(), RuntimeError> {
        let was_composing = self.composing;
        self.composing = false;
        if let Some(input) = &self.input {
            input.set_value("");
        }
        if !self.target_matches(ui) {
            if was_composing && let Ok(empty) = TextPreedit::new("", None) {
                let _ = ui.text_preedit(&empty);
            }
            return Ok(());
        }
        if let Ok(empty) = TextPreedit::new("", None) {
            ui.text_preedit(&empty)?;
        }
        if let Some(committed) = sanitized_commit(data) {
            ui.text_input(&committed)?;
        }
        Ok(())
    }

    /// Handles fallback `input` events from mobile virtual keyboards or voice
    /// dictation when `keydown` did not already insert the text.
    pub(crate) fn fallback_input(&mut self, ui: &mut Runtime) -> Result<(), RuntimeError> {
        if self.composing {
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
        if self.keydown_delivered_text {
            self.keydown_delivered_text = false;
            return Ok(());
        }
        if !self.target_matches(ui) {
            return Ok(());
        }
        if let Some(committed) = sanitized_commit(&value) {
            ui.text_input(&committed)?;
        }
        Ok(())
    }

    /// Cancels any active composition state (for example on blur).
    pub(crate) fn reset(&mut self) {
        self.composing = false;
        self.keydown_delivered_text = false;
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

    fn target_matches(&self, ui: &Runtime) -> bool {
        let current = ui.text_input_state().map(|(id, state)| (id, state.session));
        self.target.is_some() && self.target == current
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

fn is_active_element(element: &web_sys::Element) -> bool {
    let Some(window) = web_sys::window() else {
        return false;
    };
    let Some(document) = window.document() else {
        return false;
    };
    document
        .active_element()
        .is_some_and(|active| active.is_same_node(Some(element)))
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
