mod semantics;

use crate::{Invalidation, KeyCode, ParameterId};
pub use semantics::{SemanticAction, SemanticItem, SemanticRole, SemanticValue, Semantics};
use std::{
    collections::{BTreeMap, VecDeque},
    time::Duration,
};

/// Event-history recording mode. Off is the allocation-free default.
///
/// Recording is independent of what is drawn: [`DebugOverlay`] switches the
/// development overlay, so a host that records history sees no markers and a
/// host that wants markers records nothing.
///
/// With the `serde` feature it implements `Serialize` and `Deserialize`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Deserialize, serde::Serialize))]
pub enum DebugMode {
    /// No event history recording. On-demand inspection works.
    #[default]
    Off,
    /// Record bounded event history for local tools or an application's tooling adapter.
    Inspect,
}

/// What development drawing [`Runtime::paint`](crate::Runtime::paint) appends
/// above the composed scene. Set with
/// [`Runtime::set_debug_overlay`](crate::Runtime::set_debug_overlay).
///
/// The overlay is part of the [`DisplayList`](crate::DisplayList), so every
/// backend, headless test and captured scene sees the same drawing. It consists
/// of plain [`FillRect`](crate::DrawCommand::FillRect) commands in fixed colors
/// that do not depend on the theme, carries no clip, and enters no resource
/// table. It changes no layout, hit testing, focus,
/// inspected component data or workspace document.
///
/// Both drawing modes read what the development validation engine collected and
/// therefore draw only in builds with `debug_assertions`; a default release
/// build appends nothing in any mode. Composing the overlay never invalidates
/// anything: the scene is marked for one repaint when the setting changes and
/// when a completed validation pass changes what the overlay shows, so an idle
/// window with stable issues stays idle.
///
/// With the `serde` feature it implements `Serialize` and `Deserialize`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Deserialize, serde::Serialize))]
pub enum DebugOverlay {
    /// Appends nothing and reads nothing. The default.
    #[default]
    Off,
    /// Outlines every component a [`ValidationMarker`](crate::ValidationMarker)
    /// names, in the marker's color, two physical pixels wide.
    ///
    /// At most [`Runtime::MAX_OVERLAY_MARKERS`](crate::Runtime::MAX_OVERLAY_MARKERS)
    /// outlines are drawn per window. Markers beyond that bound, and markers
    /// without visible bounds (a hidden or unmeasured component), are counted in
    /// a badge in the window's top-right corner instead of being dropped. The
    /// badge shows the count in a built-in block numeral, up to `999+`.
    Issues,
    /// Outlines the visible part of every presented, measured component's border
    /// box one physical pixel wide, and its content box where the component
    /// reports valid padding, in composition-independent incarnation order.
    ///
    /// At most [`Runtime::MAX_OVERLAY_BOXES`](crate::Runtime::MAX_OVERLAY_BOXES)
    /// components are outlined per window; the rest are left out. This mode does
    /// not draw validation markers.
    Boxes,
}

/// Owned application-provided diagnostic data, with no live UI handles.
///
/// A transport adapter chooses serialization and must represent non-finite numbers
/// explicitly if a host reports them. These are diagnostic observations, not
/// accepted input values or a project persistence schema.
///
/// With the `serde` feature it implements `Serialize` and `Deserialize`.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Deserialize, serde::Serialize))]
pub enum InspectValue {
    /// A boolean observation.
    Bool(bool),
    /// A numeric observation in units described by its property name/provider.
    Number(#[cfg_attr(feature = "serde", serde(with = "crate::serde_float"))] f64),
    /// UTF-8 text deliberately exposed by the application/component.
    Text(String),
    /// Ordered observations.
    List(Vec<InspectValue>),
    /// Named nested observations.
    Object(BTreeMap<String, InspectValue>),
}
impl InspectValue {
    /// `value` as the decimal it is written as: 0.8 rather than
    /// 0.800000011920929, which is the same `f32`.
    ///
    /// The built-in controls report every `f32` this way. Use it where a
    /// component of your own fills [`SemanticValue::Number`]; for a property,
    /// `InspectValue::from(value)` does the same. `f64::from(value)` would report
    /// the digits nobody chose. Infinities and NaN are kept.
    ///
    /// ```
    /// use pert_ui_runtime::InspectValue;
    /// let level = 0.8_f32;
    /// assert_eq!(InspectValue::decimal(level), 0.8);
    /// assert_eq!(InspectValue::from(level), InspectValue::Number(0.8));
    /// assert_ne!(f64::from(level), 0.8);
    /// ```
    #[must_use]
    pub fn decimal(value: f32) -> f64 {
        value.to_string().parse().unwrap_or(f64::from(value))
    }
}
/// A [`Number`](InspectValue::Number) with the [decimal](InspectValue::decimal)
/// that `value` is written as.
impl From<f32> for InspectValue {
    fn from(value: f32) -> Self {
        Self::Number(Self::decimal(value))
    }
}

/// Optional geometry/style observations, reported by inspection and drawn by
/// the [`DebugOverlay::Boxes`] development overlay.
///
/// Values must describe actual retained layout; absence means not measured, not
/// zero. Runtime supplies composed allocations; components supply known style
/// observations, using logical pixels and linear RGBA colors.
///
/// A component builds it from [`Default`], with
/// `..BoxModelInspection::default()` in a struct expression or by assigning
/// fields of a default value, so a field added in a later version does not
/// break it.
///
/// With the `serde` feature it implements `Serialize` and `Deserialize`.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Deserialize, serde::Serialize),
    serde(deny_unknown_fields)
)]
pub struct BoxModelInspection {
    /// Border-box `[x, y, width, height]` in root/window logical pixels.
    /// The runtime reports the component's last committed allocation, and
    /// none while that allocation is from another window than the one the
    /// component is now presented in (after a detach or redock, until that
    /// window's layout commits it).
    #[cfg_attr(feature = "serde", serde(default, with = "crate::serde_float"))]
    pub border_box: Option<[f32; 4]>,
    /// Margins `[top, right, bottom, left]` in logical pixels.
    #[cfg_attr(feature = "serde", serde(default, with = "crate::serde_float"))]
    pub margin: Option<[f32; 4]>,
    /// Padding `[top, right, bottom, left]` in logical pixels.
    #[cfg_attr(feature = "serde", serde(default, with = "crate::serde_float"))]
    pub padding: Option<[f32; 4]>,
    /// Effective foreground color `[red, green, blue, alpha]`, each in `0..=1`.
    #[cfg_attr(feature = "serde", serde(default, with = "crate::serde_float"))]
    pub foreground: Option<[f32; 4]>,
    /// Effective component-local background paint of the last recorded box.
    pub background: Option<crate::PaintInspection>,
    /// Painted outline stroke, absent until a border is actually painted.
    pub border: Option<BorderInspection>,
    /// Isolated group opacity in `0.0..=1.0`, populated by the runtime from
    /// [`Component::opacity`](crate::Component::opacity) at
    /// [`Detail::Full`](crate::Detail::Full) (overwriting any value returned by
    /// `Component::inspect`).
    ///
    /// Absent at detail levels below [`Detail::Full`](crate::Detail::Full) or
    /// when the component is fully opaque (`1.0`).
    #[cfg_attr(feature = "serde", serde(default, with = "crate::serde_float"))]
    pub opacity: Option<f32>,
}

/// A painted outline's measured stroke, inside the border box.
///
/// Absence means no border was painted, not a zero-width border. Containers
/// report the stroke of the last paint, so a role change is visible only after
/// the next paint.
///
/// With the `serde` feature it implements `Serialize` and `Deserialize`.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Deserialize, serde::Serialize),
    serde(deny_unknown_fields)
)]
pub struct BorderInspection {
    /// Stroke width in logical pixels, from the effective `MetricRole::BorderWidth`.
    #[cfg_attr(feature = "serde", serde(with = "crate::serde_float"))]
    pub width: f32,
    /// Effective component-local border paint.
    pub paint: crate::PaintInspection,
}

/// A component's explicit inspection contribution; empty by default.
///
/// A component builds it from [`Default`], with `..ComponentDetails::default()`
/// in a struct expression or by assigning fields of a default value, so a field
/// added in a later version does not break it.
///
/// With the `serde` feature it implements `Serialize` and `Deserialize`.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Deserialize, serde::Serialize),
    serde(deny_unknown_fields)
)]
pub struct ComponentDetails {
    /// Typed role, name, value, state and actions; absent for layout-only
    /// containers and for components that have not described themselves.
    pub semantics: Option<Semantics>,
    /// Layout/input intent for automatic development validation. Standard controls
    /// populate it from their real metadata; custom controls may describe exceptions.
    pub validation: crate::ValidationHints,
    /// Actual layout/style data when available; unmeasured fields stay absent.
    pub box_model: BoxModelInspection,
    /// Explicit component state, such as labels, selections or cached sizes.
    /// Arbitrary Rust signal contents are not automatically serialized.
    pub properties: BTreeMap<String, InspectValue>,
}

/// One retained component in the inspection tree/registry.
///
/// With the `serde` feature it implements `Serialize` and `Deserialize`.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
#[cfg_attr(
    feature = "serde",
    derive(serde::Deserialize, serde::Serialize),
    serde(deny_unknown_fields)
)]
pub struct ComponentInspection {
    /// Runtime-local incarnation number; scoped to the enclosing runtime snapshot.
    pub id: u64,
    /// Stable caller key, distinct from runtime incarnation.
    pub key: String,
    /// The name declared with [`Element::expose_part`](crate::Element::expose_part),
    /// if any, independent of the logical key, semantic name and workspace
    /// path. Schema 17 added this field. A present name is not blank; `None`
    /// means no declaration.
    ///
    /// This is descriptive metadata, not a unique widget identity or a remote
    /// lookup protocol: the snapshot does not encode the scoping walk.
    /// Resolve names on the UI thread with [`Runtime::find_exposed_part`](crate::Runtime::find_exposed_part)
    /// and use the returned incarnation's owned inspection for tooling.
    /// With `serde` this field is required (null means no declaration), and a
    /// present name empty after trimming is refused.
    #[cfg_attr(
        feature = "serde",
        serde(deserialize_with = "crate::tooling::diagnostics::name_or_none")
    )]
    pub exposed_part: Option<String>,
    /// The addressable key path of [workspace persistence](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/theme-and-workspace.md#workspace-persistence):
    /// application keys and container slots from the root down to the segment
    /// this component introduces, without library-internal structure. `None`
    /// for a structural component, which shares its nearest addressable
    /// ancestor's address, and for a drag preview. Schema 12 added this field.
    /// This logical path precedes persistence-only disambiguation by
    /// [`Element::workspace_collision_slot`](crate::Element::workspace_collision_slot).
    pub path: Option<Vec<String>>,
    /// Lifetime owner incarnation, retained when presentation detaches.
    pub parent: Option<u64>,
    /// Presentation parent incarnation; None at a native root.
    pub presentation_parent: Option<u64>,
    /// Native presentation root incarnation. Bounds and clips use its coordinates.
    pub window: u64,
    /// Accumulated [view scale](crate::ViewTransform) of the committed
    /// geometry this record reports: the scale
    /// [`details.box_model.border_box`](BoxModelInspection::border_box), the
    /// [clip](crate::ValidationHints::clip) and every item's
    /// [bounds](SemanticItem::bounds) are in, from the same successful
    /// layout; 1 outside any view transform. Bounds and clips stay
    /// window-logical, the actual rendered frame. Before the component's first
    /// layout, and while its committed geometry is from another window than
    /// the one it is now in (after a detach or redock, until that window's
    /// layout succeeds, when `border_box` and the clip are absent too), it is
    /// the scale the component will be laid out at. Schema 11 added this
    /// field; schema 16 made it the committed layout's scale.
    #[cfg_attr(feature = "serde", serde(with = "crate::serde_float"))]
    pub view_scale: f32,
    /// Whether presentation is enabled for this mount. It stays true for a
    /// component that is scrolled out of view, whose
    /// [clip](crate::ValidationHints::clip) is empty, for one not laid out
    /// yet, which has no [border box](BoxModelInspection::border_box), and
    /// for one another component covers.
    pub visible: bool,
    /// Whether this mount owns keyboard/edit focus.
    pub focused: bool,
    /// Strongest outstanding invalidation, including hidden accumulated work.
    pub dirty: Option<Invalidation>,
    /// Number of collected read subscriptions (including repeated reads).
    pub subscriptions: usize,
    /// Next elapsed wake, the earlier of an update deadline and an event-phase
    /// timer; absent for sleeping/hidden components.
    pub next_deadline: Option<Duration>,
    /// The enclosing component whose name was given to this one because it had
    /// none of its own, such as the [`SemanticRole::Field`] wrapping a control.
    /// Usually the parent; for a part of a composite (internal structure such
    /// as a `Select`'s anchor, under a composite that reports no semantics
    /// itself) it is the naming ancestor above that composite. The name is
    /// already copied into `details.semantics`.
    pub labelled_by: Option<u64>,
    /// The component whose delayed tooltip help explains this component,
    /// resolved at [`Detail::Semantics`](crate::Detail::Semantics) and above
    /// (`None` below `Detail::Semantics`, where `Component::inspect` does not
    /// run). A component that declares [`Semantics::provides_help`] for itself
    /// (such as `InlineToggle`, `InlineChoice` or a tool-window stripe) reports
    /// its own `id`; a control wrapped in a `Tooltip` (including `Menu::icon`'s
    /// trigger and composites such as `Menu` or `InlineSelect`) reports the
    /// `Tooltip`'s `id`. Automatic ellipsis help on a `Label`, `DragTooltip`
    /// and `Field::help` (already reported in [`Semantics::description`]) do
    /// not populate this field, and a `Tooltip`'s own popup subtree never
    /// inherits it. Schema 27 added this field.
    pub help_owner: Option<u64>,
    /// Explicitly supplied component/layout data.
    pub details: ComponentDetails,
}

/// One still-owned local parameter, including availability after removal.
///
/// With the `serde` feature it implements `Serialize` and `Deserialize`.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
#[cfg_attr(
    feature = "serde",
    derive(serde::Deserialize, serde::Serialize),
    serde(deny_unknown_fields)
)]
pub struct ParameterInspection {
    /// Complete parameter incarnation.
    pub id: ParameterId,
    /// Family-tagged specification together with base, preview, effective
    /// value, revision and availability. Choices stay identities.
    pub parameter: crate::AnyParameterSnapshot,
    /// Host notification health; `Unobserved` without a registered sink.
    pub delivery: crate::DeliveryStatus,
}

/// Recorded framework operation category, independent of any external transport.
///
/// With the `serde` feature it implements `Serialize` and `Deserialize`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
#[cfg_attr(
    feature = "serde",
    derive(serde::Deserialize, serde::Serialize),
    serde(deny_unknown_fields)
)]
pub enum EventKind {
    /// Mount admission.
    Mount,
    /// Component removal.
    Unmount,
    /// Visibility transition.
    Visibility,
    /// Focus transfer or loss.
    Focus,
    /// General event closure dispatched; its arbitrary return type is opaque.
    Dispatch,
    /// Explicit fallible application event.
    Application,
    /// Physical key delivery, without capturing text content. Keys delivered
    /// to a component that [conceals its input](crate::Component::conceals_input)
    /// are not recorded.
    KeyInput(crate::KeyEvent),
    /// Committed text delivery; text itself is not retained in history.
    TextInput {
        /// UTF-8 byte count; actual text content is not retained.
        bytes: usize,
    },
    /// Retained component evaluation.
    Update,
    /// An elapsed event-phase component timer.
    Timer,
    /// A retained subtree moved to another owner or position.
    Reparent,
    /// A drag session was adopted; `component` is its source.
    DragStart,
    /// A drag session ended; `component` is its source. `Succeeded` is a drop,
    /// `Cancelled` a cancellation, and `Failed` a refusal or a participant's
    /// error. The payload is never recorded.
    DragEnd,
    /// Parameter edit admission.
    EditBegin,
    /// Parameter preview update.
    EditPreview,
    /// A local commit, remote submission, final authority response or replay of
    /// a terminal receipt. A successful submission means its proposal was retained,
    /// not that its base changed or an external authority accepted it. Match the
    /// authority receipt for remote acceptance. Event history is parameter-scoped
    /// diagnostic data and carries no proposal token; retain submission receipts
    /// separately to correlate the edit protocol.
    EditCommit,
    /// Explicit or lifecycle-triggered cancellation.
    EditCancel,
    /// External authoritative parameter write.
    HostWrite,
    /// Effective scalar overlay change.
    Effective,
    /// Parameter metadata replacement.
    Metadata,
    /// Parameter removal or local host shutdown.
    ParameterRemoved,
}

/// Outcome of a recorded operation. Success means accepted by this local contract.
///
/// With the `serde` feature it implements `Serialize` and `Deserialize`.
#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Deserialize, serde::Serialize))]
pub enum EventStatus {
    /// The operation completed successfully.
    Succeeded,
    /// A terminal gesture was cancelled without committing.
    Cancelled,
    /// The framework cannot infer an arbitrary event closure's application result.
    Dispatched,
    /// Failed or rejected, with a diagnostic message truncated to
    /// [`Self::MAX_MESSAGE_CHARS`] Unicode characters.
    Failed(String),
}

impl EventStatus {
    /// Whether an operation succeeded, or how it failed.
    pub(crate) fn of<T, E: std::fmt::Display>(result: &Result<T, E>) -> Self {
        match result {
            Ok(_) => Self::Succeeded,
            Err(error) => Self::Failed(error.to_string()),
        }
    }
    /// The most Unicode characters of a [`Self::Failed`] message that event
    /// history retains; the rest is cut off when the event is recorded.
    pub const MAX_MESSAGE_CHARS: usize = 512;
}

/// One chronological diagnostic event in a bounded in-memory history.
///
/// With the `serde` feature it implements `Serialize` and `Deserialize`.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
#[cfg_attr(
    feature = "serde",
    derive(serde::Deserialize, serde::Serialize),
    serde(deny_unknown_fields)
)]
pub struct EventRecord {
    /// Monotonic runtime-local sequence, independent of elapsed timestamp ties.
    pub sequence: u64,
    /// Elapsed time of the latest flush. Events between flushes may share this time.
    pub at: Duration,
    /// Operation category.
    pub kind: EventKind,
    /// Component incarnation, when applicable.
    pub component: Option<u64>,
    /// Parameter incarnation, when applicable.
    pub parameter: Option<ParameterId>,
    /// Result known to the runtime or explicitly reported by an application event.
    pub status: EventStatus,
}

/// Versioned, owned snapshot of observable runtime and explicitly exposed app state.
///
/// Capture on the UI thread, then transfer the snapshot to an external inspector
/// or the application's tooling thread. It contains no Rc, callbacks, backend handles or mutation
/// capabilities. This is not a heap dump or persisted application document. A host
/// explicitly contributes additional app state through `Runtime::inspect_with`.
/// The runtime starts no server, network listener or transport; an adapter or
/// the application implements MCP or another protocol on top of this snapshot.
///
/// With the `serde` feature it implements `Serialize` and `Deserialize`.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
#[cfg_attr(
    feature = "serde",
    derive(serde::Deserialize, serde::Serialize),
    serde(deny_unknown_fields)
)]
pub struct InspectionSnapshot {
    /// Snapshot schema revision, independent of crate versions. Snapshots
    /// captured by this runtime carry [`InspectionSnapshot::SCHEMA_VERSION`],
    /// and deserializing one with another revision fails. It is the first
    /// field, so a serializer that keeps field order writes it first. Schema
    /// 16 made it the first field.
    #[cfg_attr(
        feature = "serde",
        serde(deserialize_with = "crate::tooling::diagnostics::current_schema")
    )]
    pub schema_version: u32,
    /// Native presentation roots, including known hidden roots, in creation order.
    pub windows: Vec<WindowInspection>,
    /// Live-data sources adopted by the runtime, in creation order, with their
    /// schedule, freshness and loss totals. Schema 5 added this field.
    pub sources: Vec<crate::SourceInspection>,
    /// Current event-history recording mode.
    pub mode: DebugMode,
    /// Current development overlay setting. Schema 10 added this field and
    /// removed the `BoxModel` recording mode it replaces.
    pub overlay: DebugOverlay,
    /// The active drag session, without its payload. Schema 11 added this field.
    pub drag: Option<crate::DragInspection>,
    /// Current elapsed runtime clock.
    pub at: Duration,
    /// Earliest pending work, absent when the runtime can sleep.
    pub next_deadline: Option<Duration>,
    /// All mounted components, including hidden ones, in incarnation order.
    pub components: Vec<ComponentInspection>,
    /// Still-owned registered parameters, in registration order.
    pub parameters: Vec<ParameterInspection>,
    /// All currently held physical keys.
    pub pressed_keys: Vec<KeyCode>,
    /// Explicit host-provided app state. Empty for ordinary `inspect`.
    pub application: BTreeMap<String, InspectValue>,
    /// Up to [`Self::MAX_EVENTS`] retained events in oldest-to-newest order.
    pub events: Vec<EventRecord>,
    /// Events evicted or rejected by history exhaustion since this history began.
    /// Saturates at `u64::MAX`; sequence numbers never wrap.
    pub dropped_events: u64,
    /// Advances when the history is cleared or its mode changes, so a reader
    /// that keeps a sequence cursor can tell a reset from nothing new. Schema
    /// 12 added this field.
    pub history_generation: u64,
    /// Development errors and marker data, independently of event-history mode.
    /// Release builds return a disabled empty report. Results describe the last
    /// validation pass; `pending` indicates changes waiting for a flush.
    pub validation: crate::ValidationReport,
}

impl InspectionSnapshot {
    /// Schema revision this runtime writes into
    /// [`schema_version`](Self::schema_version).
    ///
    /// It changes when a field is added, removed or reinterpreted, not with the
    /// crate version. With the `serde` feature, deserializing a snapshot or a
    /// [`QueryResult`](crate::QueryResult) whose `schema_version` is any other
    /// revision fails with the message "inspection schema version 18 is not
    /// supported (this build writes 20)", naming the version found; unknown
    /// fields are rejected as before. A document whose version is not its
    /// first field, as a format or an intermediate map may reorder it, can
    /// fail on an unknown or missing field of the other revision first. An
    /// external inspector that reads several revisions compares the version
    /// before decoding and treats an unknown revision as unsupported rather
    /// than reinterpreting it.
    pub const SCHEMA_VERSION: u32 = 28;
    /// The most events history retains. Recording one more evicts the oldest
    /// and counts it in [`Self::dropped_events`].
    pub const MAX_EVENTS: usize = 256;
}

/// Reads the name of an exposed part or a window's title as it is, unless blank.
#[cfg(feature = "serde")]
fn name_or_none<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let name = <Option<String> as serde::Deserialize>::deserialize(deserializer)?;
    if name.as_ref().is_some_and(|name| name.trim().is_empty()) {
        Err(serde::de::Error::custom(
            "an exposed component part name or a window title must not be blank",
        ))
    } else {
        Ok(name)
    }
}

/// A document of an inspection schema revision this build does not read.
#[cfg(feature = "serde")]
#[derive(Debug, thiserror::Error)]
#[error("inspection schema version {found} is not supported (this build writes {supported})")]
struct UnsupportedSchema {
    found: u32,
    supported: u32,
}

/// Reads an envelope's `schema_version`, rejecting every revision other than
/// [`InspectionSnapshot::SCHEMA_VERSION`].
#[cfg(feature = "serde")]
pub(crate) fn current_schema<'de, D>(deserializer: D) -> Result<u32, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let found = <u32 as serde::Deserialize>::deserialize(deserializer)?;
    if found == InspectionSnapshot::SCHEMA_VERSION {
        Ok(found)
    } else {
        Err(serde::de::Error::custom(UnsupportedSchema {
            found,
            supported: InspectionSnapshot::SCHEMA_VERSION,
        }))
    }
}

#[derive(Default)]
pub(crate) struct History {
    pub(crate) mode: DebugMode,
    pub(crate) records: VecDeque<EventRecord>,
    pub(crate) dropped: u64,
    pub(crate) generation: u64,
    sequence: u64,
}

impl History {
    pub(crate) fn record(
        &mut self,
        at: Duration,
        kind: EventKind,
        component: Option<u64>,
        parameter: Option<&ParameterId>,
        status: impl FnOnce() -> EventStatus,
    ) {
        if self.mode == DebugMode::Off {
            return;
        }
        let Some(sequence) = self.sequence.checked_add(1) else {
            self.dropped = self.dropped.saturating_add(1);
            return;
        };
        self.sequence = sequence;
        if self.records.len() == InspectionSnapshot::MAX_EVENTS {
            self.records.pop_front();
            self.dropped = self.dropped.saturating_add(1);
        }
        let mut status = status();
        if let EventStatus::Failed(message) = &mut status {
            *message = message
                .chars()
                .take(EventStatus::MAX_MESSAGE_CHARS)
                .collect();
        }
        self.records.push_back(EventRecord {
            sequence,
            at,
            kind,
            component,
            parameter: parameter.cloned(),
            status,
        });
    }
}

/// Owned observations of one native presentation root, captured on the UI thread.
///
/// With the `serde` feature it implements `Serialize` and `Deserialize`.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
#[cfg_attr(
    feature = "serde",
    derive(serde::Deserialize, serde::Serialize),
    serde(deny_unknown_fields)
)]
pub struct WindowInspection {
    /// Runtime-local window incarnation, never a native OS handle.
    pub id: u64,
    /// The title last asked for: the one a detached window opened with, or that
    /// of the latest [`Runtime::request_window_title`](crate::Runtime::request_window_title)
    /// or [`EventContext::set_window_title`](crate::EventContext::set_window_title).
    /// `None` for a main window that was never given one that way, since the host
    /// names it. Schema 28 added this field. With `serde` it is required (null means
    /// none), and a blank title is refused.
    #[cfg_attr(
        feature = "serde",
        serde(deserialize_with = "crate::tooling::diagnostics::name_or_none")
    )]
    pub title: Option<String>,
    /// Effective logical dimensions and scale, including application zoom.
    pub viewport: crate::Viewport,
    /// Runtime presentation eligibility, not a claim about unknown OS minimization.
    pub presentable: bool,
    /// Retained focus incarnation in this root, if any.
    pub focused: Option<u64>,
    /// Active content command target, independent of component focus.
    pub command_target: Option<u64>,
    /// Earliest eligible work for this root.
    pub next_deadline: Option<Duration>,
}
