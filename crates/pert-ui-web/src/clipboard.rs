//! Browser clipboard adapter for [`pert_ui::host::Clipboard`].
//!
//! Browser clipboard reads are asynchronous and permission-gated, whereas
//! `pert-ui`'s `Clipboard` contract is synchronous. This adapter keeps an
//! in-memory buffer so copy, cut and paste inside the UI always succeed,
//! mirrors writes to `navigator.clipboard.writeText` on a best-effort basis,
//! and accepts external text pushed from DOM `paste` events via
//! [`Self::set_from_paste`].

use pert_ui::host::{Clipboard, ClipboardError};
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::{JsFuture, spawn_local};

/// In-memory clipboard with DOM `paste` ingestion and best-effort browser
/// clipboard write mirroring.
#[derive(Clone, Debug, Default)]
pub(crate) struct WebClipboard {
    text: Rc<RefCell<Option<String>>>,
}

impl WebClipboard {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Replaces the buffered clipboard text with plain text received from a
    /// browser `paste` event so the runtime's synchronous `read_text` sees
    /// external clipboard contents, or with none when the pasted item has no
    /// text.
    pub(crate) fn set_from_paste(&self, text: Option<String>) {
        *self.text.borrow_mut() = text;
    }
}

impl Clipboard for WebClipboard {
    fn read_text(&mut self) -> Result<String, ClipboardError> {
        self.text.borrow().clone().ok_or(ClipboardError::NoText)
    }

    fn write_text(&mut self, text: &str) -> Result<(), ClipboardError> {
        *self.text.borrow_mut() = Some(text.to_owned());
        try_write_browser_clipboard(text);
        Ok(())
    }
}

fn try_write_browser_clipboard(text: &str) {
    let Some(window) = web_sys::window() else {
        return;
    };
    let navigator = window.navigator();
    let Ok(clipboard) = js_sys::Reflect::get(&navigator, &"clipboard".into()) else {
        return;
    };
    if clipboard.is_undefined() || clipboard.is_null() {
        return;
    }
    let Ok(write_fn) = js_sys::Reflect::get(&clipboard, &"writeText".into()) else {
        return;
    };
    if let Ok(function) = write_fn.dyn_into::<js_sys::Function>()
        && let Ok(result) = function.call1(&clipboard, &JsValue::from_str(text))
        && let Ok(promise) = result.dyn_into::<js_sys::Promise>()
    {
        // Await the promise on a local microtask so permission/focus
        // rejections never surface as an unhandled Promise rejection.
        spawn_local(async move {
            let _ = JsFuture::from(promise).await;
        });
    }
}
