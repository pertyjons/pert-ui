//! Focus/session correlation for untagged native IME event streams.
use crate::host::HostIntegration;
use crate::{Runtime, RuntimeError, TextEditError, TextField, TextPreedit, WidgetId};
use winit::event::Ime;

#[derive(Default)]
pub(super) struct NativeIme {
    target: Option<(WidgetId, u64)>,
    enabled: bool,
    pub(super) composing: bool,
}
impl NativeIme {
    fn target(ui: &Runtime) -> Option<(WidgetId, u64)> {
        ui.text_input_state().map(|(id, state)| (id, state.session))
    }
    pub(super) fn reconcile(&mut self, ui: &Runtime) -> bool {
        let target = Self::target(ui);
        if target == self.target {
            return false;
        }
        self.target = target;
        self.enabled = false;
        self.composing = false;
        true
    }
    pub(super) fn wanted(&self) -> bool {
        self.target.is_some()
    }
    /// Follows the state an event reports without delivering its text. An
    /// event of another recipient or session changes nothing: reconciling
    /// starts that one over.
    pub(super) fn note(&mut self, ui: &Runtime, event: &Ime) {
        if self.target.is_none() || self.target != Self::target(ui) {
            return;
        }
        match event {
            Ime::Enabled => self.enabled = true,
            Ime::Disabled => {
                self.enabled = false;
                self.composing = false;
            }
            // The IME composes whether or not its preedit can be shown, so key
            // text stays with it until it commits.
            Ime::Preedit(text, _) if self.enabled => self.composing = !text.is_empty(),
            Ime::Commit(_) if self.enabled => self.composing = false,
            _ => {}
        }
    }
    pub(super) fn receive(&mut self, ui: &mut Runtime, event: Ime) -> Result<(), RuntimeError> {
        let flushed = ui.flush(ui.now());
        self.note(ui, &event);
        flushed?;
        // Never accept a commit using the previous recipient/session, even if
        // redraw/about_to_wait has not yet reconciled platform state.
        if self.target.is_none() || self.target != Self::target(ui) {
            return Ok(());
        }
        match event {
            Ime::Disabled => ui.text_preedit(&TextPreedit::new("", None)?)?,
            Ime::Preedit(text, cursor) if self.enabled => {
                // winit reports the composition selection as a `(start, end)` pair.
                let cursor = cursor.map(|(start, end)| start..end);
                ui.text_preedit(&preedit(text, cursor)?)?;
            }
            Ime::Commit(text) if self.enabled => {
                if let Some(text) = commit(&text) {
                    ui.text_input(&text)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

/// The preedit shown for OS-supplied composition text. A malformed one, with
/// control characters or unsupported Unicode line separators, over
/// [`TextEditError::MAX_TEXT_BYTES`] or with a cursor off its
/// character boundaries, is not shown: the field shows no composition until
/// a valid preedit or the commit arrives, rather than failing the component.
fn preedit(
    text: String,
    cursor: Option<std::ops::Range<usize>>,
) -> Result<TextPreedit, RuntimeError> {
    if TextField::check(&text).is_ok()
        && let Ok(preedit) = TextPreedit::new(text, cursor)
    {
        return Ok(preedit);
    }
    Ok(TextPreedit::new("", None)?)
}

/// The text inserted for an OS-supplied commit, or `None`. Control characters
/// are removed, as for key text; a commit over [`TextEditError::MAX_TEXT_BYTES`] is dropped
/// whole, because no field accepts it and a partial insertion would be
/// wrong text.
fn commit(text: &str) -> Option<String> {
    let text: String = text.chars().filter(|c| !c.is_control()).collect();
    (!text.is_empty() && text.len() <= TextEditError::MAX_TEXT_BYTES).then_some(text)
}

#[cfg(test)]
mod tests;
