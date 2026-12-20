# Public API policies

Part of the [state, composition and interaction contracts](../contracts.md).

## Public compatibility policy

While no library version has been published, any change may make breaking
API or code-structure changes that improve the library, without compatibility
aliases or a version bump solely for unpublished compatibility. Record replacement usage and update repository
consumers, examples and docs together. Persisted schemas remain separately
versioned and validated. The following policy applies to published versions.

Before 1.0, a documented breaking public API change uses a new minor version
and an explicit changelog note. Patch releases preserve the published API
contract. Persisted formats carry their own version independently of the
crate version. The serde forms of value types such as `ParameterSpec` and
`ChoiceOption` are not persisted formats and carry no version: a
self-describing format reads what an earlier version wrote because added
fields are optional, while a binary format without field names reads fields
by position, so the supported round trip is reading back what the same
version wrote, and a read that succeeds does not show which version wrote
the bytes. An application that keeps them across versions stores them
self-describing or inside its own versioned schema. Backend changes are reviewed for observable facade and runtime
effects. A growing public error enum is `#[non_exhaustive]`; a deliberately
closed enum says so in rustdoc so a consumer can match it exhaustively.
Inspection records that only the runtime builds are `#[non_exhaustive]` and
grow with `SCHEMA_VERSION`. Records a component builds for
`Component::inspect` are built from `Default`. Status and outcome enums are
closed unless their rustdoc says they grow.

## Error policy

Every public failure has a typed error, with the following common rules:

- Library-owned errors derive `Clone`, `Debug`, `PartialEq` and `Eq` where
  their data permits; an error retaining an I/O source derives only `Debug`.
- A variant that rejects a key, identity, path or integer value carries it,
  and its message names it (`RuntimeError::AmbiguousKey`,
  `NumberInputError::InvalidPrecision`, `ImageError::Io`); a list's
  duplicate values are named by position (`ChoiceError::DuplicateValue`),
  since an application value need not be printable. A variant that validates
  an argument the caller passed and still holds stays unit: `GeometryError`'s,
  `LayoutError::{InvalidWeight, InvalidRatio}` and
  `ParameterError::{InvalidRange, OutOfRange, OffLattice}`. By the
  maintainer's decision of 2026-10-23, a variant that rejects a
  floating-point value also stays unit in every error enum
  (`NormalizedValueError::OutOfRange`, `PathError::InvalidParameter`,
  `NumberInputError::OutOfRange`), so that errors keep `Eq`. An owned
  identity may cost the enum `Copy`, which is not part of this policy.
- Display messages begin in lowercase and have no trailing period. An error
  whose message is text supplied by the application or the operating system
  (`InputRejection`, `ListingError`) displays it verbatim, as
  `ApplicationError` does; a `ListingError` that names a path writes it
  first. A wrapped error is transparent or exposed through
  `source()`, so a chain prints each cause once. Foreign backend failures may
  become diagnostic strings; library causes remain typed.
- An application callback returns its own failure through
  `RuntimeError::Application`, which retains the source for downcasting.
  Library variants do not stand in for unrelated host failures.
- Conversions point upwards from focused leaf errors into `RuntimeError`, then
  into drawing, workspace, window or application errors as appropriate. A
  runtime failure has one normalized representation at each higher level.
- One exception at the callback boundary: an application callback propagates
  with `?` a `WorkspaceError` or `CaptureError` that a runtime method it
  called returned, or the `WindowError` a `PresentationReceipt` reports in
  `PresentationStatus::Failed`, as `RuntimeError::Application`, holding the
  whole error, downcastable to its type. No public runtime method returns a
  `WindowError`; a callback meets one in a receipt's status. An
  error whose `Runtime` variant holds a runtime failure becomes that failure
  itself, so it keeps one form. `RuntimeError` gains no variant for these,
  and `DrawError` has no such conversion, since drawing fails in paint and
  host paths that already return it.
- Errors carry no location; a rejected key or value is the failure's data,
  not where it happened. `Runtime::last_failure` reports where the
  latest flush, paint or interval service first failed in a component: its
  key path and the failing callback, or `FailurePhase::Reconcile` when the
  children it requested were rejected. A reconciliation site keeps two
  paths apart: `path` names the mounted component that requested the
  children, and `description` the keys down to the rejected description,
  which need not be mounted. Direct calls to `reconcile_children` and
  `mount_tree` return their error to the caller and record no site.
- One limit has one reporting variant across paths that share the limit.
  Every public `Result` has an `# Errors` rustdoc section naming the variants
  and conditions, including forwarded failures.
- A `TryFrom` or `FromStr` implementation states its failures in one line
  linking the constructor that documents them. Serde implementations, derived
  or hand-written, are documented at the type: a type whose deserialization
  validates has a `# Serialization` section naming the format and every
  rejection, and its impls carry no documentation of their own. They do not
  invent variants for `D::Error`.
- A conversion that only checks a value's kind may return its input unchanged
  as the error, as std's array `TryFrom` does; its rustdoc says so.

Errors do not silently discard failed I/O, edits, persistence or state
reconstruction. A caller can inspect the typed source chain and decide its
own recovery policy.

## Public naming rules

Validated values use a fallible constructor and conventional `TryFrom` where
appropriate. A single-value type's raw value is read with `get()` (a string
with `as_str()`) unless the unit itself is the point of the type. A
validated quantity (a position, extent, factor, rate or capacity, such as
`NormalizedValue`, `Length`, `UiZoom` or `Capacity`) also converts into its
raw number with `From` (`f32::from(value)`), as std's `NonZero*` types do;
numeric identities and counters (`Revision`, `Sequence`) have no such `From`. Types with
several components expose named component accessors and a whole-value
accessor named for its content (`channels`, `values`, `entries`). Limits the
library chooses are associated `MIN_*` or `MAX_*` constants of the type they
bound; intrinsic bounds of a domain (nonzero, nonnegative, the unit interval)
are documented on the constructor and its `# Errors` section without
constants. A constant that bounds the value itself has type `Self`
(`UiZoom::MAX`, `PowerExponent::MIN`), so it is a valid value and `get()`
gives the raw number; a constant that bounds a measure of it (bytes, a
count, a depth, digits) has that measure's integer type. A limit shared by
several types is defined once, and its rustdoc says why it lives there:
- a validation limit, which input fails, lives on the owner of the shared
  format (`Workspace::MAX_STRING_BYTES` for its document, the `svg_images` module's
  `MAX_NESTING` for SVG input), otherwise on the error type whose one
  variant reports it (`TextEditError::MAX_TEXT_BYTES`); the bounded
  constructors link to it from `# Errors`;
- a rendering cap, at which output degrades instead of failing, has no
  reporting variant, so it lives on the error type of the operation it keeps
  from failing, and that type's rustdoc names it as the case that is not an
  error (`TextError::MAX_FONT_PIXELS`).

A value is clamped only where the [data
invariants](../../AGENTS.md#rust-and-data-invariants) allow it: a documented
control or layout limit, or a documented presentation mapping that is total
over its input; an invalid explicit text offset, identity or stored
preference value is rejected, never coerced.

Constructor parameters run: the state owner (`ui`), then the stable key of a
keyed item, then the state the constructor binds, then content and options
(`Checkbox::new(value, label)`, `MenuItem::radio(key, selection, value,
label)`, `TableController::new(ui, selection, columns, source)`).

Capability restrictions take `impl Into<Permission>` and compose with `and`;
they accept fixed booleans and read bindings without separate names. A
builder for an ordinary boolean property takes a `bool`; the binding variant
adds `_signal` and takes a `ReadSignal<bool>`. `_signal` names a method that
takes a one-way `ReadSignal` (`Runtime::command_enabled_signal`). A builder
that binds state the component also writes takes `impl Into<Signal<T>>` and is
named `bind_<property>` (`Collapsible::bind_expanded`,
`PropertyGrid::bind_label_width`). A no-argument builder moves
one fixed option of a description away from its default and has no way back
(`disabled()`, `read_only()`, `frameless()`, `nonmodal()`). An option the
application decides from data takes a `bool`, and so do the state-reporting
setters of data descriptions (`Semantics::disabled(bool)`,
`PickItem::disabled(bool)`), which report state rather than restrict a
capability. A fixed metadata shortcut on a specification stays
no-argument (`ParameterSpec::read_only()`).

When a type offers an owned and a reactive read of one value, the bare name
is the owned read and `x_binding()` the reactive one, which returns a
`ReadSignal` (`TaskReceipt::status` and `status_binding`,
`UiSettings::zoom` and `zoom_binding`, `DeliveryMonitor::snapshot` and
`snapshot_binding`). A type with only a reactive read uses the bare name
(`Parameter::snapshot`, `DialogController::status`). A retained `ReadSignal`
reads the value current at each `get()`, not the value when it was obtained,
so code that needs a point-in-time value keeps the result of `get()`, as
`Parameter::snapshot` documents beside `AnyParameter::snapshot`, which is
owned.

Geometry is in logical pixels unless its name says physical
(`PhysicalExtent`). A length a component property takes and stores is a
`Length` (`TableColumn::width`, `QuickPick::width`). Geometry values are
validated by their own constructors over bare finite `f32` logical pixels:
`Point::new` and `Rect::new`'s origin accept any finite value, `Size::new` and
`Rect::new`'s extent any finite nonnegative one, zero included. A constructor
whose argument must be positive may take `f32` and return `GeometryError`
(`VirtualList::new`'s row height). Geometry the library reports, or that is
read back for arithmetic, is bare `f32` logical pixels
(`TableColumn::fixed_width`, `Painter::metric`, and `ToolWindowChange::extent`,
which `ToolWindowChange::with_geometry` sets).

Ordinary property builders replace earlier values. An element builder
appends one element to a described collection (a layout's tool windows, a
title bar's actions, a description's semantic actions), and its plural form
appends several. A builder that sets a whole list or one slot
(`Semantics::items`, `ToolWindow::actions`, `Toast::action`) replaces.

`with_` has three meanings, told apart by the receiver. An associated
`Type::with_x(x, …)` is `new` with part `x` supplied by the caller, as
`Vec::with_capacity` is (`Menu::with_state`, `CollectionFilter::with_query`).
A consuming `self.with_x(…)` returning `Self` or `Result<Self, _>` is a
builder on a value or data type (`Color::with_alpha`, `Element::with_grow`);
it needs no readback getter, but a getter, where one exists, takes the bare
name (`Element::grow`). A borrowing `with_x(closure)` gives scoped access and
returns the closure's result (`Painter::with_clip`), or wraps it in a
`Result` when the access itself can fail before the closure runs
(`SeriesSource::with_window`). Component descriptions use bare builder names.

Cloneable UI-thread handles that drive a widget are `*Controller`. `*State`
names a value its owner holds directly, never a shared handle: captured
component or device state (`ViewState`, `KeyboardState`) or an owned state
machine (`ParameterState`). An owned point-in-time copy of observable data
is a `*Snapshot` (`ParameterSnapshot`, `InspectionSnapshot`); one inspection
record is an `*Inspection`; the summary of a finished check or batch is a
`*Report` (`ValidationReport`, `DrainReport`). Other passive data take a
descriptive noun (`ChildInfo`, `CommandEntry`, `ProfileStats`).
Application-owned state that widgets follow through handles the application
keeps, such as collection selection (`ListSelection`) and form status
(`FormFields` and its `FieldHandle`s), is named for what it holds.
`*Controller` is reserved for handles to state that a mounted widget owns.
Collection selection remains application-owned and addressed by stable key.

A `*Receipt` reports one queued request through an owned `status()` and a
`status_binding()` for reactive UI. A receipt is `#[must_use]` when dropping
it can hide an outcome that nothing else reports, a failure or a
cancellation: `ShownTaskReceipt` is the only report of a `defer_while_shown`
operation cancelled because its component was hidden or removed. A
`TaskReceipt`'s failure also propagates from the flush and its only
cancellations, shutdown and a panic as the operation unwinds, are events the
application sees itself, and a `ToastReceipt`'s failing action also
propagates and its expiry or dismissal is presentation, so neither carries
the attribute. The attribute is on the receipt type, not on the method: a
`#[must_use]` method returning `Result` would be satisfied by `?`. A cross-thread reply
that carries its answer and is consumed once, such as the `Pending<T>` an
`InspectionClient` request returns, is not a receipt. A `*Outcome` is the
non-error result of an interaction or operation, distinct from `Result` as an error carrier. A
result may instead be named for what it delivers (`Frame`, `ChildReveal`),
and it may carry a continuation for unfinished work (`ContentJump::Pending`).
An outcome of local processing does not report acceptance by the authority,
which stays a separate report, as for [user-write
callbacks](composition.md#user-write-callbacks).
