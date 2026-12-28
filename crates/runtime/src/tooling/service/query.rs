//! What a query asks for, and its answer.

use crate::{
    ComponentInspection, InspectValue, ParameterInspection, SemanticRole, SourceInspection,
    ValidationReport, WindowInspection,
};
use std::{collections::BTreeMap, time::Duration};

/// How a query finds components.
///
/// The interface has three kinds of identity and a selector uses each for what
/// it is good for: the addressable key path of
/// [workspace persistence](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/theme-and-workspace.md#workspace-persistence),
/// which survives restarts and reordering; the runtime incarnation from an
/// earlier result, which never retargets; and the typed semantics, which find
/// a control the way a user describes it. A selector may match several
/// components, and a result lists every match in incarnation order rather than
/// picking one. A stale incarnation or an unknown path matches nothing, which
/// is an empty result, not an error and not a nearby component.
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::{SemanticRole, Selector};
/// let save = Selector::within(
///     Selector::path(["toolbar"]),
///     Selector::semantic(SemanticRole::Button, Some("Save")),
/// );
/// let every_tab = Selector::children(["main", "tabs"]);
/// assert_ne!(save, every_tab);
/// ```
///
/// With the `serde` feature it implements `Serialize` and `Deserialize`.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Deserialize, serde::Serialize),
    serde(deny_unknown_fields)
)]
pub enum Selector {
    /// The component that introduces the last segment of this addressable
    /// path. Structural wrappers beneath it share its address but never match.
    Path(Vec<String>),
    /// Every addressable child of the component at this path: each component
    /// whose path is this one plus one segment.
    ///
    /// The match compares absolute paths across the runtime, and results are
    /// in incarnation order, as every query's are. A part's descendants
    /// address without the part's name, so they are not children of the
    /// part's path, and two components with one path, such as two lists
    /// under structural wrappers keyed alike, pool their children.
    /// [`Driver::address_children`](crate::testing::Driver::address_children)
    /// lists one parent's children in child order, relative to it as
    /// [`Runtime::find`](crate::Runtime::find) resolves them.
    Children(Vec<String>),
    /// Every addressable descendant of the component at this path.
    Descendants(Vec<String>),
    /// One runtime incarnation, [`ComponentInspection::id`]. A replacement
    /// mounted under the same key is a different incarnation and does not
    /// match.
    Id(u64),
    /// Every component with this caller key, wherever it is mounted.
    Key(String),
    /// Every component whose resolved semantics have this role and, when a
    /// name is given, exactly this name (the name a wrapping `Field` gives its
    /// control counts).
    Semantic {
        /// The required [`SemanticRole`].
        role: SemanticRole,
        /// The required name, or `None` for any name.
        name: Option<String>,
    },
    /// The component that owns keyboard focus in each window.
    Focused,
    /// Every component presented in this window incarnation,
    /// [`WindowInspection::id`].
    Window(u64),
    /// The components the second selector matches among the logical
    /// descendants of those the first matches.
    Within(Box<Selector>, Box<Selector>),
}

impl Selector {
    /// The component at this addressable key path.
    pub fn path(segments: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self::Path(segments.into_iter().map(Into::into).collect())
    }
    /// Every addressable child of the component at this path, in
    /// incarnation order, matched by absolute path; see
    /// [`Self::Children`] for how that differs from one parent's children
    /// in child order.
    pub fn children(segments: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self::Children(segments.into_iter().map(Into::into).collect())
    }
    /// Every addressable descendant of the component at this path.
    pub fn descendants(segments: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self::Descendants(segments.into_iter().map(Into::into).collect())
    }
    /// One runtime incarnation from an earlier result.
    #[must_use]
    pub const fn id(id: u64) -> Self {
        Self::Id(id)
    }
    /// Every component with this caller key.
    pub fn key(key: impl Into<String>) -> Self {
        Self::Key(key.into())
    }
    /// Every component with this role and, when given, this resolved name.
    pub fn semantic(role: SemanticRole, name: Option<impl Into<String>>) -> Self {
        Self::Semantic {
            role,
            name: name.map(Into::into),
        }
    }
    /// The focused component of each window.
    #[must_use]
    pub const fn focused() -> Self {
        Self::Focused
    }
    /// Every component presented in this window.
    #[must_use]
    pub const fn window(id: u64) -> Self {
        Self::Window(id)
    }
    /// What `inner` matches among the logical descendants of what `ancestor`
    /// matches.
    #[must_use]
    pub fn within(ancestor: Self, inner: Self) -> Self {
        Self::Within(Box::new(ancestor), Box::new(inner))
    }
}

/// Which components around a match a query returns.
///
/// With the `serde` feature it implements `Serialize` and `Deserialize`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Deserialize, serde::Serialize))]
pub enum Depth {
    /// The matches only. The default.
    #[default]
    Matches,
    /// The matches and their immediate logical children.
    Children,
    /// The matches and their whole logical subtrees.
    Subtree,
}

/// How much a query reports about each returned component.
///
/// Describing runs `Component::inspect` only at [`Detail::Semantics`] and above,
/// for the returned components and the ones around them that can name or explain
/// them, so it costs in proportion to what a query returns and how deep that lies
/// rather than to the interface. A [`Selector::Semantic`] asks every candidate besides, whatever the
/// detail; see [`Runtime::query`](crate::Runtime::query).
///
/// With the `serde` feature it implements `Serialize` and `Deserialize`.
#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
#[cfg_attr(feature = "serde", derive(serde::Deserialize, serde::Serialize))]
pub enum Detail {
    /// Identity, ancestry, window, key path, visibility, focus and scheduling
    /// state; `details` stays empty.
    Identity,
    /// Identity plus the allocated border box and effective clip, when layout
    /// has produced them. The default.
    #[default]
    Geometry,
    /// Geometry plus the typed semantics, with each item's window bounds
    /// ([`SemanticItem::bounds`](crate::SemanticItem::bounds)).
    Semantics,
    /// Everything [`Runtime::inspect`](crate::Runtime::inspect) reports: box model, properties and
    /// validation hints included.
    Full,
}

/// A request for parts of the interface: which components, at what depth and
/// detail, and which other sections of a snapshot.
///
/// Each section is absent from the [`QueryResult`] unless asked for, so an
/// absent section is distinguishable from an empty one. A query with no
/// selector returns no components.
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::{Depth, Detail, InspectionQuery, Selector};
/// let query = InspectionQuery::components(Selector::path(["mixer", "channel-3"]))
///     .depth(Depth::Children)
///     .detail(Detail::Semantics)
///     .limit(64)
///     .events_after(120);
/// assert_eq!(query.limit_value(), Some(64));
/// ```
///
/// With the `serde` feature it implements `Serialize` and `Deserialize`.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Deserialize, serde::Serialize),
    serde(deny_unknown_fields)
)]
#[must_use]
pub struct InspectionQuery {
    selector: Option<Selector>,
    depth: Depth,
    detail: Detail,
    limit: Option<usize>,
    parameters: bool,
    events_after: Option<u64>,
    windows: bool,
    sources: bool,
    validation: bool,
    application: bool,
}

impl InspectionQuery {
    /// A query for no components and no other section; add what is wanted.
    pub fn new() -> Self {
        Self::default()
    }
    /// A query for the components `selector` matches.
    pub fn components(selector: Selector) -> Self {
        Self {
            selector: Some(selector),
            ..Self::default()
        }
    }
    /// Selects the components the query returns.
    pub fn select(mut self, selector: Selector) -> Self {
        self.selector = Some(selector);
        self
    }
    /// Returns the matches only, their children or their subtrees.
    pub const fn depth(mut self, depth: Depth) -> Self {
        self.depth = depth;
        self
    }
    /// How much to report per component.
    pub const fn detail(mut self, detail: Detail) -> Self {
        self.detail = detail;
        self
    }
    /// At most this many components, in incarnation order;
    /// [`QueryResult::truncated`] reports when more matched.
    pub const fn limit(mut self, limit: usize) -> Self {
        self.limit = Some(limit);
        self
    }
    /// Includes every still-owned registered parameter.
    pub const fn parameters(mut self) -> Self {
        self.parameters = true;
        self
    }
    /// Includes the retained events with a sequence greater than `sequence`,
    /// with the eviction count and the history generation; zero asks for
    /// every retained event.
    pub const fn events_after(mut self, sequence: u64) -> Self {
        self.events_after = Some(sequence);
        self
    }
    /// Includes the native presentation roots.
    pub const fn windows(mut self) -> Self {
        self.windows = true;
        self
    }
    /// Includes the adopted live-data sources.
    pub const fn sources(mut self) -> Self {
        self.sources = true;
        self
    }
    /// Includes the development validation report.
    pub const fn validation(mut self) -> Self {
        self.validation = true;
        self
    }
    /// Includes the application's explicitly exposed properties: what the
    /// provider given to [`Runtime::query_with`](crate::Runtime::query_with) or
    /// [`InspectionService::set_application`](crate::InspectionService::set_application) returns, or an empty map.
    pub const fn application(mut self) -> Self {
        self.application = true;
        self
    }
    /// The selector, if any.
    #[must_use]
    pub const fn selector(&self) -> Option<&Selector> {
        self.selector.as_ref()
    }
    /// The requested depth.
    #[must_use]
    pub const fn depth_value(&self) -> Depth {
        self.depth
    }
    /// The requested detail.
    #[must_use]
    pub const fn detail_value(&self) -> Detail {
        self.detail
    }
    /// The component limit, if any.
    #[must_use]
    pub const fn limit_value(&self) -> Option<usize> {
        self.limit
    }
    /// The event cursor, if events were requested.
    #[must_use]
    pub const fn events_after_value(&self) -> Option<u64> {
        self.events_after
    }
    /// Whether parameters were requested.
    #[must_use]
    pub const fn wants_parameters(&self) -> bool {
        self.parameters
    }
    /// Whether windows were requested.
    #[must_use]
    pub const fn wants_windows(&self) -> bool {
        self.windows
    }
    /// Whether live-data sources were requested.
    #[must_use]
    pub const fn wants_sources(&self) -> bool {
        self.sources
    }
    /// Whether the validation report was requested.
    #[must_use]
    pub const fn wants_validation(&self) -> bool {
        self.validation
    }
    /// Whether application properties were requested.
    #[must_use]
    pub const fn wants_application(&self) -> bool {
        self.application
    }
}

/// The retained events after a cursor, with what a poller needs to trust them.
///
/// With the `serde` feature it implements `Serialize` and `Deserialize`.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Deserialize, serde::Serialize),
    serde(deny_unknown_fields)
)]
pub struct EventHistory {
    /// Retained events with a sequence greater than the cursor, oldest first.
    pub events: Vec<crate::EventRecord>,
    /// Events evicted or rejected since this history began, cumulative. A
    /// reader that keeps a cursor detects a gap by the first returned sequence
    /// being more than one past its cursor, within one generation; a rise in
    /// this count alone only says the ring wrapped, which may have evicted
    /// events it had already read.
    pub dropped_events: u64,
    /// Advances when the history is cleared or its recording mode changes, so
    /// an empty reply after a reset is distinguishable from nothing new.
    pub generation: u64,
}

/// What a query returned. Sections the query did not ask for are `None`.
///
/// A result describes one flush's state, like a snapshot: `at` is the runtime
/// clock of the capture and `schema_version` the
/// [`InspectionSnapshot::SCHEMA_VERSION`](crate::InspectionSnapshot::SCHEMA_VERSION) its records follow.
///
/// With the `serde` feature it implements `Serialize` and `Deserialize`.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Deserialize, serde::Serialize),
    serde(deny_unknown_fields)
)]
pub struct QueryResult {
    /// The snapshot schema the records follow. Deserializing a result of
    /// another revision fails, as for
    /// [`InspectionSnapshot::SCHEMA_VERSION`](crate::InspectionSnapshot::SCHEMA_VERSION).
    #[cfg_attr(
        feature = "serde",
        serde(deserialize_with = "crate::tooling::diagnostics::current_schema")
    )]
    pub schema_version: u32,
    /// The runtime clock at capture.
    pub at: Duration,
    /// The returned components in incarnation order, at the requested detail.
    pub components: Vec<ComponentInspection>,
    /// How many components the selector and depth produced before the limit.
    pub matched: usize,
    /// Whether the limit left some of them out.
    pub truncated: bool,
    /// Every still-owned parameter, when requested.
    pub parameters: Option<Vec<ParameterInspection>>,
    /// The events after the cursor, when requested.
    pub events: Option<EventHistory>,
    /// The native presentation roots, when requested.
    pub windows: Option<Vec<WindowInspection>>,
    /// The adopted live-data sources, when requested.
    pub sources: Option<Vec<SourceInspection>>,
    /// The validation report, when requested.
    pub validation: Option<ValidationReport>,
    /// The application's exposed properties, when requested.
    pub application: Option<BTreeMap<String, InspectValue>>,
}
