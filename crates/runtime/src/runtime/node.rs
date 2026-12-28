//! Mounted component identity, its retained entry and per-component state.

use super::{
    component::{Component, Invalidation},
    context::EventContext,
    error::RuntimeError,
    measurements, native_windows, settings,
    shared::Shared,
};
use crate::signal::Subscription;
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
    time::Duration,
};

/// Opaque identity of one mounted component in one runtime.
///
/// Clones refer to the same incarnation. Unmounted handles never address a later
/// component, even if it uses the same key. Handles are UI-local, not `Send`/`Sync`,
/// and must not be persisted. Keeping a handle alive does not keep a mount alive.
#[derive(Clone)]
pub struct WidgetId(pub(crate) Rc<Node>);

impl WidgetId {
    pub(crate) fn incarnation(&self) -> u64 {
        self.0.serial
    }
    /// Whether this component is currently mounted and visible.
    #[must_use]
    pub fn is_visible(&self) -> bool {
        self.0.is_visible()
    }
    /// Creates a non-owning reference to this mounted component incarnation.
    ///
    /// Storing a [`WeakWidgetId`] avoids keeping an unmounted node's metadata
    /// alive after removal while still letting a controller or helper address
    /// the live component when it exists.
    #[must_use]
    pub fn downgrade(&self) -> WeakWidgetId {
        WeakWidgetId(Rc::downgrade(&self.0))
    }
}

/// A non-owning reference to a mounted component incarnation, created with
/// [`WidgetId::downgrade`].
///
/// Upgrades to [`WidgetId`] only while the component incarnation is still
/// alive, and provides targeted invalidation and capture release for
/// component controllers without retaining the node.
#[derive(Clone, Default)]
pub struct WeakWidgetId(Weak<Node>);

impl std::fmt::Debug for WeakWidgetId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WeakWidgetId")
            .field("alive", &(self.0.strong_count() > 0))
            .finish()
    }
}

impl WeakWidgetId {
    /// Upgrades to a [`WidgetId`] if the component incarnation is still alive.
    #[must_use]
    pub fn upgrade(&self) -> Option<WidgetId> {
        self.0.upgrade().map(WidgetId)
    }
    /// Marks the referenced component dirty with `kind` if it is still alive.
    pub fn invalidate(&self, kind: Invalidation) {
        if let Some(node) = self.0.upgrade() {
            node.invalidate(kind);
        }
    }
    /// Marks the referenced component's logical parent dirty with `kind` if
    /// both are still alive.
    pub fn invalidate_parent(&self, kind: Invalidation) {
        if let Some(node) = self.0.upgrade()
            && let Some(parent) = node.logical_parent()
        {
            parent.invalidate(kind);
        }
    }
    /// Releases pointer capture held by the referenced component, if any.
    pub fn release_capture(&self) {
        if let Some(node) = self.0.upgrade() {
            node.release_capture();
        }
    }
    /// Checks that the referenced component, if still alive, belongs to the
    /// same runtime as `cx`.
    ///
    /// # Errors
    /// Returns [`RuntimeError::ForeignRuntime`] when the component belongs to
    /// another runtime.
    pub fn check_runtime(&self, cx: &EventContext) -> Result<(), RuntimeError> {
        match self.0.upgrade() {
            Some(node) if !Rc::ptr_eq(&node.shared, &cx.node.shared) => {
                Err(RuntimeError::ForeignRuntime)
            }
            _ => Ok(()),
        }
    }
}

impl PartialEq for WidgetId {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for WidgetId {}
impl std::hash::Hash for WidgetId {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(Rc::as_ptr(&self.0), state);
    }
}
impl std::fmt::Debug for WidgetId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WidgetId")
            .field("serial", &self.0.serial)
            .field("mounted", &self.0.mounted.get())
            .finish_non_exhaustive()
    }
}

pub(crate) trait ContextLoss {
    fn cancel(&self);
}

pub(crate) struct Node {
    pub(super) window: RefCell<Rc<native_windows::WindowShared>>,
    pub(super) detached: Cell<bool>,
    /// Whether the view may move into its own native window, read when asked.
    pub(super) detachable: RefCell<crate::Permission>,
    pub(crate) font_layout: [Cell<u64>; 3],
    pub(crate) font_paint: Cell<u64>,
    pub(crate) metric_layout: [Cell<u64>; 3],
    pub(crate) metric_paint: Cell<u64>,
    pub(super) focus_reader: Cell<bool>,
    /// Whether the component's last update read the motion preference.
    pub(super) motion_reader: Cell<bool>,
    /// Whether this node is already in the motion-preference subscriber list.
    pub(super) motion_listed: Cell<bool>,
    /// Whether a retained measurement or arrangement read the window extent,
    /// through `MeasureContext::viewport`; cleared with those results.
    pub(crate) viewport_layout: Cell<bool>,
    /// Whether the component's last update read the window extent.
    pub(super) viewport_update: Cell<bool>,
    /// Whether the component's retained drawing read the window extent.
    pub(super) viewport_paint: Cell<bool>,
    pub(super) focus_update_reader: Cell<bool>,
    /// Whether the component has requested its own children through
    /// `UpdateContext::request_children`, after which it owns them and a new
    /// description of it leaves them in place.
    pub(super) self_managed: Cell<bool>,
    /// Constructor-generated parts are retained across compatible descriptions.
    pub(super) initial_children_owned: bool,
    /// False until this component's latest requested children are applied.
    pub(super) children_current: Cell<bool>,
    pub(super) hover_within: Cell<bool>,
    pub(super) hover_reader: Cell<bool>,
    pub(super) input_cancelled: Cell<bool>,
    pub(super) serial: u64,
    pub(crate) shared: Rc<Shared>,
    pub(super) mounted: Cell<bool>,
    pub(super) visible: Cell<bool>,
    pub(super) local_visible: Cell<bool>,
    /// Lifetime owner. Mutable: `Runtime::reparent` moves a retained subtree to
    /// another owner without changing any incarnation.
    pub(super) parent: RefCell<Option<Weak<Node>>>,
    pub(super) parent_serial: Cell<Option<u64>>,
    pub(super) layout_dirty: Cell<bool>,
    /// The component's most recently used measurements, kept until its layout
    /// is invalidated.
    pub(super) measured: Cell<measurements::Measurements>,
    pub(super) limits: Cell<Option<crate::SizeLimits>>,
    /// What the subtree has to show, kept until its layout is invalidated.
    pub(super) presence: Cell<Option<crate::Presence>>,
    pub(super) bounds: Cell<Option<crate::Rect>>,
    /// Allocated size in this component's own local pixels. `bounds` is the same
    /// allocation in the window, so the two differ by `scale`.
    pub(super) size: Cell<Option<crate::Size>>,
    /// Accumulated view scale of this component's local space: the product of its
    /// presentation ancestors' `child_transform` scales, 1 for a surface or root.
    pub(super) scale: Cell<f32>,
    /// The accumulated view scale this component's text and coverage were last
    /// prepared at. It follows `scale`, except during a continuous zoom, when
    /// drawing prepared at an earlier scale is stretched until the scale rests;
    /// see [`VIEW_SCALE_SETTLE`].
    pub(super) prepared_scale: Cell<f32>,
    /// When `scale` last changed, which tells a continuous zoom from a single
    /// change.
    pub(super) scale_changed: Cell<Option<Duration>>,
    /// Whether this node is in its window's list of stretched components.
    pub(super) stretched: Cell<bool>,
    /// `scale` times this component's own `child_transform` scale, as last
    /// propagated to its children.
    pub(super) content_scale: Cell<f32>,
    /// This component's `child_transform` offset as of its last arrangement.
    pub(super) view_offset: Cell<crate::Point>,
    /// Where the presentation parent's last `arrange` placed this component, in
    /// the parent's content space, with the local clip it gave.
    pub(super) placement: Cell<Option<crate::runtime::tree::Placement>>,
    /// The visible children this component's last `arrange` placed, in order;
    /// their placements are reused while it is only moved.
    pub(super) arranged_children: RefCell<Vec<u64>>,
    pub(super) clip: Cell<Option<crate::Rect>>,
    pub(super) inherited_clip: Cell<Option<crate::Rect>>,
    pub(super) children_clip: Cell<Option<crate::Rect>>,
    /// The accumulated view scale `bounds` and `clip` were computed at, from
    /// the same successful layout; `None` before the first. Inspection
    /// reports geometry at this scale, not at `scale`, which can change
    /// before a layout commits.
    pub(super) committed_scale: Cell<Option<f32>>,
    /// The serial of the window this node was in when a layout last committed
    /// its geometry; `None` before the first. A move to another window
    /// changes `window` at once, and the geometry stays the source's until
    /// the destination's layout commits it.
    pub(super) committed_window: Cell<Option<u64>>,
    /// Set immediately before a layout calls the component's `arrange` and
    /// cleared when that layout commits the node, so a failed layout's
    /// arrangement, which already replaced the component's retained geometry,
    /// is never paired with older committed bounds.
    pub(super) arranged_uncommitted: Cell<bool>,
    /// The part of the component its tooltip help anchors to, in its local
    /// pixels, as its last arrangement declared with
    /// [`ArrangeContext::set_help_anchor`]; `None` anchors help to the whole
    /// component.
    pub(crate) help_anchor: Cell<Option<crate::Rect>>,
    pub(super) dirty: Cell<Option<Invalidation>>,
    pub(super) deadline: Cell<Option<Duration>>,
    pub(super) presentation_suspended: Cell<bool>,
    pub(super) animated: Cell<bool>,
    pub(super) timer: Cell<Option<Duration>>,
    pub(super) gestures: RefCell<Vec<Weak<dyn ContextLoss>>>,
}

impl Node {
    /// Whether the runtime applied this component's latest child request
    /// ([`UpdateContext::request_children`]); true before any request.
    pub(crate) fn children_adopted(&self) -> bool {
        self.children_current.get()
    }
    /// Effective visibility, the condition a focus request checks.
    pub(crate) fn is_visible(&self) -> bool {
        self.visible.get()
    }
    pub(crate) fn is_presented(&self) -> bool {
        self.visible.get()
            && self.window().visible.get()
            && !self.clip.get().is_some_and(crate::Rect::is_empty)
    }
    /// The scale of the geometry the last successful layout committed, when
    /// that layout committed it in the window this node is now in; `None`
    /// before the first layout and after a move to another window until a
    /// layout there commits the node.
    pub(crate) fn committed_geometry(&self) -> Option<f32> {
        (self.committed_window.get() == Some(self.window().serial))
            .then(|| self.committed_scale.get())
            .flatten()
    }
    /// The height this node was last measured at, in window pixels at its
    /// committed scale, for development validation's fixed-height check. It
    /// is multiplied in `f64`, so a valid measurement times a valid scale
    /// stays finite.
    #[cfg(debug_assertions)]
    pub(crate) fn measured_height(&self) -> Option<f64> {
        let height = f64::from(self.measured.get().latest()?.height());
        Some(height * f64::from(self.committed_scale.get().unwrap_or(self.scale.get())))
    }
    /// The width this node was last measured at, in window pixels, as
    /// [`Self::measured_height`] gives its height.
    #[cfg(debug_assertions)]
    pub(crate) fn measured_width(&self) -> Option<f64> {
        let width = f64::from(self.measured.get().latest()?.width());
        Some(width * f64::from(self.committed_scale.get().unwrap_or(self.scale.get())))
    }
    /// The fixed slot its parent last placed it into with
    /// [`ArrangeContext::place_fixed_slot`](crate::ArrangeContext::place_fixed_slot):
    /// the fixed axis and its extent, in window pixels like
    /// [`Self::measured_height`].
    #[cfg(debug_assertions)]
    pub(crate) fn slot_extent(&self) -> Option<(crate::Orientation, f64)> {
        let (axis, extent) = self.placement.get()?.2?;
        let scale = f64::from(self.committed_scale.get().unwrap_or(self.scale.get()));
        Some((axis, f64::from(extent) * scale))
    }
    /// The constraints this node was last measured under.
    #[cfg(debug_assertions)]
    pub(crate) fn measured_constraints(&self) -> Option<crate::Constraints> {
        self.measured.get().latest_constraints()
    }
    pub(crate) fn presentation_interval(&self) -> Duration {
        self.window().presentation_interval.get()
    }
    /// Physical pixels per local logical pixel at which this component's
    /// coverage is prepared: the window's effective scale times the accumulated
    /// view scale. When a view magnifies, the cap is the greater of the window
    /// scale and [`Viewport::MAX_VIEW_RASTER_SCALE`](crate::Viewport::MAX_VIEW_RASTER_SCALE), preserving a denser window.
    pub(crate) fn raster_scale(&self) -> f64 {
        crate::Viewport::raster_scale(
            self.window().viewport.get().scale(),
            self.prepared_scale.get(),
        )
    }
    /// Maps a window-logical point into this component's local space.
    pub(super) fn window_to_local(&self, point: crate::Point) -> Option<crate::Point> {
        let [x, y, _, _] = self.bounds.get()?.values();
        let scale = f64::from(self.scale.get());
        crate::Point::new(
            ((f64::from(point.x()) - f64::from(x)) / scale) as f32,
            ((f64::from(point.y()) - f64::from(y)) / scale) as f32,
        )
        .ok()
    }
    /// Maps a window-logical point into this component's local space using its
    /// last committed layout scale in its current window, or `None` if no
    /// layout has committed this node in its current window yet.
    pub(super) fn committed_window_to_local(&self, point: crate::Point) -> Option<crate::Point> {
        let scale = f64::from(self.committed_geometry()?);
        let [x, y, _, _] = self.bounds.get()?.values();
        crate::Point::new(
            ((f64::from(point.x()) - f64::from(x)) / scale) as f32,
            ((f64::from(point.y()) - f64::from(y)) / scale) as f32,
        )
        .ok()
    }
    pub(super) fn window(&self) -> Rc<native_windows::WindowShared> {
        self.window.borrow().clone()
    }
    /// Lifetime owner, which presentation movement does not change.
    pub(crate) fn logical_parent(&self) -> Option<Rc<Node>> {
        self.parent.borrow().as_ref().and_then(Weak::upgrade)
    }
    pub(crate) fn logical_parent_serial(&self) -> Option<u64> {
        self.parent_serial.get()
    }

    pub(super) fn invalidate_focus_path(self: &Rc<Self>) {
        let mut current = Some(self.clone());
        while let Some(node) = current {
            if node.focus_reader.get() || node.focus_update_reader.get() {
                node.invalidate(Invalidation::Paint);
            }
            current = node.presentation_parent();
        }
    }

    pub(crate) fn invalidate_presentation(self: &Rc<Self>, kind: Invalidation) {
        if !self.mounted.get() {
            return;
        }
        if kind == Invalidation::Paint && !self.is_presented() {
            self.presentation_suspended.set(true);
        } else {
            self.invalidate(kind);
        }
    }
    pub(crate) fn invalidate(self: &Rc<Self>, kind: Invalidation) {
        if !self.mounted.get() {
            return;
        }
        if kind == Invalidation::Layout {
            self.invalidate_layout();
        }
        self.dirty
            .set(Some(self.dirty.get().map_or(kind, |old| old.max(kind))));
        if self.visible.get() {
            self.window()
                .pending
                .borrow_mut()
                .insert(self.serial, Rc::downgrade(self));
        }
    }
    pub(super) fn invalidate_layout(&self) {
        self.layout_dirty.set(true);
        self.measured.set(measurements::Measurements::default());
        // Every measurement's dependencies stay until here, also those of an
        // evicted entry an ancestor's retained result may have been computed
        // from.
        self.metric_layout[1].set(0);
        self.font_layout[1].set(0);
        // Limits, measurements and arrangement all run again before they are
        // retained, and record a new read of the window extent if they make one.
        self.viewport_layout.set(false);
        self.limits.set(None);
        self.presence.set(None);
        if self.visible.get() {
            self.window().layout_pending.set(true);
            if let Some(parent) = self.presentation_parent() {
                parent.invalidate_layout();
            }
        }
    }
    pub(super) fn stop_deadline(&self) {
        if let Some(deadline) = self.deadline.take() {
            self.window()
                .deadlines
                .borrow_mut()
                .remove(&(deadline, self.serial));
        }
    }
    pub(super) fn stop_timer(&self) {
        if let Some(timer) = self.timer.take() {
            self.window()
                .timers
                .borrow_mut()
                .remove(&(timer, self.serial));
        }
    }
    pub(super) fn start_timer(self: &Rc<Self>, deadline: Duration) {
        self.stop_timer();
        self.timer.set(Some(deadline));
        self.window()
            .timers
            .borrow_mut()
            .insert((deadline, self.serial), Rc::downgrade(self));
    }
    /// Releases the pointer capture this component holds, as context loss
    /// does, leaving its timer and other input state alone.
    pub(crate) fn release_capture(&self) {
        if self.window().capture.get() == Some(self.serial) {
            self.window().capture.set(None);
        }
    }
    pub(super) fn lose_context(&self) {
        self.stop_timer();
        if self.shared.drag_source.get() == Some(self.serial) {
            self.shared.drag_lost.set(true);
        }
        if self.window().capture.get() == Some(self.serial) {
            self.window().capture.set(None);
        }
        let gestures = std::mem::take(&mut *self.gestures.borrow_mut());
        for gesture in gestures {
            if let Some(gesture) = gesture.upgrade() {
                gesture.cancel();
            }
        }
    }
}

impl Entry {
    /// Ends the input this component takes part in: its capture, timer and
    /// gestures, then its own state through
    /// [`Component::cancel_input`](crate::Component::cancel_input).
    pub(super) fn cancel_input(&mut self) {
        self.node.input_cancelled.set(true);
        self.node.lose_context();
        self.component.cancel_input(&mut crate::EventContext {
            node: self.node.clone(),
        });
    }
    /// Ends the input like [`Self::cancel_input`], without telling a component
    /// whose input was already cancelled again.
    pub(super) fn cancel_input_once(&mut self) {
        if self.node.input_cancelled.get() {
            self.node.lose_context();
        } else {
            self.cancel_input();
        }
    }
}

/// A child's serial with the label and rich label a parent's read replaced.
pub(super) type PreviousLabel = (u64, Option<String>, Option<crate::RichText>);

pub(super) struct Entry {
    pub(super) key: String,
    pub(super) addressing: crate::layout::Addressing,
    pub(super) collision_slot: bool,
    pub(super) exposed_part: Option<String>,
    pub(super) label: Option<String>,
    pub(super) rich_label: Option<crate::RichText>,
    /// A bound label the parent's update reads into `label` and `rich_label`.
    pub(super) label_source: Option<crate::TextSource>,
    /// An icon composed before a bound label when it is read.
    pub(super) label_leading: Option<crate::IconSource>,
    /// Whether the element takes part in content search (`Element::with_searchable`).
    pub(super) searchable: bool,
    /// Whether pointer hit testing skips this element's body (`Element::with_pass_through`).
    pub(super) pass_through: bool,
    /// The share of spare main-axis space (`Element::with_grow`).
    pub(super) grow: u16,
    /// The grid columns the element takes (`Element::with_column_span`).
    pub(super) column_span: std::num::NonZeroU16,
    pub(super) node: Rc<Node>,
    pub(super) component: Box<dyn Component>,
    pub(super) drawing: Vec<crate::DrawCommand>,
    pub(super) child_clip: Option<crate::LayerClip>,
    pub(super) last_opacity: Cell<crate::Opacity>,
    pub(super) masks: Vec<crate::MaskImage>,
    pub(super) images: Vec<crate::RasterImage>,
    pub(super) gradients: Vec<crate::Gradient>,
    pub(super) vectors: Vec<crate::VectorGeometry>,
    pub(super) foreground: usize,
    pub(super) paint_dirty: Cell<bool>,
    pub(super) text_drawn: bool,
    /// The last paint placed drawing on the physical pixel grid.
    pub(super) grid_aligned: bool,
    pub(super) text_origin: Option<[u64; 2]>,
    pub(super) text_mode: settings::TextRenderingMode,
    pub(super) children: Vec<u64>,
    pub(super) raised_children: Vec<u64>,
    pub(super) kind: std::any::TypeId,
    pub(super) subscriptions: Vec<Subscription>,
    /// The revisions of the series the last successful update read.
    pub(super) series: Vec<crate::ReadSignal<u64>>,
    /// The parent whose description lists this component: its lifetime parent,
    /// unless a move placed it deeper inside that parent's subtree, where it
    /// stays described by the parent (see `Runtime::homes`). `None` for roots.
    pub(super) home: Option<u64>,
}
