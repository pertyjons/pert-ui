//! Flushing every window, and when the application is due.

use crate::runtime::{Runtime, RuntimeError, flush::FlushReport};
use std::time::Duration;

impl Runtime {
    // Documented on `crate::host::HostIntegration::application_deadline`.
    pub(crate) fn application_deadline(&self) -> Option<Duration> {
        if self.shared.closed.get() {
            return None;
        }
        // Only a shown root's flush applies component requests, reveals and
        // drags, and prepares a stretched component; with every root hidden
        // they wait without being due.
        let presentable = self.windows().any(|window| window.shared.visible.get());
        if !self.shared.tasks.borrow().is_empty()
            || !self.shared.computations.borrow().is_empty()
            || self.has_presentation_requests()
            || !self.shared.command_requests.borrow().is_empty()
            || self.shared.has_deferred()
            || self.shared.notifications_due()
            || (presentable
                && (self.shared.component_requests_pending()
                    || !self.shared.reveal_requests.borrow().is_empty()
                    || self.drag_needs_service()))
        {
            return Some(self.now());
        }
        self.windows()
            .filter_map(|window| window.deadline(self.now()))
            .chain(self.shared.source_deadline(self.now()))
            .chain(self.interval_deadline())
            .chain(self.shared.scale_settle_deadline().filter(|_| presentable))
            .chain(self.shared.font_search_deadline().filter(|_| presentable))
            .min()
    }
    // Documented on `crate::host::HostIntegration::flush_windows`.
    pub(crate) fn flush_windows(&mut self, now: Duration) -> Result<FlushReport, RuntimeError> {
        let previous = self.current_window();
        // Inspection is answered once, after every root, so a reply describes
        // the whole application; and even when every root is hidden, so a
        // request does not keep the application due forever. Nested inside
        // another boundary, such as a queued command's flush, it answers
        // nothing; the boundary is released on unwinding too.
        let nested = self.shared.answer_depth.get() > 0;
        if !nested {
            // A new outermost flush of every root describes its own failure.
            self.shared.reset_failure();
        }
        let result = {
            let _boundary = self.shared.answer_boundary();
            self.flush_each_window(now)
        };
        self.restore_window(&previous)?;
        if nested {
            return result;
        }
        self.answer_after_flush(result, Self::application_deadline)
    }
    fn flush_each_window(&mut self, now: Duration) -> Result<FlushReport, RuntimeError> {
        // Only a time a callback reached during this call carries
        // over to later roots; the caller's own time may not go
        // back. Refused inside the boundary, so a queued inspection
        // request is answered with the failure.
        if now < self.now() {
            return Err(RuntimeError::TimeReversed);
        }
        let mut count = 0;
        let mut flushed = false;
        for window in self.native_windows() {
            if !self.contains_window(&window) {
                continue;
            }
            self.select_window(&window)?;
            if window.0.visible.get() {
                flushed = true;
                // A mailbox handler in an earlier root's flush may
                // have flushed at a later time.
                let now = now.max(self.now());
                count += self.flush(now)?.components_updated;
            }
        }
        // With every root hidden no flush delivers the application's
        // work, and a queued command, task or mailbox value would
        // keep the application due forever: the service delivers
        // deferred tasks, interval timers and mailbox values once,
        // and the commands run after it, since a command flushes
        // first and would take the service's error as its own. A task
        // queued with `EventContext::defer_while_shown` whose widget
        // is not shown is cancelled, as that method documents.
        if !flushed {
            self.service_application(now.max(self.now()))?;
            self.dispatch_queued_commands()?;
        }
        Ok(FlushReport {
            components_updated: count,
            next_deadline: self.application_deadline(),
        })
    }
    pub(in crate::runtime) fn window_inspections(&self) -> Vec<crate::WindowInspection> {
        let mut windows: Vec<_> = self
            .windows()
            .map(|window| crate::WindowInspection {
                id: window.shared.serial,
                title: window.shared.title.borrow().clone(),
                viewport: window.shared.viewport.get(),
                presentable: window.shared.visible.get(),
                focused: window.shared.focused_serial(),
                command_target: window
                    .shared
                    .current_command_target()
                    .map(|node| node.serial),
                next_deadline: window.deadline(self.now()),
            })
            .collect();
        windows.sort_by_key(|w| w.id);
        windows
    }
}
