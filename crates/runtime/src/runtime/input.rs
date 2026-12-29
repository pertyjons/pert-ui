//! Key and text input, the clipboard and input cancellation.

use super::{
    Runtime,
    component::Invalidation,
    context::EventContext,
    error::RuntimeError,
    node::{Entry, Node, WidgetId},
    notify,
};
use crate::InputOutcome;
use std::rc::Rc;

/// How the text phase of a key ended.
pub(super) enum TextPhase {
    /// An editor used the key.
    Handled,
    /// An editor wants the text of the key.
    InsertText,
    /// No editor took it. Ordinary bubbling starts at this component.
    Left(Option<u64>),
}

impl Runtime {
    /// Returns shared application physical-key state, independent of text/IME.
    pub fn keyboard(&self) -> &crate::KeyboardState {
        &self.keyboard
    }

    /// Applies a physical key transition and dispatches it to the focused component.
    ///
    /// An ignored key bubbles through the focused component's ancestors. With
    /// nothing focused, a key other than Tab goes to the first visible component
    /// that opts in through [`Component::receives_unfocused_keys`](crate::Component::receives_unfocused_keys), such as a
    /// `MenuBar`, and is otherwise dropped; Tab moves focus as usual.
    ///
    /// Repeats do not add another held key. An orphan `Repeat`, for a key that
    /// is not held (for example one pressed before focus arrived), never
    /// establishes a press: it is returned as `Repeated` without reaching any
    /// component, and the key's later release is `UnmatchedRelease`, as through
    /// [`Runtime::command_key_input`].
    ///
    /// An Escape press (not a repeat or a release) goes to the first of these
    /// that takes it:
    ///
    /// 1. During a drag session it cancels the drag and reaches no component.
    /// 2. Without modifiers, shown delayed help takes it and closes.
    /// 3. While a popup, menu or dialog is open, it is offered to the focused
    ///    editors as the native path's text phase offers it (see
    ///    [`Component::text_key_event`](crate::Component::text_key_event)), so an editor that answers it, such
    ///    as a search field with a query, keeps the surface open.
    /// 4. Otherwise the topmost interactive surface it may dismiss closes.
    /// 5. Only then, when a component is focused, its pointer capture, its
    ///    timer, a drag it started and its parameter edit sessions (begun with
    ///    [`Parameter::begin_edit`](crate::Parameter::begin_edit)) end, without
    ///    calling [`Component::cancel_input`](crate::Component::cancel_input), and the component receives
    ///    Escape as an ordinary key, bubbling as any key does. With nothing
    ///    focused it goes to the unfocused-key recipient with no such cleanup.
    ///
    /// Where an earlier step takes Escape, step 5's cleanup of the focused
    /// component does not run. The consumer's own lifecycle still cleans up as
    /// it always does: cancelling a drag releases the source's pointer capture
    /// and reports [`DragOutcome::Cancelled`](crate::DragOutcome::Cancelled) to
    /// its [`Component::drag_finished`](crate::Component::drag_finished); closing delayed help or a surface hides
    /// or removes what it showed, and each component hidden or removed that way
    /// loses its capture, timer and edit sessions and receives
    /// [`Component::cancel_input`](crate::Component::cancel_input), as hiding with [`Self::set_visible`] does,
    /// with focus that was inside moving elsewhere. A component the consumer
    /// does not touch keeps its capture, timer and edit sessions. Released keys
    /// never automatically commit a generic gesture: a control chooses its own
    /// confirmation key/action.
    ///
    /// This is the headless entry point: it routes neither command bindings nor
    /// [`Runtime::register_held_input`] registrations, which only
    /// [`Runtime::command_key_input`], the native path, routes. Use it to
    /// drive components directly; a test that claims what an application's
    /// user sees from a key uses `command_key_input` instead.
    ///
    /// Before dispatch, the runtime settles queued computations and flushes
    /// pending readers in this window. This includes derived permissions.
    /// The key is delivered at once and its recipient writes what its own
    /// rules write, as [`Self::text_input`] describes; the tree, derived
    /// bindings and layout show the result after the next [`Self::flush`].
    ///
    /// A synthesized press of a key that is physically held is a repeat
    /// ([`KeyTransition::Repeated`](crate::KeyTransition::Repeated)), as the
    /// keyboard state classifies it. Controls that act on a fresh press, such
    /// as `InlineText`'s F2, ignore it. To start editing
    /// from code, use [`TextCommand::BeginEdit`](crate::TextCommand::BeginEdit).
    ///
    /// # Errors
    /// Propagates component input errors, and the errors of the flush that
    /// delivers a notification the key requested, including a
    /// [`Component::deliver_notifications`](crate::Component::deliver_notifications) error; physical state remains
    /// updated so it cannot become stuck merely because a component rejected
    /// an event. Older or external notification errors propagate without cancelling
    /// this key's input ownership after dispatch. If a preflush prevents a held
    /// key's release from reaching its owner, cleanup still ends its held actions.
    /// Direct or attributable failures clean up each mounted component actually
    /// called, including keyboard and Escape-text bubbling. Preparation and
    /// callbacks may transfer focus; cleanup never retargets the new focus.
    /// With no delivered callback, failure cleanup retains the preflush owner.
    pub fn key_input(
        &mut self,
        code: crate::KeyCode,
        action: crate::KeyAction,
    ) -> Result<crate::KeyEvent, RuntimeError> {
        let _timing = self
            .shared
            .profiler
            .span(crate::ProfileOperation::KeyInput, None, "");
        self.shared.writable()?;
        let notifications = notify::InputNotificationGuard::new(self.shared.clone());
        let preflush_owner = self
            .window
            .focus
            .clone()
            .or_else(|| self.id_of(self.unfocused_key_recipient()?));
        if let Some(owner) = &preflush_owner {
            owner.0.input_cancelled.set(false);
        }
        // Cancel pending coordinate changes while pre-release key ownership is
        // still observable. Physical state advances even when that flush fails.
        let geometry = self.settle_geometry();
        let orphan = action == crate::KeyAction::Repeat && !self.keyboard.is_pressed(code);
        let event = self.keyboard.apply(code, action);
        let modifiers_changed =
            self.shared.modifiers.replace(self.keyboard.modifiers()) != self.keyboard.modifiers();
        notifications.activate();
        let mut recipients = Vec::new();
        let result = geometry.and_then(|()| {
            if orphan {
                // Nothing changed: an orphan repeat is refused before delivery.
                return Ok(());
            }
            if let Some(owner) = &self.window.focus {
                owner.0.input_cancelled.set(false);
            }
            if modifiers_changed && self.drag_in_window() {
                self.prepare_input(true)?;
            }
            if self.drag_key(event, modifiers_changed)? {
                return Ok(());
            }
            self.key_transition(event, &mut recipients)
        });
        // A notification the event requested fails like the event itself.
        let result = result.and_then(|()| self.deliver_input_notifications());
        if let Err(error) = result {
            if notifications.cancel_on_error(event.transition == crate::KeyTransition::Released) {
                // Preparation may transfer focus before dispatch, and callbacks
                // may transfer it again. Clean the actual called incarnations.
                // With no delivered callback, preserve preflush-release ownership.
                if recipients.is_empty() {
                    recipients.extend(preflush_owner);
                }
                for id in recipients {
                    if let Some(entry) = self.entries.get_mut(&id.0.serial)
                        && Rc::ptr_eq(&entry.node, &id.0)
                        && entry.node.mounted.get()
                        && !entry.node.input_cancelled.get()
                    {
                        entry.cancel_input();
                    }
                }
            }
            return Err(error);
        }
        Ok(event)
    }

    /// Offers a fresh Escape to the focused editors before an open surface
    /// closes on it, as [`Runtime::command_key_input`]'s text phase does, so
    /// an editor inside a popup (a search field clearing its query, a draft
    /// being discarded) answers the first Escape on both input paths. Runs
    /// only while an interactive surface is open, the one case where the
    /// order changes the outcome; returns whether an editor handled the key.
    fn escape_text_phase(
        &mut self,
        event: crate::KeyEvent,
        recipients: &mut Vec<WidgetId>,
    ) -> Result<bool, RuntimeError> {
        if !self.window.surfaces.iter().any(|s| s.kind.interactive()) {
            return Ok(false);
        }
        let input = crate::CommandKeyInput::new(
            crate::KeyCode::Escape,
            crate::KeyAction::Press,
            crate::CommandKey::Named(crate::KeyCode::Escape),
        );
        self.shared.input_dispatched();
        Ok(match self.text_phase(input, event, recipients)? {
            TextPhase::Handled | TextPhase::InsertText => true,
            TextPhase::Left(_) => false,
        })
    }
    /// Offers a key to the focused component as text editing. An editor that
    /// leaves the key (`Ignored`) passes the text phase on to its parent, so
    /// a control that owns an embedded editor answers the keys the editor
    /// leaves to it before capture bindings see them. The first component
    /// that is not an editor ends the phase; ordinary bubbling starts there.
    pub(super) fn text_phase(
        &mut self,
        input: crate::CommandKeyInput,
        event: crate::KeyEvent,
        recipients: &mut Vec<WidgetId>,
    ) -> Result<TextPhase, RuntimeError> {
        let mut serial = self.window.focus.as_ref().map(|id| id.0.serial);
        while let Some(current) = serial {
            let entry = self
                .entries
                .get_mut(&current)
                .ok_or(RuntimeError::Unmounted)?;
            entry.node.input_cancelled.set(false);
            recipients.push(WidgetId(entry.node.clone()));
            let outcome = entry.component.text_key_event(
                &mut EventContext::new(&entry.node),
                input,
                event.transition,
                &self.keyboard,
            )?;
            match outcome {
                crate::TextKeyOutcome::Handled => return Ok(TextPhase::Handled),
                crate::TextKeyOutcome::InsertText => return Ok(TextPhase::InsertText),
                crate::TextKeyOutcome::Ignored => {
                    serial = entry.node.presentation_parent_serial();
                }
                crate::TextKeyOutcome::NotAnEditor => break,
            }
        }
        Ok(TextPhase::Left(serial))
    }

    /// Offers a key to a component and those it is presented in, innermost
    /// first, until one handles it. Each is noted among the `recipients`.
    pub(super) fn bubble(
        &mut self,
        mut serial: u64,
        recipients: &mut Vec<WidgetId>,
        mut offer: impl FnMut(&mut Entry, &crate::KeyboardState) -> Result<InputOutcome, RuntimeError>,
    ) -> Result<bool, RuntimeError> {
        loop {
            if !self.modal_allows(serial) {
                return Ok(false);
            }
            let Some(entry) = self.entries.get_mut(&serial) else {
                return Ok(false);
            };
            // A delivered key may begin new component-owned input after preparation
            // cancelled its previous context, including unfocused recipients.
            entry.node.input_cancelled.set(false);
            recipients.push(WidgetId(entry.node.clone()));
            if offer(entry, &self.keyboard)? == InputOutcome::Handled {
                return Ok(true);
            }
            match entry.node.presentation_parent_serial() {
                Some(parent) => serial = parent,
                None => return Ok(false),
            }
        }
    }

    /// Delivers a key to `serial` and then outwards. Returns whether it was handled.
    pub(super) fn dispatch_keyboard(
        &mut self,
        serial: u64,
        event: crate::KeyEvent,
        recipients: &mut Vec<WidgetId>,
    ) -> Result<bool, RuntimeError> {
        // A key typed into a component holding secret input is not recorded,
        // neither at that component nor while it bubbles.
        let concealed = self
            .entries
            .get(&serial)
            .is_some_and(|entry| entry.component.conceals_input());
        let shared = self.shared.clone();
        self.bubble(serial, recipients, |entry, keyboard| {
            let serial = Some(entry.node.serial);
            let _timing =
                shared
                    .profiler
                    .span(crate::ProfileOperation::KeyInput, serial, &entry.key);
            let result = entry.component.keyboard_event(
                &mut EventContext::new(&entry.node),
                event,
                keyboard,
            );
            if !concealed {
                shared.record(crate::EventKind::KeyInput(event), serial, None, || {
                    crate::EventStatus::of(&result)
                });
            }
            result
        })
    }

    fn unfocused_key_recipient(&self) -> Option<u64> {
        self.navigation_order().into_iter().find(|serial| {
            self.modal_navigation_allows(*serial)
                && self.entries[serial].component.receives_unfocused_keys()
        })
    }

    /// Applies a pending zoom or density change, which cancels input.
    pub(super) fn settle_geometry(&mut self) -> Result<(), RuntimeError> {
        if self.geometry_pending() {
            self.flush_now()?;
        }
        Ok(())
    }

    // Derived writes queue computations before they invalidate component
    // readers. Only flush if settlement actually leaves work in this window.
    pub(super) fn prepare_input(&mut self, require_layout: bool) -> Result<(), RuntimeError> {
        if !self.shared.computations.borrow().is_empty() {
            self.shared.settle_computations()?;
        }
        if !self.window.shared.pending.borrow().is_empty()
            || (require_layout
                && (self.geometry_pending() || self.window.shared.layout_pending.get()))
        {
            self.flush_now()?;
        }
        Ok(())
    }

    fn key_transition(
        &mut self,
        event: crate::KeyEvent,
        recipients: &mut Vec<WidgetId>,
    ) -> Result<(), RuntimeError> {
        self.prepare_input(false)?;
        if event.presses(crate::KeyCode::Escape)
            && (self.tooltip_escape()?
                || self.escape_text_phase(event, recipients)?
                || self.surface_escape()?)
        {
            return Ok(());
        }
        if self.window.shared.layout_pending.get() {
            self.flush_now()?;
        }
        let recipient = if self.traverses(event) && self.has_tab_stop() {
            None
        } else if let Some(id) = &self.window.focus {
            if event.presses(crate::KeyCode::Escape) {
                id.0.lose_context();
            }
            Some(id.0.serial)
        } else if let Some(serial) = self.unfocused_key_recipient() {
            Some(serial)
        } else {
            return Ok(());
        };
        self.shared.input_dispatched();
        match recipient {
            Some(serial) => self.dispatch_keyboard(serial, event, recipients).map(drop),
            None => self.traverse(event, recipients),
        }
    }
    /// Whether this window shows anything that can take focus.
    fn has_tab_stop(&self) -> bool {
        self.entries.values().any(|entry| {
            entry.node.in_window(&self.window.shared)
                && entry.node.visible.get()
                && entry.component.focusable()
        })
    }

    // Documented on `crate::host::HostIntegration::set_clipboard`.
    pub(crate) fn set_clipboard(
        &mut self,
        clipboard: impl crate::Clipboard + 'static,
    ) -> Result<(), RuntimeError> {
        self.shared.writable()?;
        let previous = self
            .shared
            .clipboard
            .try_borrow_mut()
            .map_err(|_| RuntimeError::BorrowConflict)?
            .replace(Box::new(clipboard));
        drop(previous);
        Ok(())
    }

    /// Reads the clipboard's text on the UI thread, from application code or
    /// a command action, without involving any component or moving focus.
    ///
    /// The native `App` installs the platform clipboard; a headless runtime
    /// has none until
    /// [`HostIntegration::set_clipboard`](crate::host::HostIntegration::set_clipboard) installs a
    /// service.
    ///
    /// # Errors
    /// As [`EventContext::clipboard_text`]: `Closed` after shutdown, the phase
    /// errors of a write from inside update, layout, paint, inspection or
    /// delivery, `BorrowConflict` from inside the clipboard service,
    /// [`ClipboardError::Unavailable`](crate::ClipboardError::Unavailable) without a
    /// service, and the service's own [`ClipboardError`](crate::ClipboardError).
    pub fn clipboard_text(&self) -> Result<String, RuntimeError> {
        self.shared.clipboard_read()
    }

    /// Writes text to the clipboard on the UI thread, from application code
    /// or a command action, without involving any component or moving focus:
    /// a "Copy" command that copies the application's own data uses this.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::testing::HostIntegration;
    /// use pert_ui::prelude::*;
    /// use pert_ui::{Clipboard, ClipboardError, CommandSource};
    /// struct Memory(std::rc::Rc<std::cell::RefCell<String>>);
    /// impl Clipboard for Memory {
    ///     fn read_text(&mut self) -> Result<String, ClipboardError> { Ok(self.0.borrow().clone()) }
    ///     fn write_text(&mut self, text: &str) -> Result<(), ClipboardError> {
    ///         *self.0.borrow_mut() = text.to_owned();
    ///         Ok(())
    ///     }
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let held = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
    /// ui.set_clipboard(Memory(held.clone()))?;
    /// let copy = ui.register_command("Copy line", CommandScope::Application, vec![],
    ///     |ui, _| ui.set_clipboard_text("12:00:01 INFO started"))?;
    /// let context = ui.command_context(CommandSource::Programmatic);
    /// ui.invoke_command(&copy, context)?;
    /// assert_eq!(*held.borrow(), "12:00:01 INFO started");
    /// assert_eq!(ui.clipboard_text()?, "12:00:01 INFO started");
    /// # Ok::<(), RuntimeError>(())
    /// ```
    ///
    /// # Errors
    /// As [`Self::clipboard_text`]; the service reports a failed write as its
    /// own [`ClipboardError`](crate::ClipboardError).
    pub fn set_clipboard_text(&self, text: &str) -> Result<(), RuntimeError> {
        self.shared.clipboard_write(text)
    }

    /// Whether the focused component in this window currently has an active
    /// text-input / IME session, even when its caret is clipped out of sight.
    pub(crate) fn has_text_input_focus(&self) -> bool {
        let Some(id) = self.window.focus.as_ref() else {
            return false;
        };
        let Some(entry) = self.entries.get(&id.0.serial) else {
            return false;
        };
        id.0.visible.get() && entry.component.text_input_state().is_some()
    }

    // Documented on `crate::host::HostIntegration::text_input_state`.
    pub(crate) fn text_input_state(&self) -> Option<(WidgetId, crate::TextInputState)> {
        let id = self.window.focus.as_ref()?;
        let entry = self.entries.get(&id.0.serial)?;
        if !id.0.visible.get() {
            return None;
        }
        let state = entry.component.text_input_state()?;
        let [x, y, _, _] = id.0.bounds()?.values();
        let caret =
            pert_ui_scene::map_rect(state.caret, (f64::from(x), f64::from(y)), id.0.scale.get())?
                .intersection(id.0.clip()?);
        let [_, _, w, h] = caret.values();
        if w <= 0.0 || h <= 0.0 {
            return None;
        }
        Some((
            id.clone(),
            crate::TextInputState {
                caret,
                session: state.session,
            },
        ))
    }

    // Documented on `crate::host::HostIntegration::text_preedit`.
    pub(crate) fn text_preedit(
        &mut self,
        preedit: &crate::TextPreedit,
    ) -> Result<(), RuntimeError> {
        self.shared.writable()?;
        self.flush_now()?;
        self.deliver_preedit(preedit)
    }

    // Documented on `crate::host::HostIntegration::text_preedit_to`.
    pub(crate) fn text_preedit_to(
        &mut self,
        recipient: &WidgetId,
        session: u64,
        preedit: &crate::TextPreedit,
    ) -> Result<bool, RuntimeError> {
        self.compose(recipient, session, |ui| ui.deliver_preedit(preedit))
    }

    // Documented on `crate::host::HostIntegration::text_input_to`.
    pub(crate) fn text_input_to(
        &mut self,
        recipient: &WidgetId,
        session: u64,
        text: &str,
    ) -> Result<bool, RuntimeError> {
        self.compose(recipient, session, |ui| ui.deliver_text(text))
    }
    /// Delivers to the composition `session` of `recipient`. Returns whether it
    /// still was the current one.
    fn compose(
        &mut self,
        recipient: &WidgetId,
        session: u64,
        deliver: impl FnOnce(&mut Self) -> Result<(), RuntimeError>,
    ) -> Result<bool, RuntimeError> {
        self.shared.writable()?;
        self.flush_now()?;
        let current = self.composes(recipient, session);
        if current {
            deliver(self)?;
        }
        Ok(current)
    }

    /// Whether `recipient` has focus with the composition session `session`. A
    /// caret scrolled out of sight does not end the session.
    fn composes(&self, recipient: &WidgetId, session: u64) -> bool {
        self.window.focus.as_ref() == Some(recipient)
            && self
                .entries
                .get(&recipient.0.serial)
                .and_then(|entry| entry.component.text_input_state())
                .is_some_and(|state| state.session == session)
    }

    fn deliver_preedit(&mut self, preedit: &crate::TextPreedit) -> Result<(), RuntimeError> {
        if let Some(entry) = self.text_recipient() {
            entry
                .component
                .text_preedit(&mut EventContext::new(&entry.node), preedit)?;
            entry.node.invalidate(Invalidation::Paint);
        }
        self.deliver_input_notifications()
    }
    /// The focused component, prepared for text.
    fn text_recipient(&mut self) -> Option<&mut Entry> {
        let serial = self.window.focus.as_ref()?.0.serial;
        let entry = self.entries.get_mut(&serial)?;
        entry.node.input_cancelled.set(false);
        Some(entry)
    }

    /// Dispatches committed text to the focused component without changing keys.
    ///
    /// Empty text inserts nothing and leaves a selection in place, as an input
    /// method's empty commit must: deleting a selection takes a Backspace or
    /// Delete key. The text is delivered at once and is written as the focused
    /// component's own rules write it: a plain text editor writes its binding
    /// immediately, while a draft, a parameter proposal and a notification for
    /// a hidden window are not written yet. Derived bindings, dynamic children
    /// and layout show the result after the next [`Self::flush`], so a test
    /// flushes before it inspects.
    ///
    /// # Errors
    /// Forwards the errors of the [`Self::flush`] that runs first, the component's
    /// text-input error, and the errors of the flush that delivers a notification
    /// the text requested, including a [`Component::deliver_notifications`](crate::Component::deliver_notifications) error.
    /// With no focus, text is ignored.
    pub fn text_input(&mut self, text: &str) -> Result<(), RuntimeError> {
        self.shared.writable()?;
        self.flush_now()?;
        self.deliver_text(text)
    }

    // Documented on `crate::host::HostIntegration::text_input_if_focused`.
    pub(crate) fn text_input_if_focused(
        &mut self,
        recipient: &WidgetId,
        text: &str,
    ) -> Result<bool, RuntimeError> {
        self.shared.writable()?;
        self.flush_now()?;
        let focused = self.window.focus.as_ref() == Some(recipient);
        if focused {
            self.deliver_text(text)?;
        }
        Ok(focused)
    }

    fn deliver_text(&mut self, text: &str) -> Result<(), RuntimeError> {
        let shared = self.shared.clone();
        let operation = crate::ProfileOperation::TextInput;
        let _timing = shared.profiler.span(operation, None, "");
        if let Some(entry) = self.text_recipient() {
            entry.node.invalidate(Invalidation::Paint);
            let serial = Some(entry.node.serial);
            let _timing = shared.profiler.span(operation, serial, &entry.key);
            let result = entry
                .component
                .text_input(&mut EventContext::new(&entry.node), text);
            shared.record(
                crate::EventKind::TextInput { bytes: text.len() },
                serial,
                None,
                || crate::EventStatus::of(&result),
            );
            result?;
        }
        self.deliver_input_notifications()
    }

    // Documented on `crate::host::HostIntegration::cancel_input`.
    pub(crate) fn cancel_input(&mut self) -> Result<(), RuntimeError> {
        self.shared.writable()?;
        if self.drag_in_window() {
            self.cancel_drag_infallibly();
        }
        self.cancel_held(crate::HeldCancellation::InputFailure);
        self.forget_physical_input();
        self.window.shared.requested_focus.take();
        self.window.restore_focus = false;
        let recipients = self.input_recipients();
        self.window.shared.end_capture();
        self.cancel_recipients(recipients);
        Ok(())
    }

    /// Forgets the held keys and buttons. A command key that is still down stays
    /// suppressed until its release.
    pub(super) fn forget_physical_input(&mut self) {
        self.suppressed_keys
            .extend(self.command_presses.keys().copied());
        self.command_presses.clear();
        self.keyboard.clear();
        self.shared.modifiers.set(crate::Modifiers::default());
        self.window.buttons.clear();
        self.window.dismissed_buttons.clear();
        self.window.claimed_buttons.clear();
        self.window.shared.held_buttons.set(0);
    }

    pub(super) fn input_recipients(&self) -> Vec<u64> {
        let path = |start: Option<u64>| {
            start
                .into_iter()
                .flat_map(|serial| self.presented_in(serial))
                .map(|entry| entry.node.serial)
        };
        let window = &self.window.shared;
        let mut recipients: Vec<_> = path(window.focused_serial()).collect();
        // Both paths are the same from the first component they share.
        let captured: Vec<_> = path(window.capture.get())
            .take_while(|serial| !recipients.contains(serial))
            .collect();
        recipients.extend(captured);
        recipients
    }

    pub(super) fn cancel_recipients(&mut self, recipients: impl IntoIterator<Item = u64>) {
        for serial in recipients {
            if let Some(entry) = self.entries.get_mut(&serial) {
                entry.node.stop_deadline();
                entry.node.animated.set(false);
                entry.cancel_input();
                entry.node.invalidate(Invalidation::Paint);
            }
        }
    }

    /// Performs a text command (clipboard, selection or beginning an edit) on one
    /// component's own text, for hosts and application chrome such as an Edit
    /// menu acting on the focused editor, or a command that renames a label.
    ///
    /// Delivery is immediate and synchronous, unlike
    /// [`EventContext::request_text_command`], which a component uses to reach
    /// another component during a flush. A component that is not an editor reports
    /// `NotAnEditor` without an error; when the focused component lies inside its
    /// subtree, the command goes on to that one, so a composite control whose text
    /// mode is an embedded editor (such as a row with a
    /// `DraftEditor`) answers through it. A resting
    /// label has no focused descendant, so code that begins an edit targets the
    /// label itself.
    ///
    /// Two commands request focus, and none moves it out of the target
    /// control: an editor that answers
    /// [`TextCommand::BeginEdit`](crate::TextCommand::BeginEdit) `Handled` is
    /// editing on return and has requested focus for its editing part, and
    /// an in-place control that answers
    /// [`TextCommand::DiscardDraft`](crate::TextCommand::DiscardDraft)
    /// `Handled` by ending a session whose editor held focus has requested
    /// focus for itself, as Escape does. Either request moves focus at the
    /// next flush, since this call does not flush. An
    /// `InlineText` in
    /// row mode, which is not focusable at rest,
    /// requests none: at that flush focus falls back to its nearest
    /// focusable ancestor, such as its list, as when Escape ends the session.
    ///
    /// # Errors
    /// Rejects foreign, unmounted, hidden and modal-blocked IDs (`Hidden` and
    /// `ModalBlocked`, as [`Self::event`]
    /// does) before the editor sees the command, so a hidden editor's selection
    /// is never cut or replaced. Clipboard failures and text the editor rejects for
    /// its characters propagate from the receiving editor, which preserves its
    /// text in that case; a paste that would exceed the editor's size limit is
    /// refused as `Unavailable` rather than failing.
    pub fn text_command(
        &mut self,
        id: &WidgetId,
        command: crate::TextCommand,
    ) -> Result<crate::TextCommandOutcome, RuntimeError> {
        self.admit_input(id)?;
        self.deliver_text_command(&id.0, command)
    }

    /// The open modal dialog that keeps input from a component, for a tool or a
    /// test that wants to say why input was refused as
    /// [`RuntimeError::ModalBlocked`]. It is told by the content it shows, as in
    /// [`PressTarget::Blocked`](crate::PressTarget::Blocked). `None` when no dialog
    /// does. With several, it is one that has to close before the component gets
    /// input.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// # struct View;
    /// # impl pert_ui::Component for View {
    /// #     fn update(&mut self, _: &mut pert_ui::UpdateContext)
    /// #         -> Result<(), pert_ui::RuntimeError> { Ok(()) }
    /// # }
    /// let mut ui = pert_ui::Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.set_viewport(pert_ui::Viewport::new(100.0, 100.0, 1.0)?)?;
    /// let view = ui.mount_tree(pert_ui::Element::new("view", View))?;
    /// ui.flush(std::time::Duration::ZERO)?;
    /// assert_eq!(ui.blocking_dialog(&view)?, None);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Errors
    /// `ForeignRuntime` or `Unmounted` for an ID that is not mounted here.
    pub fn blocking_dialog(&self, id: &WidgetId) -> Result<Option<WidgetId>, RuntimeError> {
        self.check(id)?;
        let root = self.blocking_modal_of(id.0.serial);
        let entry = root.and_then(|root| self.entries.get(&root));
        Ok(entry.map(|entry| WidgetId(entry.node.clone())))
    }

    /// Sets the number of one component, such as a slider, a knob or a number
    /// field, as one complete edit, for tools and hosts that name a value rather
    /// than a gesture. The number is in the unit of the component's
    /// [`SemanticValue::Number`](crate::SemanticValue::Number).
    ///
    /// Pending changes of every window are carried out first, at the runtime's
    /// present time, so that the component meets its bindings and permissions as
    /// they are now. Then delivery is immediate and synchronous. The focus and the
    /// pointer stay where they are, and the component need not be in view, only
    /// visible. A
    /// component without a number of its own reports
    /// [`NotOffered`](crate::SetNumberOutcome::NotOffered); text controls take
    /// text input instead. Derived bindings and layout follow at the next
    /// [`Self::flush`].
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{SetNumberOutcome, component::*, prelude::*};
    /// use std::time::Duration;
    /// struct Percent(Signal<f64>);
    /// impl Component for Percent {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    ///     fn set_number(&mut self, _: &mut EventContext, number: f64)
    ///         -> Result<SetNumberOutcome, RuntimeError> {
    ///         if !(0.0..=100.0).contains(&number) {
    ///             return Ok(SetNumberOutcome::Refused);
    ///         }
    ///         self.0.set(number)?;
    ///         Ok(SetNumberOutcome::Set)
    ///     }
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.set_viewport(Viewport::new(100.0, 100.0, 1.0)?)?;
    /// let value = ui.signal(10.0);
    /// let percent = ui.mount_tree(Element::new("percent", Percent(value.clone())))?;
    /// ui.flush(Duration::ZERO)?;
    /// assert_eq!(ui.set_number(&percent, 40.0)?, SetNumberOutcome::Set);
    /// assert_eq!(ui.set_number(&percent, 400.0)?, SetNumberOutcome::Refused);
    /// assert_eq!(value.get()?, 40.0);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Errors
    /// Rejects foreign, unmounted, hidden and modal-blocked IDs as
    /// [`Self::text_command`] does, before the component sees the number, and
    /// `Closed` after shutdown, and returns the error of a change that was pending;
    /// the number is not set then. Forwards the component's error. An error of a
    /// callback that reports the new value, such as `on_save`, comes after the
    /// value was set, so look at the value before trying again.
    pub fn set_number(
        &mut self,
        id: &WidgetId,
        number: f64,
    ) -> Result<crate::SetNumberOutcome, RuntimeError> {
        self.shared.writable()?;
        self.check(id)?;
        self.flush_windows(self.now())?;
        self.admit_input(id)?;
        if !number.is_finite() {
            return Ok(crate::SetNumberOutcome::Refused);
        }
        let Some(entry) = self.entries.get_mut(&id.0.serial) else {
            return Err(RuntimeError::Unmounted);
        };
        entry.node.input_cancelled.set(false);
        entry
            .component
            .set_number(&mut EventContext::new(&entry.node), number)
    }

    /// Delivers a text command to `node`, or, when it is not an editor, to the
    /// focused component inside its subtree: a composite control whose text
    /// mode is an embedded editor child answers through that editor.
    pub(super) fn deliver_text_command(
        &mut self,
        node: &Rc<Node>,
        command: crate::TextCommand,
    ) -> Result<crate::TextCommandOutcome, RuntimeError> {
        let outcome = self.send_text_command(node, command)?;
        if outcome != crate::TextCommandOutcome::NotAnEditor {
            return Ok(outcome);
        }
        let focused = node.window().focused.get().filter(|focused| {
            focused.serial != node.serial
                && focused.visible.get()
                && self.descendant(focused.serial, node.serial)
        });
        match focused {
            Some(focused) => self.send_text_command(&focused, command),
            None => Ok(outcome),
        }
    }
    fn send_text_command(
        &mut self,
        node: &Node,
        command: crate::TextCommand,
    ) -> Result<crate::TextCommandOutcome, RuntimeError> {
        let Some(entry) = self.entries.get_mut(&node.serial) else {
            return Ok(crate::TextCommandOutcome::NotAnEditor);
        };
        entry.node.input_cancelled.set(false);
        entry
            .component
            .text_command(&mut EventContext::new(&entry.node), command)
    }
}
