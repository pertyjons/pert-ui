//! Validated geometry and public retained layout callbacks.
use crate::{Component, Rect, Runtime, RuntimeError};

/// One row a collection builds: a component or a described [`Element`],
/// without a key of its own.
///
/// Convert a component with `.into()` (or [`RowItem::from`]): it is described
/// as an element while its type is still known, so its reconciliation and
/// initial children work as for any element. Convert an [`Element`] built with
/// its label, part, hints, children or other element builders the same way: it
/// keeps all of them, and only its key is replaced.
///
/// [`Self::into_element`] does that keying, for the built-in collections and
/// for any composite that builds its own keyed rows. The row is a description:
/// converting it mounts nothing, and the key must follow the ordinary
/// sibling-key rules (nonempty and unique among the siblings it is requested
/// with).
#[derive(Debug)]
#[must_use]
pub struct RowItem(Element);
impl RowItem {
    /// The row as an element under `key`, with everything else it was
    /// described with.
    pub fn into_element(self, key: impl Into<String>) -> Element {
        let mut element = self.0;
        element.key = key.into();
        element
    }
}
/// Describes the component as an element whose key the collection replaces.
impl<C: Component + 'static> From<C> for RowItem {
    fn from(component: C) -> Self {
        Self(Element::new("row", component))
    }
}
/// Keeps the element whole; only its key is replaced when it is keyed.
impl From<Element> for RowItem {
    fn from(element: Element) -> Self {
        Self(element)
    }
}

/// What a keyed repeater's (`Each`) `build` returns for one item: any
/// component, described under the item's key, or an [`Element`], whose own key
/// is replaced with the item's.
///
/// The trait is sealed and its conversion is the library's: code never names
/// or implements it directly, it only returns a component or an element from
/// `build`, where the type is inferred. Nothing else can be an item:
///
/// ```compile_fail
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::EachItem;
/// struct Row;
/// impl EachItem for Row {}
/// ```
///
/// A generic function cannot call the sealed conversion either, without or
/// with an argument for the private token it requires:
///
/// ```compile_fail
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::{EachItem, Element};
/// fn convert<R: EachItem>(value: R) -> Element {
///     value.into_item("chosen".to_owned())
/// }
/// ```
///
/// ```compile_fail
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::{EachItem, Element};
/// fn convert<R: EachItem>(value: R) -> Element {
///     value.into_item("chosen".to_owned(), Default::default())
/// }
/// ```
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot be an `Each` item",
    label = "an `Each` item is a component or an `Element`",
    note = "return the component itself, such as `Label::new(text)`, or an `Element` for items of different component types"
)]
pub trait EachItem: each_sealed::EachItemSeal {}
/// Every component is an item, described under the item's key.
#[diagnostic::do_not_recommend]
impl<C: Component + 'static> EachItem for C {}
/// An element is an item, with its key replaced by the item's.
impl EachItem for Element {}

mod each_sealed {
    use super::{Component, Element};

    /// Proof that the conversion is called from this crate: the field is
    /// private, only [`Self::new`] constructs one and nothing outside the
    /// crate can name, construct, default or duplicate it, so no code
    /// outside it can call [`EachItemSeal::into_item`].
    #[derive(Debug)]
    pub struct Token(());
    impl Token {
        pub(super) fn new() -> Self {
            Self(())
        }
    }

    /// Seals [`EachItem`](super::EachItem) and carries its conversion. The
    /// distinct name keeps rustc from pointing at a dependency's own
    /// `Sealed` trait when code tries to implement `EachItem`.
    pub trait EachItemSeal {
        /// The item's element under `key`.
        fn into_item(self, key: String, token: Token) -> Element;
    }
    #[diagnostic::do_not_recommend]
    impl<C: Component + 'static> EachItemSeal for C {
        fn into_item(self, key: String, _: Token) -> Element {
            Element::new(key, self)
        }
    }
    impl EachItemSeal for Element {
        fn into_item(mut self, key: String, _: Token) -> Element {
            self.key = key;
            self
        }
    }
}

/// Direction of a linear control, slot or line: a slider, a level meter, a
/// virtual list's scroll axis or a divider. Positions increase rightward or
/// upward.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Orientation {
    /// Along x; the default. A slider has its minimum on the left and a
    /// divider is a horizontal line.
    #[default]
    Horizontal,
    /// Along y. A slider has its minimum at the bottom and a divider is a
    /// vertical line.
    Vertical,
}

/// Invalid layout configuration or a violated custom-container contract.
///
/// Invalid sizes, points and rectangles are [`GeometryError`]s; this error is
/// about how a container distributes space and treats its children.
///
/// A key variant carries the key it rejects, so the error is `Clone` but not
/// `Copy`; the argument variants stay unit, because the caller holds the
/// weight or ratio it passed.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum LayoutError {
    /// A custom layout addressed a missing child or placed a child twice, or a
    /// line index is outside a `VirtualAxis`.
    #[error("invalid child placement")]
    InvalidChild,
    /// A described item's key is empty or whitespace-only. Keys identify
    /// children for reconciliation and persistence and must carry text.
    #[error("item key is blank")]
    BlankKey,
    /// A described item's human-readable label, such as a tab title, section
    /// title, property label or breadcrumb segment, is empty or whitespace-only.
    #[error("item label is blank")]
    BlankLabel,
    /// Two described items of one container share the key held here, so
    /// neither could be addressed or retained unambiguously.
    #[error("two items share the key `{0}`")]
    DuplicateKey(String),
    /// A described item uses the key held here, which the container reserves
    /// for a part it generates itself, such as an overflow menu.
    #[error("item key `{0}` is reserved")]
    ReservedKey(String),
    /// An operation addressed the key held here, which the container does not
    /// have, such as a tool window or column that was never described or has
    /// been removed.
    #[error("no item has the key `{0}`")]
    UnknownKey(String),
    /// An operation addressed a tool-window edge the layout does not offer:
    /// one set to hold nothing, or one nothing is described on and the
    /// layout did not set.
    #[error("edge is not available in this layout")]
    UnavailableEdge,
    /// A table was described without columns.
    #[error("a table needs at least one column")]
    NoColumns,
    /// A weight that shares out space, such as a weighted grid track or a flexible
    /// table column, is not finite and strictly positive.
    #[error("layout weight must be finite and positive")]
    InvalidWeight,
    /// A split ratio is not finite or lies outside `0..=1`.
    #[error("split ratio must be within 0..=1")]
    InvalidRatio,
    /// A grid was given no column tracks.
    #[error("grid needs at least one column track")]
    NoTracks,
    /// A grid child's column span cannot be placed: a grid of tracks takes
    /// no span above one, and an equal-column grid none wider than its
    /// column count. The fields name the child's key, its span and the
    /// columns the grid offers a span (one for a grid of tracks).
    #[error("grid child `{key}` spans {span} columns; the grid allows at most {columns}")]
    SpanTooWide {
        /// The key of the child whose span was refused.
        key: String,
        /// The child's column span.
        span: u16,
        /// The widest span the grid accepts.
        columns: u16,
    },
    /// A virtualized list was given zero lanes.
    #[error("a virtual axis needs at least one lane")]
    NoLanes,
}

use crate::{GeometryError, Size};

/// Available measurement space in logical pixels, with an explicit unbounded
/// value on each axis.
///
/// This is available space, not permission to violate a child's intrinsic minimum.
/// A component may report a larger extent, which its container clips or scrolls.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Constraints {
    width: Option<f32>,
    height: Option<f32>,
}

/// Hard outer size limits, independent of preferred measurement and allocation.
/// Default permits any finite nonnegative size. Unbounded axes use `None`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SizeLimits {
    minimum: Size,
    maximum: Constraints,
}
impl SizeLimits {
    /// Specifies a hard minimum with no upper bound.
    #[must_use]
    pub const fn at_least(minimum: Size) -> Self {
        Self {
            minimum,
            maximum: Constraints {
                width: None,
                height: None,
            },
        }
    }
    /// Specifies one fixed outer size: `size` is both the minimum and the
    /// maximum on each axis.
    ///
    /// Equal bounds cannot be inverted, so unlike [`SizeLimits::new`] this
    /// cannot fail, and a fixed-size component can return it from
    /// [`Component::size_limits`](crate::Component::size_limits) directly.
    /// A size in whole logical pixels is built infallibly with
    /// `Size::from([width, height])`; [`Size::new`] takes fractional values
    /// and fails on a negative or non-finite one.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{Constraints, Size, SizeLimits};
    /// let size = Size::from([260, 260]); // the infallible form
    /// let fixed = SizeLimits::exact(size);
    /// assert_eq!(fixed, SizeLimits::new(size, Constraints::bounded(size))?);
    /// assert_eq!(fixed.constrain(Size::from([400, 10])), size);
    /// assert_eq!(size, Size::new(260.0, 260.0)?);
    /// # Ok::<(), pert_ui::GeometryError>(())
    /// ```
    #[must_use]
    pub const fn exact(size: Size) -> Self {
        Self {
            minimum: size,
            maximum: Constraints::bounded(size),
        }
    }
    pub(crate) fn available(self, constraints: Constraints) -> Constraints {
        fn axis(value: Option<f32>, minimum: f32, maximum: Option<f32>) -> Option<f32> {
            match (value, maximum) {
                (Some(value), maximum) => Some(value.max(minimum).min(maximum.unwrap_or(f32::MAX))),
                (None, maximum) => maximum,
            }
        }
        Constraints {
            width: axis(constraints.width, self.minimum.width(), self.maximum.width),
            height: axis(
                constraints.height,
                self.minimum.height(),
                self.maximum.height,
            ),
        }
    }
    /// Validates that each finite upper bound is at least the corresponding minimum.
    ///
    /// # Errors
    /// [`GeometryError::InvertedBounds`] when a maximum is below its minimum.
    pub fn new(minimum: Size, maximum: Constraints) -> Result<Self, GeometryError> {
        if maximum.width().is_some_and(|v| v < minimum.width())
            || maximum.height().is_some_and(|v| v < minimum.height())
        {
            return Err(GeometryError::InvertedBounds);
        }
        Ok(Self { minimum, maximum })
    }
    /// Smallest permitted logical outer size.
    #[must_use]
    pub const fn minimum(self) -> Size {
        self.minimum
    }
    /// Upper logical bounds; `None` means unbounded on that axis.
    #[must_use]
    pub const fn maximum(self) -> Constraints {
        self.maximum
    }
    /// Clamps a measured size into these limits, raising it to the minimum first.
    ///
    /// This is the last step of a container's own `measure`: a preferred or natural
    /// size is a request, while limits are hard. The minimum wins over a smaller
    /// maximum only for limits built outside [`SizeLimits::new`], which rejects that
    /// combination. Both extents stay finite and nonnegative, so the result is always
    /// a valid [`Size`].
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// # use pert_ui::{Constraints, Size, SizeLimits};
    /// let limits = SizeLimits::new(Size::new(40.0, 20.0)?, Constraints::new(Some(80.0), None)?)?;
    /// let size = limits.constrain(Size::new(120.0, 10.0)?);
    /// assert_eq!((size.width(), size.height()), (80.0, 20.0));
    /// # Ok::<(), pert_ui::GeometryError>(())
    /// ```
    #[must_use]
    pub fn constrain(self, size: Size) -> Size {
        let width = size
            .width()
            .max(self.minimum.width())
            .min(self.maximum.width.unwrap_or(f32::MAX));
        let height = size
            .height()
            .max(self.minimum.height())
            .min(self.maximum.height.unwrap_or(f32::MAX));
        Size::new(width, height).unwrap_or(Size::ZERO)
    }
}
impl Constraints {
    /// Creates available space, each extent in logical pixels; `None` means
    /// unbounded.
    ///
    /// # Errors
    /// [`GeometryError::NonFinite`] for NaN or an infinity (unbounded is `None`)
    /// and [`GeometryError::Negative`] for a negative extent.
    pub fn new(width: Option<f32>, height: Option<f32>) -> Result<Self, GeometryError> {
        let values = [width, height].into_iter().flatten();
        if values.clone().any(|v| !v.is_finite()) {
            return Err(GeometryError::NonFinite);
        }
        if values.into_iter().any(|v| v < 0.0) {
            return Err(GeometryError::Negative);
        }
        Ok(Self { width, height })
    }
    /// Bounded available space from a validated size.
    #[must_use]
    pub const fn bounded(size: Size) -> Self {
        Self {
            width: Some(size.width()),
            height: Some(size.height()),
        }
    }
    /// Available width in logical pixels; `None` is unbounded.
    #[must_use]
    pub const fn width(self) -> Option<f32> {
        self.width
    }
    /// Available height in logical pixels; `None` is unbounded.
    #[must_use]
    pub const fn height(self) -> Option<f32> {
        self.height
    }
}

// Rectangle from raw layout arithmetic, as a runtime error for layout callbacks.
// Containers that already hold a validated `Size`, and optionally a `Point`, use
// `Rect::from_size`/`Rect::from_origin_size` and need no conversion.
pub(crate) fn rect(x: f32, y: f32, width: f32, height: f32) -> Result<Rect, RuntimeError> {
    Ok(Rect::new(x, y, width, height)?)
}

/// Owned keyed description used by [`Runtime::mount_tree`].
///
/// Descriptions are constructed on the UI thread at mount/structural-update time,
/// never per frame. Sibling keys must be nonempty and unique. A description owns
/// its component and children; mounting establishes runtime identity separately.
#[must_use]
pub struct Element {
    pub(crate) key: String,
    pub(crate) addressing: Addressing,
    pub(crate) collision_slot: bool,
    pub(crate) exposed_part: Option<String>,
    pub(crate) label: Option<String>,
    pub(crate) rich_label: Option<crate::RichText>,
    /// A label from [`Self::with_label`], kept so a binding can be read.
    pub(crate) label_source: Option<crate::TextSource>,
    /// An icon a container composes before a bound label, such as a tab's
    /// leading icon slot.
    pub(crate) label_leading: Option<crate::IconSource>,
    pub(crate) detachable: crate::Permission,
    pub(crate) searchable: bool,
    /// The share of a row's or column's spare main-axis space; see
    /// [`Self::with_grow`].
    pub(crate) grow: u16,
    /// The columns an equal-column grid gives the element; see
    /// [`Self::with_column_span`].
    pub(crate) column_span: std::num::NonZeroU16,
    pub(crate) component: Box<dyn Component>,
    pub(crate) reconcile: Reconcile,
    pub(crate) kind: std::any::TypeId,
    pub(crate) children: Vec<Self>,
}
/// Shows the key, the fixed label and the children, so a described tree
/// formats as its keys. The component, a bound label and the callbacks are
/// not formatted.
impl std::fmt::Debug for Element {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Element")
            .field("key", &self.key)
            .field("label", &self.label)
            .field("children", &self.children)
            .finish_non_exhaustive()
    }
}
pub(crate) type Reconcile =
    fn(&mut dyn Component, Box<dyn Component>) -> Option<crate::Invalidation>;

/// The empty leaf of [`Element::spacer`]: no size of its own, no drawing.
struct Spacer;
impl Component for Spacer {
    fn update(&mut self, _: &mut crate::UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
}

/// Describes a component as a keyed [`Element`] in place, so a tree reads in
/// the order it is built.
///
/// `component.key("status")` is exactly `Element::new("status", component)`:
/// the key keeps the same sibling-scoped identity role, and validation still
/// happens when the element is mounted. Every [`Component`] has it through a
/// blanket implementation; implementing the trait yourself is never needed.
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::{Component, IntoElement, Runtime, RuntimeError, UpdateContext};
/// struct Panel;
/// impl Component for Panel {
///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
/// }
/// struct Item(&'static str);
/// impl Component for Item {
///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
/// }
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
/// let root = ui.mount_tree(
///     Panel.key("content").children([
///         Item("Settings").key("title"),
///         Item("Save").key("save"),
///     ]),
/// )?;
/// assert_eq!(ui.key(&root)?, "content");
/// assert!(ui.find(&root, &["save"])?.is_some());
/// # Ok::<(), RuntimeError>(())
/// ```
pub trait IntoElement: Component + Sized + 'static {
    /// Describes this component under `key`, as [`Element::new`] does.
    fn key(self, key: impl Into<String>) -> Element {
        Element::new(key, self)
    }
}
impl<C: Component + 'static> IntoElement for C {}

impl Element {
    /// Describes a component. Key validation occurs atomically before mounting.
    pub fn new<C: Component + 'static>(key: impl Into<String>, mut component: C) -> Self {
        let children = component.take_children();
        Self {
            key: key.into(),
            addressing: Addressing::Own,
            collision_slot: false,
            exposed_part: None,
            label: None,
            rich_label: None,
            label_source: None,
            label_leading: None,
            detachable: crate::Permission::allowed(),
            searchable: true,
            grow: 0,
            column_span: std::num::NonZeroU16::MIN,
            kind: std::any::TypeId::of::<C>(),
            component: Box::new(component),
            reconcile: |current, next| {
                let current: &mut dyn std::any::Any = current;
                let next: Box<dyn std::any::Any> = next;
                // Reconciliation validates concrete types before any mutation.
                match (current.downcast_mut::<C>(), next.downcast::<C>()) {
                    (Some(current), Ok(next)) => current.reconcile(*next),
                    _ => None,
                }
            },
            children,
        }
    }
    /// Adds a display label independent of the stable key. Containers such as Tabs
    /// consume this metadata; reconciliation updates it without remounting state.
    ///
    /// The label is a [`TextSource`](crate::TextSource). Fixed rich content
    /// supplies [`Self::rich_label`] as well, with its plain text as
    /// [`Self::label`]. A binding is read by the runtime in the parent's
    /// update, which it subscribes, so a container sees the current text in
    /// [`ChildInfo::label`](crate::ChildInfo::label) and
    /// [`ChildInfo::rich_label`](crate::ChildInfo::rich_label) without
    /// polling, and the label names the component as below. Until that first
    /// read the label is absent; a mounted child described again with the
    /// same binding keeps the text already read. A binding from another
    /// runtime fails the parent's update with
    /// [`RuntimeError::ForeignRuntime`](crate::RuntimeError::ForeignRuntime).
    ///
    /// The label also names the component in inspection when the component
    /// reports [`Semantics`](crate::Semantics) without a name of its own, so a
    /// control that has no visible label, such as a search field or a list, can
    /// still be named where it is described. A name the component reports
    /// itself always wins, and a blank label names nothing. On a composite
    /// without semantics of its own, the label names its unnamed structural
    /// control even when the composite itself is [structural](Self::structural).
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{
    ///     Component, ComponentDetails, Element, Runtime, RuntimeError, SemanticRole, Semantics,
    ///     UpdateContext,
    /// };
    /// struct SearchBox;
    /// impl Component for SearchBox {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    ///     fn inspect(&self) -> ComponentDetails {
    ///         ComponentDetails {
    ///             semantics: Some(Semantics::new(SemanticRole::TextInput)),
    ///             ..ComponentDetails::default()
    ///         }
    ///     }
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.mount_tree(Element::new("search", SearchBox).with_label("Find pages"))?;
    /// let named = ui
    ///     .inspect()
    ///     .components
    ///     .into_iter()
    ///     .find(|component| component.key == "search")
    ///     .and_then(|component| component.details.semantics)
    ///     .and_then(|semantics| semantics.name);
    /// assert_eq!(named.as_deref(), Some("Find pages"));
    /// # Ok::<(), RuntimeError>(())
    /// ```
    pub fn with_label(mut self, label: impl Into<crate::TextSource>) -> Self {
        let source: crate::TextSource = label.into();
        match source.fixed() {
            Some(content) => {
                self.label = Some(content.plain_text());
                self.rich_label = content.as_plain().is_none().then(|| content.clone());
                self.label_source = None;
            }
            None => {
                self.label = None;
                self.rich_label = None;
                self.label_source = Some(source);
            }
        }
        self
    }
    /// The bound label given to [`Self::with_label`], or `None` for fixed or
    /// absent label metadata. A container that checks its children's labels
    /// when it is described accepts a bound label there and checks the text
    /// when it is read.
    #[must_use]
    pub fn label_source(&self) -> Option<&crate::TextSource> {
        self.label_source
            .as_ref()
            .filter(|source| source.is_bound())
    }
    /// Composes `icon` before a bound label when it is read, for a container
    /// descriptor's leading icon slot.
    pub fn with_label_leading(mut self, icon: Option<crate::IconSource>) -> Self {
        self.label_leading = icon;
        self
    }
    /// Replaces each described direct child with the result of `map`.
    pub fn map_children(mut self, map: impl FnMut(Self) -> Self) -> Self {
        self.children = self.children.into_iter().map(map).collect();
        self
    }
    /// Converts a keyed item (`EachItem`) into an `Element` under `key`.
    pub fn from_each_item(item: impl EachItem, key: impl Into<String>) -> Self {
        item.into_item(key.into(), each_sealed::Token::new())
    }
    /// Restricts moving this view into its own native window with a fixed or
    /// reactive [`Permission`](crate::Permission).
    ///
    /// Defaults to permitted, which by itself changes nothing: no library gesture
    /// detaches a view unless a container offers one, and the only container that
    /// does is `Tabs::detachable`. A denial is a refusal that both that gesture
    /// and [`crate::Runtime::request_detach`],
    /// [`HostIntegration::prepare_detach`](crate::host::HostIntegration::prepare_detach)
    /// and [`crate::EventContext::detach_view`] honor, returning
    /// `RuntimeError::NotDetachable` instead of moving the view. The runtime
    /// reads the permission's current value when a detach is asked for, so a
    /// bound permission needs no subscription there; a binding from another
    /// runtime makes the request fail with `RuntimeError::ForeignRuntime`.
    /// Repeated calls combine restrictions, and a fixed denial cannot be lifted
    /// by a binding. Reconciliation replaces the permission with the new
    /// description's without remounting, and an already detached view keeps its
    /// window and can still re-dock. A container reads the permission through
    /// [`ChildInfo::detach_permission`](crate::ChildInfo::detach_permission).
    /// `Tab::detachable` sets it for a tab.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::testing::HostIntegration;
    /// use pert_ui::{Component, Element, NativeWindowOptions, Runtime, RuntimeError, UpdateContext};
    /// struct Readout;
    /// impl Component for Readout {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let view = ui.mount_tree(
    ///     Element::new("readout", Readout).with_detachable(false),
    /// )?;
    /// assert_eq!(
    ///     ui.prepare_detach(&view, NativeWindowOptions::new("Readout")?).err(),
    ///     Some(RuntimeError::NotDetachable),
    /// );
    /// # Ok::<(), RuntimeError>(())
    /// ```
    pub fn with_detachable(mut self, permission: impl Into<crate::Permission>) -> Self {
        self.detachable = self.detachable.and(permission);
        self
    }
    /// Whether this description permits native detachment now: the current
    /// value of its permission, read without subscribing, with a binding that
    /// cannot be read counted as a refusal. True by default.
    #[must_use]
    pub fn detachable(&self) -> bool {
        self.detachable.get().unwrap_or(false)
    }
    /// The permission given to [`Self::with_detachable`]; allowed by default.
    #[must_use]
    pub fn detach_permission(&self) -> &crate::Permission {
        &self.detachable
    }
    /// Includes or excludes this component and its whole subtree from
    /// [content search](crate::Runtime::content_search); included by default.
    ///
    /// Exclusion is the application's choice where it describes the content,
    /// for decorative text, sample data or anything it does not want offered
    /// as a destination. A concealed field never exposes its value whether or
    /// not it is excluded; this option also keeps its name out. Reconciliation
    /// updates it without remounting.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{component::*, prelude::*};
    /// use pert_ui::ContentQuery;
    ///
    /// struct Group;
    /// impl Component for Group {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    /// }
    /// struct Text(&'static str);
    /// impl Component for Text {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    ///     fn inspect(&self) -> ComponentDetails {
    ///         ComponentDetails {
    ///             semantics: Some(Semantics::new(SemanticRole::Label).name(self.0)),
    ///             ..ComponentDetails::default()
    ///         }
    ///     }
    /// }
    ///
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.mount_tree(Element::new("root", Group).children([
    ///     Element::new("shown", Text("Mixer settings")),
    ///     Element::new("sample", Text("Mixer sample text")).with_searchable(false),
    /// ]))?;
    /// let hits = ui.content_search(ContentQuery::new("mixer")?).step(&ui)?.hits;
    /// assert_eq!(hits.len(), 1);
    /// assert_eq!(hits[0].text, "Mixer settings");
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn with_searchable(mut self, searchable: bool) -> Self {
        self.searchable = searchable;
        self
    }
    /// Whether this description takes part in content search; true by default.
    #[must_use]
    pub fn searchable(&self) -> bool {
        self.searchable
    }
    /// Gives this element a share of the spare main-axis space of the
    /// `Row` or `Column` it is in: after every
    /// child has its natural size, the space left over is divided among the
    /// growing children in proportion to their weights, each up to its own
    /// maximum size, and what a maximum stops goes to the others. `0`, the
    /// default, keeps the natural size. The spare space is what the
    /// container's own allocation leaves: a column in a vertical scroll area
    /// is given at least the visible height, so a growing child fills the
    /// visible space the content leaves, and nothing once the content is
    /// taller. In a row whose width or a column whose height is bounded, a
    /// growing child also takes its share of a shortfall: when the natural
    /// lengths do not fit, growing children give up the difference by weight,
    /// down to each one's minimum, so a growing list or editor fills what the
    /// others leave instead of keeping its whole natural length, and a growing
    /// bar or label beside fixed content fits a narrow cell. A row measures
    /// each child it shrank again at its final width, so a label that wraps
    /// gets the height of its new lines and the row grows to it, and a label
    /// with [`TextOverflow::Ellipsis`](crate::TextOverflow::Ellipsis)
    /// truncates. Children without a weight keep their natural length, so a
    /// container whose ungrown children and grown minimums exceed it still
    /// overflows, which development validation reports as
    /// [`ValidationCode::EscapesParent`](crate::ValidationCode::EscapesParent);
    /// a child that must keep a width keeps it as a minimum, for example
    /// through `Container::size_limits`.
    /// `Wrap` and other containers ignore the
    /// weight unless they document otherwise; a custom container reads it
    /// with [`MeasureContext::grow`]. Reconciliation updates it without
    /// remounting.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{component::*, prelude::*};
    /// use std::time::Duration;
    ///
    /// struct Stack;
    /// impl Component for Stack {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    ///     fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
    ///         let free = Constraints::new(Some(size.width()), None)?;
    ///         let mut heights: Vec<f32> = (0..cx.len())
    ///             .map(|i| Ok(cx.measure(i, free)?.height()))
    ///             .collect::<Result<_, RuntimeError>>()?;
    ///         let weights: Vec<f32> = (0..cx.len())
    ///             .map(|i| Ok(f32::from(cx.measurement().grow(i)?)))
    ///             .collect::<Result<_, RuntimeError>>()?;
    ///         let extra = size.height() - heights.iter().sum::<f32>();
    ///         let total: f32 = weights.iter().sum();
    ///         if total > 0.0 {
    ///             for (height, weight) in heights.iter_mut().zip(weights) {
    ///                 *height = (*height + extra * weight / total).max(0.0);
    ///             }
    ///         }
    ///         let mut y = 0.0;
    ///         for (i, height) in heights.into_iter().enumerate() {
    ///             cx.place(i, Rect::new(0.0, y, size.width(), height)?)?;
    ///             y += height;
    ///         }
    ///         Ok(())
    ///     }
    /// }
    /// struct Fixed(f32, f32);
    /// impl Component for Fixed {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    ///     fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
    ///         Ok(Size::new(self.0, self.1)?)
    ///     }
    /// }
    ///
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.set_viewport(Viewport::new(400.0, 300.0, 1.0)?)?;
    /// let root = ui.mount_tree(Stack.key("editor").children([
    ///     Fixed(400.0, 24.0).key("title"),
    ///     Fixed(400.0, 40.0).key("body").with_grow(1),
    /// ]))?;
    /// ui.flush(Duration::ZERO)?;
    /// let body = ui.find(&root, &["body"])?.ok_or("mounted")?;
    /// let bounds = ui.bounds(&body)?.ok_or("laid out")?;
    /// // The growing child takes the container's spare height, down to the window edge.
    /// assert_eq!(bounds.y() + bounds.height(), 300.0);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// A growing bar gives up width so the percentage beside it stays in a
    /// window narrower than the bar's preferred 192 pixels plus the label:
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{component::*, prelude::*};
    /// use std::time::Duration;
    ///
    /// struct Strip;
    /// impl Component for Strip {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    ///     fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
    ///         let free = Constraints::new(None, Some(size.height()))?;
    ///         let mut widths: Vec<f32> = (0..cx.len())
    ///             .map(|i| Ok(cx.measure(i, free)?.width()))
    ///             .collect::<Result<_, RuntimeError>>()?;
    ///         let weights: Vec<f32> = (0..cx.len())
    ///             .map(|i| Ok(f32::from(cx.measurement().grow(i)?)))
    ///             .collect::<Result<_, RuntimeError>>()?;
    ///         let extra = size.width() - widths.iter().sum::<f32>();
    ///         let total: f32 = weights.iter().sum();
    ///         if total > 0.0 {
    ///             for (width, weight) in widths.iter_mut().zip(weights) {
    ///                 *width = (*width + extra * weight / total).max(0.0);
    ///             }
    ///         }
    ///         let mut x = 0.0;
    ///         for (i, width) in widths.into_iter().enumerate() {
    ///             cx.place(i, Rect::new(x, 0.0, width, size.height())?)?;
    ///             x += width;
    ///         }
    ///         Ok(())
    ///     }
    /// }
    /// struct Fixed(f32, f32);
    /// impl Component for Fixed {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    ///     fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
    ///         Ok(Size::new(self.0, self.1)?)
    ///     }
    /// }
    ///
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.set_viewport(Viewport::new(120.0, 40.0, 1.0)?)?;
    /// let root = ui.mount_tree(Strip.key("status").children([
    ///     Fixed(192.0, 16.0).key("bar").with_grow(1),
    ///     Fixed(36.0, 16.0).key("percent"),
    /// ]))?;
    /// ui.flush(Duration::ZERO)?;
    /// let percent = ui.find(&root, &["percent"])?.ok_or("mounted")?;
    /// let bounds = ui.bounds(&percent)?.ok_or("laid out")?;
    /// // Its allocation ends inside the window, not only its clipped bounds.
    /// assert!(bounds.x() + bounds.width() <= 120.0);
    /// let bar = ui.find(&root, &["bar"])?.ok_or("mounted")?;
    /// assert!(ui.bounds(&bar)?.ok_or("laid out")?.width() < 192.0);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn with_grow(mut self, weight: u16) -> Self {
        self.grow = weight;
        self
    }
    /// This description's growth weight; `0`, natural size, by default.
    #[must_use]
    pub fn grow(&self) -> u16 {
        self.grow
    }
    /// Sets how many columns of an equal-column `Grid` the
    /// element takes; one by default.
    ///
    /// The grid places the element at the next column where the whole span
    /// fits in the current row, starting a new row when it does not, and
    /// gives it the spanned columns' widths plus the gaps between them.
    /// `Grid::equal` rejects a span wider than its
    /// column count and `Grid::new`, whose tracks have
    /// their own widths, rejects any span above one; other containers ignore
    /// it. Like [`Self::with_grow`], the span is element metadata that
    /// reconciliation updates in place under the same key, requesting
    /// layout of the parent. A custom container reads it with
    /// [`MeasureContext::column_span`].
    ///
    /// A card whose dials take one column and whose menu takes two keeps
    /// both rows on the same column lines:
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{component::*, prelude::*};
    /// use std::num::NonZeroU16;
    /// use std::time::Duration;
    ///
    /// struct EqualGrid { columns: u16, cell: f32 }
    /// impl Component for EqualGrid {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    ///     fn arrange(&self, cx: &mut ArrangeContext<'_>, _: Size) -> Result<(), RuntimeError> {
    ///         let (mut col, mut row) = (0u16, 0u16);
    ///         for i in 0..cx.len() {
    ///             let span = cx.measurement().column_span(i)?.get();
    ///             if col + span > self.columns {
    ///                 col = 0;
    ///                 row += 1;
    ///             }
    ///             cx.place(
    ///                 i,
    ///                 Rect::new(
    ///                     f32::from(col) * self.cell,
    ///                     f32::from(row) * 24.0,
    ///                     f32::from(span) * self.cell,
    ///                     24.0,
    ///                 )?,
    ///             )?;
    ///             col += span;
    ///         }
    ///         Ok(())
    ///     }
    /// }
    /// struct Cell;
    /// impl Component for Cell {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    /// }
    ///
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.set_viewport(Viewport::new(400.0, 200.0, 1.0)?)?;
    /// let two = NonZeroU16::new(2).ok_or("nonzero")?;
    /// let root = ui.mount_tree(EqualGrid { columns: 4, cell: 48.0 }.key("card").children([
    ///     Cell.key("attack"),
    ///     Cell.key("decay"),
    ///     Cell.key("sustain"),
    ///     Cell.key("release"),
    ///     Cell.key("shape").with_column_span(two),
    ///     Cell.key("mode").with_column_span(two),
    /// ]))?;
    /// ui.flush(Duration::ZERO)?;
    /// let x = |key: &str| -> Result<f32, Box<dyn std::error::Error>> {
    ///     let id = ui.find_descendant(&root, key)?.ok_or("mounted")?;
    ///     Ok(ui.bounds(&id)?.ok_or("laid out")?.x())
    /// };
    /// assert_eq!(x("shape")?, x("attack")?);
    /// assert_eq!(x("mode")?, x("sustain")?);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn with_column_span(mut self, span: std::num::NonZeroU16) -> Self {
        self.column_span = span;
        self
    }
    /// The columns this description takes in an equal-column grid; one by
    /// default.
    #[must_use]
    pub fn column_span(&self) -> std::num::NonZeroU16 {
        self.column_span
    }
    /// An empty element that takes a row's or column's spare space with
    /// weight 1, pushing the elements after it to the far end.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{Component, Element, IntoElement, Runtime, RuntimeError, UpdateContext};
    /// struct StatusBar;
    /// impl Component for StatusBar {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    /// }
    /// struct Readout(&'static str);
    /// impl Component for Readout {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    /// }
    /// let gap = Element::spacer("gap");
    /// assert_eq!(gap.grow(), 1);
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let bar = ui.mount_tree(StatusBar.key("status").children([
    ///     Readout("Saved").key("message"),
    ///     gap,
    ///     Readout("12 words").key("count"),
    /// ]))?;
    /// assert_eq!(ui.children(&bar)?.len(), 3);
    /// # Ok::<(), RuntimeError>(())
    /// ```
    pub fn spacer(key: impl Into<String>) -> Self {
        Self::new(key, Spacer).with_grow(1)
    }
    /// Supplies styled display metadata, consumed by containers such as Tabs.
    /// `label()` returns its text without icons. If that text is blank, an existing
    /// label is preserved as its human-readable name; otherwise the name is absent.
    /// For icon-only metadata, call `with_label("Name")` before this method.
    /// Keys remain independent.
    pub fn with_rich_label(mut self, label: crate::RichText) -> Self {
        self.label_source = None;
        let plain = label.plain_text();
        if !plain.trim().is_empty() {
            self.label = Some(plain);
        }
        self.rich_label = Some(label);
        self
    }
    /// Optional styled label metadata. Ordinary `with_label` leaves this absent.
    pub fn rich_label(&self) -> Option<&crate::RichText> {
        self.rich_label.as_ref()
    }
    /// Stable sibling key; mounting validates it independently of display labels.
    pub fn key(&self) -> &str {
        &self.key
    }
    /// Optional description label, independent of the component's own text;
    /// `None` for a bound label, which the runtime reads after mounting.
    pub fn label(&self) -> Option<&str> {
        self.label.as_deref()
    }
    /// Supplies ordered children; built-in containers do this automatically.
    pub fn children(mut self, children: impl IntoIterator<Item = Self>) -> Self {
        self.children = children.into_iter().collect();
        self
    }
    /// Marks this description as internal structure of the component that built
    /// it, for [workspace persistence](crate::Workspace).
    ///
    /// A structural element contributes no segment to a
    /// [`WorkspacePath`](crate::WorkspacePath), for itself or for its
    /// descendants, and its own state is never captured. Use it for wrappers,
    /// viewports and layout scaffolding a container creates for itself: their
    /// keys are an implementation detail, and keeping them out of the document
    /// means restructuring a container does not invalidate saved workspaces.
    ///
    /// Application-supplied children nested inside remain addressable under
    /// their own keys, so a structural wrapper is invisible rather than opaque.
    /// The marking is fixed at mount; reconciliation does not change it.
    pub fn structural(mut self) -> Self {
        self.addressing = Addressing::Structural;
        self.collision_slot = false;
        self
    }
    /// Marks a legacy wrapper as [structural](Self::structural), reserving
    /// its key as a fallback workspace segment for ambiguous descendants.
    ///
    /// Prefer [`Self::slot`] for new containers. This is for containers whose
    /// existing documents omit the wrapper. When exactly two components
    /// share a path and only one has a fallback wrapper, that component
    /// gains the nearest wrapper's key at its position in the path, provided
    /// the resulting path is free. Unique paths, including distinct children
    /// of identically named parents, stay unchanged. Reserve the wrapper
    /// key and mount competing branches together. Any remaining conflict
    /// with a participant fails capture or explicit restore with
    /// [`WorkspaceError::DuplicatePath`](crate::WorkspaceError::DuplicatePath).
    ///
    /// This affects persistence only. Inspection and lookup still see the
    /// structural tree. Like other addressing builders this replaces earlier
    /// addressing and is fixed at mount. Changing which addresses compete
    /// across sessions requires the host to migrate the affected entries.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{Component, Element, Runtime, RuntimeError, UpdateContext,
    ///     ViewState, WorkspaceError};
    /// struct Panel;
    /// impl Component for Panel {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
    ///         Ok(())
    ///     }
    ///     fn workspace_state(&self) -> Result<Option<ViewState>, WorkspaceError> {
    ///         Ok(Some(ViewState::new("panel")?))
    ///     }
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let header = Element::new("header", Panel).workspace_collision_slot()
    ///     .children([Element::new("details", Panel)]);
    /// ui.mount_tree(Element::new("tool", Panel)
    ///     .children([Element::new("details", Panel), header]))?;
    /// let saved = ui.capture_workspace()?;
    /// let paths: Vec<_> = saved.entries().map(|(path, _)| path.to_string()).collect();
    /// assert_eq!(paths, ["tool", "tool/details", "tool/header/details"]);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn workspace_collision_slot(mut self) -> Self {
        self.addressing = Addressing::Structural;
        self.collision_slot = true;
        self
    }
    /// Exposes this element as a named part of its enclosing composite.
    ///
    /// The name is for [`Runtime::find_exposed_part`](crate::Runtime::find_exposed_part)
    /// and the testing driver's part queries. It is independent of the logical
    /// key, semantic name and workspace addressing: this does not change
    /// [`Self::structural`], [`Self::part`] or [`Self::slot`]. A second call
    /// replaces the name, and a same-key redescription replaces or removes it
    /// without remounting the component or invalidating layout or paint solely
    /// for that change.
    ///
    /// A name must contain a non-whitespace character; mounting or adopting a
    /// blank declaration fails with [`RuntimeError::EmptyExposedPartName`]
    /// before mutation. Matching is exact, without trimming or splitting `/`.
    /// A part is a nested lookup scope: expose an internally composed control
    /// under its own name to keep its parts separate. Ordinary application
    /// children do not merge their descendants into the enclosing scope.
    /// Duplicate declared names remain inspectable, but singular lookup refuses
    /// their ambiguity. A name selects a current part; retain its `WidgetId`,
    /// not this name, when addressing an event to that incarnation.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{component::*, prelude::*};
    /// struct Panel;
    /// impl Component for Panel {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    /// }
    /// struct Action;
    /// impl Component for Action {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let root = ui.mount_tree(Panel.key("panel").children([
    ///     Action.key("button").expose_part("action"),
    /// ]))?;
    /// let action = ui.find_exposed_part(&root, "action")?
    ///     .ok_or_else(|| ApplicationError::from("the panel exposes action"))?;
    /// assert_eq!(ui.key(&action)?, "button");
    /// assert!(ui.find_exposed_part(&root, "button")?.is_none());
    /// # Ok::<(), RuntimeError>(())
    /// ```
    pub fn expose_part(mut self, name: impl Into<String>) -> Self {
        self.exposed_part = Some(name.into());
        self
    }
    /// Names a structural element's position, for [workspace
    /// persistence](crate::Workspace).
    ///
    /// The name replaces this element's key as its path segment, for itself and
    /// for its descendants. A container that routes several application-supplied
    /// children through internal structure must declare a slot per position:
    /// without one, two children the application happened to key alike would
    /// address the same path. Names are stable vocabulary, such as `left` or
    /// `center`, and are part of the document format.
    pub fn slot(mut self, name: impl Into<String>) -> Self {
        self.addressing = Addressing::Slot(name.into());
        self.collision_slot = false;
        self
    }
    /// Names an internal element whose own state is worth persisting, for
    /// [workspace persistence](crate::Workspace).
    ///
    /// The name addresses this element's state directly under the nearest
    /// addressable ancestor, and descendants address as if it were
    /// [`structural`](Self::structural). That keeps an internal participant's
    /// address independent of how deeply the container nests it: a divider named
    /// `left-divider` stays `frame/left-divider` however many other dividers
    /// wrap it.
    pub fn part(mut self, name: impl Into<String>) -> Self {
        self.addressing = Addressing::Part(name.into());
        self.collision_slot = false;
        self
    }
}

/// How a mounted element contributes to [`WorkspacePath`](crate::WorkspacePath)
/// addressing.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum Addressing {
    /// The element's key is its path segment. The default for every description.
    #[default]
    Own,
    /// Contributes nothing and never participates.
    Structural,
    /// Contributes `name` for itself and its descendants.
    Slot(String),
    /// Contributes `name` for itself only.
    Part(String),
}

/// Measures a custom container's visible children without exposing runtime internals.
///
/// Calls are UI-local, read-only and cached by child identity/constraints. Binding
/// reads belong in `Component::update`. Hidden children are absent from this list.
pub struct MeasureContext<'a> {
    pub(crate) node: &'a std::rc::Rc<crate::runtime::Node>,
    pub(crate) reads: &'a std::cell::Cell<u64>,
    pub(crate) font_reads: &'a std::cell::Cell<u64>,
    pub(crate) runtime: &'a Runtime,
    pub(crate) children: &'a [u64],
}

/// Shows the number of visible children, not their measurements.
impl std::fmt::Debug for MeasureContext<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MeasureContext")
            .field("children", &self.children.len())
            .finish_non_exhaustive()
    }
}
impl MeasureContext<'_> {
    /// Current logical window bounds for anchored surface sizing.
    ///
    /// Reading it makes this component's retained measurement and arrangement
    /// depend on the window extent: a resize or a scale change invalidates its
    /// layout before this value is consumed again. A component that does not
    /// read it keeps its retained layout through a resize that leaves its
    /// constraints unchanged.
    #[must_use]
    pub fn viewport(&self) -> crate::Viewport {
        self.node.viewport_layout.set(true);
        self.runtime.viewport()
    }

    /// Physical pixels per component-local logical pixel used to prepare retained
    /// raster coverage. This combines the effective window scale with accumulated
    /// ancestor [`crate::ViewTransform`] scales, using the same density as text.
    /// Magnification is capped at the greater of the window scale and 8 physical
    /// pixels per local pixel; shrinking uses the accumulated scale without that
    /// cap. Thus a denser window is never reduced by the view rasterization cap.
    ///
    /// A single view-scale change invalidates layout immediately. During a
    /// continuous zoom this value retains the prepared scale until the view
    /// settles; composition stretches existing coverage in the meantime. Panning
    /// does not change it. A promoted surface uses its native window's scale.
    /// Custom raster widgets use this value during measure/arrange and retain
    /// their resources until their physical dimensions change.
    #[must_use]
    pub fn raster_scale(&self) -> f64 {
        self.node.raster_scale()
    }

    /// Active theme density for component-specific measurements. Subscribes
    /// this layout callback even when the presets have identical metrics.
    #[must_use]
    pub fn density(&self) -> crate::Density {
        self.reads
            .set(self.reads.get() | crate::runtime::theme::DENSITY_MASK);
        self.runtime.layout_density(self.node)
    }

    /// Resolves a theme measurement and subscribes this component's current layout
    /// callback. Changes invalidate layout and paint; hidden components defer work.
    /// Limits, measure and arrange collect separate dependencies, including text
    /// size reads made by `text`. Custom widgets use the same path as built-ins.
    #[must_use]
    pub fn metric(&self, role: crate::MetricRole) -> f32 {
        self.reads.set(self.reads.get() | role.mask());
        self.runtime.metric(self.node, role)
    }

    /// Returns the font family `style` currently resolves to and subscribes
    /// this layout callback to changes of its [`FontRole`](crate::FontRole), as
    /// preparing text in that style does.
    ///
    /// Text prepared through [`Self::text`] and [`Self::paragraph`] is cached
    /// and needs no such check. Compare the identity when a component retains
    /// measurements of its own across layout passes, such as the heights of rows
    /// outside the view: two fonts can agree in every size sampled and still
    /// break lines differently. The identity covers the font family alone, so
    /// compare the style's [`metric`](crate::TextStyle::metric),
    /// [`Self::raster_scale`] and the wrapping width beside it.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::*;
    /// use std::cell::RefCell;
    /// /// Adds up many rows, and measures them again only when a measurement
    /// /// could differ.
    /// #[derive(Debug, Default)]
    /// struct Rows {
    ///     rows: Vec<String>,
    ///     measured: RefCell<Option<((FontFamilyId, f32, f64), Size)>>,
    /// }
    /// impl Component for Rows {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    ///     fn measure(&self, cx: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
    ///         let style = TextStyle::Body;
    ///         let key = (cx.font(style)?, cx.metric(style.metric()), cx.raster_scale());
    ///         if let Some((old, size)) = &*self.measured.borrow()
    ///             && *old == key
    ///         {
    ///             return Ok(*size);
    ///         }
    ///         let (mut width, mut height) = (0.0_f32, 0.0);
    ///         for row in &self.rows {
    ///             let size = cx.text(row, None, style)?.size();
    ///             width = width.max(size.width());
    ///             height += size.height();
    ///         }
    ///         let size = Size::new(width, height)?;
    ///         *self.measured.borrow_mut() = Some((key, size));
    ///         Ok(size)
    ///     }
    ///     fn paint(&self, _: &mut Painter) -> Result<(), DrawError> { Ok(()) }
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
    /// ui.set_viewport(Viewport::new(200.0, 60.0, 1.0)?)?;
    /// let rows = Rows { rows: vec!["One".into(), "Two".into()], ..Rows::default() };
    /// ui.mount_tree(Element::new("rows", rows))?;
    /// ui.flush(std::time::Duration::ZERO)?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Errors
    /// Returns [`RuntimeError::Text`] with [`TextError::NoFont`](crate::TextError::NoFont)
    /// when no font is available for `style`'s role (or [`TextError::Font`](crate::TextError::Font)
    /// when initial fonts cannot be read), [`RuntimeError::Font`] with
    /// [`FontError::Discovery`](crate::FontError::Discovery) if a lazy
    /// [`FontDiscovery`](crate::FontDiscovery) session fails while resolving `style`'s
    /// role, and `BorrowConflict` when called while text is being prepared.
    pub fn font(&self, style: crate::TextStyle) -> Result<crate::FontFamilyId, RuntimeError> {
        let role = style.font_role();
        self.runtime.track_fonts(self.node);
        self.font_reads.set(self.font_reads.get() | role.mask());
        self.runtime.default_font_family_id(role)
    }

    /// Prepares shared default typography at this component's effective scale:
    /// the viewport scale times the accumulated
    /// [view scale](crate::ViewTransform) of its ancestors, so text inside a
    /// magnified view is prepared at its displayed size, subject to the cap
    /// described by [`Self::raster_scale`]. A view scale change
    /// invalidates the layout of the components under it for that reason; during
    /// a continuous zoom that happens once the scale has rested, and text is
    /// prepared at the scale it was last prepared at until then.
    ///
    /// Width is optional logical wrapping space. The UI-local service caches at
    /// most 128 preparations and 16 MiB total for coverage and owned cache metadata,
    /// evicting oldest entries. Width changes that preserve all positioned glyphs
    /// and raster bounds reuse the same coverage. Valid preparations exceeding
    /// the cache budget remain usable without being cached.
    /// Live `TextLayout` owners retain their own shared resources beyond eviction.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Text`] with [`TextError::NoFont`](crate::TextError::NoFont)
    /// when no font is available for `format`'s role,
    /// [`TextError::Geometry`](crate::TextError::Geometry) for invalid geometry (a
    /// non-finite or negative width or a zero font size),
    /// [`TextError::Font`](crate::TextError::Font) for an unreadable font, or
    /// [`TextError::TooLarge`](crate::TextError::TooLarge) for a result beyond a
    /// [`TextLimit`](crate::TextLimit); [`RuntimeError::TextEdit`] with
    /// [`TextEditError::TooLarge`](crate::TextEditError::TooLarge) for text longer than
    /// [`TextEditError::MAX_TEXT_BYTES`](crate::TextEditError::MAX_TEXT_BYTES); and
    /// [`RuntimeError::BorrowConflict`] when text is prepared reentrantly.
    pub fn text(
        &self,
        text: &str,
        width: Option<f32>,
        format: impl Into<crate::TextFormat>,
    ) -> Result<crate::TextLayout, RuntimeError> {
        let format = format.into();
        self.runtime.track_fonts(self.node);
        self.runtime.prepare_text(
            self.node,
            text,
            crate::text::TextRequest::new(format, self.metric(format.metric()), self.font_reads)
                .width(width),
        )
    }
    /// Shapes one LF-free paragraph, tracking font and metric dependencies.
    /// Give a wrapping width in logical pixels or `None` for one line.
    /// Coverage is generated only for the region requested during painting.
    ///
    /// # Errors
    /// Returns [`RuntimeError::TextEdit`] for invalid control characters or text
    /// longer than [`crate::TextEditError::MAX_TEXT_BYTES`]; [`RuntimeError::Text`]
    /// with [`TextError::NoFont`](crate::TextError::NoFont) when no font is
    /// available for `format`'s role,
    /// [`TextError::Geometry`](crate::TextError::Geometry) for invalid geometry (a
    /// non-finite or negative width or a zero font size),
    /// [`TextError::Font`](crate::TextError::Font) for an unreadable font, or
    /// [`TextError::TooLarge`](crate::TextError::TooLarge) for a result beyond a
    /// [`TextLimit`](crate::TextLimit); and [`RuntimeError::BorrowConflict`] on
    /// reentrant preparation.
    pub fn paragraph(
        &self,
        text: &str,
        width: Option<f32>,
        format: impl Into<crate::TextFormat>,
        direction: crate::ParagraphDirection,
    ) -> Result<crate::ParagraphLayout, RuntimeError> {
        let format = format.into();
        self.runtime.track_fonts(self.node);
        self.runtime.prepare_paragraph(
            self.node,
            text,
            crate::text::TextRequest::new(format, self.metric(format.metric()), self.font_reads)
                .width(width),
            direction,
        )
    }
    /// Prepares plain text to fit `width` logical pixels as `overflow` asks:
    /// wrapped at the width, or kept on one line with an ellipsis replacing the
    /// grapheme clusters that do not fit. This is how `Label::overflow`
    /// truncates, and custom widgets use the same path.
    ///
    /// Typography, scale, tracking and caching are those of [`Self::text`].
    /// A truncated result is searched by shaping candidates without
    /// rasterizing them; the cut is remembered per text, font, size, scale and
    /// width, so later layout passes at the same width prepare only the shown
    /// text. When even the ellipsis alone does not fit, the result shows the
    /// ellipsis and is wider than `width`; the caller clips it. With an
    /// ellipsis mode, a first line longer than
    /// [`TextEditError::MAX_TEXT_BYTES`](crate::TextEditError::MAX_TEXT_BYTES) is
    /// cut first, as [`TextOverflow`](crate::TextOverflow) describes, so its
    /// length is not an error and the result is always truncated.
    ///
    /// # Errors
    /// The errors of [`Self::text`], except that with an ellipsis mode the
    /// byte limit is never one; a shown truncation wider than the raster
    /// limit (in a very wide `width`) is still
    /// [`TextLimit::RasterSide`](crate::TextLimit::RasterSide). A non-finite
    /// or negative `width` is [`RuntimeError::Text`] with
    /// [`TextError::Geometry`](crate::TextError::Geometry).
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{
    ///     Component, Constraints, Element, FontData, FontSource, MeasureContext, Runtime,
    ///     RuntimeError, Size, TextOverflow, TextStyle, UpdateContext, Viewport,
    /// };
    /// use std::{cell::Cell, rc::Rc, time::Duration};
    ///
    /// struct Name(Rc<Cell<bool>>);
    /// impl Component for Name {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
    ///         Ok(())
    ///     }
    ///     fn measure(&self, cx: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
    ///         let fitted = cx.fitted_text(
    ///             "A rather long track name",
    ///             60.0,
    ///             TextStyle::Body,
    ///             TextOverflow::Ellipsis,
    ///         )?;
    ///         self.0.set(fitted.is_truncated());
    ///         Ok(fitted.layout().size())
    ///     }
    /// }
    ///
    /// let fonts = FontSource::fixed(
    ///     FontData::from_static(pert_ui_noto::SANS),
    ///     FontData::from_static(pert_ui_noto::SANS_MONO),
    /// )?;
    /// let mut ui = Runtime::with_fonts(fonts);
    /// ui.set_viewport(Viewport::new(320.0, 80.0, 1.0)?)?;
    /// let truncated = Rc::new(Cell::new(false));
    /// ui.mount_tree(Element::new("name", Name(truncated.clone())))?;
    /// ui.flush(Duration::ZERO)?;
    /// assert!(truncated.get());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn fitted_text(
        &self,
        text: &str,
        width: f32,
        format: impl Into<crate::TextFormat>,
        overflow: crate::TextOverflow,
    ) -> Result<crate::FittedText, RuntimeError> {
        let format = format.into();
        self.runtime.track_fonts(self.node);
        self.runtime.prepare_fitted_text(
            self.node,
            text,
            crate::text::TextRequest::new(format, self.metric(format.metric()), self.font_reads),
            width,
            overflow,
        )
    }
    /// Prepares one rich Unicode paragraph with shared baseline and wrapping.
    /// Tracks font/icon roles and theme sizes for this layout callback. Exact fonts
    /// are immutable; role overrides invalidate only their readers. Span colors are
    /// resolved by `TextLayout::paint`, without reshaping on palette changes.
    /// Width is optional logical wrapping space, as for [`Self::text`].
    /// Uses the same limits/cache as `text`, plus at most
    /// [`RichText::MAX_SEGMENTS`](crate::RichText::MAX_SEGMENTS) inline segments.
    ///
    /// # Errors
    /// The errors of [`Self::text`] (note that icon-only rich text and spans
    /// carrying an explicit [`FontId`](crate::FontId) or
    /// [`FontFamilyId`](crate::FontFamilyId) do not require default text
    /// roles, whereas empty rich text still checks `format`'s role), plus
    /// [`RuntimeError::Font`] with [`FontError::ForeignFont`](crate::FontError::ForeignFont)
    /// for an exact font, family or custom icon glyph of another runtime, and
    /// [`RuntimeError::Text`] with [`TextLimit::Segments`](crate::TextLimit::Segments)
    /// for more than [`RichText::MAX_SEGMENTS`](crate::RichText::MAX_SEGMENTS) inline segments.
    pub fn rich_text(
        &self,
        text: &crate::RichText,
        width: Option<f32>,
        format: impl Into<crate::TextFormat>,
    ) -> Result<crate::TextLayout, RuntimeError> {
        let format = format.into();
        self.runtime.track_fonts(self.node);
        let size = self.metric(format.metric());
        let (icon_size, gap, sizes) = text.metrics(|role| self.metric(role));
        self.runtime.prepare_rich_text(
            self.node,
            text,
            crate::text::TextRequest::new(format, size, self.font_reads)
                .width(width)
                .inline(icon_size, gap)
                .span_sizes(&sizes),
        )
    }
    /// Stable sibling key at a visible child index; hidden children are absent.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Layout`] with [`LayoutError::InvalidChild`] for an index
    /// outside the visible children.
    pub fn key(&self, index: usize) -> Result<&str, RuntimeError> {
        let serial = *self.children.get(index).ok_or(LayoutError::InvalidChild)?;
        Ok(self.runtime.child_key(serial))
    }
    /// Reads the child's preferred parent-local origin for free positioning.
    /// Flow containers may ignore this preference.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Layout`] with [`LayoutError::InvalidChild`] for an index
    /// outside the visible children.
    pub fn position(&self, index: usize) -> Result<crate::Point, RuntimeError> {
        let serial = *self.children.get(index).ok_or(LayoutError::InvalidChild)?;
        Ok(self.runtime.child_position(serial))
    }
    /// Reads whether a visible child opts into the row's resolved content height.
    ///
    /// Custom horizontal containers may honor [`Component::fills_row_height`]
    /// with the same natural-then-stretched measurement policy as `Row`.
    /// The read-only query does not measure the child or schedule work.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Layout`] with [`LayoutError::InvalidChild`] for an
    /// index outside the visible children.
    pub fn fills_row_height(&self, index: usize) -> Result<bool, RuntimeError> {
        let serial = *self.children.get(index).ok_or(LayoutError::InvalidChild)?;
        Ok(self.runtime.child_fills_row_height(serial))
    }
    /// A child's growth weight from [`Element::with_grow`]: its share of spare
    /// main-axis space in a container that distributes it, `0` for none. A
    /// custom container that grows children reads it here.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Layout`] with [`LayoutError::InvalidChild`] for an
    /// index outside the visible children.
    pub fn grow(&self, index: usize) -> Result<u16, RuntimeError> {
        let serial = *self.children.get(index).ok_or(LayoutError::InvalidChild)?;
        Ok(self.runtime.child_grow(serial))
    }
    /// A child's column span from [`Element::with_column_span`], one by
    /// default. A custom container that places children in shared columns
    /// reads it here; the value is the child's own metadata, so a span
    /// wider than the container's columns is the container's to handle.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Layout`] with [`LayoutError::InvalidChild`] for an
    /// index outside the visible children.
    pub fn column_span(&self, index: usize) -> Result<std::num::NonZeroU16, RuntimeError> {
        let serial = *self.children.get(index).ok_or(LayoutError::InvalidChild)?;
        Ok(self.runtime.child_column_span(serial))
    }
    /// Reads a child's hard size limits.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Layout`] with [`LayoutError::InvalidChild`] for an index
    /// outside the visible children, and forwards the errors of the child's
    /// [`Component::measure_limits`].
    pub fn limits(&self, index: usize) -> Result<SizeLimits, RuntimeError> {
        let serial = *self.children.get(index).ok_or(LayoutError::InvalidChild)?;
        self.runtime.child_limits(serial)
    }
    /// Number of visible children, in presentation order.
    #[must_use]
    pub fn len(&self) -> usize {
        self.children.len()
    }
    /// Whether there are no visible children.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.children.is_empty()
    }
    /// Measures a child under available space, reusing one of the child's
    /// four most recent measurements at equal constraints, as
    /// [`Component::measure`] describes.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Layout`] with [`LayoutError::InvalidChild`] for an index
    /// outside the visible children, and forwards the errors of the child's
    /// [`Component::measure_limits`] and [`Component::measure`].
    pub fn measure(&self, index: usize, available: Constraints) -> Result<Size, RuntimeError> {
        let serial = *self.children.get(index).ok_or(LayoutError::InvalidChild)?;
        self.runtime.measure_node(serial, available)
    }
}

/// Assigns custom-container children rectangles relative to its content origin.
///
/// Every visible child must be placed exactly once. Rectangles may overflow;
/// runtime clips to ancestor allocations. State writes are forbidden. A returned
/// error leaves layout pending for retry; no partial layout is presented.
pub struct ArrangeContext<'a> {
    pub(crate) measure: MeasureContext<'a>,
    pub(crate) placements: Vec<Option<Rect>>,
    pub(crate) clips: Vec<Option<Rect>>,
    /// The fixed slot a child was placed into with
    /// [`ArrangeContext::place_fixed_slot`]: its fixed axis and that axis's
    /// extent, in this component's local pixels.
    pub(crate) slots: Vec<Option<(crate::Orientation, f32)>>,
}

/// Shows the number of visible children and the rectangles placed so far.
impl std::fmt::Debug for ArrangeContext<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ArrangeContext")
            .field("children", &self.measure.children.len())
            .field("placements", &self.placements)
            .finish_non_exhaustive()
    }
}
impl ArrangeContext<'_> {
    /// Borrows child measurement access, for algorithms shared with `measure`.
    #[must_use]
    pub fn measurement(&self) -> &MeasureContext<'_> {
        &self.measure
    }
    /// Number of visible children.
    #[must_use]
    pub fn len(&self) -> usize {
        self.measure.len()
    }
    /// Whether there are no visible children.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.measure.is_empty()
    }
    /// Measures a child, reusing one of the child's four most recent
    /// measurements at equal constraints, as [`Component::measure`] describes.
    ///
    /// # Errors
    /// As [`MeasureContext::measure`].
    pub fn measure(&self, index: usize, available: Constraints) -> Result<Size, RuntimeError> {
        self.measure.measure(index, available)
    }
    /// Measures child `index` again under the space this component's own
    /// [`Component::measure`] was last given, so the child's latest
    /// measurement is the one this component's measurement was computed from.
    /// That space is the constraints this component was last measured under,
    /// within its resolved size limits
    /// ([`Component::measure_limits`]), exactly
    /// as the runtime passes them to `measure`: a component with a maximum
    /// width refreshes its child at that width, not at the wider space its
    /// parent offered.
    ///
    /// It is for a component that forwards a child's measurement, whose
    /// [`Component::measure`] returns what `cx.measure(index, space)` gives
    /// for the child under the space it was offered, and that reports
    /// [`ValidationHints::fixed_height`](crate::ValidationHints::fixed_height).
    /// Development validation checks the child against the height it was last
    /// measured at. When the runtime answers this component's own measurement
    /// from its retained results, its `measure` is not called, so the child's
    /// latest measurement can be from other constraints, such as a column's
    /// previous width: a report of content too tall for the fixed height
    /// would then stay after the content fits, or be missed. Call it in
    /// [`Component::arrange`], before placing the child. A fixed-height
    /// component that measures its child in `arrange` with the constraints it
    /// gives, as a table cell does, needs no call; neither does a component
    /// that does not report `fixed_height`.
    ///
    /// The measurement reuses the child's retained result for those
    /// constraints when it has one. Before this component's first measurement
    /// it measures nothing. Development builds only: release builds keep no
    /// such record, and the call checks `index` and measures nothing.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::component::*;
    /// use pert_ui::prelude::*;
    ///
    /// /// Gives its one child exactly its own measurement and size, and asks
    /// /// that the child fit the height it is given.
    /// struct Band(Option<Element>);
    /// impl Component for Band {
    ///     fn take_children(&mut self) -> Vec<Element> {
    ///         self.0.take().into_iter().collect()
    ///     }
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
    ///         Ok(())
    ///     }
    ///     fn measure(&self, cx: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
    ///         cx.measure(0, space)
    ///     }
    ///     fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
    ///         cx.refresh_forwarded(0)?;
    ///         cx.place(0, Rect::from_size(size))
    ///     }
    ///     fn inspect(&self) -> ComponentDetails {
    ///         let mut details = ComponentDetails::default();
    ///         details.validation.fixed_height = true;
    ///         details
    ///     }
    /// }
    ///
    /// struct Fits;
    /// impl Component for Fits {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
    ///         Ok(())
    ///     }
    ///     fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
    ///         Ok(Size::new(40.0, 16.0)?)
    ///     }
    /// }
    ///
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.mount_tree(Element::new("band", Band(Some(Element::new("text", Fits)))))?;
    /// ui.flush(ui.now())?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Errors
    /// Returns [`RuntimeError::Layout`] with [`LayoutError::InvalidChild`] for
    /// an index outside the visible children, and in development builds
    /// forwards the errors of this component's [`Component::measure_limits`]
    /// and of [`MeasureContext::measure`].
    pub fn refresh_forwarded(&self, index: usize) -> Result<(), RuntimeError> {
        if index >= self.len() {
            return Err(LayoutError::InvalidChild.into());
        }
        #[cfg(debug_assertions)]
        if let Some(constraints) = self
            .measure
            .runtime
            .forwarded_constraints(self.measure.node)?
        {
            self.measure.measure(index, constraints)?;
        }
        Ok(())
    }
    /// Places a child with an explicit parent-local clipping boundary for its entire
    /// subtree, including overflowing flow containers. Useful for independent grid
    /// cells; the boundary is intersected with inherited viewport clipping.
    ///
    /// # Errors
    /// As [`Self::place`].
    pub fn place_clipped(
        &mut self,
        index: usize,
        bounds: Rect,
        clip: Rect,
    ) -> Result<(), RuntimeError> {
        self.place(index, bounds)?;
        self.clips[index] = Some(clip);
        Ok(())
    }
    /// Places a child into a slot that is fixed along `axis`, as
    /// [`Self::place_clipped`] does, and declares that the child must fit
    /// it, as a row of a fixed-extent list must.
    ///
    /// With [`Orientation::Vertical`](crate::Orientation::Vertical) the slot's
    /// height is fixed, as in a vertical list: the child is first measured at
    /// the slot's width with an unbounded height. With
    /// [`Orientation::Horizontal`](crate::Orientation::Horizontal) its width is
    /// fixed, as in a horizontal list: the child is measured at the slot's
    /// height with an unbounded width. The measurement goes through
    /// [`Self::measure`]: one more measurement request per call, answered from
    /// the child's retained results while equal constraints remain among them
    /// (a miss can measure its descendants again). The child is still placed
    /// in `slot`, whatever it measured.
    ///
    /// Development validation then reports a child that measured more than
    /// the slot along `axis`, as
    /// [`ValidationCode::ExceedsFixedHeight`](crate::ValidationCode::ExceedsFixedHeight)
    /// or [`ValidationCode::ExceedsFixedWidth`](crate::ValidationCode::ExceedsFixedWidth).
    /// A later placement of the child with [`Self::place`] or
    /// [`Self::place_clipped`] clears the declaration; an arrangement the
    /// runtime reuses, as when the component only moves, keeps it. This
    /// operation makes its measurement request in every build, release
    /// included; only the report is development-only.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::component::*;
    /// use pert_ui::prelude::*;
    ///
    /// /// Stacks its children in rows of 24 pixels, whatever they need.
    /// struct Rows(Vec<Element>);
    /// impl Component for Rows {
    ///     fn take_children(&mut self) -> Vec<Element> {
    ///         std::mem::take(&mut self.0)
    ///     }
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
    ///         Ok(())
    ///     }
    ///     fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
    ///         for index in 0..cx.len() {
    ///             let row = Rect::new(0.0, index as f32 * 24.0, size.width(), 24.0)?;
    ///             cx.place_fixed_slot(index, row, row, Orientation::Vertical)?;
    ///         }
    ///         Ok(())
    ///     }
    /// }
    ///
    /// struct Fits;
    /// impl Component for Fits {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
    ///         Ok(())
    ///     }
    ///     fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
    ///         Ok(Size::new(40.0, 16.0)?)
    ///     }
    /// }
    ///
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.mount_tree(Element::new("rows", Rows(vec![Fits.key("a")])))?;
    /// ui.flush(ui.now())?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Errors
    /// As [`Self::measure`] and [`Self::place`]; the child is not placed when
    /// its measurement fails.
    pub fn place_fixed_slot(
        &mut self,
        index: usize,
        slot: Rect,
        clip: Rect,
        axis: crate::Orientation,
    ) -> Result<(), RuntimeError> {
        if index >= self.len() {
            return Err(LayoutError::InvalidChild.into());
        }
        let (constraints, extent) = match axis {
            crate::Orientation::Vertical => {
                (Constraints::new(Some(slot.width()), None)?, slot.height())
            }
            crate::Orientation::Horizontal => {
                (Constraints::new(None, Some(slot.height()))?, slot.width())
            }
        };
        self.measure(index, constraints)?;
        self.place_clipped(index, slot, clip)?;
        self.slots[index] = Some((axis, extent));
        Ok(())
    }
    /// Whether the runtime applied this component's latest child request, as
    /// [`UpdateContext::children_adopted`](crate::UpdateContext::children_adopted) reports it, so an arrangement can
    /// leave out children its latest request did not describe. Reading it
    /// neither subscribes nor schedules anything.
    pub fn children_adopted(&self) -> bool {
        self.measure.node.children_adopted()
    }
    /// Requests one more update of this component after the current layout pass.
    ///
    /// Use it for retained decisions that depend on the final allocation, such as
    /// collapsing toolbar groups into an overflow surface: record the layout-derived
    /// state in interior-mutable fields, request the update, and apply it in
    /// `Component::update` by changing `child_visible` results and requesting
    /// layout. The runtime runs another update wave and layout inside the same
    /// flush, so the presented frame already reflects the applied state. The
    /// component must converge: a flush is limited to `Runtime::MAX_FLUSH_WAVES`
    /// waves and then fails with `RuntimeError::UpdateLimit`. Nothing is scheduled
    /// once the state settles; this is not a timer.
    pub fn request_update(&self) {
        self.measure.node.invalidate(crate::Invalidation::Paint);
    }
    /// Anchors this component's tooltip help to a part of itself: `anchor`,
    /// in the component's local pixels, takes the place of the component's
    /// whole bounds when the runtime chooses the side of a child surface of
    /// [`SurfaceKind::Tooltip`](crate::SurfaceKind::Tooltip) and keeps the
    /// gap from it.
    ///
    /// It is for a component that paints several parts itself and shows help
    /// for one of them at a time, such as a row of icon buttons: without the
    /// call, help centers on the whole row. The anchor holds for this
    /// arrangement only, so a component that declares one calls this in every
    /// [`Component::arrange`], and invalidates layout when the part its help
    /// describes changes. It applies to every tooltip surface the component
    /// owns and to nothing else; the placement of the help child itself is
    /// still required and still ignored for position, as for any tooltip
    /// surface. The anchor is not clamped to the component: a part scrolled
    /// out of it anchors help where the part would be.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::component::*;
    /// use pert_ui::prelude::*;
    /// use std::time::Duration;
    ///
    /// /// Two painted halves; its help, always shown here, names the right one.
    /// struct Halves(Option<Element>);
    /// impl Component for Halves {
    ///     fn take_children(&mut self) -> Vec<Element> {
    ///         self.0.take().into_iter().collect()
    ///     }
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
    ///         Ok(())
    ///     }
    ///     fn child_surface(&self, _: &str) -> Option<SurfaceKind> {
    ///         Some(SurfaceKind::Tooltip)
    ///     }
    ///     fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
    ///         Ok(Size::new(200.0, 20.0)?)
    ///     }
    ///     fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
    ///         let half = size.width() / 2.0;
    ///         cx.set_help_anchor(Rect::new(half, 0.0, half, size.height())?);
    ///         // Only the help's size counts; the runtime moves it to its side.
    ///         let help = cx.measure(0, Constraints::new(None, None)?)?;
    ///         cx.place(0, Rect::new(0.0, 0.0, help.width(), help.height())?)
    ///     }
    /// }
    ///
    /// struct Tip;
    /// impl Component for Tip {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    ///     fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
    ///         Ok(Size::new(40.0, 16.0)?)
    ///     }
    /// }
    /// struct Offset;
    /// impl Component for Offset {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    ///     fn arrange(&self, cx: &mut ArrangeContext<'_>, _: Size) -> Result<(), RuntimeError> {
    ///         cx.place(0, Rect::new(0.0, 60.0, 200.0, 20.0)?)
    ///     }
    /// }
    ///
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.set_viewport(Viewport::new(400.0, 300.0, 1.0)?)?;
    /// let help = Element::new("help", Tip);
    /// let owner = Element::new("halves", Halves(Some(help)));
    /// let page = ui.mount_tree(Element::new("page", Offset).children([owner]))?;
    /// ui.flush(Duration::ZERO)?;
    /// let owner = ui.children(&page)?[0].clone();
    /// let help = ui.bounds(&ui.children(&owner)?[0])?.unwrap();
    /// let owner = ui.bounds(&owner)?.unwrap();
    /// // Centered above the right half, not above the whole component.
    /// let center = help.x() + help.width() / 2.0;
    /// assert_eq!(center, owner.x() + 150.0);
    /// assert!(help.y() + help.height() <= owner.y());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn set_help_anchor(&mut self, anchor: Rect) {
        self.measure.node.help_anchor.set(Some(anchor));
    }
    /// Places a child once.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Layout`] with [`LayoutError::InvalidChild`] for an index
    /// outside the visible children or a child placed before.
    pub fn place(&mut self, index: usize, rect: Rect) -> Result<(), RuntimeError> {
        let slot = self
            .placements
            .get_mut(index)
            .ok_or(LayoutError::InvalidChild)?;
        if slot.is_some() {
            return Err(LayoutError::InvalidChild.into());
        }
        *slot = Some(rect);
        Ok(())
    }
}
