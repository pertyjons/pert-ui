//! Bounded native motion coalescing; discrete input remains ordered.
use crate::{Point, PointerEvent, PointerKind, Runtime, RuntimeError};

pub(super) struct Motion {
    position: Point,
    outside: bool,
    pending: bool,
    scale: f64,
}
impl Default for Motion {
    fn default() -> Self {
        Self {
            position: Point::default(),
            outside: true,
            pending: false,
            scale: 1.0,
        }
    }
}
impl Motion {
    #[cfg(test)]
    pub(super) fn queue(&mut self, position: Point) {
        self.queue_at_scale(position, 1.0);
    }
    pub(super) fn queue_at_scale(&mut self, position: Point, scale: f64) {
        self.scale = scale;
        self.position = position;
        self.outside = false;
        self.pending = true;
    }
    /// Queues that the pointer left the window, in place of a queued move.
    pub(super) fn queue_leave(&mut self) {
        self.outside = true;
        self.pending = true;
    }
    pub(super) fn discard(&mut self) {
        self.pending = false;
    }
    pub(super) fn flush(&mut self, runtime: &mut Runtime) -> Result<(), RuntimeError> {
        if std::mem::take(&mut self.pending) {
            self.dispatch(runtime, PointerKind::Move)?;
        }
        Ok(())
    }
    pub(super) fn send(
        &mut self,
        runtime: &mut Runtime,
        kind: PointerKind,
    ) -> Result<(), RuntimeError> {
        self.flush(runtime)?;
        self.dispatch(runtime, kind)
    }
    fn dispatch(&mut self, runtime: &mut Runtime, kind: PointerKind) -> Result<(), RuntimeError> {
        if kind == PointerKind::Leave {
            self.outside = true;
        }
        let scale = runtime.viewport().scale();
        if self.scale != scale {
            self.position = Point::new(
                (f64::from(self.position.x()) * self.scale / scale) as f32,
                (f64::from(self.position.y()) * self.scale / scale) as f32,
            )?;
            self.scale = scale;
        }
        let event = PointerEvent::new(self.position, kind);
        runtime.pointer_input(if self.outside { event.outside() } else { event })?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
