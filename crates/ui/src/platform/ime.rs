//! Winit adapter over [`crate::host::HostImeSession`].

use crate::host::{HostImeSession, NativeImeEvent};
use crate::{Runtime, RuntimeError};
use winit::event::Ime;

#[derive(Default)]
pub(super) struct NativeIme {
    session: HostImeSession,
}

impl NativeIme {
    pub(super) fn reconcile(&mut self, ui: &Runtime) -> bool {
        self.session.reconcile(ui)
    }

    pub(super) fn wanted(&self) -> bool {
        self.session.wanted()
    }

    pub(super) fn is_composing(&self) -> bool {
        self.session.is_composing()
    }

    #[cfg(test)]
    pub(super) fn is_enabled(&self) -> bool {
        self.session.is_enabled()
    }

    pub(super) fn note(&mut self, ui: &Runtime, event: &Ime) {
        self.session.note(ui, &translate_ref(event));
    }

    pub(super) fn receive(&mut self, ui: &mut Runtime, event: Ime) -> Result<(), RuntimeError> {
        self.session.receive(ui, translate(event))
    }
}

fn translate_ref(event: &Ime) -> NativeImeEvent {
    match event {
        Ime::Enabled => NativeImeEvent::Enabled,
        Ime::Disabled => NativeImeEvent::Disabled,
        Ime::Preedit(text, cursor) => NativeImeEvent::Preedit {
            text: text.clone(),
            cursor: cursor.map(|(start, end)| start..end),
        },
        Ime::Commit(text) => NativeImeEvent::Commit(text.clone()),
    }
}

fn translate(event: Ime) -> NativeImeEvent {
    match event {
        Ime::Enabled => NativeImeEvent::Enabled,
        Ime::Disabled => NativeImeEvent::Disabled,
        Ime::Preedit(text, cursor) => NativeImeEvent::Preedit {
            text,
            cursor: cursor.map(|(start, end)| start..end),
        },
        Ime::Commit(text) => NativeImeEvent::Commit(text),
    }
}

#[cfg(test)]
mod tests;
