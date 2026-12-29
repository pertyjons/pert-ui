//! What a component means to a person and to tools.

/// What kind of thing a component is to a person or a tool, independent of how
/// it is drawn.
///
/// The vocabulary is general user-interface structure, with no application
/// meaning. It is deliberately close to what platform accessibility
/// interfaces expect, so that a later adapter maps roles instead of guessing
/// them from drawing, but no such adapter or platform dependency exists yet.
/// Layout-only containers report no semantics at all rather than a generic role.
///
/// With the `serde` feature it implements `Serialize` and `Deserialize`.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Deserialize, serde::Serialize))]
pub enum SemanticRole {
    /// Static text.
    Label,
    /// An action that runs when activated.
    Button,
    /// Navigation to another place, such as a section of the application,
    /// that happens when activated.
    Link,
    /// A two-state box that is checked or not.
    Checkbox,
    /// A two-state on/off switch.
    Switch,
    /// Mutually exclusive options presented as a list of radio buttons.
    RadioGroup,
    /// Mutually exclusive options presented as joined segments.
    SegmentedChoice,
    /// A numeric value adjusted along a track.
    Slider,
    /// A numeric value edited as text.
    NumberInput,
    /// A single line of editable text.
    TextInput,
    /// A single line of editable text that is a query, typically filtering
    /// results presented beside it.
    SearchInput,
    /// Several lines of editable text.
    MultilineTextInput,
    /// A value presented for reading only.
    Readout,
    /// How far a task has come, or that it is running or how it ended.
    ProgressIndicator,
    /// A closed control that opens a list of options.
    ComboBox,
    /// A list from which one option is chosen.
    ListBox,
    /// A control or surface offering commands.
    Menu,
    /// A row of titles, each opening a menu of an application's commands.
    MenuBar,
    /// A strip of titles selecting which view is shown.
    TabList,
    /// The content belonging to one tab or other retained view.
    View,
    /// Related content under an optional heading.
    Group,
    /// One control together with its label, help text and status.
    Field,
    /// A viewport over content larger than itself.
    ScrollArea,
    /// A sequence of items, possibly mounted only in part.
    List,
    /// An expandable hierarchy of items, possibly mounted only in part.
    Tree,
    /// Rows of cells under column headers, possibly mounted only in part.
    Table,
    /// One cell of a table row, named by its column.
    Cell,
    /// A row of commands and compact controls.
    Toolbar,
    /// A surface that holds a task until it is answered or dismissed.
    Dialog,
    /// A dialog that interrupts to confirm or report something.
    AlertDialog,
    /// Persistent feedback in the ordinary layout.
    Alert,
    /// A stack of transient notifications.
    Notifications,
    /// Delayed help for another component, or the readout of a drag. The
    /// `Tooltip` widget reports it for itself around its anchor, also while it is
    /// closed, which [`Semantics::expanded`] tells; the [`Self::Label`] inside it
    /// draws the text. The help that other controls show reports it for the text,
    /// which is visible only while the help shows. Both have the text as their
    /// name while it shows.
    Tooltip,
    /// An anchored surface with arbitrary content.
    Popover,
    /// A movable window inside the application view.
    Window,
    /// A boundary that resizes the two regions beside it.
    Splitter,
    /// A fixed visual separator.
    Separator,
    /// A picture; its name is the text alternative for a person who cannot see
    /// it, and a purely decorative image has none.
    Image,
}

/// The content of an editable or stateful control, in a typed form a tool can
/// compare.
///
/// Static text is not a value: a `Label` reports its text as
/// its [`Semantics`] `name` and has no value. Text is what a reader sees,
/// already formatted and localized by whoever supplied it. Numbers are
/// canonical values in the component's own domain, not normalized positions
/// and not display strings.
///
/// A value made of several numbers, such as a color or a point, has no variant
/// of its own: report [`Self::Text`] presenting the whole value and one
/// [`InspectValue::Number`](crate::InspectValue::Number) property per component in
/// [`ComponentDetails::properties`](crate::ComponentDetails::properties), as `ColorPicker`
/// reports its hex text with `hue`, `saturation`, `value` and `alpha`.
///
/// With the `serde` feature it implements `Serialize` and `Deserialize`.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
#[cfg_attr(
    feature = "serde",
    derive(serde::Deserialize, serde::Serialize),
    serde(deny_unknown_fields)
)]
pub enum SemanticValue {
    /// An editable control's text, or a stateful control's content presented
    /// as text.
    Text(String),
    /// A two-state value.
    Bool(bool),
    /// A number with the bounds of its domain where they are known.
    Number {
        /// The current canonical value.
        #[cfg_attr(feature = "serde", serde(with = "crate::serde_float"))]
        value: f64,
        /// The lowest accepted value, if bounded below.
        #[cfg_attr(feature = "serde", serde(default, with = "crate::serde_float"))]
        minimum: Option<f64>,
        /// The highest accepted value, if bounded above.
        #[cfg_attr(feature = "serde", serde(default, with = "crate::serde_float"))]
        maximum: Option<f64>,
    },
    /// One of several options.
    Choice {
        /// Position of the chosen option, absent when the bound value matches none.
        selected: Option<usize>,
        /// How many options are offered.
        count: usize,
        /// The chosen option's presented label, when one is chosen.
        label: Option<String>,
        /// The heading of the group the chosen option is presented under, as
        /// its item's [`SemanticItem::group`]; absent when nothing is chosen,
        /// the option is outside a group or the control shows no groups. A
        /// dropdown shows the two as "LFO 1 › Out", so a reader tells options
        /// with the same label apart by their groups. Schema 23 added this
        /// field.
        #[cfg_attr(feature = "serde", serde(default))]
        group: Option<String>,
    },
}

/// Something a person can currently do to a component.
///
/// Actions describe what the component offers right now; a disabled or read-only
/// component offers fewer. Inspection is read-only, so listing an action does not
/// provide a way to invoke it: tools drive components through the same input the
/// runtime accepts from a host.
///
/// With the `serde` feature it implements `Serialize` and `Deserialize`.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Deserialize, serde::Serialize))]
pub enum SemanticAction {
    /// Run the component's action.
    Activate,
    /// Flip a two-state value.
    Toggle,
    /// Replace the value, for example by typing.
    SetValue,
    /// Step the value up.
    Increment,
    /// Step the value down.
    Decrement,
    /// Choose one of the offered options.
    Select,
    /// Open the component's surface or content.
    Expand,
    /// Close the component's surface or content.
    Collapse,
    /// Dismiss the component.
    Dismiss,
    /// Change which part of the content is in view.
    Scroll,
    /// Change the component's extent.
    Resize,
    /// Change the component's position.
    Move,
}

/// One row of a component that presents several choices or commands itself,
/// such as an option, a menu command or a tab title.
///
/// Rows of this kind are drawn by one component and are not components, so they
/// have no identity or focus of their own; their order is their presentation
/// order. A component may give each its rectangle
/// ([`local_bounds`](Self::local_bounds)), which an inspection reports in window
/// coordinates as [`bounds`](Self::bounds); a component gives bounds only where
/// it reports them, and among the built-in components a
/// `Table`'s column titles, `Tabs`' titles,
/// open menu rows, the `Select` list's options, the options
/// of an open `MultiSelect` popup and the results of an
/// open `QuickPick`, a
/// `ToastHost`'s toasts, an
/// `Accordion`'s headers, the options of a
/// `RadioGroup`, `SegmentedControl`
/// or `InlineChoice` and a tool-window stripe's
/// buttons do. Offscreen rows have no bounds;
/// menu separator bands are not items. A ComboBox's option descriptions, such
/// as those of a Select's or a MultiSelect's trigger, carry no list geometry,
/// open or closed. Inspection does not scroll. A component whose rows are real
/// child components reports none and lets the children describe themselves,
/// except a `VirtualList` that
/// reports its rows as items, as the
/// MultiSelect and QuickPick lists do: its items carry the rectangles where it
/// placed its rows, and the rows still describe themselves.
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::{Rect, SemanticAction, SemanticItem, SemanticRole, Semantics};
/// let semantics = Semantics::new(SemanticRole::Menu).items([
///     SemanticItem::new("Copy")
///         .action(SemanticAction::Activate)
///         .local_bounds(Rect::new(0.0, 0.0, 120.0, 24.0)?),
///     SemanticItem::new("Paste").disabled(true).action(SemanticAction::Activate),
/// ]);
/// assert_eq!(semantics.items[0].actions, [SemanticAction::Activate]);
/// assert!(semantics.items[1].disabled && semantics.items[1].actions.is_empty());
/// // Window bounds are the runtime's to fill when it inspects the component.
/// assert_eq!(semantics.items[0].bounds, None);
/// # Ok::<(), pert_ui::GeometryError>(())
/// ```
///
/// With the `serde` feature it implements `Serialize` and `Deserialize`.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
#[cfg_attr(
    feature = "serde",
    derive(serde::Deserialize, serde::Serialize),
    serde(deny_unknown_fields)
)]
pub struct SemanticItem {
    /// The row's presented name; absent when it has none, never empty.
    pub name: Option<String>,
    /// Help describing this item while browsing. Empty text is absent in inspections.
    #[cfg_attr(feature = "serde", serde(default))]
    pub description: Option<String>,
    /// The heading of the group the row is presented under, such as a
    /// `ChoiceGroup`'s label; absent for a row outside a
    /// group. Empty text is absent in inspections. The row's name stays its own
    /// label; a chosen row's group is also in
    /// [`SemanticValue::Choice`]'s `group`. Schema 22 added this field.
    #[cfg_attr(feature = "serde", serde(default))]
    pub group: Option<String>,
    /// Whether this row is the chosen or highlighted one.
    pub selected: bool,
    /// Whether this row cannot be acted on. A disabled row offers no actions.
    pub disabled: bool,
    /// Whether the row's own content, such as a submenu, is open; absent when
    /// the row has none.
    pub expanded: Option<bool>,
    /// Whether a setting row, such as a checkable or exclusive menu command, is
    /// on; absent for a row that is not a setting.
    pub checked: Option<bool>,
    /// The keyboard shortcut the row presents, in the running platform's
    /// convention; absent when it shows none.
    pub shortcut: Option<String>,
    /// What can currently be done to this row, sorted and without duplicates.
    pub actions: Vec<SemanticAction>,
    /// The visible part of the row, `[x, y, width, height]` in the logical
    /// pixels of the component's window
    /// ([`ComponentInspection::window`](crate::ComponentInspection::window)), the coordinates of
    /// [`BoxModelInspection::border_box`](crate::BoxModelInspection::border_box).
    ///
    /// The runtime fills it when an inspection describes the component with
    /// semantics ([`Runtime::inspect`](crate::Runtime::inspect),
    /// [`Runtime::inspect_with`](crate::Runtime::inspect_with), and
    /// [`Runtime::query`](crate::Runtime::query) at
    /// [`Detail::Semantics`](crate::Detail::Semantics) or
    /// [`Detail::Full`](crate::Detail::Full)), from the rectangle the
    /// component gave with [`local_bounds`](Self::local_bounds): moved by the
    /// component's committed border-box origin, scaled by its
    /// [`ComponentInspection::view_scale`](crate::ComponentInspection::view_scale) and intersected with its committed
    /// clip ([`ValidationHints::clip`](crate::ValidationHints::clip)), the
    /// values the same record reports. It therefore follows view scaling,
    /// ancestor clipping, promoted surfaces and detached windows as the
    /// component's own geometry does.
    ///
    /// It is absent, never a guess, when the component gave the row no
    /// rectangle; before the component's first layout; while its committed
    /// geometry is from another window than the one it is now in (after a
    /// detach or redock, until that window's layout succeeds); while it is
    /// not presented (hidden, its window hidden, or clipped away entirely),
    /// although its border box keeps its last bounds; when the visible part
    /// is empty, as for a row scrolled or clipped out of view; and after a
    /// failed layout that arranged the component, until a layout succeeds.
    /// A change not yet laid out shows here as late as it shows in the
    /// border box; state the component changes outside layout, such as a
    /// scroll offset, shows at once.
    ///
    /// A value a component assigns here directly is replaced: an inspection
    /// carries window bounds only. Schema 16 added this field.
    #[cfg_attr(feature = "serde", serde(default, with = "crate::serde_float"))]
    pub bounds: Option<[f32; 4]>,
    /// The rectangle `local_bounds` gave, in the reporting component's local
    /// coordinates; the runtime transforms it into `bounds` and clears it.
    #[cfg_attr(feature = "serde", serde(skip))]
    local: Option<crate::Rect>,
}
impl SemanticItem {
    /// Creates an enabled, unselected row; empty text leaves the name absent.
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: not_empty(name.into()),
            description: None,
            group: None,
            selected: false,
            disabled: false,
            expanded: None,
            checked: None,
            shortcut: None,
            actions: Vec::new(),
            bounds: None,
            local: None,
        }
    }
    /// Gives the row a rectangle in the reporting component's own local
    /// coordinates: the origin at its top-left, in local logical pixels, the
    /// space its [`paint`](crate::Component::paint) draws in and
    /// [`EventContext::to_local`](crate::EventContext::to_local) maps a pointer
    /// position to.
    ///
    /// The rectangle is the one the component's painting and pointer handling
    /// use for the row now: computed from the geometry its last `arrange`
    /// retained and from state it changes outside layout that its painting
    /// and hit testing read, such as a scroll offset. The runtime transforms
    /// it into window coordinates and cuts it to the component's visible part
    /// when it inspects the component, as [`bounds`](Self::bounds) describes;
    /// a row without one has no bounds.
    ///
    /// A custom segmented control reporting both segments, mounted at an
    /// offset, reads their window bounds through the test driver:
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::component::*;
    /// use pert_ui::prelude::*;
    /// use pert_ui::testing::*;
    /// use pert_ui::GeometryError;
    ///
    /// /// Two segments side by side, each half of the control.
    /// struct Segments;
    /// impl Component for Segments {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
    ///         Ok(())
    ///     }
    ///     fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
    ///         Ok(Size::new(200.0, 30.0)?)
    ///     }
    ///     fn inspect(&self) -> ComponentDetails {
    ///         let segment = |name: &str, x: f32| {
    ///             Ok::<_, GeometryError>(SemanticItem::new(name)
    ///                 .action(SemanticAction::Select)
    ///                 .local_bounds(Rect::new(x, 0.0, 100.0, 30.0)?))
    ///         };
    ///         let items = [segment("Day", 0.0), segment("Week", 100.0)];
    ///         ComponentDetails {
    ///             semantics: Some(Semantics::new(SemanticRole::Group)
    ///                 .items(items.into_iter().filter_map(Result::ok))),
    ///             ..ComponentDetails::default()
    ///         }
    ///     }
    /// }
    ///
    /// # struct OffsetHost(Vec<Element>);
    /// # impl Component for OffsetHost {
    /// #     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    /// #     fn take_children(&mut self) -> Vec<Element> { std::mem::take(&mut self.0) }
    /// #     fn arrange(&self, cx: &mut ArrangeContext<'_>, _: Size) -> Result<(), RuntimeError> {
    /// #         cx.place(0, Rect::new(0.0, 24.0, 200.0, 30.0)?)
    /// #     }
    /// # }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.set_viewport(Viewport::new(400.0, 200.0, 1.0)?)?;
    /// let root = ui.mount_tree(Element::new(
    ///     "page",
    ///     OffsetHost(vec![Element::new("segments", Segments)]),
    /// ))?;
    /// let mut driver = Driver::new(&mut ui);
    /// driver.settle()?;
    /// let segments = driver.find(&root, &["segments"])?;
    /// let [x, y, ..] = driver.runtime().bounds(&segments)?.ok_or("laid out")?.values();
    /// let items = driver.semantics(&segments)?.items;
    /// assert_eq!(items[0].bounds, Some([x, y, 100.0, 30.0]));
    /// assert_eq!(items[1].bounds, Some([x + 100.0, y, 100.0, 30.0]));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn local_bounds(mut self, rect: crate::Rect) -> Self {
        self.local = Some(rect);
        self
    }
    /// Takes the local rectangle [`Self::local_bounds`] gave, leaving none, and
    /// clears any window bounds assigned directly.
    pub fn take_local(&mut self) -> Option<crate::Rect> {
        self.bounds = None;
        self.local.take()
    }
    /// Marks the row as the chosen or highlighted one.
    #[must_use]
    pub const fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
    /// Marks the row as unavailable, which withdraws its actions, including any
    /// offered afterwards. A later `disabled(false)` does not restore the
    /// withdrawn actions; only actions offered after it apply.
    #[must_use]
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        normalize_actions(&mut self.actions, disabled);
        self
    }
    /// Reports whether the row's own content is open.
    #[must_use]
    pub const fn expanded(mut self, expanded: bool) -> Self {
        self.expanded = Some(expanded);
        self
    }
    /// Reports the on/off state of a setting row.
    #[must_use]
    pub const fn checked(mut self, checked: bool) -> Self {
        self.checked = Some(checked);
        self
    }
    /// Reports the keyboard shortcut the row presents; empty text leaves it absent.
    #[must_use]
    pub fn shortcut(mut self, shortcut: impl Into<String>) -> Self {
        self.shortcut = not_empty(shortcut.into());
        self
    }
    /// Restores the documented invariants the builders keep, for a row whose
    /// public fields were assigned directly: a non-empty name, and sorted,
    /// distinct actions, none while disabled.
    pub(crate) fn normalize(&mut self) {
        for text in [
            &mut self.name,
            &mut self.description,
            &mut self.group,
            &mut self.shortcut,
        ] {
            *text = text.take().and_then(not_empty);
        }
        normalize_actions(&mut self.actions, self.disabled);
    }
    /// Offers one action while the row is not disabled, keeping the list sorted
    /// and free of duplicates.
    #[must_use]
    pub fn action(mut self, action: SemanticAction) -> Self {
        if !self.disabled {
            self.actions.push(action);
        }
        normalize_actions(&mut self.actions, self.disabled);
        self
    }
}

/// A component's typed meaning: role, name, value, state and offered actions.
///
/// This is the contract a future accessibility adapter, an inspector and
/// automated tests share, so none of them has to interpret the free-form
/// [`ComponentDetails::properties`](crate::ComponentDetails::properties). Every built-in control reports it from its
/// retained state, and a custom component does the same from
/// [`Component::inspect`](crate::Component::inspect):
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::{ComponentDetails, SemanticAction, SemanticRole, SemanticValue, Semantics};
/// let details = ComponentDetails {
///     semantics: Some(
///         Semantics::new(SemanticRole::Switch)
///             .name("Metronome")
///             .value(SemanticValue::Bool(true))
///             .action(SemanticAction::Toggle),
///     ),
///     ..ComponentDetails::default()
/// };
/// let semantics = details.semantics.as_ref().unwrap();
/// assert_eq!(semantics.name.as_deref(), Some("Metronome"));
/// assert_eq!(semantics.actions, [SemanticAction::Toggle]);
/// ```
///
/// Everything is an owned observation captured on the UI thread. Absent means
/// not known or not applicable, never an empty placeholder. An actual empty
/// editable value is present as Text(String::new()); it is not absent. Reporting semantics
/// schedules nothing and is evaluated only when a snapshot is captured.
///
/// The builders keep the invariants the fields document. A component may also
/// assign the public fields directly; the snapshot then restores them: an
/// empty name or description becomes absent, a [warning](Self::warning) mark
/// without a description is dropped, a [protected](Self::protected)
/// value is withdrawn, and actions are sorted, distinct and absent while
/// disabled, for the component and each of its [`SemanticItem`] rows.
///
/// With the `serde` feature it implements `Serialize` and `Deserialize`.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
#[cfg_attr(
    feature = "serde",
    derive(serde::Deserialize, serde::Serialize),
    serde(deny_unknown_fields)
)]
pub struct Semantics {
    /// What kind of thing this is.
    pub role: SemanticRole,
    /// The short name a person would call it by, such as a button's text or a
    /// field's label. A component without a name of its own may receive one from
    /// an enclosing [`SemanticRole::Field`]; see
    /// [`ComponentInspection::labelled_by`](crate::ComponentInspection::labelled_by).
    pub name: Option<String>,
    /// Longer supporting text, such as help text or a status message.
    pub description: Option<String>,
    /// The content of an editable or stateful control: a field's text, a
    /// toggle's state, a slider's number, a chooser's selection. Static text,
    /// such as a `Label`'s, is the `name` and leaves the value
    /// absent. An ordinary empty text editor reports
    /// Some(SemanticValue::Text(String::new())); an absent value is not an empty
    /// editor. A protected editor deliberately withdraws its value instead.
    pub value: Option<SemanticValue>,
    /// What can currently be done to it, sorted and without duplicates.
    pub actions: Vec<SemanticAction>,
    /// The rows this component presents itself, in presentation order; empty
    /// when it has none or when its rows are child components. Rows have no
    /// identity or focus of their own; a component may give each its
    /// rectangle ([`SemanticItem::local_bounds`]), which an inspection reports
    /// in window coordinates as [`SemanticItem::bounds`].
    pub items: Vec<SemanticItem>,
    /// Whether interaction is unavailable. A disabled component offers no actions.
    pub disabled: bool,
    /// Whether the value can be read and selected but not changed.
    pub read_only: bool,
    /// Whether the application or the component reports the content as not
    /// acceptable, such as a field in error or an unparsable draft.
    pub invalid: bool,
    /// Whether the [description](Self::description) is a warning: the
    /// content is acceptable but needs attention, as a `Field`
    /// with a warning status reports. It marks the description, so it is
    /// false while the description is absent. Schema 15 added this field.
    pub warning: bool,
    /// Whether an owned surface or content is open; absent when there is none.
    pub expanded: Option<bool>,
    /// Whether the application requires a value, such as a mandatory form
    /// field. It is presentation only: the component reports it and never
    /// enforces it by itself. Schema 13 added this field.
    pub required: bool,
    /// Whether the value is secret, such as a password: [`Self::value`] is
    /// then absent, and search, history and other tooling built on semantics
    /// must not read or record the content. Schema 13 added this field.
    pub protected: bool,
    /// Whether this component describes its immediate children: a child with no
    /// name of its own receives this name, and every child that reports semantics
    /// receives this invalid state and this description, with its
    /// [warning](Self::warning) mark. A child's own description, such as an
    /// editor's unsaved-draft note, is kept while this component's
    /// description is ordinary text, such as help; while this component is
    /// [invalid](Self::invalid) or its description is a
    /// [warning](Self::warning), its description is the error or the warning
    /// and replaces the child's. A [`SemanticRole::Field`] sets it, which is
    /// how a wrapped control is named and how its error or warning reaches
    /// the control.
    pub names_children: bool,
    /// Whether this component provides delayed tooltip help: for itself when
    /// its role is not [`SemanticRole::Tooltip`] (as `InlineToggle`,
    /// `InlineChoice` and a tool-window stripe do), or for its wrapped anchor
    /// when its role is [`SemanticRole::Tooltip`] (as `Tooltip` does). The
    /// runtime resolves this into
    /// [`ComponentInspection::help_owner`](crate::ComponentInspection::help_owner).
    /// Schema 27 added this field.
    pub provides_help: bool,
    /// The name of [`Self::default_name`]. Inspection moves it to `name` or
    /// drops it, so a snapshot never holds it.
    #[cfg_attr(feature = "serde", serde(skip))]
    default_name: Option<String>,
}
impl Semantics {
    /// Creates semantics with a role and nothing else known.
    #[must_use]
    pub const fn new(role: SemanticRole) -> Self {
        Self {
            role,
            name: None,
            description: None,
            value: None,
            actions: Vec::new(),
            items: Vec::new(),
            disabled: false,
            read_only: false,
            invalid: false,
            warning: false,
            expanded: None,
            required: false,
            protected: false,
            names_children: false,
            provides_help: false,
            default_name: None,
        }
    }
    /// Replaces the role, for an owner that presents another component's
    /// semantics as its own kind of thing.
    #[must_use]
    pub const fn role(mut self, role: SemanticRole) -> Self {
        self.role = role;
        self
    }
    /// Sets the name; empty text leaves it absent.
    #[must_use]
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = not_empty(name.into());
        self
    }
    /// Sets the name to use when nobody has chosen one, such as "Color picker";
    /// empty text leaves it absent. A component that has a name for itself
    /// reports it here, and one from the application with [`Self::name`], which
    /// an element's label does not replace.
    ///
    /// Inspection and content search name the component by the first of these
    /// that there is: its [`name`](field@Self::name), its element's label
    /// ([`Element::with_label`](crate::Element::with_label)), the name of a
    /// parent that [names its children](field@Self::names_children), such as a
    /// `Field`, and this default. The default names the component alone and not
    /// its children. It is no field of the serialized form.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{
    ///     Component, ComponentDetails, Element, Runtime, RuntimeError, SemanticRole, Semantics,
    ///     UpdateContext,
    /// };
    /// struct Clock;
    /// impl Component for Clock {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    ///     fn inspect(&self) -> ComponentDetails {
    ///         let semantics = Semantics::new(SemanticRole::Readout).default_name("Clock");
    ///         ComponentDetails {
    ///             semantics: Some(semantics),
    ///             ..ComponentDetails::default()
    ///         }
    ///     }
    /// }
    /// let name = |clock: Element| -> Result<Option<String>, RuntimeError> {
    ///     let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    ///     ui.mount_tree(clock)?;
    ///     let clock = ui.inspect().components.swap_remove(0);
    ///     Ok(clock.details.semantics.and_then(|semantics| semantics.name))
    /// };
    /// assert_eq!(name(Element::new("clock", Clock))?.as_deref(), Some("Clock"));
    /// let labeled = Element::new("clock", Clock).with_label("Time in Tokyo");
    /// assert_eq!(name(labeled)?.as_deref(), Some("Time in Tokyo"));
    /// # Ok::<(), RuntimeError>(())
    /// ```
    #[must_use]
    pub fn default_name(mut self, name: impl Into<String>) -> Self {
        self.default_name = not_empty(name.into());
        self
    }
    /// Takes the default name out, for when nothing else names the component.
    pub(crate) fn take_default_name(&mut self) -> Option<String> {
        self.default_name.take()
    }
    /// Sets the description; empty text leaves it absent.
    #[must_use]
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = not_empty(description.into());
        self
    }
    /// Sets the `value` field, the content of an editable or stateful control;
    /// static text is the name instead. A [protected](Self::protected) value
    /// stays absent.
    ///
    /// Which content an editor reports while an edit is pending is the
    /// editor's rule, stated on its page: a text editor such as
    /// `TextField` reports its current text, the draft,
    /// while `IntegerInput` and
    /// `DecimalInput` report the saved number and keep
    /// the draft in their `text` property
    /// (inspection).
    #[must_use]
    pub fn value(mut self, value: SemanticValue) -> Self {
        if !self.protected {
            self.value = Some(value);
        }
        self
    }
    /// Offers one action while not disabled, keeping the list sorted and free
    /// of duplicates. A disabled control offers no actions, whichever of this
    /// and [`Self::disabled`] is called first.
    #[must_use]
    pub fn action(mut self, action: SemanticAction) -> Self {
        if !self.disabled {
            self.actions.push(action);
        }
        normalize_actions(&mut self.actions, self.disabled);
        self
    }
    /// Offers several actions while not disabled, appending them to those
    /// offered earlier as [`Self::action`] does.
    #[must_use]
    pub fn actions(self, actions: impl IntoIterator<Item = SemanticAction>) -> Self {
        actions.into_iter().fold(self, Self::action)
    }
    /// Sets the rows this component presents itself, replacing earlier ones.
    #[must_use]
    pub fn items(mut self, items: impl IntoIterator<Item = SemanticItem>) -> Self {
        self.items = items.into_iter().collect();
        self
    }
    /// Marks interaction as unavailable when `disabled` is true, which also
    /// withdraws every action offered so far or later through
    /// [`Semantics::enabled_actions`]. A later `disabled(false)` does not
    /// restore the withdrawn actions; only actions offered after it apply.
    #[must_use]
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        normalize_actions(&mut self.actions, disabled);
        self
    }
    /// Offers the actions only while not disabled, so a control states its
    /// actions once and its enabled flag decides whether they apply.
    #[must_use]
    pub fn enabled_actions(self, actions: impl IntoIterator<Item = SemanticAction>) -> Self {
        if self.disabled {
            self
        } else {
            self.actions(actions)
        }
    }
    /// Marks the value as readable but not changeable.
    #[must_use]
    pub const fn read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }
    /// Marks the content as not acceptable.
    #[must_use]
    pub const fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }
    /// Marks the [description](Self::description) as a warning, which a
    /// naming parent gives its children in place of their own descriptions
    /// (see [`Self::names_children`]). A snapshot drops the mark while the
    /// description is absent.
    #[must_use]
    pub const fn warning(mut self, warning: bool) -> Self {
        self.warning = warning;
        self
    }
    /// Reports whether an owned surface or content is open.
    #[must_use]
    pub const fn expanded(mut self, expanded: bool) -> Self {
        self.expanded = Some(expanded);
        self
    }
    /// Marks the value as required by the application.
    #[must_use]
    pub const fn required(mut self, required: bool) -> Self {
        self.required = required;
        self
    }
    /// Marks the value as secret and withdraws any reported value, so a
    /// protected component never exposes its content through inspection,
    /// whichever of this and [`Self::value`] is called first.
    #[must_use]
    pub fn protected(mut self, protected: bool) -> Self {
        self.protected = protected;
        if protected {
            self.value = None;
        }
        self
    }
    /// Lets the name, description and invalid state describe immediate children.
    #[must_use]
    pub const fn names_children(mut self) -> Self {
        self.names_children = true;
        self
    }
    /// Marks this component as providing delayed tooltip help (for itself, or
    /// for its wrapped anchor when its role is [`SemanticRole::Tooltip`]);
    /// resolved into
    /// [`ComponentInspection::help_owner`](crate::ComponentInspection::help_owner).
    #[must_use]
    pub const fn provides_help(mut self, provides_help: bool) -> Self {
        self.provides_help = provides_help;
        self
    }
    /// Restores the documented invariants the builders keep, for semantics
    /// whose public fields were assigned directly: no empty name or
    /// description, no warning mark without a description, no value while
    /// protected, sorted and distinct actions,
    /// none while disabled, and the same for every row.
    pub(crate) fn normalize(&mut self) {
        self.name = self.name.take().and_then(not_empty);
        self.description = self.description.take().and_then(not_empty);
        self.warning &= self.description.is_some();
        if self.protected {
            self.value = None;
        }
        normalize_actions(&mut self.actions, self.disabled);
        for item in &mut self.items {
            item.normalize();
        }
    }
}

/// Empty text says nothing, so it is absent.
fn not_empty(text: String) -> Option<String> {
    (!text.is_empty()).then_some(text)
}

/// Sorts and deduplicates `actions`, or clears them for a disabled target.
fn normalize_actions(actions: &mut Vec<SemanticAction>, disabled: bool) {
    if disabled {
        actions.clear();
    } else {
        actions.sort_unstable();
        actions.dedup();
    }
}
