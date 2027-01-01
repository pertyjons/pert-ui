//! The line between two resizable parts: the keys that move it and its look.

use crate::shared::{axis::Axis, chrome::control_shape, keys::plain_or_shift};
use crate::{
    Color, ColorRole, DrawError, GeometryError, KeyCode, KeyEvent, KeyTransition, KeyboardState,
    MetricRole, Painter, Rect,
};
use std::collections::BTreeSet;

/// The keys held to resize at a divider: the arrows along its axis, and
/// PageUp and PageDown for a coarse step.
#[derive(Debug, Default)]
pub(crate) struct ResizeKeys(BTreeSet<KeyCode>);

/// What a key does to a divider.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum KeyResize {
    /// It is not the divider's.
    Ignored,
    /// It is the divider's and moves nothing.
    Held,
    /// It moves the divider by these logical pixels toward the end of the
    /// axis, or toward the start when negative. The first starts a resize.
    Step(f32),
    /// It was the last held key, whose release ends the resize.
    Ended,
}

impl ResizeKeys {
    /// Forgets the held keys, whose repeats then move nothing.
    pub(crate) fn clear(&mut self) {
        self.0.clear();
    }
    /// Follows a key of a focused divider that is moved along `axis`.
    pub(crate) fn key(
        &mut self,
        axis: Axis,
        event: KeyEvent,
        keyboard: &KeyboardState,
    ) -> KeyResize {
        let (forward, coarse) = match keyboard.control_key(event) {
            KeyCode::PageUp => (false, true),
            KeyCode::PageDown => (true, true),
            key => match axis.arrow(key) {
                Some(forward) => (forward, false),
                None => return KeyResize::Ignored,
            },
        };
        let direction = if forward { 1.0 } else { -1.0 };
        let modifiers = keyboard.modifiers();
        match event.transition {
            KeyTransition::Pressed if !self.0.contains(&event.code) => {
                // A new Control, Alt or Super chord is left to command
                // bindings; keys already held keep resizing.
                if !plain_or_shift(modifiers) || (coarse && modifiers.shift) {
                    return KeyResize::Ignored;
                }
                self.0.insert(event.code);
            }
            KeyTransition::Pressed => {}
            KeyTransition::Repeated if self.0.contains(&event.code) => {}
            KeyTransition::Repeated => return KeyResize::Held,
            KeyTransition::Released | KeyTransition::UnmatchedRelease => {
                return if self.0.remove(&event.code) && self.0.is_empty() {
                    KeyResize::Ended
                } else {
                    KeyResize::Held
                };
            }
        }
        KeyResize::Step(
            direction
                * match (coarse, modifiers.shift) {
                    (true, _) => 32.0,
                    (false, true) => 1.0,
                    (false, false) => 8.0,
                },
        )
    }
}

/// The color of a divider's line, which at `rest` has one of its own. Its keys
/// take focus, so the focus color covers a resize with them.
pub(crate) fn divider_role(
    focused: bool,
    resizing: bool,
    hovered: bool,
    rest: ColorRole,
) -> ColorRole {
    if focused {
        ColorRole::FocusRing
    } else if resizing {
        ColorRole::Primary
    } else if hovered {
        ColorRole::ResizeHandleHover
    } else {
        rest
    }
}

/// The line of a `divider` that is moved along `axis`. `place` is where in
/// the divider it runs, from 0 at the start of the axis to 1 at its end.
pub(crate) fn divider_line(
    axis: Axis,
    divider: Rect,
    thickness: f32,
    place: f32,
) -> Result<Rect, GeometryError> {
    let ((start, extent), (across, length)) = (axis.span(divider), axis.other().span(divider));
    axis.rect(
        (start + (extent - thickness) * place, across),
        (thickness, length),
    )
}

/// Paints the grip of a `divider` that is moved along `axis`: a pill centered
/// on its line of `thickness`, symmetric in physical pixels.
pub(crate) fn paint_divider_grip(
    painter: &mut Painter,
    axis: Axis,
    divider: Rect,
    thickness: f32,
    color: Color,
) -> Result<(), DrawError> {
    let ((start, extent), (across, length)) = (axis.span(divider), axis.other().span(divider));
    if extent <= 0.0 || length <= 0.0 {
        return Ok(());
    }
    // An even-width grip over an odd-width line can rasterize with its only
    // extra pixel on one side. Add the same integral pixel margin to both line
    // edges, preserving their common pixel phase.
    let scale = painter.pixel_scale();
    let margin_pixels = if thickness > 0.0 {
        (f64::from(thickness) * scale).round().max(1.0).min(
            (f64::from(extent - thickness) * scale / 2.0)
                .floor()
                .max(0.0),
        )
    } else {
        0.0
    };
    let width = thickness + (2.0 * margin_pixels / scale) as f32;
    let grip = (painter.metric(MetricRole::IconSize) * 1.5).min(length);
    let area = axis.rect(
        (
            start + (extent - width) / 2.0,
            across + (length - grip) / 2.0,
        ),
        (width, grip),
    )?;
    painter.with_part(crate::PaintPart::Handle, |p| {
        p.fill_shape(area, control_shape(p)?, color)
    })
}

#[cfg(test)]
mod tests;
