//! Owned anchored surfaces built on the public component contract.
use crate::layout::rect;
use crate::*;
use std::time::Duration;

/// Presentation and input policy for an owner's promoted child subtree.
///
/// A pointer press inside an admitted interactive surface keeps focus that is
/// already inside it rather than moving it to a focusable ancestor outside;
/// see [`Component::focusable`](crate::Component::focusable).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SurfaceKind {
    /// Interactive nonmodal surface. Shared routing transfers focus on admission,
    /// consumes outside presses, dismisses on Escape and restores the opener.
    Popover,
    /// Noninteractive help. Drawing is lifted but pointer/focus routing skips the
    /// entire subtree. It must not contain interactive children. The runtime
    /// places it on the compass side of its owner's bounds that the pointer
    /// chose when it was shown, `MetricRole::TooltipGap` away and never over
    /// the owner; an owner that names one of several parts it paints gives
    /// that part's rectangle instead with
    /// [`ArrangeContext::set_help_anchor`](crate::ArrangeContext::set_help_anchor).
    /// The runtime and dismisses it on any pointer press in the window and on
    /// an unmodified Escape. The owner supplies the look, the show delay and
    /// the child's visibility, and should keep it hidden after
    /// `dismiss_surface` until the pointer and focus have left; wrapping a
    /// [`Tooltip`] provides all of it. See the
    /// [tooltip help contract](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts.md#tooltip-help)
    /// describes.
    Tooltip,
    /// Window-modal content, centered in the window. Blocks input outside its
    /// subtree; Escape requests cancellation and outside presses are consumed.
    Dialog,
    /// Application-modal content in one available root. Blocks every other root
    /// until its admitted chain closes; unrelated modal admission is rejected.
    ApplicationDialog,
    /// Modal content centered/clipped within its logical owner's allocation.
    /// Only that owner's subtree is blocked; unrelated views remain interactive.
    ViewDialog,
    /// Nonmodal notifications placed at the bottom right of the window. Admission
    /// never transfers focus and outside presses do not dismiss notifications.
    Notification,
    /// A submenu using its owner's supplied child placement, preferring the right
    /// side and flipping left within the window. Shares popover dismissal rules.
    Submenu,
    /// A context menu at the owner's supplied local child position, constrained
    /// to the window. Shares popover focus and dismissal rules.
    ContextMenu,
}
impl SurfaceKind {
    pub(crate) fn nonmodal(self) -> bool {
        matches!(self, Self::Popover | Self::Submenu | Self::ContextMenu)
    }
    pub(crate) fn modal(self) -> bool {
        matches!(
            self,
            Self::Dialog | Self::ViewDialog | Self::ApplicationDialog
        )
    }
    pub(crate) fn interactive(self) -> bool {
        self.nonmodal() || self.modal()
    }
}
/// Why the framework asks an owner to close its anchored surface.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SurfaceDismissal {
    /// The window has no nonzero space above or below the anchor.
    ///
    /// The anchor is the owner's whole allocation, so an owner as tall as the
    /// window can never present a popover, select list or other anchored
    /// interactive surface. That includes any such owner mounted directly as
    /// a root, because a root is allocated the entire viewport; place the
    /// owner inside a layout container instead. Tooltip help may go beside
    /// the anchor or be cut to the room left, and is dismissed this way only
    /// when no room is left at all, as for an anchor that fills the window.
    NoSpace,
    /// Initial Escape press on the topmost interactive surface.
    Escape,
    /// A consumed pointer press outside the current surface chain. Tooltip
    /// help is dismissed this way by any pointer press in its window, which
    /// hiding the help does not consume.
    OutsidePress,
    /// Keyboard focus moved outside the logical owner subtree, or out of a
    /// nonmodal surface it had entered to another part of the owner, such as
    /// the surface's own anchor.
    FocusLeft,
    /// The native window lost its input context.
    WindowFocusLost,
    /// The owner or an ancestor became hidden. Hiding the native root ends
    /// nonmodal surfaces this way but only suspends a modal dialog.
    OwnerHidden,
    /// The owning incarnation was removed.
    OwnerRemoved,
    /// The anchor became fully clipped or the viewport lost its extent.
    AnchorClipped,
    /// Another independent nonmodal surface chain opened.
    Replaced,
    /// Another modal chain already blocks the requested scope.
    ModalConflict,
}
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
/// Standard elevation shadow for popovers, menus, selects, toasts and toolbar
/// overflow panels.
pub(crate) const POPUP_SHADOW: crate::BoxShadow =
    crate::BoxShadow::new(crate::Length::trusted(12.0))
        .with_offset(crate::Point::trusted(0.0, 4.0));

/// Larger elevation shadow for modal dialogs, decorated floating windows and
/// floating tool-window frames.
pub(crate) const DIALOG_SHADOW: crate::BoxShadow =
    crate::BoxShadow::new(crate::Length::trusted(24.0))
        .with_offset(crate::Point::trusted(0.0, 8.0));

/// The shared frame of every built-in transient surface: a Surface fill with a
/// PanelBorder outline at border width, rounded by the theme corner radius, and
/// a popup elevation shadow in `ColorRole::Shadow`. The frame stays fixed while
/// content inside it scrolls, and it is reproducible by consumers through
/// `Container::border_role` and `Container::shadow_role`.
pub(crate) fn transient_panel(content: Element) -> Container {
    transient_panel_plain(content).shadow_role(POPUP_SHADOW, ColorRole::Shadow)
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
/// The frame of every help surface: a `TooltipBackground` fill with a
/// `TooltipBorder` outline, `TooltipPadding` inside and the theme corner
/// radius, as consumers can build with a `Container`. Its text uses
/// [`HELP_TEXT`] in `OnTooltip`.
pub(crate) fn help_panel(content: Element) -> Container {
    Container::new(content)
        .background_paint_role(crate::PaintRole::TooltipBackground)
        .border_role(ColorRole::TooltipBorder)
        .padding(MetricRole::TooltipPadding)
        .cursor(crate::CursorIcon::Default)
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
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{
    ///     Element, KeyAction, KeyCode, Label, Popover, Runtime, SurfaceDismissal, Viewport,
    /// };
    /// let mut ui = Runtime::new();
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
/// [tooltip help contract](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts.md#tooltip-help)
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
    children: Vec<Element>,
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
            children: vec![
                Element::new("anchor", Container::new(anchor)).structural(),
                Element::new("popup", help_panel(Element::new("help", help).structural()))
                    .structural(),
            ],
            timer: HelpTimer::default(),
        }
    }
}
impl Component for Tooltip {
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.children)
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

/// The compass direction of help from its anchor.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum HelpSide {
    North,
    NorthEast,
    East,
    SouthEast,
    South,
    SouthWest,
    West,
    NorthWest,
}
impl HelpSide {
    /// Fallbacks after the preferred side and its opposite.
    const ORDER: [Self; 8] = [
        Self::North,
        Self::South,
        Self::East,
        Self::West,
        Self::NorthEast,
        Self::NorthWest,
        Self::SouthEast,
        Self::SouthWest,
    ];
    fn opposite(self) -> Self {
        match self {
            Self::North => Self::South,
            Self::NorthEast => Self::SouthWest,
            Self::East => Self::West,
            Self::SouthEast => Self::NorthWest,
            Self::South => Self::North,
            Self::SouthWest => Self::NorthEast,
            Self::West => Self::East,
            Self::NorthWest => Self::SouthEast,
        }
    }
    /// Horizontal and vertical steps: -1 west/north, 0 centered, 1 east/south.
    fn steps(self) -> (i8, i8) {
        match self {
            Self::North => (0, -1),
            Self::NorthEast => (1, -1),
            Self::East => (1, 0),
            Self::SouthEast => (1, 1),
            Self::South => (0, 1),
            Self::SouthWest => (-1, 1),
            Self::West => (-1, 0),
            Self::NorthWest => (-1, -1),
        }
    }
    /// The side the pointer prefers: thirds of the anchor on each axis, with
    /// the middle and a pointer outside the anchor preferring north.
    pub(crate) fn preferred(anchor: Rect, pointer: Option<Point>) -> Self {
        let Some(pointer) = pointer.filter(|point| anchor.contains(*point)) else {
            return Self::North;
        };
        let [x, y, w, h] = anchor.values();
        let third = |at: f32, start: f32, extent: f32| -> i8 {
            if at < start + extent / 3.0 {
                -1
            } else if at > start + extent * 2.0 / 3.0 {
                1
            } else {
                0
            }
        };
        match (third(pointer.x(), x, w), third(pointer.y(), y, h)) {
            (0, 1) => Self::South,
            (1, 0) => Self::East,
            (-1, 0) => Self::West,
            (1, -1) => Self::NorthEast,
            (1, 1) => Self::SouthEast,
            (-1, 1) => Self::SouthWest,
            (-1, -1) => Self::NorthWest,
            _ => Self::North,
        }
    }
    /// Help's rectangle on this side, slid along a cardinal side into the
    /// window, or `None` when it does not fit whole.
    fn fit(self, anchor: Rect, size: Size, window: Size, gap: f32) -> Option<[f32; 2]> {
        let [ax, ay, aw, ah] = anchor.values();
        let (w, h) = (size.width(), size.height());
        let (sx, sy) = self.steps();
        let along = |start: f32, extent: f32, own: f32, limit: f32| {
            (start + (extent - own) / 2.0).clamp(0.0, (limit - own).max(0.0))
        };
        let x = match sx {
            -1 => ax - gap - w,
            1 => ax + aw + gap,
            _ => along(ax, aw, w, window.width()),
        };
        let y = match sy {
            -1 => ay - gap - h,
            1 => ay + ah + gap,
            _ => along(ay, ah, h, window.height()),
        };
        let inside = x >= 0.0 && y >= 0.0 && x + w <= window.width() && y + h <= window.height();
        inside.then_some([x, y])
    }
}

/// Places help of `size` beside `anchor` in a window of `window`, `gap` away
/// and never over the anchor, as the tooltip help contract describes: the
/// preferred side, its opposite, then the fixed order; with no side fitting
/// whole, north or south with more room, slid into the window and cut at its
/// edge. Returns the rectangle and the side taken.
pub(crate) fn place_help(
    anchor: Rect,
    size: Size,
    window: Size,
    gap: f32,
    preferred: HelpSide,
) -> Result<(Rect, HelpSide), RuntimeError> {
    let sides = [preferred, preferred.opposite()]
        .into_iter()
        .chain(HelpSide::ORDER);
    for side in sides {
        if let Some([x, y]) = side.fit(anchor, size, window, gap) {
            return Ok((rect(x, y, size.width(), size.height())?, side));
        }
    }
    let [ax, ay, aw, ah] = anchor.values();
    let above = (ay - gap).max(0.0);
    let below = (window.height() - (ay + ah + gap)).max(0.0);
    let width = size.width().min(window.width());
    let x = (ax + (aw - width) / 2.0).clamp(0.0, (window.width() - width).max(0.0));
    Ok(if above >= below {
        let height = size.height().min(above);
        (rect(x, above - height, width, height)?, HelpSide::North)
    } else {
        (
            rect(x, ay + ah + gap, width, size.height().min(below))?,
            HelpSide::South,
        )
    })
}

#[cfg(test)]
mod help_placement_tests {
    use super::{HelpSide, place_help};
    use crate::layout::rect;
    use crate::{Point, Rect, Size};

    fn size(w: f32, h: f32) -> Size {
        Size::new(w, h).unwrap()
    }
    fn at(x: f32, y: f32) -> Option<Point> {
        Some(Point::new(x, y).unwrap())
    }
    fn place(anchor: Rect, help: Size, side: HelpSide) -> [f32; 4] {
        place_help(anchor, help, size(400.0, 300.0), 6.0, side)
            .unwrap()
            .0
            .values()
    }

    #[test]
    fn the_pointer_picks_one_of_eight_sides_and_the_middle_prefers_north() {
        let anchor = rect(100.0, 100.0, 90.0, 30.0).unwrap();
        let cases = [
            ((105.0, 102.0), HelpSide::NorthWest),
            ((145.0, 102.0), HelpSide::North),
            ((185.0, 102.0), HelpSide::NorthEast),
            ((105.0, 115.0), HelpSide::West),
            ((145.0, 115.0), HelpSide::North),
            ((185.0, 115.0), HelpSide::East),
            ((105.0, 128.0), HelpSide::SouthWest),
            ((145.0, 128.0), HelpSide::South),
            ((185.0, 128.0), HelpSide::SouthEast),
        ];
        for ((x, y), side) in cases {
            assert_eq!(HelpSide::preferred(anchor, at(x, y)), side, "{x},{y}");
        }
        assert_eq!(HelpSide::preferred(anchor, at(10.0, 10.0)), HelpSide::North);
        assert_eq!(HelpSide::preferred(anchor, None), HelpSide::North);
    }

    #[test]
    fn every_side_keeps_the_gap_and_never_covers_the_anchor() {
        let anchor = rect(150.0, 120.0, 60.0, 30.0).unwrap();
        let help = size(50.0, 20.0);
        let expected = [
            (HelpSide::North, [155.0, 94.0]),
            (HelpSide::South, [155.0, 156.0]),
            (HelpSide::East, [216.0, 125.0]),
            (HelpSide::West, [94.0, 125.0]),
            (HelpSide::NorthEast, [216.0, 94.0]),
            (HelpSide::NorthWest, [94.0, 94.0]),
            (HelpSide::SouthEast, [216.0, 156.0]),
            (HelpSide::SouthWest, [94.0, 156.0]),
        ];
        for (side, [x, y]) in expected {
            let placed = place(anchor, help, side);
            assert_eq!(placed, [x, y, 50.0, 20.0], "{side:?}");
            let shown = rect(placed[0], placed[1], placed[2], placed[3]).unwrap();
            assert!(shown.intersection(anchor).is_empty(), "{side:?}");
        }
    }

    #[test]
    fn a_side_without_room_gives_way_to_its_opposite_then_the_fixed_order() {
        // At the top edge north has no room, so south is used.
        let top = rect(150.0, 0.0, 60.0, 30.0).unwrap();
        assert_eq!(place(top, size(50.0, 20.0), HelpSide::North)[1], 36.0);
        // In the top-left corner north-west mirrors to south-east.
        let corner = rect(0.0, 0.0, 60.0, 30.0).unwrap();
        assert_eq!(
            place(corner, size(50.0, 20.0), HelpSide::NorthWest),
            [66.0, 36.0, 50.0, 20.0]
        );
        // A full-height strip at the left edge: north and south have no room,
        // west neither, so east is used.
        let strip = rect(0.0, 0.0, 40.0, 300.0).unwrap();
        assert_eq!(
            place(strip, size(50.0, 20.0), HelpSide::West),
            [46.0, 140.0, 50.0, 20.0]
        );
    }

    #[test]
    fn with_north_and_south_full_the_fixed_order_puts_help_east() {
        // A tall anchor in the middle: north, then its opposite south, have
        // no room, and east comes before west in the fixed order.
        let tall = rect(150.0, 10.0, 60.0, 280.0).unwrap();
        let (placed, taken) = place_help(
            tall,
            size(50.0, 20.0),
            size(400.0, 300.0),
            6.0,
            HelpSide::North,
        )
        .unwrap();
        assert_eq!(taken, HelpSide::East);
        assert_eq!(placed.values(), [216.0, 140.0, 50.0, 20.0]);
    }

    #[test]
    fn north_and_south_slide_along_the_edge_but_diagonals_do_not() {
        let right = rect(370.0, 150.0, 30.0, 20.0).unwrap();
        assert_eq!(
            place(right, size(80.0, 20.0), HelpSide::North),
            [320.0, 124.0, 80.0, 20.0]
        );
        // North-east has no room at the right edge; its opposite does.
        assert_eq!(
            place(right, size(80.0, 20.0), HelpSide::NorthEast),
            [284.0, 176.0, 80.0, 20.0]
        );
    }

    #[test]
    fn with_no_side_fitting_whole_help_is_cut_at_the_window_edge() {
        let anchor = rect(0.0, 100.0, 400.0, 150.0).unwrap();
        let placed = place(anchor, size(300.0, 120.0), HelpSide::South);
        assert_eq!(placed, [50.0, 0.0, 300.0, 94.0]);
        // An anchor that fills the window leaves no room at all.
        let full = rect(0.0, 0.0, 400.0, 300.0).unwrap();
        assert_eq!(place(full, size(50.0, 20.0), HelpSide::North)[3], 0.0);
    }
}
