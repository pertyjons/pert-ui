//! Mounted component identity, its retained entry and per-component state.

use super::{
    component::{Component, Invalidation},
    context::EventContext,
    error::RuntimeError,
    geometry::Geometry,
    measurements, native_windows,
    reads::Reads,
    settings,
    shared::Shared,
    weak_list::WeakList,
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
    /// The incarnation number inspection and scene attribution report for this
    /// component: [`ComponentInspection::id`](crate::ComponentInspection::id),
    /// [`PresentedComponent::id`](crate::PresentedComponent::id) and
    /// [`OriginRun::component_id`](crate::OriginRun::component_id).
    ///
    /// Distinct for every component mount in one runtime. Never reused after
    /// unmount, never persistable across sessions and never comparable across
    /// runtimes.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{
    ///     Component, Element, FontSource, Runtime, RuntimeError, UpdateContext, Viewport,
    /// };
    ///
    /// struct Leaf;
    /// impl Component for Leaf {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
    ///         Ok(())
    ///     }
    /// }
    ///
    /// let mut ui = Runtime::with_fonts(FontSource::none());
    /// ui.set_viewport(Viewport::new(80.0, 24.0, 1.0)?)?;
    /// let widget = ui.mount_tree(Element::new("leaf", Leaf))?;
    /// ui.flush(std::time::Duration::ZERO)?;
    /// let (_, origins) = ui.paint_attributed()?;
    /// assert!(origins.component(widget.id()).is_some());
    /// assert_eq!(ui.inspect().components[0].id, widget.id());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn id(&self) -> u64 {
        self.0.serial
    }
    pub(crate) fn incarnation(&self) -> u64 {
        self.id()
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
            Some(node) => cx.node.shared.check_same(&node.shared),
            None => Ok(()),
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

/// Holds a component that may unmount meanwhile.
#[derive(Default)]
pub(super) struct NodeSlot(RefCell<Weak<Node>>);

impl NodeSlot {
    pub(super) fn get(&self) -> Option<Rc<Node>> {
        self.0.borrow().upgrade()
    }
    pub(super) fn set(&self, node: &Rc<Node>) {
        self.0.replace(Rc::downgrade(node));
    }
    pub(super) fn clear(&self) {
        self.0.take();
    }
}

/// A focus transfer that waits for pending updates and layout.
#[derive(Clone)]
pub(super) struct FocusRequest {
    node: Weak<Node>,
    /// Whether it asks for the first focusable component inside its target
    /// rather than the target itself.
    pub(super) within: bool,
}

impl FocusRequest {
    pub(super) fn new(node: &Rc<Node>, within: bool) -> Self {
        Self {
            node: Rc::downgrade(node),
            within,
        }
    }
    pub(super) fn target(&self) -> Option<Rc<Node>> {
        self.node.upgrade()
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
    pub(crate) reads: Reads,
    /// Whether the component has requested its own children through
    /// `UpdateContext::request_children`, after which it owns them and a new
    /// description of it leaves them in place.
    pub(super) self_managed: Cell<bool>,
    /// Constructor-generated parts are retained across compatible descriptions.
    pub(super) initial_children_owned: bool,
    /// False until this component's latest requested children are applied.
    pub(super) children_current: Cell<bool>,
    pub(super) hover_within: Cell<bool>,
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
    pub(super) geometry: Cell<Option<Geometry>>,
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
    /// Where the presentation parent's last `arrange` placed this component.
    pub(super) placement: Cell<Option<crate::layout::Placement>>,
    /// The visible children this component's last `arrange` placed, in order;
    /// their placements are reused while it is only moved.
    pub(super) arranged_children: RefCell<Vec<u64>>,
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
    pub(super) gestures: WeakList<dyn ContextLoss>,
}

impl Node {
    /// A mounted component of `window` that has not been laid out.
    pub(super) fn new(
        serial: u64,
        shared: Rc<Shared>,
        window: Rc<native_windows::WindowShared>,
        parent: Option<&Rc<Self>>,
        visible: bool,
        detachable: crate::Permission,
        initial_children_owned: bool,
    ) -> Self {
        Self {
            window: RefCell::new(window),
            detached: Cell::new(false),
            detachable: RefCell::new(detachable),
            reads: Reads::default(),
            self_managed: Cell::new(false),
            initial_children_owned,
            children_current: Cell::new(true),
            hover_within: Cell::new(false),
            input_cancelled: Cell::new(false),
            serial,
            shared,
            mounted: Cell::new(true),
            visible: Cell::new(visible),
            local_visible: Cell::new(true),
            parent_serial: Cell::new(parent.map(|parent| parent.serial)),
            parent: RefCell::new(parent.map(Rc::downgrade)),
            layout_dirty: Cell::new(true),
            measured: Cell::new(measurements::Measurements::default()),
            limits: Cell::new(None),
            presence: Cell::new(None),
            geometry: Cell::new(None),
            scale: Cell::new(1.0),
            prepared_scale: Cell::new(1.0),
            scale_changed: Cell::new(None),
            stretched: Cell::new(false),
            content_scale: Cell::new(1.0),
            placement: Cell::new(None),
            arranged_children: RefCell::new(Vec::new()),
            arranged_uncommitted: Cell::new(false),
            help_anchor: Cell::new(None),
            dirty: Cell::new(None),
            deadline: Cell::new(None),
            presentation_suspended: Cell::new(false),
            animated: Cell::new(false),
            timer: Cell::new(None),
            gestures: WeakList::default(),
        }
    }
    /// Whether the runtime applied this component's latest child request
    /// ([`UpdateContext::request_children`]); true before any request.
    pub(crate) fn children_adopted(&self) -> bool {
        self.children_current.get()
    }
    /// Effective visibility, the condition a focus request checks.
    pub(crate) fn is_visible(&self) -> bool {
        self.visible.get()
    }
    /// The constraints this node was last measured under.
    #[cfg(debug_assertions)]
    pub(crate) fn measured_constraints(&self) -> Option<crate::Constraints> {
        self.measured.get().latest_constraints()
    }
    pub(crate) fn presentation_interval(&self) -> Duration {
        self.window().presentation_interval.get()
    }
    pub(super) fn window(&self) -> Rc<native_windows::WindowShared> {
        self.window.borrow().clone()
    }
    pub(super) fn in_window(&self, window: &native_windows::WindowShared) -> bool {
        std::ptr::eq(&**self.window.borrow(), window)
    }
    /// Lifetime owner, which presentation movement does not change.
    pub(crate) fn logical_parent(&self) -> Option<Rc<Node>> {
        self.parent.borrow().as_ref().and_then(Weak::upgrade)
    }
    pub(crate) fn logical_parent_serial(&self) -> Option<u64> {
        self.parent_serial.get()
    }

    pub(super) fn invalidate_focus_path(self: &Rc<Self>) {
        for node in self.presentation_path() {
            if node.reads.update.focus.get() || node.reads.paint.borrow().focus.get() {
                node.invalidate(Invalidation::Paint);
            }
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
        self.reads.measure.clear();
        // Limits, measurements and arrangement all run again before they are
        // retained, and record a new read of the window extent if they make one.
        self.reads.layout_viewport.set(false);
        self.limits.set(None);
        self.presence.set(None);
        if self.visible.get() {
            self.window().layout_pending.set(true);
            if let Some(parent) = self.presentation_parent() {
                parent.invalidate_layout();
            }
        }
    }
    /// Asks for focus once pending updates and layout are done.
    pub(super) fn request_focus(self: &Rc<Self>, within: bool) {
        self.window().request_focus(self, within);
        self.invalidate(Invalidation::Paint);
    }
    pub(super) fn stop_deadline(&self) {
        self.window().deadlines.clear(self);
    }
    /// Whether its window's focus is on this component or inside it on screen.
    pub(super) fn focus_within(&self) -> bool {
        self.window().focused.get().is_some_and(|focused| {
            let mut path = focused.presentation_path();
            path.any(|node| node.serial == self.serial)
        })
    }
    /// The time `delay` from now.
    pub(super) fn deadline_after(&self, delay: Duration) -> Result<Duration, RuntimeError> {
        if delay.is_zero() {
            return Err(RuntimeError::ZeroDelay);
        }
        let now = self.shared.now.get();
        now.checked_add(delay).ok_or(RuntimeError::Exhausted)
    }
    pub(super) fn stop_timer(&self) {
        self.window().timers.clear(self);
    }
    /// Releases the pointer capture this component holds, as context loss
    /// does, leaving its timer and other input state alone.
    pub(crate) fn release_capture(&self) {
        if self.window().capture.get() == Some(self.serial) {
            self.window().end_capture();
        }
    }
    pub(super) fn lose_context(&self) {
        self.stop_timer();
        if self.shared.drag_source.get() == Some(self.serial) {
            self.shared.drag_lost.set(true);
        }
        self.release_capture();
        for gesture in self.gestures.take() {
            gesture.cancel();
        }
    }
}

impl Entry {
    /// The entry of a component described by `element`, whose children are
    /// mounted after it. `home` is the parent that describes it.
    pub(super) fn new(
        element: crate::Element,
        node: Rc<Node>,
        home: Option<u64>,
        text_mode: settings::TextRenderingMode,
    ) -> Self {
        Self {
            key: element.key,
            addressing: element.addressing,
            metadata: element.metadata,
            node,
            component: element.component,
            drawing: Vec::new(),
            child_clip: None,
            last_opacity: Cell::new(crate::Opacity::OPAQUE),
            masks: Vec::new(),
            images: Vec::new(),
            gradients: Vec::new(),
            vectors: Vec::new(),
            foreground: 0,
            origins: None,
            role: Cell::new(None),
            paint_dirty: Cell::new(true),
            text_drawn: false,
            grid_aligned: false,
            text_origin: None,
            text_mode,
            subscriptions: Vec::new(),
            series: Vec::new(),
            children: Vec::new(),
            raised_children: Vec::new(),
            kind: element.kind,
            home,
        }
    }
    /// Lets the child `serial` go, which another owner takes or teardown ends.
    pub(super) fn release_child(&mut self, serial: u64) {
        self.children.retain(|id| *id != serial);
        self.raised_children.retain(|id| *id != serial);
        self.node.invalidate(Invalidation::Layout);
    }
    /// Ends the input this component takes part in: its capture, timer and
    /// gestures, then its own state through
    /// [`Component::cancel_input`](crate::Component::cancel_input).
    pub(super) fn cancel_input(&mut self) {
        self.node.input_cancelled.set(true);
        self.node.lose_context();
        self.component
            .cancel_input(&mut EventContext::new(&self.node));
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

/// The component that `node` refers to, unless it was unmounted meanwhile.
pub(super) fn mounted(node: &Weak<Node>) -> Option<Rc<Node>> {
    node.upgrade().filter(|node| node.mounted.get())
}

pub(super) struct Entry {
    pub(super) key: String,
    pub(super) addressing: crate::layout::Addressing,
    /// What the last description said beside the component. The text of a bound
    /// label is what the parent's update read last.
    pub(super) metadata: crate::layout::Metadata,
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
    /// What `drawing` is, or `None` when it was recorded without that.
    pub(super) origins: Option<Box<crate::painting::origins::RecordedOrigins>>,
    /// The semantic role since the last update, layout or description, once asked for.
    pub(super) role: Cell<Option<Option<crate::SemanticRole>>>,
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
