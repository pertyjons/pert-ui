//! Owned anchored surfaces built on the public component contract.
mod drag;
use crate::support::rect;
use crate::*;
pub use drag::DragTooltip;
use std::time::Duration;

fn children(anchor: Element, content: Element) -> Vec<Element> {
    vec![
        Element::new("anchor", Container::new(anchor)).structural(),
        Element::new(
            "popup",
            transient_panel(
                Element::new(
                    "scroll",
                    ScrollArea::new(
                        Element::new(
                            "surface",
                            Container::new(content).padding(MetricRole::ControlPaddingX),
                        )
                        .structural(),
                    )
                    .axes(ScrollAxes::Both),
                )
                .structural(),
            ),
        )
        .structural(),
    ]
}
/// Elevation shadow for transient popups: menus, dropdown lists, popovers,
/// non-modal quick picks and toolbar overflow panels.
pub(crate) const POPUP_SHADOW: crate::Shadow = crate::Shadow::POPUP;

/// Larger elevation shadow for modal dialogs, decorated floating windows and
/// floating tool-window frames.
pub(crate) const DIALOG_SHADOW: crate::Shadow = crate::Shadow::DIALOG;

/// The shared frame of every built-in transient popup: a `PopupBackground` fill
/// with a `PanelBorder` outline at border width, rounded by the theme corner
/// radius, and [`Shadow::POPUP`] in `ColorRole::Shadow`.
pub(crate) fn transient_panel(content: Element) -> Container {
    Container::transient_panel(content)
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
    if cx.len() > 2 {
        return Err(LayoutError::InvalidChild.into());
    }
    if !cx.is_empty() {
        cx.place(0, Rect::from_size(size))?;
    }
    if cx.len() == 2 {
        let viewport = cx.measurement().viewport();
        let available = Constraints::new(Some(viewport.width()), Some(viewport.height()))?;
        let popup = cx.measure(1, available)?;
        let width = popup.width().max(size.width()).min(viewport.width());
        // The panel subtracts its own padding before measuring the list. Its
        // help wraps at the allocated width even when the anchor widens it.
        let height = if width_policy == PopupWidth::SelectionList && width < viewport.width() {
            cx.measure(1, Constraints::new(Some(width), available.height())?)?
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
type DismissHandler =
    Box<dyn FnMut(&mut EventContext, SurfaceDismissal) -> Result<(), RuntimeError>>;

/// An anchored nonmodal surface with retained content and automatic placement.
///
/// The caller supplies an open-state signal, an anchor and content. False is
/// closed; true admits a surface above ordinary drawing and outside ancestor clips.
/// The surface is a rounded Surface panel with a PanelBorder outline and
/// ControlPaddingX inside; content scrolls inside the fixed frame.
/// Placement prefers below, flips above when needed and constrains/scrolls oversized
/// content inside the window. Anchor movement follows layout without polling.
/// The surface never overlaps its anchor: with no room on either side the request
/// is refused with [`SurfaceDismissal::NoSpace`] and the signal returns to false.
/// A popover mounted directly as a root is allocated the whole viewport, so it is
/// always refused; mount it inside a layout container such as a `Column`.
/// Escape/outside press, focus leaving, clipped/hidden/removed owners and window
/// focus loss set the signal false. Focus leaves when it moves out of the
/// content after having been inside it, also to the popover's own anchor (Tab,
/// Shift+Tab or [`Runtime::focus`](crate::Runtime::focus)); focus then stays
/// where it moved. A press on non-focusable content keeps focus that is
/// already inside the content. When the content has nothing focusable, focus
/// stays where it was, such as on the anchor, and a press on the content can
/// move it to a focusable ancestor outside, which closes the popover (see
/// [`Component::focusable`](crate::Component::focusable)). Outside presses and
/// their releases are consumed.
/// One independent interactive chain is open per window; nested popovers are allowed.
/// Admission focuses the first eligible descendant; closing restores a surviving
/// opener unless focus intentionally moved elsewhere. Hidden content retains state.
///
/// For surfaces constructed with [`Self::new`], compatible redescription
/// reconciles anchor and content by key and adopts a replacement external open
/// signal from the next update. The replaced signal is no longer read or written.
/// [`Self::on_dismiss`] reports why the framework closed the surface; closing
/// it by writing the signal is the application's own act and reports nothing.
/// [`ColorPicker::into_popover`] instead owns one retained composition: its
/// initial anchor, picker binding/options and open state survive redescription.
/// Ownership is fixed at mount; changing construction mode requires a new key.
#[must_use]
pub struct Popover {
    children: Vec<Element>,
    open: Signal<bool>,
    shown: bool,
    /// A convenience controller owns its initial anchor/content and open state.
    /// This policy remains fixed for the mounted incarnation.
    retain_parts: bool,
    /// The change handler of a [`ColorPicker`](crate::ColorPicker) this
    /// owned surface retains: a new description's handler reaches it here.
    picker_changed: Option<crate::color_picker::ChangeSlot>,
    on_dismiss: Option<DismissHandler>,
}
description_debug!(Popover);
impl Popover {
    pub(crate) fn empty(open: Signal<bool>) -> Self {
        Self {
            children: Vec::new(),
            open,
            shown: false,
            retain_parts: false,
            picker_changed: None,
            on_dismiss: None,
        }
    }
    pub(crate) fn set_list_content(&mut self, anchor: Element, content: Element) {
        self.children = vec![
            Element::new("anchor", Container::new(anchor)).structural(),
            Element::new(
                "popup",
                transient_panel(content).padding(MetricRole::ControlPaddingX),
            )
            .structural(),
        ];
    }

    /// Creates a surface; an anchor Button may set the supplied signal to open it.
    /// All elements and the signal belong to the mounting runtime's UI thread.
    /// Compatible redescription adopts a replacement external signal and
    /// reconciles children. A convenience-owned surface from
    /// [`ColorPicker::into_popover`] retains its controller and initial parts;
    /// changing between these ownership modes requires a new element key.
    pub fn new(open: impl Into<Signal<bool>>, anchor: Element, content: Element) -> Self {
        let open: Signal<bool> = open.into();
        Self {
            children: children(anchor, content),
            open,
            shown: false,
            retain_parts: false,
            picker_changed: None,
            on_dismiss: None,
        }
    }
    /// Runs after the framework closed the surface, with the reason: Escape,
    /// an outside press, focus leaving, a hidden or removed owner, lost
    /// window focus, a clipped anchor or no space. It runs in the event
    /// phase, after the open signal was set to false, and may write state.
    /// A close the application performs by writing the signal is not a
    /// dismissal and reports nothing, so the handler sees only the user's and
    /// the framework's closes. Describing the surface again replaces the
    /// handler, or removes it when the new description has none, including on
    /// a convenience-owned surface. A failure propagates through input
    /// routing; the surface stays closed and the same close is not reported
    /// again when the runtime retries a deferred dismissal. Hiding or
    /// removing the owner of a surface the application already closed
    /// reports nothing either.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{
    ///     Element, KeyAction, KeyCode, Label, Popover, Runtime, SurfaceDismissal, Viewport,
    /// };
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
    /// ui.set_viewport(Viewport::new(300.0, 200.0, 1.0)?)?;
    /// let open = ui.signal(false);
    /// let reason = ui.signal(None);
    /// let report = reason.clone();
    /// let popover = Popover::new(
    ///     open.clone(),
    ///     Element::new("anchor", Label::new("Anchor")),
    ///     Element::new("content", Label::new("Content")),
    /// )
    /// .on_dismiss(move |_, why| report.set(Some(why)));
    /// ui.mount_tree(Element::new("root", pert_ui::Column::new([
    ///     Element::new("popover", popover),
    /// ])))?;
    /// ui.flush(std::time::Duration::ZERO)?;
    /// open.set(true)?;
    /// ui.flush(std::time::Duration::ZERO)?;
    /// ui.key_input(KeyCode::Escape, KeyAction::Press)?;
    /// ui.key_input(KeyCode::Escape, KeyAction::Release)?;
    /// ui.flush(std::time::Duration::ZERO)?;
    /// assert_eq!(reason.get()?, Some(SurfaceDismissal::Escape));
    /// assert!(!open.get()?);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn on_dismiss(
        mut self,
        dismiss: impl FnMut(&mut EventContext, SurfaceDismissal) -> Result<(), RuntimeError> + 'static,
    ) -> Self {
        self.on_dismiss = Some(Box::new(dismiss));
        self
    }
    /// Creates a convenience surface whose initial parts and open state form one
    /// retained controller. Rebinding or changing ownership requires a new key.
    pub(crate) fn owned(open: Signal<bool>, anchor: Element, content: Element) -> Self {
        Self {
            retain_parts: true,
            ..Self::new(open, anchor, content)
        }
    }
    /// Carries a retained picker's change handler through redescription.
    pub(crate) fn carrying(mut self, changed: crate::color_picker::ChangeSlot) -> Self {
        self.picker_changed = Some(changed);
        self
    }
}
impl Component for Popover {
    fn retain_initial_children(&self) -> bool {
        self.retain_parts
    }
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        // The handler replaces unconditionally, like any callback, before the
        // ownership rules below decide what else the description changes.
        self.on_dismiss = next.on_dismiss;
        // The retained picker keeps everything but its handler, which follows
        // the description like any callback.
        if let (Some(mine), Some(next)) = (&self.picker_changed, &next.picker_changed) {
            mine.replace_from(next);
        }
        if self.retain_parts || self.open.read_only().same_source(&next.open.read_only()) {
            return None;
        }
        // The next update reads the new signal and shows or hides the surface.
        self.open = next.open;
        Some(Invalidation::Layout)
    }
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.children)
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.shown = cx.read(&self.open)?;
        Ok(())
    }
    fn child_visible(&self, key: &str) -> bool {
        key != "popup" || self.shown
    }
    fn child_surface(&self, key: &str) -> Option<SurfaceKind> {
        (key == "popup").then_some(SurfaceKind::Popover)
    }
    fn dismiss_surface(
        &mut self,
        cx: &mut EventContext,
        reason: SurfaceDismissal,
    ) -> Result<(), RuntimeError> {
        // The runtime asks every owner of a surface child, shown or not. A
        // surface the application already closed through its signal has
        // nothing to dismiss when its owner is hidden or removed, and a
        // dismissal the runtime retries after the handler failed must not
        // report the same close twice: the signal was set before the handler
        // ran, so a false signal here means the close is already complete.
        if !self.open.get()? {
            self.shown = false;
            return Ok(());
        }
        self.open.set(false)?;
        self.shown = false;
        if let Some(dismiss) = &mut self.on_dismiss {
            dismiss(cx, reason)?;
        }
        Ok(())
    }
    fn measure(&self, cx: &MeasureContext<'_>, a: Constraints) -> Result<Size, RuntimeError> {
        measure_anchor(cx, a)
    }
    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
        if cx.is_empty() {
            Ok(SizeLimits::default())
        } else {
            cx.limits(0)
        }
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, s: Size) -> Result<(), RuntimeError> {
        arrange_surface(cx, s)
    }
    fn keyboard_event(
        &mut self,
        _: &mut EventContext,
        _: KeyEvent,
        _: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        Ok(InputOutcome::Ignored)
    }
    fn inspect(&self) -> ComponentDetails {
        let mut d = ComponentDetails::default();
        d.properties
            .insert("open".into(), InspectValue::Bool(self.shown));
        d.semantics = Some(
            Semantics::new(SemanticRole::Popover)
                .expanded(self.shown)
                .enabled_actions(self.shown.then_some(SemanticAction::Dismiss)),
        );
        d
    }
}

/// Delayed, noninteractive help for an anchor's hover or descendant keyboard focus.
///
/// Help is small `TextStyle::Micro` text in `ColorRole::OnTooltip` on a
/// `PaintRole::TooltipBackground` fill with a `ColorRole::TooltipBorder`
/// outline and `MetricRole::TooltipPadding`; by default these follow the
/// other floating panels' colors, and the theme can restyle help alone. Text
/// wraps at `MetricRole::TooltipMaxWidth`. Help shows after 500 ms using the
/// shared runtime scheduler, on one of eight compass sides of the anchor that
/// the pointer's position over it chooses: its upper, lower, left and right
/// thirds prefer north, south, west and east, corners combine them, and the
/// middle prefers north, as does help shown for keyboard focus. It keeps
/// `MetricRole::TooltipGap` from the anchor and never covers it; a side
/// without room in the window gives way to another, as the
/// [tooltip help contract](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/input-focus.md#tooltip-help)
/// orders them. The side stays while the help is shown.
///
/// Leaving hover and focus, window focus loss, hiding/removal or a fully
/// clipped anchor cancels presentation. Any pointer press in the window hides
/// shown help without being consumed, and a press on the anchor also cancels
/// pending help. An unmodified Escape press dismisses shown help in the
/// window and takes that Escape, so a second Escape reaches surfaces, the
/// focused component and commands as usual; with no help shown, Escape is not
/// consumed. After a press or Escape, hover shows no help until the pointer
/// has left the anchor, and focus inside none until focus has left it, so a
/// click that focuses the anchor never brings its help back. No polling,
/// independent timer, focus capture or interactive tooltip content is
/// introduced.
///
/// Re-describing the tooltip under the same key reconciles its anchor and help
/// by key, so new help text applies; the show delay and any suppression after
/// dismissal are retained.
#[must_use]
pub struct Tooltip {
    content: Option<(Element, Element)>,
    shadow: Option<(Shadow, crate::containers::ShadowColor)>,
    timer: HelpTimer,
}
description_debug!(Tooltip);
impl Tooltip {
    /// Wraps an anchor with default-styled help text and a 500 ms show delay.
    /// The text is a [`TextSource`]: fixed plain or rich content, or a binding
    /// the help follows, for controls whose accessible name changes with their
    /// state. Text changes remeasure the help when needed. The panel follows
    /// its content width, and its text wraps at `MetricRole::TooltipMaxWidth`
    /// or the window width; a wider anchor does not stretch short help text.
    /// Help text its [`Label`] cannot prepare, such
    /// as text too long to lay out at the panel's width, is refused as the
    /// label documents, and the panel is then empty rather than showing
    /// earlier text.
    pub fn new(anchor: Element, text: impl Into<TextSource>) -> Self {
        Self::with_help(anchor, Label::new(text).clearing_refused())
    }
    /// Wraps an anchor that presents a registered command, such as a
    /// [`Button::command_icon`](crate::Button::command_icon), with help naming
    /// the command and its first shortcut, for example `Undo (Ctrl+Z)`, as a
    /// menu row shows them. The shortcut follows
    /// [`Runtime::command_shortcuts`](crate::Runtime::command_shortcuts), so
    /// rebinding the command updates the help; a command without shortcuts
    /// shows its name alone. The name is the one the command has when the
    /// tooltip is built, and unregistering the command later leaves the help
    /// with its last name and shortcut. Otherwise this is [`Self::new`].
    ///
    /// # Errors
    /// `StaleCommand` if the command is no longer registered, and the errors of
    /// [`ReadSignal::map`] when called where a binding cannot be derived, such
    /// as `WriteDuringInspection` inside an inspection callback.
    pub fn command(
        ui: &crate::Runtime,
        anchor: Element,
        command: &crate::CommandId,
    ) -> Result<Self, RuntimeError> {
        let name = ui.command_name(command)?.to_owned();
        let help = ui
            .command_shortcuts(command)?
            .map(move |chords| match chords.first() {
                Some(chord) => format!("{name} ({chord})"),
                None => name.clone(),
            })?;
        Ok(Self::new(anchor, help))
    }
    fn with_help(anchor: Element, help: Label) -> Self {
        let help = help.style(HELP_TEXT).color_role(ColorRole::OnTooltip);
        Self {
            content: Some((anchor, Element::new("help", help).structural())),
            shadow: None,
            timer: HelpTimer::default(),
        }
    }
    /// Sets an outer shadow with a literal color, replacing either earlier
    /// shadow. Default is none. Window and anchor clip the shadow without
    /// changing placement, measurements or hit testing.
    pub fn shadow(mut self, shadow: Shadow, color: Color) -> Self {
        self.shadow = Some((shadow, crate::containers::ShadowColor::Literal(color)));
        self
    }
    /// Like [`Self::shadow`], following a theme color such as [`ColorRole::Shadow`].
    pub fn shadow_role(mut self, shadow: Shadow, role: ColorRole) -> Self {
        self.shadow = Some((shadow, crate::containers::ShadowColor::Role(role)));
        self
    }
}
impl Component for Tooltip {
    fn take_children(&mut self) -> Vec<Element> {
        let Some((anchor, help)) = self.content.take() else {
            return Vec::new();
        };
        vec![
            Element::new("anchor", Container::new(anchor)).structural(),
            Element::new("popup", decorated_help(help, self.shadow)).structural(),
        ]
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let (hovered, focused) = (cx.hovered(), cx.focus_within());
        self.timer.update(cx, hovered, focused)
    }
    fn child_visible(&self, key: &str) -> bool {
        key != "popup" || self.timer.shown()
    }
    fn child_surface(&self, key: &str) -> Option<SurfaceKind> {
        (key == "popup").then_some(SurfaceKind::Tooltip)
    }
    fn dismiss_surface(
        &mut self,
        _: &mut EventContext,
        _: SurfaceDismissal,
    ) -> Result<(), RuntimeError> {
        self.timer.dismiss();
        Ok(())
    }
    fn focus_within_changed(
        &mut self,
        _: &mut EventContext,
        within: bool,
    ) -> Result<(), RuntimeError> {
        if !within {
            self.timer.focus_left();
        }
        Ok(())
    }
    fn measure(&self, cx: &MeasureContext<'_>, a: Constraints) -> Result<Size, RuntimeError> {
        measure_anchor(cx, a)
    }
    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
        // The wrapper is its anchor's size, so it keeps the anchor's limits.
        if cx.is_empty() {
            Ok(SizeLimits::default())
        } else {
            cx.limits(0)
        }
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, s: Size) -> Result<(), RuntimeError> {
        if cx.len() > 2 {
            return Err(LayoutError::InvalidChild.into());
        }
        if !cx.is_empty() {
            cx.place(0, Rect::from_size(s))?;
        }
        if cx.len() == 2 {
            // The runtime moves help to its compass side; this is its size.
            let help = measure_help(cx, 1)?;
            cx.place(1, rect(0.0, s.height(), help.width(), help.height())?)?;
        }
        Ok(())
    }
    fn keyboard_event(
        &mut self,
        _: &mut EventContext,
        _: KeyEvent,
        _: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        Ok(InputOutcome::Ignored)
    }
    fn inspect(&self) -> ComponentDetails {
        let mut d = ComponentDetails::default();
        d.properties
            .insert("open".into(), InspectValue::Bool(self.timer.shown()));
        d.semantics = Some(Semantics::new(SemanticRole::Tooltip).expanded(self.timer.shown()));
        d
    }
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
    let help = measure_help(cx, 0)?;
    cx.place(0, rect(0.0, size.height(), help.width(), help.height())?)
}

/// Delayed pointer help for individually painted parts of one component.
///
/// Keep one helper on the UI thread per mounted owner. Use stable, distinct
/// keys, even when two parts have the same caption. The first part waits
/// 500 ms. Moving directly to another part while shown switches immediately.
/// Leaving, dragging or changing parts while waiting starts a fresh delay on
/// the next eligible part. A press or Escape suppresses the dismissed part
/// until the pointer leaves it. Keyboard focus alone never shows part help.
/// For a whole control with keyboard help use [`Tooltip`].
///
/// The owner supplies hit testing, forwards moves, presses and departures,
/// and includes [`Self::panel`] among its self-managed children. Reserve
/// the key `help` for it. Keep forwarding dismissals for Escape and presses
/// elsewhere. Like [`UpdateContext::request_children`], this requires an
/// owner that manages its children for the rest of the mount.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::component::*;
/// #[derive(Default)]
/// struct Strip { help: PartTooltip<bool> }
/// impl Component for Strip {
///     fn pointer_input(&mut self, cx: &mut EventContext, e: PointerEvent)
///         -> Result<InputOutcome, RuntimeError> {
///         let right = cx.to_local(e.position()).map(|p| p.x() >= 50.0);
///         match e.kind() {
///             PointerKind::Move => self.help.point(cx, right),
///             PointerKind::Press(_) => {
///                 self.help.point(cx, right);
///                 self.help.dismiss(cx);
///             }
///             _ => {}
///         }
///         Ok(InputOutcome::Ignored)
///     }
///     fn hover_changed(&mut self, cx: &mut EventContext, inside: bool) {
///         if !inside { self.help.point(cx, None); }
///     }
///     fn dismiss_surface(&mut self, cx: &mut EventContext, _: SurfaceDismissal)
///         -> Result<(), RuntimeError> {
///         self.help.dismiss(cx);
///         Ok(())
///     }
///     fn child_surface(&self, key: &str) -> Option<SurfaceKind> {
///         (key == "help").then_some(SurfaceKind::Tooltip)
///     }
///     fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
///         let part = self.help.hovered().copied().map(|right| {
///             Rect::new(if right { 50.0 } else { 0.0 }, 0.0, 50.0, 24.0)
///                 .map(|rect| (right, rect))
///         }).transpose()?;
///         if self.help.update(cx, part, false, |right| {
///             if *right { "Right".into() } else { "Left".into() }
///         })? {
///             cx.request_children(self.help.panel().into_iter().collect());
///         }
///         Ok(())
///     }
///     fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
///         Ok(Size::from([100, 24]))
///     }
///     fn arrange(&self, cx: &mut ArrangeContext<'_>, _: Size) -> Result<(), RuntimeError> {
///         self.help.arrange(cx, 0)
///     }
/// }
/// # let mut ui = pert_ui::Runtime::with_fonts(pert_ui::FontSource::none());
/// # ui.mount_tree(Element::new("strip", Strip::default()))?;
/// # Ok::<(), RuntimeError>(())
/// ```
#[must_use]
pub struct PartTooltip<K> {
    over: Option<K>,
    timer: HelpTimer,
    anchor: Option<Rect>,
    adopted_anchor: Option<Rect>,
    text: Option<String>,
    shadow: Option<(Shadow, crate::containers::ShadowColor)>,
}
description_debug!(PartTooltip<K>);
impl<K> Default for PartTooltip<K> {
    fn default() -> Self {
        Self {
            over: None,
            timer: HelpTimer::default(),
            anchor: None,
            adopted_anchor: None,
            text: None,
            shadow: None,
        }
    }
}
impl<K: Eq> PartTooltip<K> {
    /// Starts hidden with no shadow or scheduled work.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the panel's outer shadow in a literal color before mounting.
    /// Replaces either earlier shadow. The window and anchor clip the shadow.
    pub fn shadow(mut self, shadow: Shadow, color: Color) -> Self {
        self.shadow = Some((shadow, crate::containers::ShadowColor::Literal(color)));
        self
    }
    /// Like [`Self::shadow`], following a theme color such as [`ColorRole::Shadow`].
    pub fn shadow_role(mut self, shadow: Shadow, role: ColorRole) -> Self {
        self.shadow = Some((shadow, crate::containers::ShadowColor::Role(role)));
        self
    }
    /// Records a move or press over a part, or `None` on leaving it.
    /// Repeating the same key schedules no work.
    pub fn point(&mut self, cx: &EventContext, over: Option<K>) {
        if self.over != over {
            self.retarget(over);
            cx.invalidate(Invalidation::Paint);
        }
    }
    fn retarget(&mut self, over: Option<K>) {
        if self.over != over && (over.is_none() || !self.timer.shown()) {
            self.timer.retarget();
        }
        self.over = over;
    }
    /// The latest hit from [`Self::point`] or [`Self::update`], even while suppressed.
    pub fn hovered(&self) -> Option<&K> {
        self.over.as_ref()
    }

    /// Cancels pending or visible help. Call on every press after hit testing,
    /// even before a child exists, and from [`Component::dismiss_surface`].
    pub fn dismiss(&mut self, cx: &EventContext) {
        self.timer.dismiss();
        cx.invalidate(Invalidation::Paint);
    }

    /// Advances help for the current key and rectangle in owner-local logical
    /// coordinates. Recompute the hit if content moved under a still pointer.
    /// Pass `None` for a miss and set `busy` during drags to suspend the delay.
    /// Formats text only on visible updates. Moving the anchor requests layout.
    ///
    /// Returns true when the owner must request its children again, including
    /// [`Self::panel`]. Also include the panel on independent sibling changes.
    ///
    /// # Errors
    /// Returns the runtime's scheduling error if the deadline cannot be represented.
    pub fn update(
        &mut self,
        cx: &mut UpdateContext,
        part: Option<(K, Rect)>,
        busy: bool,
        text: impl FnOnce(&K) -> String,
    ) -> Result<bool, RuntimeError> {
        let (key, rect) = part.filter(|(_, r)| !r.is_empty()).unzip();
        self.retarget(key);
        if busy {
            self.timer.update_silent(self.over.is_some(), false);
        } else {
            self.timer.update(cx, self.over.is_some(), false)?;
        }
        let shown = self.over.as_ref().filter(|_| self.timer.shown());
        let anchor = shown.and(rect);
        if cx.children_adopted() {
            self.adopted_anchor = self.anchor;
        }
        if anchor != self.anchor {
            self.anchor = anchor;
            cx.request_layout();
        }
        let next = shown.map(text);
        let changed = self.text != next;
        self.text = next;
        Ok(changed || !cx.children_adopted())
    }
    /// The current themed tooltip child with key `help`, absent while hidden.
    /// Declare its surface as [`SurfaceKind::Tooltip`] in the owner.
    #[must_use]
    pub fn panel(&self) -> Option<Element> {
        Some(help_child(
            "help",
            self.text.as_ref()?.clone().into(),
            self.shadow,
        ))
    }
    /// Measures and places the panel at its visible child index using the
    /// theme width and window limits. Does nothing while hidden. After a
    /// rejected child request, places the retained panel at its prior anchor.
    /// If layout changes hit geometry, call [`ArrangeContext::request_update`]
    /// when that geometry changes so the same flush refreshes the hit.
    ///
    /// # Errors
    /// Returns layout errors for a wrong child index or failed measurement or placement.
    pub fn arrange(&self, cx: &mut ArrangeContext<'_>, index: usize) -> Result<(), RuntimeError> {
        let anchor = if cx.children_adopted() {
            self.anchor
        } else {
            self.adopted_anchor
        };
        if let Some(anchor) = anchor {
            arrange_anchored_help(cx, index, "help", anchor)?;
        }
        Ok(())
    }
}

fn help_child(
    key: &str,
    text: TextSource,
    shadow: Option<(Shadow, crate::containers::ShadowColor)>,
) -> Element {
    let label = Label::new(text)
        .clearing_refused()
        .style(HELP_TEXT)
        .color_role(ColorRole::OnTooltip);
    Element::new(key, decorated_help(Element::new("text", label), shadow))
}

fn arrange_anchored_help(
    cx: &mut ArrangeContext<'_>,
    index: usize,
    key: &str,
    anchor: Rect,
) -> Result<(), RuntimeError> {
    if cx.measurement().key(index)? != key {
        return Err(LayoutError::InvalidChild.into());
    }
    let size = measure_help(cx, index)?;
    cx.place(index, Rect::from_size(size))?;
    cx.set_help_anchor(anchor);
    Ok(())
}

fn decorated_help(
    content: Element,
    shadow: Option<(Shadow, crate::containers::ShadowColor)>,
) -> Container {
    use crate::containers::ShadowColor;
    let panel = help_panel(content);
    match shadow {
        Some((shadow, ShadowColor::Literal(color))) => panel.shadow(shadow, color),
        Some((shadow, ShadowColor::Role(role))) => panel.shadow_role(shadow, role),
        None => panel,
    }
}
