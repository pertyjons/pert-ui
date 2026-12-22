use super::*;

#[derive(Clone, Copy, PartialEq)]
enum State {
    Hidden,
    Visible(Point),
    Dismissed,
}

/// Immediate, non-interactive value feedback during one owner's drag.
///
/// Mount [`Self::panel`] once as a [`SurfaceKind::Tooltip`] child. Forward
/// visibility and layout as below. The retained label follows a private UI
/// signal. No hover delay, focus change, input capture or timer is added.
/// The owner chooses when a drag starts and what a cancellation undoes.
/// Call [`Self::finish`] on release and cancellation, and [`Self::reset`]
/// from [`Component::input_reset`]. Keep the helper and its panel together
/// when re-describing the owner.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::component::*;
/// struct Pad { tip: DragTooltip, dragging: bool }
/// impl Pad {
///     fn end(&mut self, cx: &EventContext) {
///         self.dragging = false;
///         self.tip.finish(cx);
///         cx.release_pointer();
///     }
/// }
/// impl Component for Pad {
///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
///     fn take_children(&mut self) -> Vec<Element> { vec![self.tip.panel()] }
///     fn child_surface(&self, key: &str) -> Option<SurfaceKind> {
///         (key == "drag-tip").then_some(SurfaceKind::Tooltip)
///     }
///     fn child_visible(&self, _: &str) -> bool { self.tip.is_visible() }
///     fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
///         Ok(Size::from([240, 120]))
///     }
///     fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
///         self.tip.arrange(cx, 0, size)
///     }
///     fn pointer_input(&mut self, cx: &mut EventContext, e: PointerEvent)
///         -> Result<InputOutcome, RuntimeError> {
///         match e.kind() {
///             PointerKind::Press(PointerButton::Primary) => {
///                 cx.capture_pointer()?;
///                 cx.request_focus();
///                 self.dragging = true;
///             }
///             PointerKind::Move if self.dragging => {
///                 if let Some(p) = cx.to_local(e.position()) {
///                     let text = format!("X {:.0}  Y {:.0}", p.x(), p.y());
///                     self.tip.show(cx, p, text)?;
///                 }
///             }
///             PointerKind::Release(PointerButton::Primary) if self.dragging => self.end(cx),
///             _ => return Ok(InputOutcome::Ignored),
///         }
///         Ok(InputOutcome::Handled)
///     }
///     fn focusable(&self) -> bool { true }
///     // Escape reaches the owner directly while the panel is hidden.
///     fn keyboard_event(&mut self, cx: &mut EventContext, e: KeyEvent, keys: &KeyboardState)
///         -> Result<InputOutcome, RuntimeError> {
///         if self.dragging && e.transition == KeyTransition::Pressed
///             && keys.control_key(e) == KeyCode::Escape {
///             self.end(cx);
///             return Ok(InputOutcome::Handled);
///         }
///         Ok(InputOutcome::Ignored)
///     }
///     fn focus_lost(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
///         if self.dragging { self.end(cx); }
///         Ok(())
///     }
///     fn dismiss_surface(&mut self, cx: &mut EventContext, why: SurfaceDismissal)
///         -> Result<(), RuntimeError> {
///         if why == SurfaceDismissal::Escape { self.end(cx); }
///         else { self.tip.dismiss(cx); }
///         Ok(())
///     }
///     fn cancel_input(&mut self, cx: &mut EventContext) { self.end(cx); }
///     fn input_reset(&mut self) { self.dragging = false; self.tip.reset(); }
/// }
/// let mut ui = pert_ui::Runtime::with_fonts(pert_ui::FontSource::none());
/// let pad = Pad { tip: DragTooltip::new(&ui), dragging: false };
/// ui.mount_tree(Element::new("pad", pad))?;
/// # Ok::<(), RuntimeError>(())
/// ```
#[must_use]
pub struct DragTooltip {
    text: Signal<String>,
    state: State,
    shadow: Option<(Shadow, crate::shared::chrome::ShadowColor)>,
}
description_debug!(DragTooltip);

impl DragTooltip {
    /// Creates a hidden readout on the owning UI runtime, without a shadow.
    /// The owner may be the runtime or an update or event context on it.
    pub fn new(ui: &impl crate::StateOwner) -> Self {
        Self {
            text: ui.signal(String::new()),
            state: State::Hidden,
            shadow: None,
        }
    }

    /// Sets a literal outer shadow before mounting, replacing any earlier shadow.
    pub fn shadow(mut self, shadow: Shadow, color: Color) -> Self {
        self.shadow = Some((shadow, crate::shared::chrome::ShadowColor::Literal(color)));
        self
    }

    /// Sets a themed outer shadow before mounting, replacing any earlier shadow.
    pub fn shadow_role(mut self, shadow: Shadow, role: ColorRole) -> Self {
        self.shadow = Some((shadow, crate::shared::chrome::ShadowColor::Role(role)));
        self
    }

    /// Returns the retained child keyed `drag-tip`. Reserve that key for the
    /// panel and declare its surface as [`SurfaceKind::Tooltip`].
    pub fn panel(&self) -> Element {
        help_child("drag-tip", self.text.read_only().into(), self.shadow)
    }

    /// Whether the owner should include the panel in layout and painting.
    #[must_use]
    pub fn is_visible(&self) -> bool {
        matches!(self.state, State::Visible(_))
    }

    /// Shows or updates plain text in the event phase. Pass the pointer in
    /// owner-local logical pixels, or repeat a fixed point to update in place.
    /// The window can change sides to fit new text. Repeating the same point
    /// and text schedules no work. Ignored after dismissal until the drag ends.
    /// Text refused by the label clears the displayed value.
    ///
    /// # Errors
    /// Returns [`Signal::set`] errors without moving the anchor.
    pub fn show(
        &mut self,
        cx: &EventContext,
        at: Point,
        text: impl Into<String>,
    ) -> Result<(), RuntimeError> {
        if self.state != State::Dismissed {
            self.text.set(text.into())?;
            self.transition(cx, State::Visible(at));
        }
        Ok(())
    }

    fn transition(&mut self, cx: &EventContext, next: State) {
        if self.state != next {
            let visible = self.is_visible();
            self.state = next;
            if visible || self.is_visible() {
                cx.invalidate(Invalidation::Layout);
            }
        }
    }

    /// Hides a visible panel and suppresses further updates for this gesture.
    /// Ignored while hidden, including the press starting a drag.
    /// Forward presses from [`Component::dismiss_surface`]. Escape reaches
    /// visible help first, so cancel the gesture there if appropriate.
    pub fn dismiss(&mut self, cx: &EventContext) {
        if self.is_visible() {
            self.transition(cx, State::Dismissed);
        }
    }

    /// Ends the gesture on release or cancellation and permits the next one.
    pub fn finish(&mut self, cx: &EventContext) {
        self.transition(cx, State::Hidden);
    }

    /// Clears placement and suppression during [`Component::input_reset`].
    /// Does not schedule layout. In events use [`Self::finish`].
    pub fn reset(&mut self) {
        self.state = State::Hidden;
    }

    /// Places the visible panel at its visible child index. Pass the owner's
    /// allocated size. The anchor center stays within it during capture, with
    /// five logical pixels of clearance on each side before the theme gap.
    /// The window places the panel and clips it at the viewport.
    ///
    /// # Errors
    /// Returns a layout error for the wrong child, failed measurement or placement.
    pub fn arrange(
        &self,
        cx: &mut ArrangeContext<'_>,
        index: usize,
        size: Size,
    ) -> Result<(), RuntimeError> {
        if let State::Visible(at) = self.state {
            let x = at.x().clamp(0., size.width());
            let y = at.y().clamp(0., size.height());
            arrange_anchored_help(cx, index, "drag-tip", Rect::new(x - 5., y - 5., 10., 10.)?)?;
        }
        Ok(())
    }
}
