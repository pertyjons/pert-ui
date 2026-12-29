//! Constrained local split preferences and independently lockable dividers.
use crate::shared::{
    access::Access,
    adopt::adopt,
    axis::Axis,
    divider::{KeyResize, ResizeKeys, divider_line, divider_role, paint_divider_grip},
    ended::Ended,
    geometry_report::GeometryReport,
    support::invalidation,
};
use crate::*;
use std::cell::Cell;

/// Placement of the two children; nesting composes any number of regions.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SplitAxis {
    /// First child left, second child right.
    LeftRight,
    /// First child above, second child below.
    TopBottom,
}
impl From<SplitAxis> for Axis {
    fn from(axis: SplitAxis) -> Self {
        match axis {
            SplitAxis::LeftRight => Self::Horizontal,
            SplitAxis::TopBottom => Self::Vertical,
        }
    }
}
/// Validated preferred split sizing, independent of resize permission.
/// Allocation clamps to child min/max limits without changing this preference.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SplitSizing(Sizing);
/// One of the two children of a split.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Side {
    First,
    Second,
}
impl Side {
    pub(crate) fn other(self) -> Self {
        match self {
            Self::First => Self::Second,
            Self::Second => Self::First,
        }
    }
    fn index(self) -> usize {
        match self {
            Self::First => 0,
            Self::Second => 1,
        }
    }
}
/// Which children of a split take space; only two of them have a divider.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Shares {
    Both,
    /// The child that gets the whole split.
    One(Side),
    Neither,
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Sizing {
    Stated(Extent),
    /// The content's extent of one child.
    Content(Side),
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Extent {
    /// The first child's share of the space beside the divider.
    Ratio(f32),
    /// The extent of one child.
    Child(Side, Length),
}
impl Default for SplitSizing {
    fn default() -> Self {
        Self::EQUAL
    }
}
impl SplitSizing {
    /// Equal shares of space remaining after the themed divider (8 logical pixels at Standard) (default).
    pub const EQUAL: Self = Self(Sizing::Stated(Extent::Ratio(0.5)));
    /// Sizes the first child to content until user resizing establishes a fixed extent.
    pub const CONTENT_FIRST: Self = Self(Sizing::Content(Side::First));
    /// Sizes the second child to content until user resizing establishes a fixed extent.
    pub const CONTENT_SECOND: Self = Self(Sizing::Content(Side::Second));
    /// Prefers a finite first-child fraction in `0..=1`; rejects invalid ratios.
    ///
    /// # Errors
    /// [`LayoutError::InvalidRatio`] for a non-finite ratio or one outside `0..=1`.
    pub fn ratio(value: f32) -> Result<Self, LayoutError> {
        if !value.is_finite() || !(0.0..=1.0).contains(&value) {
            return Err(LayoutError::InvalidRatio);
        }
        Ok(Self(Sizing::Stated(Extent::Ratio(value))))
    }
    /// Keeps a preferred first-child extent while the second absorbs window resizing.
    #[must_use]
    pub const fn first(extent: Length) -> Self {
        Self(Sizing::Stated(Extent::Child(Side::First, extent)))
    }
    /// Keeps a preferred second-child extent while the first absorbs window resizing.
    #[must_use]
    pub const fn second(extent: Length) -> Self {
        Self(Sizing::Stated(Extent::Child(Side::Second, extent)))
    }
    /// The rule and its value, for an application that reads a preference
    /// [`SplitPane::on_resize`] reported.
    #[must_use]
    pub fn rule(self) -> SplitRule {
        match self.0 {
            // Every stored ratio passed `Self::ratio`'s check or is `EQUAL`'s
            // 0.5, so the conversion cannot fail.
            Sizing::Stated(Extent::Ratio(value)) => {
                SplitRule::Ratio(NormalizedValue::try_from(value).unwrap_or(NormalizedValue::MIN))
            }
            Sizing::Stated(Extent::Child(Side::First, extent)) => SplitRule::First(extent),
            Sizing::Stated(Extent::Child(Side::Second, extent)) => SplitRule::Second(extent),
            Sizing::Content(Side::First) => SplitRule::ContentFirst,
            Sizing::Content(Side::Second) => SplitRule::ContentSecond,
        }
    }
}

/// What a [`SplitSizing`] prefers, read with [`SplitSizing::rule`]. Extents
/// are logical pixels along the split axis.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum SplitRule {
    /// The first child's share of the space after the divider
    /// ([`SplitSizing::ratio`], [`SplitSizing::EQUAL`]).
    Ratio(NormalizedValue),
    /// The first child's extent ([`SplitSizing::first`]).
    First(Length),
    /// The second child's extent ([`SplitSizing::second`]).
    Second(Length),
    /// The first child's content extent ([`SplitSizing::CONTENT_FIRST`]).
    ContentFirst,
    /// The second child's content extent ([`SplitSizing::CONTENT_SECOND`]).
    ContentSecond,
}
#[derive(Clone, Copy)]
struct Geometry {
    first: f32,
    available: f32,
    divider: Rect,
    limits: [SizeLimits; 2],
    extent: Extent,
}
#[derive(Clone, Copy)]
struct Drag {
    original: SplitSizing,
    position: f32,
    first: f32,
}
/// Two retained children with an independently resizable themed divider (8 logical pixels at Standard).
///
/// Equal shares and enabled resizing are defaults. Pointer dragging commits on
/// primary release. Arrow keys resize by 8 logical pixels (Shift: 1, the fine
/// step, as on value controls), and PageUp and PageDown by 32 toward the start
/// and the end, with native
/// repeats; release commits once all owned keys are up. Control, Alt and
/// Super chords are left to command bindings. Escape, context loss
/// or locking cancels a tentative resize and restores its original preference.
/// One input source owns resizing at a time: arrows are ignored during a drag,
/// and pointer admission is ignored while resize keys are held.
/// Hard child min/max limits apply; infeasible minimums overflow toward an enclosing
/// scroll viewport. If both maxima leave spare space, it stays at the trailing edge.
/// This is UI-local workspace state, never a host parameter edit or undo operation.
/// The centered grip keeps the same slim dimensions while hovered/dragged and
/// uses the button theme's corner radius. It adds equal whole physical-pixel
/// margins on both sides of the boundary line (one per side at the default 1×
/// scale), clamped to the available divider width. The full divider remains draggable.
/// Inspection reports the split as a [`SemanticRole::Splitter`] named by
/// [`StringRole::SplitterName`](crate::StringRole::SplitterName) from the
/// installed [`UiStrings`](crate::UiStrings), "Resize panes" in English, or by
/// its element's label when it has one.
///
/// Describing a mounted split again (through `Runtime::reconcile_children`)
/// applies the new axis, lock or resize permission and sizing rule. The current
/// preference is user workspace state: a position the user dragged or restored
/// survives a re-description whose [`Self::sizing`] rule is unchanged, and the
/// described rule replaces it only when that rule differs from the previously
/// described one. A new axis, a new sizing rule or locking cancels a tentative
/// resize first, restoring its original preference; the rest of the pointer
/// press is then ignored until release. [`Self::on_resize`] reports committed
/// preferences to the application.
///
/// A child whose content is hidden ([`View::visible_signal`], [`Show`]) takes no
/// space, and neither does an empty one, such as a [`Column`] without children,
/// that is given the extent of its content ([`SplitSizing::CONTENT_FIRST`],
/// [`SplitSizing::CONTENT_SECOND`]). The other child then fills the split without a
/// divider, a resize in progress is cancelled, and the preference returns with the
/// content.
///
/// The divider always claims the pointer, also while locked, when the split's
/// own element lets it through ([`Element::with_pass_through`]). A split that is
/// marked so takes part in hit testing with its divider and its children only.
#[must_use]
pub struct SplitPane {
    children: Vec<Element>,
    axis: Axis,
    sizing: Cell<SplitSizing>,
    /// The rule the description selected, which decides whether a new
    /// description replaces the user's current preference.
    described: SplitSizing,
    /// Resize permission; every builder call combines into it.
    access: Access,
    focused: bool,
    hovered: bool,
    eligible: bool,
    /// The child the last arrangement gave the whole split, if any.
    shares: Cell<Shares>,
    /// A child that takes no space while empty although the other one's extent
    /// decides the sizing: an edge of a `RegionLayout` without its own extent.
    yielding: Option<Side>,
    geometry: Cell<Option<Geometry>>,
    drag: Option<Drag>,
    ended: Ended,
    key_origin: Option<SplitSizing>,
    keys: ResizeKeys,
    /// The document extent a workspace restore produced, with the preference it
    /// resolved to. The preference stores `f32`; capture returns this exact
    /// `f64` while the preference is unchanged, so restore then capture
    /// reproduces the document instead of a widened `f32`.
    restored: Cell<Option<(SplitSizing, f64)>>,
    /// The divider's accessibility name, from the installed strings table.
    name: String,
    /// Reports the preference to `on_resize`.
    report: GeometryReport<SplitSizing>,
}
description_debug!(SplitPane);

impl SplitPane {
    /// Creates a split with distinct sibling-keyed children. Nest further splits in either child.
    pub fn new(axis: SplitAxis, first: Element, second: Element) -> Self {
        Self {
            children: vec![first, second],
            axis: axis.into(),
            sizing: Cell::new(SplitSizing::EQUAL),
            described: SplitSizing::EQUAL,
            access: Access::default(),
            name: crate::UiStrings::english()
                .text(crate::StringRole::SplitterName)
                .to_owned(),
            focused: false,
            hovered: false,
            eligible: false,
            shares: Cell::new(Shares::Both),
            yielding: None,
            geometry: Cell::new(None),
            drag: None,
            ended: Ended::default(),
            key_origin: None,
            keys: ResizeKeys::default(),
            restored: Cell::new(None),
            report: GeometryReport::new(SplitSizing::EQUAL),
        }
    }
    /// Selects an initial preferred rule; window constraint clamping never overwrites it.
    ///
    /// On a mounted split, a re-description with a different rule replaces the
    /// user's current preference; one with the same rule keeps it.
    pub fn sizing(mut self, sizing: SplitSizing) -> Self {
        self.sizing.set(sizing);
        self.described = sizing;
        self.report.know(sizing);
        self
    }
    /// The child at `index` takes no space while it is empty, whatever the sizing.
    pub(crate) fn yielding(mut self, side: Option<Side>) -> Self {
        self.yielding = side;
        self
    }
    /// Reports the committed preference after it changed, with what changed
    /// it: read the rule and its extent with [`SplitSizing::rule`], and pass it
    /// back to [`Self::sizing`] to describe the split that way.
    ///
    /// Timing class: [after settling](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#after-settling).
    ///
    /// The callback runs on the UI thread from an event phase once the
    /// flush's updates and layout have settled
    /// ([`Component::deliver_notifications`]), at most once per flush, with
    /// the last change of the flush. The origin is
    ///
    /// - [`ChangeOrigin::User`] when a pointer drag ends at its release or
    ///   held arrow keys are all released;
    /// - [`ChangeOrigin::Restore`] for [`Runtime::restore_workspace`];
    /// - [`ChangeOrigin::Redescription`] when a description with another
    ///   [`Self::sizing`] rule replaced the preference.
    ///
    /// A resize in progress is a preview and is not reported; Escape, context
    /// loss and revoking [`Self::resizable`] restore the preference from
    /// before it and report nothing. A preference that ends where it started
    /// reports nothing. The callback may write bindings; its error propagates
    /// from the flush after the other pending deliveries, the preference stays
    /// and nothing is replayed. Describing the split again replaces the
    /// callback, including removing it; a description without one discards a
    /// change not yet delivered.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::prelude::*;
    /// use pert_ui::windowing::*;
    /// use pert_ui::{KeyAction, Viewport};
    /// use std::{cell::RefCell, rc::Rc, time::Duration};
    ///
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
    /// ui.set_viewport(Viewport::new(400.0, 200.0, 1.0)?)?;
    /// let log = Rc::new(RefCell::new(Vec::new()));
    /// let seen = log.clone();
    /// let split = ui.mount_tree(Element::new(
    ///     "split",
    ///     SplitPane::new(
    ///         SplitAxis::LeftRight,
    ///         Element::new("a", Label::new("A")),
    ///         Element::new("b", Label::new("B")),
    ///     )
    ///     .sizing(SplitSizing::first(Length::new(150.0)?))
    ///     .on_resize(move |_, sizing, origin| {
    ///         seen.borrow_mut().push((sizing.rule(), origin));
    ///         Ok(())
    ///     }),
    /// ))?;
    /// ui.flush(Duration::ZERO)?;
    /// ui.focus(&split)?;
    /// // Each held arrow key moves the divider; the release commits once.
    /// ui.key_input(KeyCode::ArrowRight, KeyAction::Press)?;
    /// ui.key_input(KeyCode::ArrowRight, KeyAction::Release)?;
    /// ui.flush(Duration::ZERO)?;
    /// assert_eq!(
    ///     *log.borrow(),
    ///     [(SplitRule::First(Length::new(158.0)?), ChangeOrigin::User)]
    /// );
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn on_resize(
        mut self,
        on_resize: impl FnMut(&mut EventContext, SplitSizing, ChangeOrigin) -> Result<(), RuntimeError>
        + 'static,
    ) -> Self {
        self.report.report_to(on_resize);
        self
    }
    /// The committed preference, ignoring a resize in progress.
    fn committed(&self) -> SplitSizing {
        self.drag
            .as_ref()
            .map(|drag| drag.original)
            .or(self.key_origin)
            .unwrap_or(self.sizing.get())
    }
    /// Restricts whether the user may resize this divider. Each call combines
    /// with the permission the description already holds and the stricter
    /// wins ([`Permission::and`]), so `locked()` cannot be lifted by a later
    /// bound permission. The default allows resizing.
    ///
    /// A bound permission is read at each update. When it turns false, a
    /// tentative resize in progress, by a held pointer drag or held arrow keys,
    /// is cancelled and its original preference restored, and the rest of that
    /// press is ignored; when it turns true again, the next press can resize.
    /// Child identity and sizing are retained either way.
    pub fn resizable(mut self, permission: impl Into<Permission>) -> Self {
        self.access.enable(permission);
        self
    }
    /// Permanently locks this divider: `resizable(false)`. Child identity,
    /// sizing and input are retained.
    pub fn locked(self) -> Self {
        self.resizable(false)
    }
    // The preference as the document carries it: a rule name and, for the rules
    // that have one, an extent. The resolved allocation is deliberately absent;
    // it is a measurement, and the next layout produces it again.
    // A preference a restore produced reports the restored document value.
    fn sizing_values(&self) -> (&'static str, Option<f64>) {
        let (rule, extent) = self.sizing_shown();
        let exact = |value: f32| match self.restored.get() {
            Some((restored, document)) if restored == self.committed() => document,
            _ => f64::from(value),
        };
        (rule, extent.map(exact))
    }
    // The preference as it is, whatever number a document had for it.
    fn sizing_shown(&self) -> (&'static str, Option<f32>) {
        match self.committed().rule() {
            SplitRule::Ratio(share) => ("ratio", Some(share.get())),
            SplitRule::First(extent) => ("first", Some(extent.get())),
            SplitRule::Second(extent) => ("second", Some(extent.get())),
            SplitRule::ContentFirst => ("content-first", None),
            SplitRule::ContentSecond => ("content-second", None),
        }
    }
    /// Kept also while disabled, for when the divider is enabled there.
    fn set_hover(&mut self, cx: &mut EventContext, hovered: bool) {
        if std::mem::replace(&mut self.hovered, hovered) != hovered && self.enabled() {
            cx.invalidate(Invalidation::Paint);
        }
    }
    fn enabled(&self) -> bool {
        self.access.mode().is_available()
    }
    fn resizing(&self) -> bool {
        self.drag.is_some() || self.key_origin.is_some()
    }
    /// The divider's area at `point`.
    fn on_divider(&self, point: Point) -> bool {
        self.geometry
            .get()
            .is_some_and(|geometry| geometry.divider.contains(point))
    }
    fn resolve(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Extent, RuntimeError> {
        let side = match self.sizing.get().0 {
            Sizing::Stated(extent) => return Ok(extent),
            Sizing::Content(side) => side,
        };
        let across = self.axis.other().bound(available);
        let size = cx.measure(side.index(), self.axis.constraints(None, across)?)?;
        Ok(Extent::Child(side, Length::new(self.axis.along(size))?))
    }
    /// Which children take space.
    ///
    /// A child takes none while its content is hidden, and while it is empty if
    /// the split gives it the extent of its content. A resize in progress does
    /// not change that rule until it commits.
    ///
    /// # Errors
    /// [`LayoutError::InvalidChild`] for more than two children.
    fn shares(&self, cx: &MeasureContext<'_>) -> Result<Shares, RuntimeError> {
        if cx.len() > 2 {
            return Err(LayoutError::InvalidChild.into());
        }
        let children = (0..cx.len())
            .map(|index| cx.presence(index))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(self.shares_of(&children))
    }
    fn shares_of(&self, children: &[Presence]) -> Shares {
        let committed = self.committed().0;
        let takes = |side: Side| match children.get(side.index()) {
            Some(Presence::Shown) => true,
            Some(Presence::Empty) => {
                children.len() < 2
                    || (committed != Sizing::Content(side) && self.yielding != Some(side))
            }
            Some(Presence::Hidden) | None => false,
        };
        match (takes(Side::First), takes(Side::Second)) {
            (true, true) => Shares::Both,
            (true, false) => Shares::One(Side::First),
            (false, true) => Shares::One(Side::Second),
            (false, false) => Shares::Neither,
        }
    }
    /// The first child's extent in the last arrangement under the preference
    /// now, which a resize since then has changed.
    fn current(&self, geometry: Geometry) -> f32 {
        let extent = match self.sizing.get().0 {
            Sizing::Stated(extent) => extent,
            Sizing::Content(_) => geometry.extent,
        };
        self.allocate(geometry.available, geometry.limits, extent).0
    }
    fn allocate(&self, available: f32, limits: [SizeLimits; 2], extent: Extent) -> (f32, f32) {
        let minima = limits.map(|v| f64::from(self.axis.along(v.minimum())));
        let maxima = limits.map(|v| f64::from(self.axis.bound(v.maximum()).unwrap_or(f32::MAX)));
        let available = f64::from(available);
        if minima[0] + minima[1] > available {
            return (minima[0] as f32, minima[1] as f32);
        }
        let total = available.min(maxima[0] + maxima[1]);
        let preferred = match extent {
            Extent::Ratio(value) => available * f64::from(value),
            Extent::Child(Side::First, value) => f64::from(value.get()),
            Extent::Child(Side::Second, value) => available - f64::from(value.get()),
        };
        let first = preferred.clamp(
            minima[0].max(total - maxima[1]),
            maxima[0].min(total - minima[1]),
        );
        (first as f32, (total - first) as f32)
    }
    fn move_to(&self, cx: &mut EventContext, first: f32) -> Result<(), RuntimeError> {
        let Some(geometry) = self.geometry.get() else {
            return Ok(());
        };
        let first = Length::new(first.clamp(0.0, geometry.available))?;
        let candidate = Extent::Child(Side::First, first);
        let (first, _) = self.allocate(geometry.available, geometry.limits, candidate);
        if self.current(geometry) == first {
            return Ok(());
        }
        let next = match self.sizing.get().0 {
            Sizing::Stated(Extent::Ratio(_)) if geometry.available > 0.0 => {
                SplitSizing::ratio((first / geometry.available).clamp(0.0, 1.0))?
            }
            Sizing::Stated(Extent::Ratio(_)) => self.sizing.get(),
            Sizing::Stated(Extent::Child(Side::First, _)) | Sizing::Content(Side::First) => {
                SplitSizing::first(Length::new(first)?)
            }
            Sizing::Stated(Extent::Child(Side::Second, _)) | Sizing::Content(Side::Second) => {
                SplitSizing::second(Length::new((geometry.available - first).max(0.0))?)
            }
        };
        if self.sizing.replace(next) != next {
            cx.invalidate(Invalidation::Layout);
        }
        Ok(())
    }
    /// Gives up a resize in progress and returns to the preference before it.
    /// Returns whether there was one.
    fn cancel(&mut self) -> bool {
        self.keys.clear();
        let drag = self.drag.take().map(|drag| drag.original);
        let Some(original) = drag.or(self.key_origin.take()) else {
            return false;
        };
        self.sizing.set(original);
        true
    }
}
impl Component for SplitPane {
    /// Shown while a child takes space, which an empty one with a chosen extent
    /// does. Without the other child, the split is only what it carries.
    fn presence(&self, children: &[Presence]) -> Presence {
        if children.len() < 2 || self.shares_of(children) == Shares::Neither {
            Presence::combined(children)
        } else {
            Presence::Shown
        }
    }
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        let Self {
            children: _,
            axis,
            sizing,
            described,
            access,
            focused: _,
            hovered: _,
            eligible: _,
            shares: _,
            yielding,
            geometry: _,
            drag: _,
            ended: _,
            key_origin: _,
            keys: _,
            restored: _,
            // The name follows the installed table at the next update.
            name: _,
            report,
        } = next;
        self.report.reconcile(report, self.committed());
        let turned = adopt(&mut self.axis, axis);
        let resized = adopt(&mut self.described, described);
        let permitted = self.access.reconcile(access);
        // A bound permission is read at the next update, which cancels there.
        let cancelled = (turned || resized || !self.enabled()) && self.cancel();
        self.ended.note(cancelled);
        if resized {
            self.sizing.set(sizing.get());
            self.report.record(ChangeOrigin::Redescription);
        }
        let layout = turned | resized | cancelled | adopt(&mut self.yielding, yielding);
        invalidation(layout, permitted)
    }
    fn workspace_state(&self) -> Result<Option<crate::ViewState>, crate::WorkspaceError> {
        let (rule, extent) = self.sizing_values();
        let state =
            crate::ViewState::new("split")?.with("rule", crate::WorkspaceValue::text(rule)?)?;
        Ok(Some(match extent {
            Some(extent) => state.with("extent", crate::WorkspaceValue::number(extent)?)?,
            None => state,
        }))
    }
    fn restore_workspace_state(
        &mut self,
        state: &crate::ViewState,
    ) -> Result<Invalidation, crate::RestoreRejection> {
        use crate::RestoreRejection;
        state.expect_only(&["rule", "extent"])?;
        if self.resizing() {
            return Err(RestoreRejection::Busy);
        }
        let refused = || RestoreRejection::OutOfRange("extent".to_owned());
        let extent = |most: f64| {
            let extent = state.number("extent")?;
            if (0.0..=most).contains(&extent) {
                Ok(extent)
            } else {
                Err(refused())
            }
        };
        let length = |extent: f64| Length::new(extent as f32).map_err(|_| refused());
        let (sizing, document) = match state.text("rule")? {
            "ratio" => {
                let share = extent(1.0)?;
                let sizing = SplitSizing::ratio(share as f32).map_err(|_| refused())?;
                (sizing, Some(share))
            }
            "first" => {
                let extent = extent(f64::MAX)?;
                (SplitSizing::first(length(extent)?), Some(extent))
            }
            "second" => {
                let extent = extent(f64::MAX)?;
                (SplitSizing::second(length(extent)?), Some(extent))
            }
            "content-first" => {
                state.expect_only(&["rule"])?;
                (SplitSizing::CONTENT_FIRST, None)
            }
            "content-second" => {
                state.expect_only(&["rule"])?;
                (SplitSizing::CONTENT_SECOND, None)
            }
            _ => return Err(RestoreRejection::Unresolved("rule".to_owned())),
        };
        self.restored.set(document.map(|extent| (sizing, extent)));
        self.sizing.set(sizing);
        self.report.record(ChangeOrigin::Restore);
        Ok(Invalidation::Layout)
    }
    fn hover_changed(&mut self, cx: &mut EventContext, hovered: bool) {
        if !hovered {
            self.set_hover(cx, false);
        }
    }
    fn cursor(&self, point: Point) -> Option<CursorIcon> {
        (self.enabled()
            && self.geometry.get().is_some()
            && (self.drag.is_some() || self.on_divider(point)))
        .then(|| self.axis.resize_cursor())
    }
    /// The divider lies between the clipped children, so none loses a hit to it.
    fn hit_test_foreground(&self, point: Point) -> bool {
        self.on_divider(point)
    }
    fn clips_children(&self) -> bool {
        false
    }
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.children)
    }
    fn focusable(&self) -> bool {
        self.enabled() && self.eligible && self.geometry.get().is_some()
    }
    fn deliver_notifications(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        self.report.deliver(cx, self.committed())
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.ended.release(cx);
        self.report.set_notifier(|| cx.notifier());
        cx.strings()?
            .text(crate::StringRole::SplitterName)
            .clone_into(&mut self.name);
        self.access.read(cx)?;
        self.eligible = self.shares.get() == Shares::Both
            && cx.children().iter().filter(|child| child.visible()).count() == 2;
        if !(self.enabled() && self.eligible) && self.cancel() {
            cx.cancel_input();
            cx.request_layout();
        }
        self.focused = cx.focused() && self.enabled();
        Ok(())
    }
    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
        let divider = cx.metric(MetricRole::ResizeWidth);
        match self.shares(cx)? {
            Shares::Both => {}
            Shares::One(side) => return cx.limits(side.index()),
            Shares::Neither => return Ok(SizeLimits::default()),
        }
        let (a, b) = (cx.limits(0)?, cx.limits(1)?);
        let axis = self.axis;
        let extent = |axis: Axis| (axis.along(a.minimum()), axis.along(b.minimum()));
        let bound = |axis: Axis| axis.bound(a.maximum()).zip(axis.bound(b.maximum()));
        let ((first, second), across) = (extent(axis), extent(axis.other()));
        let minimum = axis.size(first + second + divider, across.0.max(across.1))?;
        let maximum = axis.constraints(
            bound(axis).map(|(a, b)| {
                (f64::from(a) + f64::from(b) + f64::from(divider)).min(f64::from(f32::MAX)) as f32
            }),
            bound(axis.other()).map(|(a, b)| a.max(b)),
        )?;
        Ok(SizeLimits::new(minimum, maximum)?)
    }
    fn measure(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        let divider = cx.metric(MetricRole::ResizeWidth);
        match self.shares(cx)? {
            Shares::Both => {}
            Shares::One(side) => {
                return cx.measure(
                    side.index(),
                    available.with_stretched_width(available.width().is_some()),
                );
            }
            Shares::Neither => return Ok(Size::ZERO),
        }
        let axis = self.axis;
        let limits = [cx.limits(0)?, cx.limits(1)?];
        let extent = self.resolve(cx, available)?;
        let portions = axis
            .bound(available)
            .map(|along| self.allocate((along - divider).max(0.0), limits, extent));
        let offered = |portion: Option<f32>| {
            // A child fills the width it is given: its own portion of a
            // split sideways, and the whole width otherwise.
            let stretched = match axis {
                Axis::Horizontal => portion.is_some(),
                Axis::Vertical => available.stretched_width().is_some(),
            };
            let offered = axis.constraints(portion, axis.other().bound(available))?;
            Ok::<_, RuntimeError>(offered.with_stretched_width(stretched))
        };
        let first = cx.measure(0, offered(portions.map(|v| v.0))?)?;
        let second = cx.measure(1, offered(portions.map(|v| v.1))?)?;
        Ok(axis.size(
            axis.along(first) + axis.along(second) + divider,
            axis.across(first).max(axis.across(second)),
        )?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        let divider = cx.measurement().metric(MetricRole::ResizeWidth);
        let shares = self.shares(cx.measurement())?;
        if self.shares.replace(shares) != shares {
            // A resize in progress ends with its divider.
            cx.request_update();
        }
        if shares != Shares::Both {
            self.geometry.set(None);
            for index in 0..cx.len() {
                if matches!(shares, Shares::One(side) if side.index() == index) {
                    cx.place(index, Rect::from_size(size))?;
                } else {
                    // Clipped away, whatever minimum the child insists on.
                    let nothing = Rect::from_size(Size::ZERO);
                    cx.place_clipped(index, nothing, nothing)?;
                }
            }
            return Ok(());
        }
        let available = (self.axis.along(size) - divider).max(0.0);
        let limits = [cx.measurement().limits(0)?, cx.measurement().limits(1)?];
        let extent = self.resolve(cx.measurement(), Constraints::bounded(size))?;
        let (first, second) = self.allocate(available, limits, extent);
        let across = self.axis.across(size);
        let band = |start: f32, extent: f32| self.axis.rect((start, 0.0), (extent, across));
        for (index, band) in [band(0.0, first)?, band(first + divider, second)?]
            .into_iter()
            .enumerate()
        {
            cx.place_clipped(index, band, band)?;
        }
        self.geometry.set(Some(Geometry {
            first,
            available,
            divider: band(first, divider)?,
            limits,
            extent,
        }));
        Ok(())
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        let hovered = !event.is_outside()
            && cx
                .to_local(event.position())
                .is_some_and(|point| self.on_divider(point));
        self.set_hover(cx, hovered);
        if !self.enabled() {
            cx.release_pointer();
            return Ok(InputOutcome::Ignored);
        }
        match event.kind() {
            PointerKind::Press(PointerButton::Primary) => {
                if self.key_origin.is_some() {
                    return Ok(InputOutcome::Handled);
                }
                let (Some(geometry), Some(point)) =
                    (self.geometry.get(), cx.to_local(event.position()))
                else {
                    return Ok(InputOutcome::Ignored);
                };
                if !geometry.divider.contains(point) {
                    return Ok(InputOutcome::Ignored);
                }
                self.cancel();
                self.drag = Some(Drag {
                    original: self.sizing.get(),
                    position: self.axis.coordinate(point),
                    first: geometry.first,
                });
                cx.capture_pointer()?;
                cx.invalidate(Invalidation::Paint);
            }
            PointerKind::Move if self.drag.is_some() => {
                // Local positions, so the divider follows the pointer under a
                // view transform as well.
                if let (Some(drag), Some(point)) = (self.drag, cx.to_local(event.position())) {
                    self.move_to(cx, drag.first + self.axis.coordinate(point) - drag.position)?;
                }
            }
            PointerKind::Release(PointerButton::Primary) if self.drag.is_some() => {
                self.drag = None;
                cx.release_pointer();
                cx.invalidate(Invalidation::Paint);
                self.report.record(ChangeOrigin::User);
            }
            _ => return Ok(InputOutcome::Ignored),
        }
        Ok(InputOutcome::Handled)
    }
    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        event: KeyEvent,
        keyboard: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        let control = keyboard.control_key(event);
        // Escape belongs to this split only while it owns a tentative resize;
        // otherwise it continues to ancestors and window/application commands.
        if control == KeyCode::Escape {
            if !self.cancel() {
                return Ok(InputOutcome::Ignored);
            }
            cx.release_pointer();
            cx.invalidate(Invalidation::Layout);
            return Ok(InputOutcome::Handled);
        }
        if !self.enabled() || !cx.focused() {
            return Ok(InputOutcome::Ignored);
        }
        if self.drag.is_some() {
            return Ok(InputOutcome::Handled);
        }
        match self.keys.key(self.axis, event, keyboard) {
            KeyResize::Ignored => return Ok(InputOutcome::Ignored),
            KeyResize::Held => {}
            KeyResize::Step(step) => {
                self.key_origin.get_or_insert(self.sizing.get());
                if let Some(geometry) = self.geometry.get() {
                    self.move_to(cx, self.current(geometry) + step)?;
                }
            }
            KeyResize::Ended => {
                self.key_origin = None;
                self.report.record(ChangeOrigin::User);
            }
        }
        Ok(InputOutcome::Handled)
    }
    fn cancel_input(&mut self, cx: &mut EventContext) {
        cx.invalidate(if self.cancel() {
            Invalidation::Layout
        } else {
            Invalidation::Paint
        });
        self.focused = false;
        cx.release_pointer();
    }
    fn paint_foreground(&self, painter: &mut Painter) -> Result<(), DrawError> {
        if let Some(geometry) = self.geometry.get() {
            let divider = geometry.divider;
            let thickness = painter
                .metric(MetricRole::BorderWidth)
                .min(divider.width().min(divider.height()));
            let rest = if self.enabled() {
                ColorRole::ResizeHandle
            } else {
                ColorRole::Divider
            };
            let hovered = self.hovered && self.enabled();
            let color = painter.color(divider_role(self.focused, self.resizing(), hovered, rest));
            // One shared line owns the boundary; child panels need no duplicate
            // edge. A plain rectangle: the grip is aligned to its pixel phase.
            painter.fill_rect(divider_line(self.axis, divider, thickness, 0.5)?, color);
            if self.enabled() {
                paint_divider_grip(painter, self.axis, divider, thickness, color)?;
            }
        }
        Ok(())
    }
    fn inspect(&self) -> ComponentDetails {
        let mut details = ComponentDetails::default();
        details
            .properties
            .insert("resizable".into(), InspectValue::Bool(self.enabled()));
        // The committed preference: the rule's name and, for the rules that have
        // one, its extent or ratio.
        let (rule, extent) = self.sizing_shown();
        details
            .properties
            .insert("rule".into(), InspectValue::Text(rule.into()));
        if let Some(extent) = extent {
            details.properties.insert(
                "extent".into(),
                InspectValue::Number(crate::shared::number_format::decimal(extent)),
            );
        }
        // Only two children that take space have a divider between them.
        details.semantics = (self.shares.get() == Shares::Both).then(|| {
            Semantics::new(SemanticRole::Splitter)
                .default_name(self.name.clone())
                .disabled(!self.enabled())
                .enabled_actions([SemanticAction::Resize])
        });
        details
    }
}
