//! Moving focus through the Tab stops, and bringing the next one into view.

use super::*;

impl Runtime {
    /// Asks each scrolling ancestor, innermost first, to bring `id` into view,
    /// settling layout after each one that moved. A settling flush can change
    /// the tree, so the path is rebuilt from the live target after every
    /// flush: the walk stops when the target is unmounted or hidden, or when
    /// the ancestor it just asked is no longer on the target's path.
    pub(super) fn reveal_focus(&mut self, id: &WidgetId) -> Result<(), RuntimeError> {
        let mut child = id.0.serial;
        let mut parent = id.0.presentation_parent_serial();
        while let Some(serial) = parent {
            if !id.0.mounted.get() || !id.0.visible.get() {
                break;
            }
            let Some(bounds) = id.0.bounds.get() else {
                break;
            };
            let surface = self.surface_kind(serial).is_some();
            let Some(key) = self.entries.get(&child).map(|step| step.key.clone()) else {
                break;
            };
            let Some(entry) = self.entries.get_mut(&serial) else {
                break;
            };
            if entry
                .component
                .reveal_through(&mut EventContext::new(&entry.node), &key, bounds)?
            {
                self.flush_now()?;
            }
            // Continue above `serial` only while it is still on the path.
            if surface || !id.0.mounted.get() || !self.descendant(id.0.serial, serial) {
                break;
            }
            child = serial;
            parent = self.presentation_parent_of(serial);
        }
        Ok(())
    }

    fn revealable(&self, serial: u64) -> bool {
        self.presented_in(serial)
            .skip(1)
            .any(|entry| entry.component.can_reveal())
    }

    /// Moves focus in visible tree order in `direction`, wrapping at either end.
    /// Hidden or fully clipped components and nonfocusable containers are skipped.
    /// Uses current layout.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after shutdown, and `WriteDuringUpdate`,
    /// `WriteDuringLayout`, `WriteDuringPaint`, `WriteDuringInspection` or
    /// `WriteDuringDelivery` when called from inside that phase; forwards the errors of the
    /// [`Self::flush`] that runs first when layout is pending, of an ancestor's
    /// [`Component::reveal`](crate::Component::reveal), and of [`Self::focus`].
    pub fn focus_next(&mut self, direction: crate::FocusDirection) -> Result<(), RuntimeError> {
        let reverse = direction == crate::FocusDirection::Backward;
        self.shared.writable()?;
        if self.window.shared.layout_pending.get() {
            self.flush_now()?;
        }
        let order = self.navigation_order();
        let focused = self.window.focus.as_ref().map(|id| id.0.serial);
        // The focused component keeps its place in the order even when it is
        // not a tab stop itself, so traversal continues from where it is.
        let mut current = None;
        let mut ids = Vec::new();
        for serial in order {
            let entry = &self.entries[&serial];
            let stop = !self.tooltip_node(serial)
                && self.modal_navigation_allows(serial)
                && entry.component.focusable()
                && entry.component.tab_stop()
                && (self.revealable(serial)
                    || entry.node.clip.get().is_some_and(|clip| !clip.is_empty()));
            // A scope's descendants are no stops, but the focused one keeps
            // its place, so traversal from it continues after the scope.
            let stop = stop && !self.outside_tab_scope(serial);
            if Some(serial) == focused {
                // Between the stops before it and the stops after it.
                current = Some((ids.len(), stop));
            }
            if stop {
                ids.push(serial);
            }
        }
        if ids.is_empty() {
            return Ok(());
        }
        let index = match (current, reverse) {
            (None, true) => ids.len() - 1,
            (None, false) => 0,
            // `at` stops precede the focused component; when it is a stop
            // itself it is `ids[at]`.
            (Some((at, _)), true) => (at + ids.len() - 1) % ids.len(),
            (Some((at, true)), false) => (at + 1) % ids.len(),
            (Some((at, false)), false) => at % ids.len(),
        };
        for offset in 0..ids.len() {
            let index = if reverse {
                (index + ids.len() - offset) % ids.len()
            } else {
                (index + offset) % ids.len()
            };
            // A reveal's settling flush can unmount or hide later candidates,
            // or this one; those are skipped.
            let Some(entry) = self.entries.get(&ids[index]) else {
                continue;
            };
            let id = WidgetId(entry.node.clone());
            self.reveal_focus(&id)?;
            // Settling the reveal can also change which scopes exclude it.
            if !id.0.mounted.get() || !id.0.visible.get() || self.outside_tab_scope(id.0.serial) {
                continue;
            }
            if id.0.clip.get().is_some_and(|clip| !clip.is_empty()) {
                return self.focus(&id);
            }
        }
        Ok(())
    }

    /// Whether an ancestor keeps this component out of Tab traversal through
    /// [`Component::descendant_tab_stops`]. The walk follows presentation
    /// parents up to the root and stops at a surface root, which starts a
    /// traversal scope of its own; a detached window root has no
    /// presentation parent, so it ends the walk too.
    pub(super) fn outside_tab_scope(&self, serial: u64) -> bool {
        self.presented_in(serial)
            .zip(self.presented_in(serial).skip(1))
            .take_while(|(entry, _)| self.surface_kind(entry.node.serial).is_none())
            .any(|(_, parent)| !parent.component.descendant_tab_stops())
    }

    /// The traversal direction the held modifiers give Tab: Shift reverses it.
    fn tab_direction(&self) -> crate::FocusDirection {
        crate::FocusDirection::from_shift(self.keyboard.modifiers().shift)
    }

    /// Offers an unmodified Tab or Shift+Tab that reached default traversal to
    /// the focused component and the ancestors ordinary bubbling reaches,
    /// innermost first ([`Component::tab_navigation`]). Returns whether one
    /// claimed it, in which case traversal does not run.
    fn offer_tab(
        &mut self,
        event: crate::KeyEvent,
        recipients: &mut Vec<WidgetId>,
    ) -> Result<bool, RuntimeError> {
        let direction = self.tab_direction();
        let Some(focused) = self.window.focus.as_ref().map(|id| id.0.serial) else {
            return Ok(false);
        };
        self.bubble(focused, recipients, |entry, _| {
            entry.component.tab_navigation(
                &mut EventContext::new(&entry.node),
                direction,
                event.transition,
            )
        })
    }

    /// Whether a key is Tab with nothing but Shift, going down.
    pub(super) fn traverses(&self, event: crate::KeyEvent) -> bool {
        let modifiers = self.keyboard.modifiers();
        event.code == crate::KeyCode::Tab
            && event.transition.is_down()
            && !modifiers.control
            && !modifiers.alt
            && !modifiers.super_key
    }

    /// Lets a component claim Tab, and moves focus when none does.
    pub(super) fn traverse(
        &mut self,
        event: crate::KeyEvent,
        recipients: &mut Vec<WidgetId>,
    ) -> Result<(), RuntimeError> {
        if !self.offer_tab(event, recipients)? {
            self.focus_next(self.tab_direction())?;
        }
        Ok(())
    }
}
