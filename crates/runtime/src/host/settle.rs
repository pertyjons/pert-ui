//! Bounded flush-and-paint settlement for custom hosts.

use crate::{DisplayList, DrawError, NativeWindowId, Runtime, RuntimeError};
use std::time::Duration;

/// Default flush budget for [`paint_settled`].
///
/// Work a flush queues for the next one (such as a command invoked by a timer)
/// takes one additional flush each; eight flushes match the built-in native
/// `App` and `pert-ui-web` hosts.
pub const DEFAULT_SETTLE_FLUSHES: usize = 8;

/// Flushes `window` at a held timestamp until it can be painted and returns its
/// composed [`DisplayList`].
///
/// This implements the flush-first bounded settle policy used by native redraw
/// loops:
///
/// 1. Selects `window` if another window is currently active, returning
///    `Ok(None)` when `window` is already retired.
/// 2. Runs up to `max_flushes` flushes at `now.max(runtime.now())`, keeping
///    time constant across retries so short timers do not keep re-firing while
///    still honoring callbacks that already flushed ahead of `now`.
/// 3. If a callback during a flush retired `window` or shut the runtime down,
///    returns `Ok(None)`. If a callback selected another window, reselects
///    `window` and uses the next flush so `window`'s own pending updates settle
///    (returning `Ok(None)` if callbacks keep selecting another window until
///    the budget is spent).
/// 4. Calls [`Runtime::paint`]. When painting returns
///    [`DrawError::PendingUpdates`], retries **only** while flush budget
///    remains and [`Runtime::next_deadline`] is due at or before
///    [`Runtime::now`]. A component that returns [`DrawError::PendingUpdates`]
///    directly without queued runtime work is returned immediately without
///    looping.
///
/// Passing `max_flushes == 0` selects `window` (or returns `Ok(None)` if
/// retired) and calls [`Runtime::paint`] once without flushing. For hosts that
/// already flushed the runtime earlier in the frame and want to paint first
/// without an extra unconditional flush, use [`paint_flushed`].
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::host::{DEFAULT_SETTLE_FLUSHES, PhysicalExtent, Runtime, Viewport, paint_settled};
/// use std::time::Duration;
///
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
/// ui.set_viewport(Viewport::from_physical(PhysicalExtent::new(120, 80), 1.0)?)?;
/// let primary = ui.primary_window();
/// let scene = paint_settled(&mut ui, &primary, Duration::ZERO, DEFAULT_SETTLE_FLUSHES)?;
/// assert!(scene.is_some());
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// # Errors
/// Returns [`DrawError::Runtime`] for flush or window-selection failures (such
/// as [`RuntimeError::Closed`] or [`RuntimeError::ForeignRuntime`]),
/// [`DrawError::PendingUpdates`] when queued work still remains after
/// `max_flushes` flushes (or when a component returns it without due work),
/// and any other [`DrawError`] from [`Runtime::paint`].
pub fn paint_settled(
    runtime: &mut Runtime,
    window: &NativeWindowId,
    now: Duration,
    max_flushes: usize,
) -> Result<Option<DisplayList>, DrawError> {
    if reselect(runtime, window)?.is_none() {
        return Ok(None);
    }
    if max_flushes == 0 {
        return Ok(Some(runtime.paint()?));
    }
    let mut remaining = max_flushes;
    loop {
        remaining -= 1;
        // Keep the timestamp constant between flushes so a short timer is not
        // due again in each iteration, while still honoring any callback that
        // already flushed ahead of `now`.
        runtime.flush(now.max(runtime.now()))?;
        match reselect_after_flush(runtime, window)? {
            None => return Ok(None),
            Some(true) if remaining == 0 => return Ok(None),
            Some(true) => continue,
            Some(false) => {}
        }
        match runtime.paint() {
            // A component may return the same error without queued work.
            Err(DrawError::PendingUpdates)
                if remaining > 0
                    && runtime
                        .next_deadline()
                        .is_some_and(|time| time <= runtime.now()) => {}
            scene => return Ok(Some(scene?)),
        }
    }
}

/// Paints an already-flushed `window`, flushing up to `max_follow_up_flushes`
/// additional times at a held timestamp **only** when [`Runtime::paint`]
/// returns [`DrawError::PendingUpdates`] with due runtime work
/// (`runtime.next_deadline() <= runtime.now()`).
///
/// Use this in hosts (such as `pert-ui-web` or split-phase engine schedules)
/// that already flushed `runtime` earlier in the frame and want to avoid an
/// unconditional second flush before painting while still settling follow-up
/// work queued during that flush.
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::host::{DEFAULT_SETTLE_FLUSHES, PhysicalExtent, Runtime, Viewport, paint_flushed};
/// use std::time::Duration;
///
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
/// ui.set_viewport(Viewport::from_physical(PhysicalExtent::new(120, 80), 1.0)?)?;
/// ui.flush(Duration::ZERO)?;
/// let primary = ui.primary_window();
/// let scene = paint_flushed(
///     &mut ui,
///     &primary,
///     Duration::ZERO,
///     DEFAULT_SETTLE_FLUSHES - 1,
/// )?;
/// assert!(scene.is_some());
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// # Errors
/// Same as [`paint_settled`].
pub fn paint_flushed(
    runtime: &mut Runtime,
    window: &NativeWindowId,
    now: Duration,
    max_follow_up_flushes: usize,
) -> Result<Option<DisplayList>, DrawError> {
    if reselect(runtime, window)?.is_none() {
        return Ok(None);
    }
    match runtime.paint() {
        Err(DrawError::PendingUpdates)
            if max_follow_up_flushes > 0
                && runtime
                    .next_deadline()
                    .is_some_and(|time| time <= runtime.now()) =>
        {
            paint_settled(runtime, window, now, max_follow_up_flushes)
        }
        scene => Ok(Some(scene?)),
    }
}

fn reselect(runtime: &mut Runtime, window: &NativeWindowId) -> Result<Option<bool>, RuntimeError> {
    let changed = runtime.current_window() != *window;
    match runtime.select_window(window) {
        Ok(()) => Ok(Some(changed)),
        Err(RuntimeError::Unmounted) => Ok(None),
        Err(error) => Err(error),
    }
}

fn reselect_after_flush(
    runtime: &mut Runtime,
    window: &NativeWindowId,
) -> Result<Option<bool>, RuntimeError> {
    if runtime.shared.is_closed() || !runtime.contains_window(window) {
        return Ok(None);
    }
    reselect(runtime, window)
}
