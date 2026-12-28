//! The pointer on a component's scrollbars, handled once for all of them.

use crate::{
    EventContext, Invalidation, Painter, Point, PointerButton, PointerEvent, PointerKind,
    RuntimeError, ScrollbarGeometry, ScrollbarGrab, shared::hover::resting_point,
};

/// A scrollbar thumb held by the pointer, and the bar the pointer rests over.
/// `B` tells the bars of a component with several apart.
#[derive(Debug)]
pub(crate) struct ThumbDrag<B = ()> {
    held: Option<(B, ScrollbarGrab)>,
    pointed: Option<B>,
}

impl<B> Default for ThumbDrag<B> {
    fn default() -> Self {
        Self {
            held: None,
            pointed: None,
        }
    }
}

/// What a pointer event means to the scrollbars.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ThumbInput<B = ()> {
    /// It is not theirs.
    Unused,
    /// The thumb is held where it cannot scroll.
    Held,
    /// The content scrolls to this offset along the bar.
    Scroll(B, f64),
}

impl<B: Copy + PartialEq> ThumbDrag<B> {
    pub(crate) fn is_held(&self) -> bool {
        self.held.is_some()
    }
    /// Whether `bar` is emphasized.
    pub(crate) fn is_active(&self, bar: B) -> bool {
        self.pointed == Some(bar) || self.held.is_some_and(|(held, _)| held == bar)
    }
    /// Answers a pointer event. `bars` holds the bars shown now.
    ///
    /// A press on a bar takes the thumb, or centers it under the pointer, and
    /// moving scrolls until the release. The bar under the resting pointer is
    /// emphasized; moving onto a child that takes the pointer delivers
    /// `Leave`, which ends that.
    pub(crate) fn pointer(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
        bars: impl Bars<B>,
    ) -> Result<ThumbInput<B>, RuntimeError> {
        match event.kind() {
            PointerKind::Press(PointerButton::Primary) => {
                let pressed = bar_under_pointer(cx, bars.clone());
                if let Some((bar, geometry, point)) = pressed.filter(|_| !event.is_outside()) {
                    cx.capture_pointer()?;
                    self.held = Some((bar, geometry.grab(point)));
                    cx.invalidate(Invalidation::Paint);
                    return Ok(self.target(cx, event, bars));
                }
            }
            PointerKind::Move if self.is_held() => {
                self.point(cx, bars.clone());
                return Ok(self.target(cx, event, bars));
            }
            PointerKind::Release(PointerButton::Primary) if self.is_held() => {
                let target = self.target(cx, event, bars.clone());
                self.end(cx, bars);
                return Ok(target);
            }
            PointerKind::Move => self.point(cx, bars),
            PointerKind::Leave => self.leave(cx),
            _ => {}
        }
        Ok(ThumbInput::Unused)
    }
    fn target(&self, cx: &EventContext, event: PointerEvent, bars: impl Bars<B>) -> ThumbInput<B> {
        let Some((held, grab)) = self.held else {
            return ThumbInput::Unused;
        };
        bars.into_iter()
            .find(|(bar, _)| *bar == held)
            .zip(cx.to_local(event.position()))
            .and_then(|((_, geometry), point)| geometry.offset_for_pointer(point, grab))
            .map_or(ThumbInput::Held, |offset| ThumbInput::Scroll(held, offset))
    }
    /// Ends the drag where it is, as Escape does, and returns whether there
    /// was one. The bar stays emphasized only under the resting pointer.
    pub(crate) fn end(&mut self, cx: &mut EventContext, bars: impl Bars<B>) -> bool {
        if self.held.take().is_none() {
            return false;
        }
        cx.release_pointer();
        self.point(cx, bars);
        cx.invalidate(Invalidation::Paint);
        true
    }
    fn point(&mut self, cx: &mut EventContext, bars: impl Bars<B>) {
        self.set_pointed(cx, bar_under_pointer(cx, bars).map(|(bar, ..)| bar));
    }
    /// The pointer is over none of the bars.
    pub(crate) fn leave(&mut self, cx: &mut EventContext) {
        self.set_pointed(cx, None);
    }
    fn set_pointed(&mut self, cx: &mut EventContext, pointed: Option<B>) {
        if self.pointed != pointed {
            self.pointed = pointed;
            cx.invalidate(Invalidation::Paint);
        }
    }
    /// Draws the bars.
    pub(crate) fn paint(&self, painter: &mut Painter, bars: impl Bars<B>) {
        for (bar, geometry) in bars {
            geometry.paint(painter, self.is_active(bar));
        }
    }
    /// Drops the thumb where the pointer is released later, and returns
    /// whether it was held. The bar under the pointer stays emphasized.
    pub(crate) fn drop_held(&mut self) -> bool {
        self.held.take().is_some()
    }
    /// Forgets both, where the pointer is released by the caller.
    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }
}

/// The bars a component shows now.
pub(crate) trait Bars<B>: IntoIterator<Item = (B, ScrollbarGeometry)> + Clone {}
impl<B, I: IntoIterator<Item = (B, ScrollbarGeometry)> + Clone> Bars<B> for I {}

/// The bar whose lane `point` is in.
pub(crate) fn bar_at<B>(bars: impl Bars<B>, point: Point) -> Option<(B, ScrollbarGeometry)> {
    bars.into_iter()
        .find(|(_, geometry)| geometry.track.contains(point))
}

fn bar_under_pointer<B>(
    cx: &EventContext,
    bars: impl Bars<B>,
) -> Option<(B, ScrollbarGeometry, Point)> {
    let point = resting_point(cx)?;
    bar_at(bars, point).map(|(bar, geometry)| (bar, geometry, point))
}
