//! What a floating frame inside a window is moved, resized and drawn by: the
//! windows of a layer and the floating panels of a tool window layout.

use crate::shared::{chrome::control_shape, surface::DIALOG_SHADOW};
use crate::*;

/// The extent of a frame that stays inside its parent on each axis, in logical
/// pixels, so there is something to take hold of.
const REACHABLE: f32 = 48.0;
/// How far a key moves or resizes a frame, in logical pixels.
const KEY_STEP: f64 = 8.0;

/// What of a frame a press takes hold of.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum FramePart {
    /// The title or drag bar, which moves the frame.
    Title,
    /// The corner grip, which resizes it.
    Grip,
}
impl FramePart {
    pub(crate) fn cursor(self) -> CursorIcon {
        match self {
            Self::Title => CursorIcon::Move,
            Self::Grip => CursorIcon::ResizeDiagonal,
        }
    }
    /// `frame` moved or resized by a distance: kept reachable in `parent`, or
    /// within `limits`.
    fn shifted(
        self,
        frame: Rect,
        (dx, dy): (f64, f64),
        limits: SizeLimits,
        parent: Option<Size>,
    ) -> Result<Rect, RuntimeError> {
        let [x, y, width, height] = frame.values();
        let size = Size::new(width, height)?;
        let sum = |start: f32, by: f64| (f64::from(start) + by).clamp(0.0, f32::MAX.into()) as f32;
        Ok(match self {
            Self::Title => {
                let (x, y) = reachable((sum(x, dx), sum(y, dy)), size, parent);
                Rect::new(x, y, width, height)?
            }
            Self::Grip => {
                let size = limits.constrain(Size::new(sum(width, dx), sum(height, dy))?);
                Rect::new(x, y, size.width(), size.height())?
            }
        })
    }
}

/// The origin nearest to `origin` that keeps a frame of `size` in reach.
pub(crate) fn reachable(origin: (f32, f32), size: Size, parent: Option<Size>) -> (f32, f32) {
    let within = |at: f32, extent: f32, room: Option<f32>| {
        let last = room.map_or(f32::MAX, |room| (room - extent.min(REACHABLE)).max(0.0));
        at.clamp(0.0, last)
    };
    (
        within(origin.0, size.width(), parent.map(Size::width)),
        within(origin.1, size.height(), parent.map(Size::height)),
    )
}

/// The frame of the component as it is shown in its parent.
fn shown(cx: &EventContext) -> Result<Option<Rect>, GeometryError> {
    let frame = cx.position_in_parent().zip(cx.size());
    frame
        .map(|(origin, size)| Rect::new(origin.x(), origin.y(), size.width(), size.height()))
        .transpose()
}

/// A move or resize of a frame with the pointer.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FrameDrag {
    pub(crate) part: FramePart,
    /// The frame it started from.
    frame: Rect,
    /// Where the pointer was then, in the window.
    pointer: Point,
}
impl FrameDrag {
    /// Takes hold of `part` and captures the pointer, unless the frame is not
    /// shown.
    pub(crate) fn begin(
        cx: &mut EventContext,
        event: PointerEvent,
        part: FramePart,
    ) -> Result<Option<Self>, RuntimeError> {
        let Some(frame) = shown(cx)? else {
            return Ok(None);
        };
        cx.capture_pointer()?;
        Ok(Some(Self {
            part,
            frame,
            pointer: event.position(),
        }))
    }
    /// The frame the pointer leads to, or `None` where it started.
    pub(crate) fn follow(
        &self,
        cx: &EventContext,
        event: PointerEvent,
        limits: SizeLimits,
    ) -> Result<Option<Rect>, RuntimeError> {
        // The pointer moves in the window; the frame is in its parent.
        let by = |to: f32, from: f32| (f64::from(to) - f64::from(from)) as f32;
        let moved = cx.to_local_delta(Point::new(
            by(event.position().x(), self.pointer.x()),
            by(event.position().y(), self.pointer.y()),
        )?);
        if moved == Point::ZERO {
            return Ok(None);
        }
        let by = (moved.x().into(), moved.y().into());
        let frame = self
            .part
            .shifted(self.frame, by, limits, cx.parent_size())?;
        Ok(Some(frame))
    }
}

/// A key that moves a frame, with Alt, or resizes it, with Alt and Shift.
/// Other chords belong to command bindings.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FrameKey {
    pub(crate) part: FramePart,
    by: (f64, f64),
}
impl FrameKey {
    pub(crate) fn of(keys: &KeyboardState, event: KeyEvent) -> Option<Self> {
        let chord = keys.chord_modifiers(event);
        if !chord.alt || chord.control || chord.super_key || !event.transition.is_down() {
            return None;
        }
        let by = match keys.control_key(event) {
            KeyCode::ArrowLeft => (-KEY_STEP, 0.0),
            KeyCode::ArrowRight => (KEY_STEP, 0.0),
            KeyCode::ArrowUp => (0.0, -KEY_STEP),
            KeyCode::ArrowDown => (0.0, KEY_STEP),
            _ => return None,
        };
        let part = if chord.shift {
            FramePart::Grip
        } else {
            FramePart::Title
        };
        Some(Self { part, by })
    }
    /// The frame it leads to from the one shown, if there is one.
    pub(crate) fn lead(
        self,
        cx: &EventContext,
        limits: SizeLimits,
    ) -> Result<Option<Rect>, RuntimeError> {
        let frame = shown(cx)?;
        frame
            .map(|frame| self.part.shifted(frame, self.by, limits, cx.parent_size()))
            .transpose()
    }
}

/// Paints a frame's shadow and surface with its title bar, `title_paint` or the
/// theme's, and clips the children to it.
pub(crate) fn paint_frame(
    p: &mut Painter,
    size: Size,
    header: f32,
    title_paint: Option<Paint>,
) -> Result<(), DrawError> {
    let (frame, shape) = (Rect::from_size(size), control_shape(p)?);
    p.with_part(PaintPart::Frame, |p| -> Result<(), DrawError> {
        p.shadow_shape(frame, shape, DIALOG_SHADOW, p.color(ColorRole::Shadow));
        p.fill_shape(frame, shape, p.color(ColorRole::Surface))?;
        let bar = Rect::new(0.0, 0.0, size.width(), header)?;
        if let Some(paint) = title_paint.or_else(|| p.resolve_paint(PaintRole::FloatingTitle, bar))
        {
            let radius = Length::new(p.metric(MetricRole::CornerRadius))?;
            p.fill_shape(bar, Shape::rounded_top(radius), paint)?;
        }
        Ok(())
    })?;
    let border = Length::new(p.metric(MetricRole::BorderWidth))?;
    p.clip_children_shape(LayerClip::new(frame, shape).with_inset(border));
    Ok(())
}

/// Paints the grip under the pointer.
pub(crate) fn paint_grip_hover(p: &mut Painter, grip: Rect) -> Result<(), DrawError> {
    p.with_part(PaintPart::Handle, |p| {
        p.fill_shape(
            grip,
            control_shape(p)?,
            p.color(ColorRole::ResizeHandleHover),
        )
    })
}

/// Paints a frame's border, over the content, so its square corners do not cut
/// it.
pub(crate) fn paint_border(p: &mut Painter, size: Size, focused: bool) -> Result<(), DrawError> {
    p.with_part(PaintPart::Frame, |p| {
        p.stroke_shape(
            Rect::from_size(size),
            control_shape(p)?,
            Length::new(p.metric(MetricRole::BorderWidth))?,
            p.color(if focused {
                ColorRole::Primary
            } else {
                ColorRole::PanelBorder
            }),
        )
    })
}

/// Draws a small triangle inside the existing corner hit area.
pub(crate) fn paint_corner_triangle(painter: &mut Painter, grip: Rect) -> Result<(), DrawError> {
    let [x, y, width, height] = grip.values();
    let side = width.min(height);
    if side == 0.0 {
        return Ok(());
    }
    let margin = 2.0_f32.min(side / 4.0);
    let leg = (side - 2.0 * margin).min(8.0);
    let right = x + width - margin;
    let bottom = y + height - margin;
    let triangle = Path::polygon([
        Point::new(right - leg, bottom)?,
        Point::new(right, bottom - leg)?,
        Point::new(right, bottom)?,
    ])?;
    painter.with_part(PaintPart::Handle, |p| {
        p.fill_path(&triangle, FillRule::NonZero, p.color(ColorRole::Muted))
    })
}

#[cfg(test)]
mod tests;
