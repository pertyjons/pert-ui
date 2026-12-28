//! Keyed retained views with a standard scrollable tab strip.
use crate::shared::{
    adopt::{adopt, adopt_source},
    change_queue::ChangeQueue,
    chrome::control_shape,
    keys::alt_only,
    labeled::{Title, check_labeled, with_leading_icon},
    manipulation::{AUTOSCROLL_INTERVAL, AUTOSCROLL_STEP},
    support::{centered, invalidation, rect},
};
use crate::*;
use std::cell::{Cell, RefCell};

/// Owned tab description with a stable key, display title and content.
/// Titles are independent of identity; inactive content stays mounted but hidden.
#[must_use]
pub struct Tab {
    element: Element,
    axes: ScrollAxes,
    /// The replaceable leading icon slot, composed before the title when the
    /// tab becomes an element.
    leading: Option<IconSource>,
}
description_debug!(Tab, key = |tab| tab.element.key());
impl Tab {
    /// Creates a tab with automatic two-axis content scrolling and no close button.
    /// The key must not be blank and must be unique in its strip, and the
    /// title must not be blank; [`Tabs`] checks both when it is described
    /// ([`LayoutError::BlankKey`], [`LayoutError::DuplicateKey`],
    /// [`LayoutError::BlankLabel`]). Title size follows text admission.
    ///
    /// The title is a [`TextSource`]: fixed plain or rich text, or a binding
    /// the tab follows without being described again, for example a
    /// translated title or one that marks unsaved changes. A bound title is
    /// checked when it is read: a blank read keeps the last title and fails
    /// the strip's update with [`LayoutError::BlankLabel`]. A tab detached
    /// into its own window opens it with the current title, and the strip asks
    /// for the window to be retitled when the title changes
    /// ([`EventContext::set_window_title`]).
    pub fn new(key: impl Into<String>, title: impl Into<TextSource>, content: Element) -> Self {
        Self {
            element: Element::new(key, View::new(content)).with_label(title),
            axes: ScrollAxes::Both,
            leading: None,
        }
    }
    /// Fits content to the tab allocation and clips overflow instead of scrolling it.
    /// Use for layouts containing their own scroll areas or splits. Nested scroll
    /// areas still scroll and reveal focus; oversized content outside them is clipped.
    /// The default from [`Self::new`] remains automatic two-axis scrolling.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{Element, Label, ScrollArea, Tab, Tabs};
    /// let tabs = Tabs::new([Tab::new(
    ///     "items", "Items",
    ///     Element::new("items-scroll", ScrollArea::new(
    ///         Element::new("content", Label::new("Scrollable content")),
    ///     )),
    /// ).fixed()]);
    /// ```
    pub fn fixed(mut self) -> Self {
        self.axes = ScrollAxes::None;
        self
    }
    /// Restricts moving this one tab into its own native window with a fixed
    /// or reactive [`Permission`].
    ///
    /// Defaults to permitted, which only matters in a strip that opted into
    /// [`Tabs::detachable`]. A forbidden tab keeps the ordinary card, cursor and
    /// selection behavior and offers no drag-out; the rest of the strip is
    /// unaffected. The strip reads a bound permission in its update, so the
    /// affordance follows it without polling. Repeated calls combine
    /// restrictions. This is `Element::with_detachable` on the tab's view, so
    /// the same refusal also applies to `Runtime::request_detach`, which reads
    /// the current value when asked.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{Element, Label, Tab, Tabs};
    /// let tabs = Tabs::new([
    ///     Tab::new("editor", "Editor", Element::new("a", Label::new("Editable"))),
    ///     Tab::new("log", "Log", Element::new("b", Label::new("Stays docked")))
    ///         .detachable(false),
    /// ])
    /// .detachable(true);
    /// ```
    pub fn detachable(mut self, permission: impl Into<Permission>) -> Self {
        self.element = self.element.with_detachable(permission);
        self
    }
    /// Replaces the title with styled text and font icons, retaining the tab key
    /// and the [`Self::leading_icon`] slot. Icon-only content keeps the
    /// existing title as its human-readable name.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{Element, Icon, Label, RichText, Tab};
    /// let tab = Tab::new("settings", "Settings", Element::new("body", Label::new("Options")))
    ///     .rich_title(RichText::new().icon(Icon::Settings)).into_element();
    /// assert_eq!(tab.label(), Some("Settings"));
    /// ```
    pub fn rich_title(mut self, title: RichText) -> Self {
        self.element = self.element.with_rich_label(title);
        self
    }
    /// Replaces the leading icon slot: one icon shown before the title with
    /// the theme's icon gap, independent of the title itself. A second call
    /// replaces the icon rather than adding one, and [`Self::rich_title`]
    /// replaces the title while keeping the slot. Compose several icons in a
    /// rich title when more than one is wanted.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{Element, Icon, Label, RichText, Tab};
    /// let tab = Tab::new("mix", "Mix", Element::new("body", Label::new("Mixer")))
    ///     .leading_icon(Icon::Settings)
    ///     .leading_icon(Icon::Folder)
    ///     .into_element();
    /// assert_eq!(tab.label(), Some("Mix"));
    /// assert_eq!(tab.rich_label(), Some(&RichText::from("Mix").leading_icon(Icon::Folder)));
    /// ```
    pub fn leading_icon(mut self, icon: impl Into<IconSource>) -> Self {
        self.leading = Some(icon.into());
        self
    }
    /// Returns the ordinary labeled view description, including for reconciliation.
    /// Reusing its key retains state; changing its title updates metadata independently.
    pub fn into_element(self) -> Element {
        let axes = self.axes;
        with_leading_icon(self.element, self.leading).map_children(|content| {
            Element::new("tab-viewport", ScrollArea::new(content).axes(axes)).part("viewport")
        })
    }
}
impl From<Tab> for Element {
    /// Converts as [`Tab::into_element`] does, so a list of tabs can be
    /// collected into the `Vec<Element>` that
    /// [`Runtime::reconcile_children`](crate::Runtime::reconcile_children)
    /// takes with `.map(Element::from)` or `.map(Into::into)`.
    fn from(tab: Tab) -> Self {
        tab.into_element()
    }
}
/// Local logical pixels below the strip, over the top of its own content, that
/// still count as the strip: a press does not become a drag-out there and a
/// release there detaches nothing. It lies inside the strip's own bounds, so
/// the strip is always the one asked about a drag over it.
const DRAG_OUT_MARGIN: f32 = 8.0;

/// The payload of a strip's drag-out: the tab's key. It is private, so no other
/// target accepts it and a release anywhere but the strip is unclaimed.
struct DraggedTab(String);

type Reorder = Box<dyn FnMut(&mut EventContext, &ListDrop<'_>) -> Result<bool, RuntimeError>>;
type OnSelect =
    Box<dyn FnMut(&mut EventContext, &crate::SelectionChange) -> Result<(), RuntimeError>>;

/// A tab by its key and the view it had: one removed and recreated under the
/// same key is another tab.
#[derive(Clone, PartialEq)]
struct TabId {
    key: String,
    view: WidgetId,
}
#[derive(Clone, PartialEq)]
enum Target {
    Tab(TabId),
    Previous,
    Next,
}
/// A mounted tab as the last update read it.
struct Entry {
    id: TabId,
    title: Title,
    /// The window it is shown in instead of the strip's body.
    window: Option<NativeWindowId>,
    /// Whether its own permission lets it move to a window.
    movable: bool,
}
/// The theme's measures of the strip and its titles.
#[derive(Clone, Copy, Default, PartialEq)]
struct Metrics {
    text: f32,
    height: f32,
    padding: f32,
    minimum_width: f32,
    arrow: f32,
    icon: f32,
    icon_gap: f32,
}
struct Header {
    id: TabId,
    text: TextLayout,
    /// Unscrolled arrangement; painting, targeting and inspection add the live offset.
    rect: Rect,
}
/// Keyed views with first-tab selection, a themed tab strip (at least 36 logical pixels at Standard) and retained inactive state.
///
/// The strip paints no background of its own, so titles and content share the
/// surface behind them. A [`ColorRole::Divider`] baseline of
/// [`MetricRole::BorderWidth`] runs beneath the titles, and the selected title
/// is joined to its content: an outline in the same color and width, with
/// rounded upper corners (the theme corner radius), comes down to the baseline,
/// which is left open between its sides, and a [`ColorRole::Primary`] accent of
/// [`MetricRole::FocusWidth`] lines its upper edge. Other titles are plain
/// [`ColorRole::OnTab`] text, with a [`ColorRole::SurfaceHover`] fill under the
/// pointer; every title has rectangular hit bounds. Focus adds the focus ring along the selected title's outline. Default has no close buttons, and titles move only through [`Tabs::reorderable`]. Clicking a title selects on matched primary
/// release. Focused unmodified Left/Right/Home/End navigate; Ctrl+Tab (Shift reverses, no Alt or Super) bubbles
/// from content. Keyboard stepping skips detached tabs, and with every tab
/// detached the keys are ignored. The selected title scrolls into view; overflow arrows and wheel
/// scrolling expose other titles in narrow allocations. Wheel input bubbles to
/// ancestors when the title offset cannot change. Hiding cancels held input.
/// Removing or detaching the selected tab selects the nearest following tab of
/// the previously shown order that is still present and docked, otherwise the
/// nearest preceding one, resolved by key so that tabs inserted in the same
/// description do not shift it; reordering preserves selection by key. Empty tabs have no focus target.
/// A strip described with its tabs is checked before anything mounts: a blank
/// key, two tabs with one key or a blank title fail the mount or
/// reconciliation with [`LayoutError::BlankKey`], [`LayoutError::DuplicateKey`]
/// or [`LayoutError::BlankLabel`], and the mounted strip, if any, is left as it
/// was. Children handed to the strip as raw elements (`Element::children` or
/// [`Runtime::reconcile_children`]) must carry display labels too, normally from
/// `Tab::into_element`; a missing or whitespace-only label there returns
/// [`LayoutError::BlankLabel`] from the update that reads it.
/// Tab keys/titles/content are separate. Native drag-out is opt-in through
/// detachable. Detached content retains its owner.
///
/// The strip takes part in [`Workspace`](crate::Workspace) persistence as the
/// `tabs` kind: it captures the selected tab key, and each tab's content has
/// its own `viewport` part (`tabs/<tab key>/viewport`), so per-tab scroll
/// positions are captured with it. docs/contracts.md describes the
/// document.
///
/// Titles and overflow arrows use SurfaceHover while hovered, without moving
/// neighboring tabs.
///
/// A detachable strip reserves an `OpenInNew` marker slot in every title, so
/// revealing the marker never reflows the strip, including for tabs that
/// [`Tab::detachable(false)`](Tab::detachable) excludes: those offer no marker,
/// no Move cursor and no drag-out. A permitted docked title shows the marker
/// in Muted while the pointer is over it and uses the Move cursor; a title being
/// dragged out, and one whose view is already detached, draw an emptied
/// SurfaceContainer slot with a PanelBorder outline, a Muted title and the marker
/// in Primary. The marker is presentation only: the whole title stays the hit
/// area, and pressing a detached title activates its window.
///
/// Application code selects a tab by key with
/// [`Runtime::reveal_child`](crate::Runtime::reveal_child)`(&tabs, key)`, the
/// same selection transition a click on the title runs, so workspace capture
/// records it and a detached tab's window is asked for access instead; focus
/// stays where it is. The strip implements
/// [`Component::reveal_child`](crate::Component::reveal_child) through that
/// transition, so [`Runtime::reveal`](crate::Runtime::reveal) and
/// [`Runtime::reveal_and_focus`](crate::Runtime::reveal_and_focus) select the
/// tab that holds their target. While a tab is being dragged out, the strip
/// refuses to change its selection; a request for the tab already shown
/// reports [`ChildReveal::AlreadyVisible`](ChildReveal::AlreadyVisible),
/// since nothing needs to change.
///
/// Describing a mounted strip again (through `Runtime::reconcile_children`)
/// applies its new [`Self::detachable`] setting and [`Self::reorderable`]
/// callback, or removes them. The selection, title scrolling, detached windows
/// and a drag session in progress are retained; the session follows the new
/// settings from its next event.
///
/// # Inspection and tests
///
/// The strip reports a `TabList` whose items are titles in display order.
/// Each arranged title exposes its visible rectangle, clipped to the title
/// viewport and excluding overflow arrows. Entirely offscreen titles have no
/// bounds. Wheel input or the overflow arrows scroll titles; keyboard selection
/// also brings the selected title into view. Inspection itself never scrolls.
/// Application tab content remains addressable by its stable tab key.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::prelude::*;
/// use pert_ui::testing::*;
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
/// ui.set_viewport(Viewport::new(600.0, 300.0, 1.0)?)?;
/// let tabs = ui.mount_tree(Tabs::new([
///     Tab::new("first", "First", Label::new("One").key("body")),
///     Tab::new("second", "Second", Label::new("Two").key("body")),
/// ]).key("tabs"))?;
/// let mut driver = Driver::new(&mut ui);
/// driver.settle()?;
/// driver.click_item(&tabs, 1)?;
/// assert!(driver.semantics(&tabs)?.items[1].selected);
/// let second = driver.find(&tabs, &["second", "body"])?;
/// assert_eq!(driver.semantics(&second)?.name.as_deref(), Some("Two"));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[must_use]
pub struct Tabs {
    /// The last requested window, whose status inspection shows.
    receipt: Option<PresentationReceipt>,
    children: Vec<Element>,
    /// The described tab keys, retained so that workspace restoration can
    /// validate a saved selection before the first update reads the tabs.
    keys: Vec<String>,
    tabs: Vec<Entry>,
    selected: Option<String>,
    headers: RefCell<Vec<Header>>,
    metrics: Cell<Metrics>,
    offset: Cell<f32>,
    total: Cell<f32>,
    viewport: Cell<Size>,
    reveal: Cell<bool>,
    focused: bool,
    /// What a press started on and its window-logical position, from which
    /// [`DRAG_THRESHOLD`](crate::DRAG_THRESHOLD) is measured.
    armed: Option<(Target, Point)>,
    /// The tab this strip's drag session carries, from its start to its end.
    dragging: Option<TabId>,
    /// What each detached tab's window shows, so a changed title retitles it.
    window_titles: crate::windows::titles::WindowTitles,
    reorder: Option<Reorder>,
    /// Local position of this strip's drag while it is over the strip and the
    /// strip is reorderable. The insertion line is derived from it at paint,
    /// so it follows the titles when the strip scrolls under a still pointer.
    drop_point: Option<Point>,
    /// Logical pixels scrolled on each tick while a reorder rests over an
    /// overflow arrow: negative towards the first title.
    autoscroll: f32,
    /// Whether a release would detach the dragged tab: the session is not over
    /// the strip.
    detaching: bool,
    /// The strip's detach permission, `None` until [`Self::detachable`] opts in.
    detachable: Option<Permission>,
    /// The detach permission's value at the last update.
    detach_allowed: bool,
    presentation_status: Option<PresentationStatus>,
    hover: Option<Target>,
    on_select: Option<OnSelect>,
    /// Selection changes for [`Self::on_select`].
    changes: ChangeQueue<crate::SelectionChange>,
    /// Why the described tabs are invalid, reported from `check_description`.
    invalid: Option<LayoutError>,
}
description_debug!(Tabs);
impl Tabs {
    /// Collects tabs; the first tab is initially selected unless
    /// [`Self::selected`] names another, with all view state retained.
    pub fn new(tabs: impl IntoIterator<Item = Tab>) -> Self {
        let children: Vec<Element> = tabs.into_iter().map(Tab::into_element).collect();
        let invalid = check_labeled(&children).err();
        Self {
            receipt: None,
            keys: children
                .iter()
                .map(|child| child.key().to_owned())
                .collect(),
            children,
            tabs: Vec::new(),
            selected: None,
            headers: RefCell::new(Vec::new()),
            metrics: Cell::default(),
            offset: Cell::new(0.0),
            total: Cell::new(0.0),
            viewport: Cell::new(Size::ZERO),
            reveal: Cell::new(true),
            focused: false,
            armed: None,
            dragging: None,
            window_titles: crate::windows::titles::WindowTitles::default(),
            reorder: None,
            drop_point: None,
            autoscroll: 0.0,
            detaching: false,
            detachable: None,
            detach_allowed: false,
            presentation_status: None,
            hover: None,
            on_select: None,
            changes: ChangeQueue::default(),
            invalid,
        }
    }
    /// Chooses the tab shown when the strip mounts, by key, instead of the
    /// first one. It applies only at mount: a restored workspace, the user and
    /// reveals decide after that, and describing the strip again with another
    /// key does not change the retained selection. The initial selection is
    /// not reported to [`Self::on_select`].
    ///
    /// The key must name one of the tabs given to [`Self::new`]; otherwise
    /// mounting or reconciling the description fails with
    /// [`LayoutError::UnknownKey`] before anything changes. A strip whose tabs
    /// are handed over as raw elements, which is what an empty `new` means,
    /// cannot check the key when it is described, so an unknown key then
    /// falls back to the first tab at the first update, as a restored
    /// selection that no longer exists would.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::prelude::*;
    /// use pert_ui::{LayoutError, Viewport};
    /// use std::time::Duration;
    /// fn tab(key: &str) -> Tab {
    ///     Tab::new(key, key, Element::new("body", Label::new(key)))
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
    /// ui.set_viewport(Viewport::new(400.0, 200.0, 1.0)?)?;
    /// let tabs = ui.mount_tree(Element::new(
    ///     "tabs",
    ///     Tabs::new([tab("mix"), tab("edit")]).selected("edit"),
    /// ))?;
    /// ui.flush(Duration::ZERO)?;
    /// assert!(ui.find_descendant(&tabs, "edit")?.is_some());
    /// assert!(ui.inspect().components.iter().any(|c| c.key == "edit" && c.visible));
    /// assert_eq!(
    ///     ui.mount_tree(Element::new("other", Tabs::new([tab("mix")]).selected("log"))),
    ///     Err(RuntimeError::Layout(LayoutError::UnknownKey("log".into())))
    /// );
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn selected(mut self, key: impl Into<String>) -> Self {
        self.selected = Some(key.into());
        self
    }
    /// Enables dragging an inline tab outside its strip and releasing to detach.
    /// Defaults to false. The native host creates an independent decorated window
    /// on release; OS placement is not guaranteed and the window does not follow
    /// the pointer. Existing detached headers request access instead of
    /// duplicating content. The default App reports failed native operations;
    /// inspection retains status.
    ///
    /// The gesture is an ordinary [drag session](EventContext::start_drag), built
    /// only on the public contract. A press on a title stays a selection gesture
    /// while the pointer is over the strip or less than eight logical pixels
    /// below it, and until it has moved [`DRAG_THRESHOLD`](crate::DRAG_THRESHOLD)
    /// window pixels. Beyond both the session starts, with the rich title as its
    /// preview. The strip forbids the drop over that same area, so returning
    /// there shows the no-drop cursor and a release there detaches nothing. A
    /// release anywhere else, over other content or outside the window, ends the
    /// session as [`DragOutcome::Unclaimed`] and detaches the tab, if the view
    /// that was dragged is still that tab's. The native window takes the tab's
    /// plain label as its title, which an icon-only title keeps. The payload is
    /// private to the strip, so no other target claims it. Escape, hiding and
    /// focus loss cancel.
    ///
    /// Enabling it also turns on the drag affordance and detached presentation
    /// described on [`Tabs`], and widens every title by IconGap plus IconSize.
    /// Inspection reports `detachable`, the `detached_tabs` count and, during a
    /// drag that would currently detach on release, the `detaching` tab key.
    /// Detachment is not limited to tabs: any mounted view can move to its own
    /// window through [`EventContext::detach_view`] or [`Runtime::request_detach`],
    /// which is how an application offers a command or button instead of a drag.
    ///
    /// The strip offers detachment only after this is called; the permission
    /// may be fixed or bound, and repeated calls combine restrictions. The strip
    /// reads it in its update, so a bound permission turns the affordance on
    /// and off without polling; same-key redescription replaces it. Revoking it,
    /// or a tab's own permission ([`Tab::detachable`]), during a drag-out
    /// forbids that drop: the release detaches nothing. An already detached
    /// tab keeps its window and can still re-dock.
    pub fn detachable(mut self, permission: impl Into<Permission>) -> Self {
        let permission = match self.detachable.take() {
            Some(current) => current.and(permission),
            None => permission.into(),
        };
        self.detachable = Some(permission);
        self.allow_fixed_detaching();
        self
    }
    /// Lets titles be dragged to a new place in the strip, and Alt with Left or
    /// Right move the selected tab one place, with no other modifier.
    ///
    /// Timing class: [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input).
    ///
    /// The strip does not own its order: the application describes the tabs, so
    /// `on_reorder` performs the move in the application's model and describes
    /// the tabs again in the new order. It receives a [`ListDrop`] naming the
    /// moved tab's key and a [`ListDropPosition`] against the current keys, never an
    /// index, and returns whether it made the edit. A position next to the moved
    /// tab itself leaves the order as it is, which the application is free to
    /// ignore. Tab keys, and with them each view's retained state, are unchanged
    /// by a move. Refusing tells the drag that the drop was refused.
    ///
    /// A press on a title becomes a [drag session](EventContext::start_drag)
    /// once it has moved [`DRAG_THRESHOLD`](crate::DRAG_THRESHOLD) window
    /// pixels, with the rich title as its preview; below that it is still a
    /// click. While the drag is over the strip, or up to eight logical pixels
    /// below it, a Primary insertion line marks where the tab would go, and
    /// resting over an overflow arrow scrolls the titles. A drop there also
    /// selects the moved tab, as a click would. With [`Self::detachable`] as
    /// well, a release where nothing takes the drag still moves the tab into its
    /// own window; without it such a release does nothing. A detached tab's
    /// title cannot be dragged. Only this strip's own tabs are accepted.
    ///
    /// The callback runs on the strip, so [`EventContext::id`] names it, and
    /// [`EventContext::defer`] describes the tabs again once the event is over:
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::prelude::*;
    /// use pert_ui::{KeyAction, Viewport};
    /// use std::{cell::RefCell, rc::Rc, time::Duration};
    /// fn tab(key: &str) -> Tab {
    ///     Tab::new(key, key, Element::new("body", Label::new(key)))
    /// }
    /// let order = Rc::new(RefCell::new(vec!["mix".to_owned(), "edit".to_owned()]));
    /// let model = order.clone();
    /// let strip = Tabs::new(order.borrow().iter().map(|key| tab(key))).reorderable(
    ///     move |cx, drop| {
    ///         let mut order = model.borrow_mut();
    ///         let moved = drop.items()[0].clone();
    ///         let from = order.iter().position(|key| *key == moved).ok_or(RuntimeError::Unmounted)?;
    ///         // Resolved before the removal: the position may name the moved tab.
    ///         let boundary = match drop.position() {
    ///             ListDropPosition::Before(key) => order.iter().position(|k| k == key),
    ///             ListDropPosition::After(key) => order.iter().position(|k| k == key).map(|i| i + 1),
    ///             _ => None,
    ///         }
    ///         .unwrap_or(order.len());
    ///         order.remove(from);
    ///         order.insert(boundary - usize::from(from < boundary), moved);
    ///         let strip = cx.id();
    ///         let tabs = order.iter().map(|key| tab(key).into_element()).collect();
    ///         cx.defer(move |ui| ui.reconcile_children(&strip, tabs))?;
    ///         Ok(true)
    ///     },
    /// );
    ///
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
    /// ui.set_viewport(Viewport::new(400.0, 200.0, 1.0)?)?;
    /// let tabs = ui.mount_tree(Element::new("tabs", strip))?;
    /// ui.flush(Duration::ZERO)?;
    /// // Alt+Right moves the selected tab, the first, one place.
    /// ui.focus(&tabs)?;
    /// ui.key_input(KeyCode::AltLeft, KeyAction::Press)?;
    /// ui.key_input(KeyCode::ArrowRight, KeyAction::Press)?;
    /// ui.flush(Duration::ZERO)?;
    /// assert_eq!(*order.borrow(), ["edit", "mix"]);
    /// let keys: Vec<_> = ui.children(&tabs)?.iter().map(|id| ui.key(id).map(str::to_owned)).collect::<Result<_, _>>()?;
    /// assert_eq!(keys, ["edit", "mix"]);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn reorderable(
        mut self,
        on_reorder: impl FnMut(&mut EventContext, &ListDrop<'_>) -> Result<bool, RuntimeError> + 'static,
    ) -> Self {
        self.reorder = Some(Box::new(on_reorder));
        self
    }
    /// Reports every change of the selected tab after it took effect, with its
    /// [`ChangeOrigin`](crate::ChangeOrigin), so an application can follow the
    /// pages a user opens without asking the strip.
    ///
    /// Timing class: [after settling](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#after-settling).
    ///
    /// The origins are:
    ///
    /// - [`ChangeOrigin::User`](crate::ChangeOrigin::User): a click, a key or a
    ///   reorder drop on the strip;
    /// - [`ChangeOrigin::Reveal`](ChangeOrigin::Reveal): a reveal, or
    ///   [`Runtime::reveal_child`](crate::Runtime::reveal_child) selecting a
    ///   tab by key, which is how an application navigates;
    /// - [`ChangeOrigin::Restore`](crate::ChangeOrigin::Restore): workspace
    ///   restoration after the strip's first update;
    /// - [`ChangeOrigin::Redescription`](crate::ChangeOrigin::Redescription):
    ///   the selected tab was removed from the description and the strip chose
    ///   its neighbour, or tabs were described into an empty strip;
    /// - [`ChangeOrigin::Presentation`](crate::ChangeOrigin::Presentation): the
    ///   selected tab was detached into its own window and the strip chose its
    ///   neighbour, or a detached tab returned and became the selection.
    ///
    /// The initial selection, including one restored before the first update,
    /// is not a change and is not reported; neither is a request for the tab
    /// already shown, nor pressing a detached tab's title, which activates its
    /// window instead.
    ///
    /// Changes are delivered through
    /// [`Component::deliver_notifications`](crate::Component::deliver_notifications):
    /// in an event phase after the update and layout waves of the flush that
    /// follows the change have settled (or of the flush in progress), one call
    /// per change, oldest first, so several changes in one flush arrive in the
    /// order they happened. Input entry points and the reveal operations,
    /// including `Runtime::reveal_child`, settle in a flush of their own, so a
    /// change they cause is delivered (and a callback error returned) before
    /// they return. The callback runs on the strip
    /// ([`EventContext::id`] names it) and may write bindings and queue work.
    /// An error does not undo the change: the remaining changes are still
    /// delivered and the first error is returned from the flush. A strip
    /// removed before delivery reports nothing.
    ///
    /// Describing the strip again replaces the callback; changes not yet
    /// delivered go to the new one, and a description without a callback
    /// discards them.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::prelude::*;
    /// use pert_ui::Viewport;
    /// use std::{cell::RefCell, rc::Rc, time::Duration};
    /// fn tab(key: &str) -> Tab {
    ///     Tab::new(key, key, Element::new("body", Label::new(key)))
    /// }
    /// let seen = Rc::new(RefCell::new(Vec::new()));
    /// let log = seen.clone();
    /// let strip = Tabs::new([tab("mix"), tab("edit")]).on_select(move |_, change| {
    ///     log.borrow_mut().push((change.selected.clone(), change.origin));
    ///     Ok(())
    /// });
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
    /// ui.set_viewport(Viewport::new(400.0, 200.0, 1.0)?)?;
    /// let tabs = ui.mount_tree(Element::new("tabs", strip))?;
    /// ui.flush(Duration::ZERO)?;
    /// assert!(seen.borrow().is_empty()); // the initial selection is not a change
    /// ui.reveal_child(&tabs, "edit")?;
    /// ui.flush(Duration::ZERO)?;
    /// assert_eq!(*seen.borrow(), [(Some("edit".to_owned()), ChangeOrigin::Reveal)]);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn on_select(
        mut self,
        on_select: impl FnMut(&mut EventContext, &crate::SelectionChange) -> Result<(), RuntimeError>
        + 'static,
    ) -> Self {
        self.on_select = Some(Box::new(on_select));
        self
    }
    /// Adopts a permission that needs no reading; a bound one is read at the
    /// next update.
    fn allow_fixed_detaching(&mut self) {
        let fixed = self.detachable.as_ref().and_then(Permission::fixed);
        self.detach_allowed = fixed.unwrap_or(false);
    }
    /// The one way the selection changes: the strip shows it, and
    /// [`Self::on_select`] hears of it unless it is what the strip starts from.
    fn choose(&mut self, key: Option<String>, origin: ChangeOrigin) {
        let previous = std::mem::replace(&mut self.selected, key);
        self.reveal.set(true);
        if self.on_select.is_some() && previous != self.selected {
            let change = crate::SelectionChange::new(previous, self.selected.clone(), origin);
            self.changes.record(change);
        }
    }
    fn position(&self, key: &str) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.id.key == key)
    }
    fn tab(&self, key: &str) -> Option<&Entry> {
        self.tabs.get(self.position(key)?)
    }
    /// The tab a gesture started on, unless its view has been replaced since.
    fn same_tab(&self, id: &TabId) -> Option<&Entry> {
        self.tab(&id.key).filter(|tab| tab.id == *id)
    }
    fn selected_index(&self) -> Option<usize> {
        self.position(self.selected.as_ref()?)
    }
    /// Whether a drag of this title may end in a window of its own.
    fn movable(&self, tab: &Entry) -> bool {
        self.detach_allowed && tab.movable && tab.window.is_none()
    }
    /// Whether a press on this title may become a drag at all.
    fn draggable(&self, tab: &Entry) -> bool {
        tab.window.is_none() && (self.reorder.is_some() || self.movable(tab))
    }
    /// The title boundary nearest a local x: `n` is before title `n`, and the
    /// count is after the last title.
    fn boundary_at(&self, x: f32) -> usize {
        let headers = self.headers.borrow();
        headers
            .iter()
            .position(|header| {
                self.displayed_header(header)
                    .is_ok_and(|displayed| x < displayed.x() + displayed.width() / 2.0)
            })
            .unwrap_or(headers.len())
    }
    fn position_for(&self, boundary: usize) -> ListDropPosition {
        if let Some(tab) = self.tabs.get(boundary) {
            ListDropPosition::Before(tab.id.key.clone())
        } else if let Some(last) = self.tabs.last() {
            ListDropPosition::After(last.id.key.clone())
        } else {
            ListDropPosition::End
        }
    }
    /// How fast a reorder at local `x` scrolls the titles: over an overflow
    /// arrow, towards that arrow's end.
    fn autoscroll_at(&self, x: f32) -> f32 {
        let (inset, _) = self.header_space();
        if inset <= 0.0 {
            0.0
        } else if x < inset {
            -AUTOSCROLL_STEP
        } else if x >= self.viewport.get().width() - inset {
            AUTOSCROLL_STEP
        } else {
            0.0
        }
    }
    fn end_drop_indication(&mut self, cx: &mut EventContext) {
        if self.drop_point.take().is_some() {
            cx.invalidate(Invalidation::Paint);
        }
        if std::mem::take(&mut self.autoscroll) != 0.0 {
            cx.cancel_timer();
        }
    }
    /// Asks the application to move a tab, and returns whether it did.
    fn request_move(
        &mut self,
        cx: &mut EventContext,
        key: &String,
        position: ListDropPosition,
    ) -> Result<bool, RuntimeError> {
        let Some(reorder) = &mut self.reorder else {
            return Ok(false);
        };
        reorder(
            cx,
            &ListDrop {
                items: std::slice::from_ref(key),
                position,
                operation: DropOperation::Move,
                internal: true,
            },
        )
    }
    /// Moves the selected tab one place through the application's callback.
    fn move_selected(&mut self, cx: &mut EventContext, forward: bool) -> Result<(), RuntimeError> {
        let key = |index: usize| Some(self.tabs.get(index)?.id.key.clone());
        let Some(index) = self.selected_index() else {
            return Ok(());
        };
        let position = if forward {
            key(index + 1).map(ListDropPosition::After)
        } else {
            index
                .checked_sub(1)
                .and_then(key)
                .map(ListDropPosition::Before)
        };
        if let (Some(moved), Some(position)) = (key(index), position) {
            self.request_move(cx, &moved, position)?;
            self.reveal.set(true);
        }
        Ok(())
    }
    /// A title's selection gesture: the selection transition, and focus to the
    /// strip.
    fn select(&mut self, cx: &mut EventContext, key: String) -> Result<(), RuntimeError> {
        if self.show(cx, key, ChangeOrigin::User)? == ChildReveal::Changed {
            cx.request_focus();
        }
        Ok(())
    }
    /// The one selection transition, shared by title gestures and
    /// [`Component::reveal_child`]: a detached tab's window is asked for
    /// access, any other tab becomes the selection. Focus is the caller's.
    fn show(
        &mut self,
        cx: &mut EventContext,
        key: String,
        origin: ChangeOrigin,
    ) -> Result<ChildReveal, RuntimeError> {
        if let Some(window) = self.tab(&key).and_then(|tab| tab.window.as_ref()) {
            self.receipt = Some(cx.activate_window(window)?);
            cx.invalidate(Invalidation::Paint);
            return Ok(ChildReveal::AlreadyVisible);
        }
        if self.selected.as_ref() == Some(&key) {
            return Ok(ChildReveal::AlreadyVisible);
        }
        self.choose(Some(key), origin);
        cx.invalidate(Invalidation::Layout);
        Ok(ChildReveal::Changed)
    }
    /// Prepares the titles and reads the strip's measures, which bring the
    /// selected title into view when they change.
    fn titles(&self, cx: &MeasureContext<'_>) -> Result<Vec<TextLayout>, RuntimeError> {
        let texts = self
            .tabs
            .iter()
            .map(|tab| cx.rich_text(&tab.title.content, None, TextStyle::Body))
            .collect::<Result<Vec<_>, _>>()?;
        let title = crate::ControlBox::new(cx, crate::ControlBoxKind::Framed)
            .min_height(Length::new(cx.metric(MetricRole::TabHeight))?);
        let metrics = Metrics {
            text: cx.metric(MetricRole::BodySize),
            height: texts.iter().fold(title.minimum_height(), |height, text| {
                height.max(title.height(text.size().height()))
            }),
            padding: cx.metric(MetricRole::ControlPaddingX),
            minimum_width: cx.metric(MetricRole::ControlWidth),
            arrow: cx.metric(MetricRole::ControlHeight),
            icon: cx.metric(MetricRole::IconSize),
            icon_gap: cx.metric(MetricRole::IconGap),
        };
        if self.metrics.replace(metrics) != metrics {
            self.reveal.set(true);
        }
        Ok(texts)
    }
    /// A title's width. A detachable strip reserves its trailing marker for
    /// every title, so revealing the marker on hover never reflows the strip.
    fn title_width(&self, text: &TextLayout) -> f32 {
        let metrics = self.metrics.get();
        let marker = if self.detach_allowed {
            metrics.icon_gap + metrics.icon
        } else {
            0.0
        };
        (text.size().width() + 2.0 * metrics.padding + marker).max(metrics.minimum_width)
    }
    /// Whether a local point is on the strip or within `DRAG_OUT_MARGIN` below
    /// it, where a drag-out has not begun and a release does not detach. The
    /// area lies inside this component's bounds, so a drag over it is always
    /// offered to the strip, which forbids the drop there.
    fn near_strip(&self, point: Point) -> bool {
        point.y() >= 0.0
            && point.y() <= self.metrics.get().height + DRAG_OUT_MARGIN
            && point.x() >= 0.0
            && point.x() <= self.viewport.get().width()
    }
    /// The width of each overflow arrow, zero while every title fits, and of
    /// the titles between them.
    fn header_space(&self) -> (f32, f32) {
        let width = self.viewport.get().width();
        if self.total.get() > width {
            let arrow = self.metrics.get().arrow;
            (arrow.min(width / 2.0), (width - 2.0 * arrow).max(0.0))
        } else {
            (0.0, width)
        }
    }
    /// The cached unscrolled title, positioned using the live scroll offset.
    fn displayed_header(&self, header: &Header) -> Result<Rect, DrawError> {
        let (inset, _) = self.header_space();
        let [x, y, width, height] = header.rect.values();
        Ok(Rect::new(x - self.offset.get() + inset, y, width, height)?)
    }
    fn target(&self, point: Point) -> Option<Target> {
        let width = self.viewport.get().width();
        let strip = Rect::new(0.0, 0.0, width, self.metrics.get().height).ok()?;
        if !strip.contains(point) {
            return None;
        }
        let (inset, _) = self.header_space();
        if inset > 0.0 && point.x() < inset {
            return Some(Target::Previous);
        }
        if inset > 0.0 && point.x() >= width - inset {
            return Some(Target::Next);
        }
        self.headers
            .borrow()
            .iter()
            .find(|header| {
                self.displayed_header(header)
                    .is_ok_and(|bounds| bounds.contains(point))
            })
            .map(|header| Target::Tab(header.id.clone()))
    }
    fn scroll(&self, cx: &mut EventContext, delta: f32) -> bool {
        let (_, width) = self.header_space();
        let next = (self.offset.get() + delta).clamp(0.0, (self.total.get() - width).max(0.0));
        let moved = self.offset.replace(next) != next;
        if moved {
            self.reveal.set(false);
            cx.invalidate(Invalidation::Layout);
        }
        moved
    }
}
/// The keys of the children that no window of their own shows.
fn docked_children(children: &[ChildInfo]) -> Vec<String> {
    children
        .iter()
        .filter(|child| child.detached_window().is_none())
        .map(|child| child.key().to_owned())
        .collect()
}
/// Which tab is selected, for capture and restoration. `docked` names the tabs
/// the strip's body can show, in order.
impl Tabs {
    fn docked(&self) -> Vec<String> {
        if self.tabs.is_empty() {
            return self.keys.clone();
        }
        self.tabs
            .iter()
            .filter(|tab| tab.window.is_none())
            .map(|tab| tab.id.key.clone())
            .collect()
    }
    /// The selection while it is docked, or the docked tab nearest to where it
    /// was: after it first, then before it.
    fn resolved_selection(&self, docked: &[String]) -> Option<String> {
        if let Some(key) = self.selected.as_ref().filter(|key| docked.contains(key)) {
            return Some(key.clone());
        }
        let neighbour = self.selected_index().and_then(|index| {
            self.tabs[index + 1..]
                .iter()
                .chain(self.tabs[..index].iter().rev())
                .map(|tab| &tab.id.key)
                .find(|key| docked.contains(key))
        });
        neighbour.or_else(|| docked.first()).cloned()
    }
    fn capture_selection(&self, docked: &[String]) -> Result<Option<ViewState>, WorkspaceError> {
        let state = ViewState::new("tabs")?;
        Ok(Some(match self.resolved_selection(docked) {
            Some(key) => state.with("selected", WorkspaceValue::text(key)?)?,
            None => state,
        }))
    }
    fn restore_selection(
        &mut self,
        state: &ViewState,
        docked: &[String],
    ) -> Result<Invalidation, RestoreRejection> {
        state.expect_only(&["selected"])?;
        if self.armed.is_some() || self.dragging.is_some() {
            return Err(RestoreRejection::Busy);
        }
        let key = if state.get("selected").is_none() && docked.is_empty() {
            None
        } else {
            // A detached tab has its own window; selecting it inline would show
            // nothing, so the entry is reported instead of leaving an empty strip.
            let key = state.text("selected")?.to_owned();
            if !docked.contains(&key) {
                return Err(RestoreRejection::Unresolved("selected".to_owned()));
            }
            Some(key)
        };
        self.choose(key, ChangeOrigin::Restore);
        Ok(Invalidation::Layout)
    }
}

impl Component for Tabs {
    fn presence(&self, _: &[Presence]) -> Presence {
        if self.tabs.is_empty() {
            Presence::Empty
        } else {
            Presence::Shown
        }
    }
    fn check_description(&self) -> Result<(), RuntimeError> {
        // The children were taken when the element was built; the
        // constructor checked them and kept their keys.
        if let Some(error) = self.invalid.clone() {
            return Err(error.into());
        }
        if let Some(key) = &self.selected
            && !self.keys.is_empty()
            && !self.keys.contains(key)
        {
            return Err(LayoutError::UnknownKey(key.clone()).into());
        }
        Ok(())
    }
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        // Selection, scrolling, detached windows and any drag session are local
        // state. A session in progress consults the new settings at its next
        // event and when it ends.
        let reorderable = next.reorder.is_some();
        let layout = adopt_source(&mut self.detachable, next.detachable);
        let paint = self.reorder.is_some() != reorderable;
        self.keys = next.keys;
        if layout {
            self.allow_fixed_detaching();
        }
        self.reorder = next.reorder;
        self.on_select = next.on_select;
        if self.on_select.is_none() {
            self.changes.forget();
        }
        if !reorderable {
            // No insertion line without a reorder; a pending autoscroll tick
            // finds nothing to do and stops.
            self.drop_point = None;
            self.autoscroll = 0.0;
        }
        invalidation(layout, paint)
    }
    fn workspace_state(&self) -> Result<Option<ViewState>, WorkspaceError> {
        self.capture_selection(&self.docked())
    }
    fn workspace_state_with_children(
        &self,
        children: &[ChildInfo],
    ) -> Result<Option<ViewState>, WorkspaceError> {
        self.capture_selection(&docked_children(children))
    }
    fn restore_workspace_state(
        &mut self,
        state: &ViewState,
    ) -> Result<Invalidation, RestoreRejection> {
        self.restore_selection(state, &self.docked())
    }
    fn restore_workspace_state_with_children(
        &mut self,
        state: &ViewState,
        children: &[ChildInfo],
    ) -> Result<Invalidation, RestoreRejection> {
        self.restore_selection(state, &docked_children(children))
    }
    fn child_redocked(&mut self, cx: &mut EventContext, child: &WidgetId) {
        if let Some(tab) = self.tabs.iter().find(|tab| tab.id.view == *child) {
            self.choose(Some(tab.id.key.clone()), ChangeOrigin::Presentation);
            cx.invalidate(Invalidation::Layout);
        }
    }
    fn hover_changed(&mut self, cx: &mut EventContext, hovered: bool) {
        if !hovered && self.hover.take().is_some() {
            cx.invalidate(Invalidation::Paint);
        }
    }
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.children)
    }
    fn child_visible(&self, key: &str) -> bool {
        self.selected.as_deref() == Some(key)
    }
    fn reveal_child(
        &mut self,
        cx: &mut EventContext,
        key: &str,
    ) -> Result<ChildReveal, RuntimeError> {
        // The runtime asks only about a mounted child. A tab being dragged out
        // keeps the strip as it is, as workspace restoration does.
        if self.dragging.is_some() {
            return Ok(ChildReveal::Refused);
        }
        self.show(cx, key.to_owned(), ChangeOrigin::Reveal)
    }
    fn deliver_notifications(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        self.window_titles.deliver(cx)?;
        if let (Some(change), Some(on_select)) = (self.changes.take(), &mut self.on_select) {
            on_select(cx, &change)?;
        }
        Ok(())
    }
    fn focusable(&self) -> bool {
        !self.tabs.is_empty()
    }
    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
        self.titles(cx)?;
        Ok(if self.tabs.is_empty() {
            SizeLimits::default()
        } else {
            SizeLimits::at_least(Size::new(96.0, self.metrics.get().height)?)
        })
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        if let Some(receipt) = &self.receipt {
            self.presentation_status = Some(cx.read_paint(&receipt.status_binding())?);
        }
        self.detach_allowed = match &self.detachable {
            Some(permission) => permission.read(cx)?,
            None => false,
        };
        // Each tab's own permission is read here too, so a bound one moves the
        // affordance without polling; reconciling fixed metadata already
        // invalidates the strip's layout.
        let permissions: Vec<Permission> = cx
            .children()
            .iter()
            .map(|child| child.detach_permission().clone())
            .collect();
        let mut unread = None;
        let movable: Vec<bool> = permissions
            .iter()
            .map(|permission| {
                permission.read(cx).unwrap_or_else(|error| {
                    unread.get_or_insert(error);
                    false
                })
            })
            .collect();
        let children = || cx.children().iter().zip(&movable);
        let described = children()
            .map(|(child, movable)| {
                Ok(Entry {
                    id: TabId {
                        key: child.key().to_owned(),
                        view: child.id().clone(),
                    },
                    title: Title::of(child)?,
                    window: child.detached_window(),
                    movable: *movable,
                })
            })
            .collect::<Result<Vec<_>, LayoutError>>()
            .map_err(RuntimeError::from);
        let tabs = match unread.map_or(described, Err) {
            Ok(tabs) => tabs,
            Err(error) => {
                // The last valid titles stay, for what each tab is now.
                for tab in &mut self.tabs {
                    let now = children().find(|(child, _)| child.key() == tab.id.key);
                    tab.window = now.and_then(|(child, _)| child.detached_window());
                    tab.movable = now.is_some_and(|(_, movable)| *movable);
                    if let Some((child, _)) = now {
                        tab.id.view = child.id().clone();
                    }
                }
                return Err(error);
            }
        };
        let windows = tabs.iter().filter_map(|tab| {
            Some((
                tab.id.key.clone(),
                tab.window.clone()?,
                tab.title.name.clone(),
            ))
        });
        let retitled = self.window_titles.update(cx, windows)?;
        let replacement = self.resolved_selection(&docked_children(cx.children()));
        if self.selected != replacement {
            // A selection still described was detached; anything else left
            // the description (or the strip was empty).
            let detached = tabs
                .iter()
                .any(|tab| self.selected.as_ref() == Some(&tab.id.key));
            self.choose(
                replacement,
                if detached {
                    ChangeOrigin::Presentation
                } else {
                    ChangeOrigin::Redescription
                },
            );
        }
        fn titled(tab: &Entry) -> (&String, &Title) {
            (&tab.id.key, &tab.title)
        }
        if !tabs.iter().map(titled).eq(self.tabs.iter().map(titled)) {
            self.reveal.set(true);
        }
        self.tabs = tabs;
        self.focused = cx.focused();
        // The initial selection is not a change.
        self.changes.connect(|| cx.notifier());
        if retitled {
            self.changes.request();
        }
        Ok(())
    }
    fn measure(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        let texts = self.titles(cx)?;
        let height = self.metrics.get().height;
        if self.tabs.is_empty() {
            return Ok(Size::ZERO);
        }
        let body = if cx.is_empty() {
            Size::ZERO
        } else {
            cx.measure(
                0,
                Constraints::new(
                    available.width(),
                    available
                        .height()
                        .map(|available| (available - height).max(0.0)),
                )?
                .with_stretched_width(available.width().is_some()),
            )?
        };
        let titles = texts.iter().map(|text| self.title_width(text)).sum::<f32>();
        Ok(Size::new(
            available
                .width()
                .unwrap_or(body.width().max(titles.min(480.0))),
            body.height() + height,
        )?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        let texts = self.titles(cx.measurement())?;
        let height = self.metrics.get().height;
        if cx.len() > 1 {
            return Err(LayoutError::InvalidChild.into());
        }
        let mut headers = Vec::with_capacity(self.tabs.len());
        let mut x = 0.0;
        for (tab, text) in self.tabs.iter().zip(texts) {
            let width = self.title_width(&text);
            headers.push(Header {
                id: tab.id.clone(),
                text,
                rect: rect(x, 0.0, width, height)?,
            });
            x += width;
        }
        if !x.is_finite() {
            return Err(crate::GeometryError::NonFinite.into());
        }
        self.total.set(x);
        if self.viewport.replace(size).width() != size.width() {
            self.reveal.set(true);
        }
        let (_, width) = self.header_space();
        let mut offset = self.offset.get().min((x - width).max(0.0));
        if self.reveal.replace(false)
            && let Some(header) = headers
                .iter()
                .find(|header| self.selected.as_ref() == Some(&header.id.key))
        {
            let [x, _, w, _] = header.rect.values();
            if x < offset {
                offset = x;
            } else if x + w > offset + width {
                offset = (x + w - width).min(x);
            }
        }
        self.offset.set(offset);
        *self.headers.borrow_mut() = headers;
        if !cx.is_empty() {
            cx.place(
                0,
                rect(0.0, height, size.width(), (size.height() - height).max(0.0))?,
            )?;
        }
        Ok(())
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        // An unarranged component has no origin to subtract, and nothing to hit.
        let Some(point) = cx.to_local(event.position()) else {
            return Ok(InputOutcome::Ignored);
        };
        let inside = !event.is_outside() && cx.pointer_inside();
        let target = self.target(point).filter(|_| inside);
        if adopt(&mut self.hover, target.clone()) {
            cx.invalidate(Invalidation::Paint);
        }
        match event.kind() {
            PointerKind::Press(PointerButton::Primary) if target.is_some() => {
                self.armed = target.map(|target| (target, event.position()));
                cx.capture_pointer()?;
                cx.invalidate(Invalidation::Paint);
            }
            // A reorderable strip starts its session once the press has moved
            // far enough; one that only detaches waits until the pointer has
            // also left the strip, where the press stays a selection gesture.
            // The distance is measured in window pixels, since it describes the
            // hand; the strip's own area is local, and may be scaled by a view.
            PointerKind::Move
                if (self.reorder.is_some() || !self.near_strip(point))
                    && !cx.drag_active()
                    && let Some((Target::Tab(id), start)) = &self.armed
                    && event.position().distance(*start) >= DRAG_THRESHOLD
                    && let Some(tab) = self.same_tab(id)
                    && self.draggable(tab) =>
            {
                let id = id.clone();
                let title = tab.title.content.clone();
                self.armed = None;
                cx.start_drag(
                    DragPayload::new(DraggedTab(id.key.clone())),
                    DropOperations::MOVE,
                    DragPreview::element(Element::new("tab", Label::new(title))),
                )?;
                // A reorderable drag starts over the strip; the first delivery
                // of the session decides what a release there would do.
                self.detaching = self.reorder.is_none();
                self.dragging = Some(id);
                cx.invalidate(Invalidation::Paint);
                return Ok(InputOutcome::Handled);
            }
            PointerKind::Release(PointerButton::Primary) if self.armed.is_some() => {
                let armed = self.armed.take().map(|(armed, _)| armed);
                cx.release_pointer();
                if armed == target {
                    let page = self.header_space().1 * 0.75;
                    match armed {
                        Some(Target::Tab(id)) => self.select(cx, id.key)?,
                        Some(Target::Previous) => {
                            self.scroll(cx, -page);
                        }
                        Some(Target::Next) => {
                            self.scroll(cx, page);
                        }
                        None => {}
                    }
                }
                cx.invalidate(Invalidation::Paint);
            }
            PointerKind::Scroll(delta) if (0.0..self.metrics.get().height).contains(&point.y()) => {
                let along = if delta.x() == 0.0 {
                    delta.y()
                } else {
                    delta.x()
                };
                if !self.scroll(cx, along) {
                    return Ok(InputOutcome::Ignored);
                }
            }
            PointerKind::Move | PointerKind::Leave if target.is_some() => {}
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
        if !event.transition.is_down() || self.tabs.is_empty() {
            return Ok(InputOutcome::Ignored);
        }
        if control == KeyCode::Escape && self.armed.is_some() {
            self.cancel_input(cx);
            cx.invalidate(Invalidation::Paint);
            cx.release_pointer();
            return Ok(InputOutcome::Handled);
        }
        let modifiers = keyboard.chord_modifiers(event);
        // The keyboard equivalent of dragging the selected title one place.
        if self.reorder.is_some()
            && cx.focused()
            && alt_only(modifiers)
            && matches!(control, KeyCode::ArrowLeft | KeyCode::ArrowRight)
        {
            self.move_selected(cx, control == KeyCode::ArrowRight)?;
            return Ok(InputOutcome::Handled);
        }
        let forward = if control == KeyCode::Tab
            && modifiers.control
            && !modifiers.alt
            && !modifiers.super_key
        {
            Some(!modifiers.shift)
        } else if cx.focused() && modifiers == Modifiers::default() {
            match control {
                KeyCode::ArrowLeft => Some(false),
                KeyCode::ArrowRight => Some(true),
                KeyCode::Home | KeyCode::End => None,
                _ => return Ok(InputOutcome::Ignored),
            }
        } else {
            return Ok(InputOutcome::Ignored);
        };
        let current = self.selected_index().unwrap_or(0);
        let len = self.tabs.len();
        // Stepping skips detached tabs, as the removal fallback does: selecting
        // one would only activate its window and leave the selection in place,
        // so the next press would land on it again.
        let docked = |index: &usize| self.tabs[*index].window.is_none();
        let index = match forward {
            Some(true) => (1..=len).map(|step| (current + step) % len).find(docked),
            Some(false) => (1..=len)
                .map(|step| (current + len - step) % len)
                .find(docked),
            None if control == KeyCode::Home => (0..len).find(docked),
            None => (0..len).rev().find(docked),
        };
        let Some(index) = index else {
            // Every tab is detached: there is no inline title to step to.
            return Ok(InputOutcome::Ignored);
        };
        self.select(cx, self.tabs[index].id.key.clone())?;
        Ok(InputOutcome::Handled)
    }
    fn input_reset(&mut self) {
        self.drop_point = None;
        // A pending autoscroll tick finds nothing to do and stops.
        self.autoscroll = 0.0;
        self.armed = None;
        self.detaching = false;
        self.hover = None;
        self.focused = false;
    }
    fn drag_event(
        &mut self,
        cx: &mut EventContext,
        event: &DragEvent<'_>,
    ) -> Result<DropResponse, RuntimeError> {
        // Only this strip's own drag concerns it.
        if event.role() != DragRole::Candidate
            || event.source() != &cx.id()
            || event
                .payload()
                .downcast_ref::<DraggedTab>()
                .is_none_or(|tab| self.dragging.as_ref().map(|id| &id.key) != Some(&tab.0))
        {
            return Ok(DropResponse::Rejected);
        }
        let point = cx
            .to_local(event.position())
            .filter(|point| event.phase() != DragPhase::Leave && self.near_strip(*point));
        let detaching = point.is_none()
            && self
                .dragging
                .as_ref()
                .and_then(|id| self.same_tab(id))
                .is_some_and(|tab| self.movable(tab));
        if adopt(&mut self.detaching, detaching) {
            cx.invalidate(Invalidation::Paint);
        }
        let Some(point) = point.filter(|_| self.reorder.is_some()) else {
            self.end_drop_indication(cx);
            // Back on a strip that only detaches, a release does nothing, which
            // the no-drop cursor says.
            return Ok(if point.is_some() {
                DropResponse::Forbidden
            } else {
                DropResponse::Rejected
            });
        };
        if event.phase() == DragPhase::Drop {
            self.end_drop_indication(cx);
            let dragged = self.dragging.as_ref().and_then(|id| self.same_tab(id));
            let Some(id) = dragged.map(|tab| tab.id.clone()) else {
                return Ok(DropResponse::Rejected);
            };
            let position = self.position_for(self.boundary_at(point.x()));
            let performed = self.request_move(cx, &id.key, position)?;
            return Ok(if performed {
                DropResponse::Accepted(DropOperation::Move)
            } else {
                DropResponse::Rejected
            });
        }
        if self.drop_point.replace(point) != Some(point) {
            cx.invalidate(Invalidation::Paint);
        }
        let speed = self.autoscroll_at(point.x());
        if speed != 0.0 && self.autoscroll == 0.0 {
            cx.set_timer(AUTOSCROLL_INTERVAL)?;
        } else if speed == 0.0 && self.autoscroll != 0.0 {
            cx.cancel_timer();
        }
        self.autoscroll = speed;
        Ok(DropResponse::Accepted(DropOperation::Move))
    }
    fn timer_elapsed(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        if self.autoscroll == 0.0 || !cx.drag_active() {
            self.autoscroll = 0.0;
            return Ok(());
        }
        if !self.scroll(cx, self.autoscroll) {
            self.autoscroll = 0.0;
        } else {
            // The titles move under a still pointer; the insertion line is
            // derived from them at paint, so it follows.
            cx.set_timer(AUTOSCROLL_INTERVAL)?;
        }
        Ok(())
    }
    fn drag_finished(
        &mut self,
        cx: &mut EventContext,
        outcome: DragOutcome,
    ) -> Result<(), RuntimeError> {
        self.detaching = false;
        self.end_drop_indication(cx);
        cx.invalidate(Invalidation::Paint);
        let Some(id) = self.dragging.take() else {
            return Ok(());
        };
        let Some(tab) = self.same_tab(&id) else {
            return Ok(());
        };
        // Released where nothing claimed it: the tab moves to its own window,
        // provided it is still permitted to.
        let window = (outcome == DragOutcome::Unclaimed && self.movable(tab))
            .then(|| tab.title.name.clone());
        // A drop in the strip selects the moved tab, as a click would, so a
        // press that wavered past the threshold still selects.
        if window.is_some() || matches!(outcome, DragOutcome::Dropped(_)) {
            self.select(cx, id.key)?;
        }
        if let Some(title) = window {
            self.receipt = Some(cx.detach_view(&id.view, NativeWindowOptions::new(title)?)?);
        }
        Ok(())
    }
    fn cursor(&self, point: Point) -> Option<CursorIcon> {
        match self.target(point)? {
            // Only a title that can be dragged offers to be.
            Target::Tab(id) if self.tab(&id.key).is_some_and(|tab| self.draggable(tab)) => {
                Some(CursorIcon::Move)
            }
            _ => None,
        }
    }
    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        let size = self.viewport.get();
        if self.tabs.is_empty() {
            return Ok(());
        }
        let Metrics {
            height,
            padding,
            icon,
            ..
        } = self.metrics.get();
        let border = painter.metric(MetricRole::BorderWidth).min(height);
        let base = height - border;
        let radius = painter.metric(MetricRole::CornerRadius);
        // Rounded above, square where the tab meets the strip baseline.
        let shape = Shape::rounded_top(Length::new(radius)?);
        let (inset, width) = self.header_space();
        // The part of the baseline the selected tab leaves open, so that the
        // tab and the content beneath it read as one surface.
        let mut opening = None;
        painter.with_clip(Rect::new(inset, 0.0, width, height)?, |painter| {
            for header in self.headers.borrow().iter() {
                let [x, _, w, _] = self.displayed_header(header)?.values();
                if x + w <= inset || x >= inset + width {
                    continue;
                }
                let selected = self.selected.as_ref() == Some(&header.id.key);
                let tab = self.tab(&header.id.key);
                // Its content is in a window, or a release would move it there.
                let away = tab.is_some_and(|tab| tab.window.is_some())
                    || (self.detaching && self.dragging.as_ref() == Some(&header.id));
                let hovered = matches!(&self.hover, Some(Target::Tab(id)) if *id == header.id);
                let gap = painter.metric(MetricRole::TabGap).min(w);
                let rect = Rect::new(x + gap / 2.0, 0.0, (w - gap).max(0.0), base)?;
                // The selected tab's silhouette runs on below the strip,
                // where the strip's clip ends it: its sides come down to
                // the baseline and nothing closes it underneath.
                // Far enough that neither its corners, its border nor the
                // focus outline and its clearance reach back up into the strip.
                let below = radius
                    + border
                    + painter.metric(MetricRole::FocusWidth)
                    + Painter::FOCUS_CONTRAST_WIDTH;
                let open = Rect::new(rect.x(), 0.0, rect.width(), height + below)?;
                if away {
                    // An emptied slot reads as static content, not as a tab.
                    painter.draw_shape(
                        rect,
                        shape,
                        ShapeStyle::fill(painter.color(ColorRole::SurfaceContainer)).with_border(
                            Length::new(border)?,
                            painter.color(ColorRole::PanelBorder),
                        ),
                    )?;
                } else if selected {
                    if border > 0.0 {
                        painter.draw_shape(
                            open,
                            shape,
                            ShapeStyle::border(
                                Length::new(border)?,
                                painter.color(ColorRole::Divider),
                            ),
                        )?;
                    }
                    let accent = painter.metric(MetricRole::FocusWidth).min(base);
                    if accent > 0.0 {
                        painter.with_clip(
                            Rect::new(rect.x(), 0.0, rect.width(), accent)?,
                            |painter| {
                                painter.fill_shape(open, shape, painter.color(ColorRole::Primary))
                            },
                        )?;
                    }
                    // The baseline ends at the outline's outer edges,
                    // which snap as its own do at any scale; the
                    // outline's sides fill the baseline's rows between.
                    let from = rect.x().max(inset);
                    let to = (rect.x() + rect.width()).min(inset + width);
                    if to > from {
                        opening = Some((from, to));
                    }
                } else if hovered {
                    painter.fill_shape(rect, shape, painter.color(ColorRole::SurfaceHover))?;
                }
                header.text.paint(
                    painter,
                    crate::Point::new(x + padding, centered(base, header.text.size().height()))?,
                    painter.color(if away {
                        ColorRole::Muted
                    } else {
                        ColorRole::OnTab
                    }),
                )?;
                let side = icon.min(w - 2.0 * padding).min(base);
                let offered = away || (hovered && tab.is_some_and(|tab| self.movable(tab)));
                if self.detach_allowed && offered && side > 0.0 {
                    painter.icon(
                        Icon::OpenInNew,
                        Rect::new(x + w - padding - side, centered(base, side), side, side)?,
                        painter.color(if away {
                            ColorRole::Primary
                        } else {
                            ColorRole::Muted
                        }),
                    )?;
                }
                if self.focused && selected {
                    painter.focus_ring(open, shape)?;
                }
            }
            if let Some(point) = self.drop_point {
                // Where the dragged title would go, between two titles.
                let headers = self.headers.borrow();
                let boundary = self.boundary_at(point.x());
                let edge = match headers.get(boundary) {
                    Some(header) => Some(self.displayed_header(header)?.x()),
                    None => headers
                        .last()
                        .map(|header| {
                            let displayed = self.displayed_header(header)?;
                            Ok::<_, DrawError>(displayed.x() + displayed.width())
                        })
                        .transpose()?,
                };
                if let Some(edge) = edge {
                    let thickness = painter.metric(MetricRole::FocusWidth);
                    let x = (edge - thickness / 2.0)
                        .clamp(inset, (inset + width - thickness).max(inset));
                    painter.fill_rect(
                        Rect::new(x, 0.0, thickness, height - border)?,
                        painter.color(ColorRole::Primary),
                    );
                }
            }
            Ok::<(), DrawError>(())
        })?;
        // Plain rectangles: the tabs' shapes snap their edges by the same
        // pixel-center rule and meet this line without a gap.
        let (from, to) = opening.unwrap_or((size.width(), size.width()));
        for (start, end) in [(0.0, from), (to, size.width())] {
            if border > 0.0 && end > start {
                painter.fill_rect(
                    Rect::new(start, base, end - start, border)?,
                    painter.color(ColorRole::Divider),
                );
            }
        }
        if inset > 0.0 {
            let side = painter.metric(MetricRole::IconSize).min(inset).min(height);
            for (base, icon, target) in [
                (0.0, Icon::ChevronLeft, Target::Previous),
                (size.width() - inset, Icon::ChevronRight, Target::Next),
            ] {
                if self.hover == Some(target) {
                    painter.fill_shape(
                        Rect::new(base, 0.0, inset, height - border)?,
                        control_shape(painter)?,
                        painter.color(ColorRole::SurfaceHover),
                    )?;
                }
                painter.icon(
                    icon,
                    Rect::new(
                        base + centered(inset, side),
                        centered(height, side),
                        side,
                        side,
                    )?,
                    painter.color(ColorRole::OnTab),
                )?;
            }
        }
        Ok(())
    }
    fn inspect(&self) -> ComponentDetails {
        let count = |which: &dyn Fn(&Entry) -> bool| {
            self.tabs.iter().filter(|tab| which(tab)).count() as f64
        };
        let mut details = ComponentDetails::default();
        details
            .properties
            .insert("detachable".into(), InspectValue::Bool(self.detach_allowed));
        details.properties.insert(
            "reorderable".into(),
            InspectValue::Bool(self.reorder.is_some()),
        );
        details.properties.insert(
            "scroll_x".into(),
            InspectValue::Number(f64::from(self.offset.get())),
        );
        details.properties.insert(
            "detached_tabs".into(),
            InspectValue::Number(count(&|tab| tab.window.is_some())),
        );
        if self.detach_allowed {
            details.properties.insert(
                "movable_tabs".into(),
                InspectValue::Number(count(&|tab| self.movable(tab) || tab.window.is_some())),
            );
        }
        if let Some(id) = self.dragging.as_ref().filter(|_| self.detaching) {
            details
                .properties
                .insert("detaching".into(), InspectValue::Text(id.key.clone()));
        }
        if let Some(status) = &self.presentation_status {
            details.properties.insert(
                "presentation_status".into(),
                InspectValue::Text(format!("{status:?}")),
            );
        }
        if let Some(key) = &self.selected {
            details
                .properties
                .insert("selected".into(), InspectValue::Text(key.clone()));
        }
        let selected = self.selected_index();
        let (inset, width) = self.header_space();
        let titles = rect(inset, 0.0, width, self.metrics.get().height).ok();
        details.semantics = Some(
            Semantics::new(SemanticRole::TabList)
                .value(SemanticValue::Choice {
                    selected,
                    count: self.tabs.len(),
                    label: selected.map(|index| self.tabs[index].title.name.clone()),
                    group: None,
                })
                .items(self.tabs.iter().enumerate().map(|(index, tab)| {
                    let item = SemanticItem::new(tab.title.name.clone())
                        .selected(selected == Some(index))
                        .action(SemanticAction::Select);
                    let headers = self.headers.borrow();
                    let bounds = headers
                        .iter()
                        .find(|header| header.id == tab.id)
                        .and_then(|header| self.displayed_header(header).ok())
                        .and_then(|bounds| Some(bounds.intersection(titles?)))
                        .filter(|bounds| !bounds.is_empty());
                    let item = match bounds {
                        Some(bounds) => item.local_bounds(bounds),
                        None => item,
                    };
                    if self.draggable(tab) {
                        item.action(SemanticAction::Move)
                    } else {
                        item
                    }
                }))
                .enabled_actions((!self.tabs.is_empty()).then_some(SemanticAction::Select)),
        );
        details.properties.insert(
            "tab_count".into(),
            InspectValue::Number(self.tabs.len() as f64),
        );
        details
    }
}
