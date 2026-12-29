//! Panels, placement and delayed help shared by anchored surfaces.

use crate::shared::support::rect;
use crate::*;
use std::{cell::RefCell, rc::Rc, time::Duration};

/// Elevation shadow for transient popups: menus, dropdown lists, popovers,
/// non-modal quick picks and toolbar overflow panels.
pub(crate) const POPUP_SHADOW: crate::Shadow = crate::Shadow::POPUP;

/// Larger elevation shadow for modal dialogs, decorated floating windows and
/// floating tool-window frames.
pub(crate) const DIALOG_SHADOW: crate::Shadow = crate::Shadow::DIALOG;

/// The element an overlay owner builds around the application's own content.
///
/// It draws nothing, handles no input and gives the content its whole area, so
/// it is reached only where the content declines the pointer. It passes such a
/// point on: whether the area is claimed is up to the owner's own element.
pub(crate) fn owned_content(key: &'static str, content: Element) -> Element {
    Element::new(key, Container::new(content).framing_content())
        .structural()
        .with_pass_through(true)
}

/// The shared frame of every built-in transient popup: a `PopupBackground` fill
/// with a `PanelBorder` outline at border width, rounded by the theme corner
/// radius, and [`Shadow::POPUP`] in `ColorRole::Shadow`.
pub(crate) fn transient_panel(content: Element) -> Container {
    Container::transient_panel(content)
}
/// Content of any size inside a panel, which scrolls it both ways.
pub(crate) fn scrolling(key: &'static str, content: Element, padding: MetricRole) -> Element {
    let content = Element::new(key, Container::new(content).padding(padding)).structural();
    Element::new("scroll", ScrollArea::new(content).axes(ScrollAxes::Both)).structural()
}

/// As [`transient_panel`] without a shadow, for surfaces whose outer wrapper
/// draws the shadow itself (such as `QuickPick`, whose shadow adapts to modal
/// versus non-modal presentation).
pub(crate) fn transient_panel_plain(content: Element) -> Container {
    Container::new(content)
        .background_paint_role(crate::PaintRole::PopupBackground)
        .border_role(ColorRole::PanelBorder)
        // A surface floats above unrelated content, so it must not inherit the
        // owner's cursor: a menu over a text field would show the editor caret.
        .cursor(crate::CursorIcon::Default)
}
/// The frame of every help surface.
pub(crate) fn help_panel(content: Element) -> Container {
    Container::help_panel(content)
}
/// The text style of help surfaces.
pub(crate) const HELP_TEXT: crate::TextStyle = crate::TextStyle::Micro;
/// The text of delayed help.
pub(crate) fn help_label(text: impl Into<TextSource>) -> Label {
    Label::new(text)
        .clearing_refused()
        .style(HELP_TEXT)
        .color_role(ColorRole::OnTooltip)
}
/// Measures a help child for its owner: wrapped at `TooltipMaxWidth` or the
/// window width, whichever is narrower.
pub(crate) fn measure_help(cx: &ArrangeContext<'_>, child: usize) -> Result<Size, RuntimeError> {
    let viewport = cx.measurement().viewport();
    let width = cx
        .measurement()
        .metric(MetricRole::TooltipMaxWidth)
        .min(viewport.width());
    let help = cx.measure(
        child,
        Constraints::new(Some(width), Some(viewport.height()))?,
    )?;
    Ok(Size::new(
        help.width().min(viewport.width()),
        help.height().min(viewport.height()),
    )?)
}
/// What a component around an anchor measures: its anchor.
pub(crate) fn measure_anchor(
    cx: &MeasureContext<'_>,
    available: Constraints,
) -> Result<Size, RuntimeError> {
    if cx.is_empty() {
        Ok(Size::ZERO)
    } else {
        cx.measure(0, available)
    }
}
/// Gives the anchor all of `size`, and returns whether its surface is shown,
/// which the caller then places as child 1.
pub(crate) fn place_anchor(cx: &mut ArrangeContext<'_>, size: Size) -> Result<bool, RuntimeError> {
    if cx.len() > 2 {
        return Err(LayoutError::InvalidChild.into());
    }
    if !cx.is_empty() {
        cx.place(0, Rect::from_size(size))?;
    }
    Ok(cx.len() == 2)
}
/// The size a surface takes, which can be as large as the window.
pub(crate) fn measure_in_window(
    cx: &MeasureContext<'_>,
    child: usize,
) -> Result<Size, RuntimeError> {
    let window = cx.viewport();
    let available = Constraints::new(Some(window.width()), Some(window.height()))?;
    cx.measure(child, available)
}
pub(crate) fn arrange_surface(cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
    arrange_popup(cx, size, PopupWidth::AtLeastAnchor)
}
pub(crate) fn arrange_select(cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
    arrange_popup(cx, size, PopupWidth::SelectionList)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PopupWidth {
    AtLeastAnchor,
    SelectionList,
}

fn arrange_popup(
    cx: &mut ArrangeContext<'_>,
    size: Size,
    width_policy: PopupWidth,
) -> Result<(), RuntimeError> {
    if place_anchor(cx, size)? {
        let viewport = cx.measurement().viewport();
        let popup = measure_in_window(cx.measurement(), 1)?;
        let width = popup.width().max(size.width()).min(viewport.width());
        // The panel subtracts its own padding before measuring the list. Its
        // help wraps at the allocated width even when the anchor widens it.
        let height = if width_policy == PopupWidth::SelectionList && width < viewport.width() {
            cx.measure(1, Constraints::new(Some(width), Some(viewport.height()))?)?
                .height()
        } else {
            popup.height()
        };
        cx.place(
            1,
            rect(0.0, size.height(), width, height.min(viewport.height()))?,
        )?;
    }
    Ok(())
}

/// Shared delayed-help scheduling for tooltips and controls that present their
/// own accessible name: one 500 ms deadline while hover or focus inside the
/// anchor justifies help, and no polling. A dismissal, by Escape or a pointer
/// press, keeps hover from showing help until the pointer leaves the anchor,
/// and focus until focus leaves it, so a click that focuses a control never
/// shows its help afterwards.
#[derive(Default)]
pub(crate) struct HelpTimer {
    shown: bool,
    started: Option<Duration>,
    /// Hover shows no help until the pointer has left the anchor.
    hover_suppressed: bool,
    /// Focus inside shows no help until focus has left the anchor.
    focus_suppressed: bool,
    /// Whether focus has been inside the anchor since the dismissal.
    focus_entered: bool,
    /// Help was dismissed since the last update, which sees whether focus is
    /// inside the anchor after the dismissing press or key.
    dismissed: bool,
}
impl HelpTimer {
    /// Advances the timer for the current update from whether the pointer is
    /// over the anchor and whether focus is inside it.
    pub(crate) fn update(
        &mut self,
        cx: &mut UpdateContext,
        hovered: bool,
        focused: bool,
    ) -> Result<(), RuntimeError> {
        if !self.track(hovered, focused) {
            self.shown = false;
            self.started = None;
        } else {
            let start = *self.started.get_or_insert(cx.now());
            let deadline = start
                .checked_add(Duration::from_millis(500))
                .ok_or(RuntimeError::Exhausted)?;
            self.shown = cx.now() >= deadline;
            if !self.shown {
                cx.wake_after(deadline - cx.now())?;
            }
        }
        Ok(())
    }
    /// As [`Self::update`] while the anchor has nothing to say: follows the
    /// pointer and focus leaving, so a dismissal ends as it otherwise would,
    /// and neither shows help nor schedules a deadline.
    pub(crate) fn update_silent(&mut self, hovered: bool, focused: bool) {
        self.track(hovered, focused);
        self.shown = false;
        self.started = None;
    }
    /// Follows the pointer and focus entering and leaving; returns whether
    /// either justifies help now.
    fn track(&mut self, hovered: bool, focused: bool) -> bool {
        self.hover_suppressed &= hovered;
        // A press dismisses help before it moves focus into the anchor; once
        // focus has entered, its leaving ends the suppression.
        self.focus_entered |= focused;
        // The first update after a dismissal sees where the press or key left
        // focus; focus outside the anchor then keeps no focus suppression.
        let dismissed = std::mem::take(&mut self.dismissed);
        if !focused && (self.focus_entered || dismissed || !self.hover_suppressed) {
            self.end_focus_suppression();
        }
        (hovered && !self.hover_suppressed) || (focused && !self.focus_suppressed)
    }
    /// Whether the help surface is currently presented.
    pub(crate) fn shown(&self) -> bool {
        self.shown
    }
    /// Hides help, or cancels pending help, until the pointer and focus have
    /// left the anchor; the next update records which of them are inside. A
    /// press may move focus into the anchor before that update, which then
    /// also shows no help until it leaves.
    pub(crate) fn dismiss(&mut self) {
        self.shown = false;
        self.started = None;
        self.hover_suppressed = true;
        self.focus_suppressed = true;
        self.focus_entered = false;
        self.dismissed = true;
    }
    /// Focus left the anchor, as `focus_within_changed(false)` reports even
    /// between updates: focus coming back may show help again.
    pub(crate) fn focus_left(&mut self) {
        self.end_focus_suppression();
    }
    fn end_focus_suppression(&mut self) {
        self.focus_suppressed = false;
        self.focus_entered = false;
        self.dismissed = false;
    }
    /// Hides help and restarts the delay, for a changed help subject. A
    /// dismissal's suppression stays: activating a control that renames
    /// itself does not bring its help back.
    pub(crate) fn restart(&mut self) {
        self.shown = false;
        self.started = None;
    }
    /// Restarts for another part of the anchor the pointer moved to, such as
    /// a segment, which is its own anchor: hover suppression ends there.
    pub(crate) fn retarget(&mut self) {
        self.restart();
        self.hover_suppressed = false;
    }
}

/// Sizes a component's single help child for owners that promote it as a
/// tooltip surface; the runtime places it on its compass side.
pub(crate) fn arrange_help(cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
    if cx.len() != 1 {
        return Err(LayoutError::InvalidChild.into());
    }
    place_help(cx, 0, size)
}

/// Gives the help child at `index` its size below an owner of `size`.
pub(crate) fn place_help(
    cx: &mut ArrangeContext<'_>,
    index: usize,
    size: Size,
) -> Result<(), RuntimeError> {
    let help = measure_help(cx, index)?;
    cx.place(
        index,
        rect(0.0, size.height(), help.width(), help.height())?,
    )
}

/// Help text read from state shared with its owner, for controls whose
/// accessible name follows the hovered or active part. The owner restarts its
/// help timer when the subject changes, so this label re-reads on presentation.
pub(crate) struct SharedText {
    source: Rc<RefCell<String>>,
    text: String,
    prepared: RefCell<Option<TextLayout>>,
}
impl Component for SharedText {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.text = self.source.borrow().clone();
        Ok(())
    }
    fn measure(&self, cx: &MeasureContext<'_>, a: Constraints) -> Result<Size, RuntimeError> {
        Ok(cx
            .text(&self.text, a.width(), crate::shared::surface::HELP_TEXT)?
            .size())
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        crate::shared::support::leaf(cx)?;
        *self.prepared.borrow_mut() = Some(cx.measurement().text(
            &self.text,
            Some(size.width()),
            crate::shared::surface::HELP_TEXT,
        )?);
        Ok(())
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        if let Some(text) = self.prepared.borrow().as_ref() {
            text.paint(p, crate::Point::ZERO, p.color(ColorRole::OnTooltip))?;
        }
        Ok(())
    }
    fn inspect(&self) -> ComponentDetails {
        let mut d = ComponentDetails::default();
        d.properties
            .insert("text".into(), InspectValue::Text(self.text.clone()));
        d.semantics = Some(Semantics::new(SemanticRole::Tooltip).name(&self.text));
        d
    }
}
/// Builds a help child whose text follows shared owner state.
pub(crate) fn shared_help_child(source: Rc<RefCell<String>>) -> Element {
    Element::new(
        "help",
        crate::shared::surface::help_panel(Element::new(
            "text",
            SharedText {
                source,
                text: String::new(),
                prepared: RefCell::new(None),
            },
        )),
    )
}
