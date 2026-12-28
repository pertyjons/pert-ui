//! Component descriptions a parent mounts.

use crate::{Component, RuntimeError};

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

/// Owned keyed description used by [`Runtime::mount_tree`](crate::Runtime::mount_tree).
///
/// Descriptions are constructed on the UI thread at mount/structural-update time,
/// never per frame. Sibling keys must be nonempty and unique. A description owns
/// its component and children; mounting establishes runtime identity separately.
#[must_use]
pub struct Element {
    pub(crate) key: String,
    pub(crate) addressing: Addressing,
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
    pub(crate) pass_through: bool,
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
            exposed_part: None,
            label: None,
            rich_label: None,
            label_source: None,
            label_leading: None,
            detachable: crate::Permission::allowed(),
            searchable: true,
            pass_through: false,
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
    /// read an application binding gives no label, while a library text
    /// ([`UiSettings::library_text`](crate::UiSettings::library_text)) gives
    /// the installed table's; a mounted child described again with the same
    /// binding keeps the text already read. A binding from another runtime fails the parent's update with
    /// [`RuntimeError::ForeignRuntime`](crate::RuntimeError::ForeignRuntime).
    ///
    /// The label also names the component in inspection when the component
    /// reports [`Semantics`](crate::Semantics) without a name of its own, so a
    /// control that has no visible label, such as a search field or a list, can
    /// still be named where it is described. A name the component reports
    /// itself always wins, and a blank label names nothing. On a composite
    /// without semantics of its own, the label names its unnamed structural
    /// control even when the composite itself is [structural](Self::structural).
    /// A text field, a number field, a search field, an inline text or a select is
    /// named this way where its label is drawn elsewhere or not at all.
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
        // A binding has no text until it is read, but a library text knows
        // the installed table's, which hidden content is searched by.
        let content = Some(source.initial_content())
            .filter(|content| !source.is_bound() || !content.plain_text().is_empty());
        self.label = content.as_ref().map(crate::RichText::plain_text);
        self.rich_label = content.filter(|content| content.as_plain().is_none());
        self.label_source = source.is_bound().then_some(source);
        self
    }
    /// The bound label given to [`Self::with_label`], or `None` for fixed or
    /// absent label metadata. A container that checks its children's labels
    /// when it is described accepts a bound label there and checks the text
    /// when it is read.
    #[must_use]
    pub fn label_source(&self) -> Option<&crate::TextSource> {
        self.label_source.as_ref()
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
    /// Controls whether pointer hit testing skips this element's own body.
    ///
    /// `false`, the default, lets [`Component::hit_test`] decide whether a
    /// point inside the element's bounds hits its body. Setting `true` skips
    /// body hit testing for this element before calling `Component::hit_test`,
    /// so clicks and hovers fall through empty areas to lower siblings or to an
    /// underlying host surface while children and foreground controls remain
    /// independently hit-tested.
    ///
    /// Changing this property on redescription refreshes hover for a stationary
    /// pointer on the next flush without forcing a full layout pass.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{Component, Element, Point, Runtime, RuntimeError, UpdateContext, Viewport};
    /// use pert_ui::host::HostIntegration;
    /// use std::time::Duration;
    ///
    /// struct Overlay;
    /// impl Component for Overlay {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    /// }
    ///
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.set_viewport(Viewport::new(100.0, 100.0, 1.0)?)?;
    /// ui.mount_tree(Element::new("overlay", Overlay).with_pass_through(true))?;
    /// ui.flush(Duration::ZERO)?;
    /// assert!(!ui.pointer_hits_ui(Point::new(50.0, 50.0)?));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn with_pass_through(mut self, pass_through: bool) -> Self {
        self.pass_through = pass_through;
        self
    }
    /// Whether pointer hit testing skips this element's own body; false by default.
    #[must_use]
    pub fn pass_through(&self) -> bool {
        self.pass_through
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
    /// with [`MeasureContext::grow`](crate::MeasureContext::grow). Reconciliation updates it without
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
    /// [`MeasureContext::column_span`](crate::MeasureContext::column_span).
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
    /// `None` for an application's binding, which the runtime reads after
    /// mounting. A library text gives the text it shows until then.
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
        self.addressing = Addressing::Structural {
            collision_slot: false,
        };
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
        self.addressing = Addressing::Structural {
            collision_slot: true,
        };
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
    Structural {
        /// Whether the wrapper's key tells apart two components that would
        /// otherwise have one workspace path.
        collision_slot: bool,
    },
    /// Contributes `name` for itself and its descendants.
    Slot(String),
    /// Contributes `name` for itself only.
    Part(String),
}
impl Addressing {
    pub(crate) const fn is_structural(&self) -> bool {
        matches!(self, Self::Structural { .. })
    }
}
