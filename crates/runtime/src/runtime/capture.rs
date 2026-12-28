//! Admission, resolution and completion of rendered-frame captures.

use super::{Entry, Runtime, native_windows::WindowShared};
use crate::{
    Capture, CaptureError, CaptureJob, CaptureRequest, CaptureTarget, DisplayList, FrameError,
    FrameImage, LimitError, Rect, RuntimeError, Selector, Viewport, tooling::service::ReplyHandle,
};
use std::{rc::Rc, sync::Arc};

type CaptureHandle = ReplyHandle<Result<Capture, CaptureError>>;

/// An admitted capture, waiting for the host to render its window.
pub(super) struct PendingCapture {
    /// What the host is handed; its token identifies this request.
    pub(super) job: CaptureJob,
    /// The incarnation admitted for a component or path target; a
    /// replacement at the same path is not it.
    component: Option<u64>,
    request: CaptureRequest,
    /// The error of the flush that admitted it, carried into the reply.
    flush_error: Option<RuntimeError>,
    pub(super) handle: CaptureHandle,
}

/// Where a capture target lies, resolved from the current state.
struct CaptureRegion {
    window: Rc<WindowShared>,
    component: Option<u64>,
    /// Logical window coordinates, the visible intersection.
    region: Rect,
    clipped: bool,
    viewport: Viewport,
}

impl Runtime {
    /// Declares whether this host renders capture jobs.
    ///
    /// Off by default, so a headless runtime answers every
    /// [`CaptureRequest`](crate::CaptureRequest) with
    /// [`CaptureError::Unsupported`](crate::CaptureError::Unsupported) at
    /// once. The native `App` turns it on; a custom host that turns it on
    /// commits to completing every job
    /// [`pending_captures`](crate::host::HostIntegration::pending_captures)
    /// lists, with a frame or with an error.
    pub fn set_capture_support(&self, supported: bool) {
        self.shared.capture_support.set(supported);
    }

    // Documented on `crate::host::HostIntegration::captures_supported`.
    #[must_use]
    pub(crate) fn captures_supported(&self) -> bool {
        self.shared.capture_support.get()
    }

    /// Asks for a screenshot from the UI thread; the reply arrives once the
    /// host has rendered the frame, or at once with the error that refused
    /// the request. The frame is rendered between this thread's flushes, so
    /// [`Pending::wait`](crate::Pending::wait) here would block forever
    /// before the host has served the request: take the reply with
    /// [`Pending::try_reply`](crate::Pending::try_reply) once it has. From
    /// another thread, use
    /// [`InspectionClient::capture`](crate::InspectionClient::capture).
    ///
    /// Admission checks that a host renders captures and that the target is
    /// mounted, visible and measured now; the geometry is taken again from
    /// the state the rendered frame shows, and a target that disappeared by
    /// then is reported rather than replaced. An admitted request marks the
    /// target's window for one repaint, which is the frame the host renders
    /// the capture from; nothing polls.
    pub fn request_capture(
        &self,
        request: CaptureRequest,
    ) -> crate::Pending<Result<Capture, CaptureError>> {
        let (handle, pending) = ReplyHandle::new();
        self.admit_capture(request, handle, None);
        pending
    }

    /// The most captures that may wait for the host at once; a further
    /// request is refused as [`CaptureError::Busy`](crate::CaptureError::Busy).
    /// Bounds the frames a host is asked to render and the images held.
    pub const MAX_PENDING_CAPTURES: usize = 16;

    pub(crate) fn admit_capture(
        &self,
        request: CaptureRequest,
        handle: CaptureHandle,
        flush_error: Option<&RuntimeError>,
    ) {
        // A closed runtime has no host left to render; the dropped handle
        // reports cancellation, as shutdown does for what was already queued.
        if self.shared.closed.get() || handle.is_cancelled() {
            return;
        }
        let target = match self.admissible_target(&request) {
            Ok(target) => target,
            Err(error) => return handle.answer(Err(error), flush_error),
        };
        target.window.scene_dirty.set(true);
        let id = self.shared.next_capture.get();
        self.shared.next_capture.set(id.saturating_add(1));
        self.shared.captures.borrow_mut().push(PendingCapture {
            job: CaptureJob {
                id,
                window: target.window.serial,
                include_overlay: request.overlay_included(),
                request: Arc::new(()),
            },
            component: target.component,
            request,
            flush_error: flush_error.cloned(),
            handle,
        });
    }

    /// The target of `request`, when a host can render it now.
    fn admissible_target(&self, request: &CaptureRequest) -> Result<CaptureRegion, CaptureError> {
        if !self.captures_supported() {
            return Err(CaptureError::Unsupported);
        }
        self.prune_cancelled_captures();
        if self.shared.captures.borrow().len() >= Self::MAX_PENDING_CAPTURES {
            return Err(CaptureError::Busy);
        }
        let target = self.resolve_capture(request.target())?;
        let extent = target.viewport.frame_extent();
        if extent.is_empty() {
            return Err(CaptureError::Hidden);
        }
        let (width, height) = (extent.width(), extent.height());
        if 4 * u128::from(width) * u128::from(height) > FrameImage::MAX_BYTES as u128 {
            return Err(CaptureError::Limit(LimitError::FrameSize { width, height }));
        }
        Ok(target)
    }

    /// Drops captures whose service closed; each dropped handle cancels its
    /// waiter.
    fn prune_cancelled_captures(&self) {
        self.shared
            .captures
            .borrow_mut()
            .retain(|capture| !capture.handle.is_cancelled());
    }

    /// The window a target is in, and its component when it names one.
    fn capture_place(
        &self,
        target: &CaptureTarget,
    ) -> Result<(Rc<WindowShared>, Option<&Entry>), CaptureError> {
        let serial = match target {
            CaptureTarget::Window(id) | CaptureTarget::Region { window: id, .. } => {
                let mut windows = self.native_windows().into_iter();
                let window = windows.find(|window| window.id() == *id);
                let window = window.ok_or(CaptureError::UnknownTarget)?;
                return Ok((window.0, None));
            }
            CaptureTarget::Component(serial) => *serial,
            CaptureTarget::Path(path) => {
                match self.resolve_selector(&Selector::Path(path.clone()), None)[..] {
                    [serial] => serial,
                    _ => return Err(CaptureError::UnknownTarget),
                }
            }
        };
        let entry = self.entries.get(&serial);
        let entry = entry.ok_or(CaptureError::UnknownTarget)?;
        Ok((entry.node.window(), Some(entry)))
    }

    /// Resolves a target against the state now: the window, the visible
    /// region in logical coordinates and whether clipping reduced it.
    fn resolve_capture(&self, target: &CaptureTarget) -> Result<CaptureRegion, CaptureError> {
        let (window, component) = self.capture_place(target)?;
        // A malformed request is invalid wherever it points.
        let part = match target {
            CaptureTarget::Region {
                x,
                y,
                width,
                height,
                ..
            } => {
                let part = Rect::new(*x, *y, *width, *height);
                Some(part.map_err(|_| CaptureError::InvalidRegion)?)
            }
            _ => None,
        };
        if !window.visible.get() || component.is_some_and(|entry| !entry.node.visible.get()) {
            return Err(CaptureError::Hidden);
        }
        let viewport = window.viewport.get();
        let geometry = match component {
            Some(entry) => {
                let geometry = entry.node.committed_geometry();
                Some(geometry.ok_or(CaptureError::Unmeasured)?)
            }
            None => None,
        };
        let frame = Rect::new(0.0, 0.0, viewport.width(), viewport.height())
            .map_err(|_| CaptureError::Unmeasured)?;
        let whole = geometry
            .map(|geometry| geometry.bounds)
            .or(part)
            .unwrap_or(frame);
        let mut region = whole.intersection(frame);
        if let Some(geometry) = geometry {
            region = region.intersection(geometry.clip);
        }
        if region.is_empty() {
            return Err(CaptureError::Hidden);
        }
        Ok(CaptureRegion {
            window,
            component: component.map(|entry| entry.node.serial),
            clipped: region != whole,
            region,
            viewport,
        })
    }

    // Documented on `crate::host::HostIntegration::pending_captures`.
    #[must_use]
    pub(crate) fn pending_captures(&self) -> Vec<CaptureJob> {
        self.prune_cancelled_captures();
        let captures = self.shared.captures.borrow();
        captures.iter().map(|capture| capture.job.clone()).collect()
    }

    /// Where the request of `job` waits. A job is trusted only as a reference
    /// to it, by the request's identity: another runtime's job can repeat the
    /// id, the window and the overlay flag.
    fn capture_position(&self, job: &CaptureJob) -> Option<usize> {
        let captures = self.shared.captures.borrow();
        captures
            .iter()
            .position(|capture| Arc::ptr_eq(&capture.job.request, &job.request))
    }

    // Documented on `crate::host::HostIntegration::capture_scene`.
    pub(crate) fn capture_scene(&mut self, job: &CaptureJob) -> Result<DisplayList, CaptureError> {
        let position = self.capture_position(job);
        let position = position.ok_or(CaptureError::UnknownTarget)?;
        let job = self.shared.captures.borrow()[position].job.clone();
        let mut windows = self.native_windows().into_iter();
        let window = windows.find(|window| window.id() == job.window);
        self.select_window(&window.ok_or(CaptureError::UnknownTarget)?)?;
        Ok(self.paint_scene(job.include_overlay)?)
    }

    // Documented on `crate::host::HostIntegration::complete_capture`.
    pub(crate) fn complete_capture(
        &self,
        job: &CaptureJob,
        frame: Result<FrameImage, CaptureError>,
    ) -> bool {
        let Some(position) = self.capture_position(job) else {
            return false;
        };
        let capture = self.shared.captures.borrow_mut().remove(position);
        if capture.handle.is_cancelled() {
            // Its service closed, so nobody waits for the image.
            return true;
        }
        let result = frame.and_then(|frame| self.finish_capture(&capture, frame));
        capture.handle.answer(result, capture.flush_error.as_ref());
        true
    }

    fn finish_capture(
        &self,
        capture: &PendingCapture,
        frame: FrameImage,
    ) -> Result<Capture, CaptureError> {
        let resolved = self.resolve_capture(capture.request.target())?;
        let window = resolved.window.serial;
        if window != capture.job.window || resolved.component != capture.component {
            return Err(CaptureError::UnknownTarget);
        }
        // The frame must be the window at its physical extent, or the crop
        // would show other pixels than the region claims.
        let viewport = resolved.viewport;
        let expected = viewport.frame_extent();
        if (frame.width(), frame.height()) != (expected.width(), expected.height()) {
            return Err(FrameError::ExtentMismatch {
                frame_width: frame.width(),
                frame_height: frame.height(),
                window_width: expected.width(),
                window_height: expected.height(),
            }
            .into());
        }
        let [x, y, width, height] = resolved.region.values();
        let (left, columns) = pixels(x, width, viewport.width(), frame.width());
        let (top, rows) = pixels(y, height, viewport.height(), frame.height());
        Ok(Capture {
            target: capture.request.target().clone(),
            window,
            component: resolved.component,
            region: resolved.region.values(),
            clipped: resolved.clipped,
            scale: viewport.scale(),
            at: self.shared.now.get(),
            overlay: capture.job.include_overlay
                && cfg!(debug_assertions)
                && self.shared.overlay.get() != crate::DebugOverlay::Off,
            image: frame.crop(left, top, columns, rows)?,
        })
    }
}

/// The first pixel and the number of pixels that show `extent` from `start` on
/// one axis of a frame. Logical coordinates map onto the frame as renderers map
/// them: by its physical size over its logical one, which differs slightly from
/// the viewport's scale when a host supplied the extent.
fn pixels(start: f32, extent: f32, logical: f32, physical: u32) -> (u32, u32) {
    let scale = f64::from(physical) / f64::from(logical);
    let inside = |at: f64| (at.max(0.0) as u32).min(physical);
    let (start, extent) = (f64::from(start), f64::from(extent));
    // Outward to the pixel grid, then inside the frame.
    let first = inside((start * scale).floor());
    let end = inside(((start + extent) * scale).ceil());
    (first, end.saturating_sub(first))
}
