//! A horizontal strip of inline controls, icon actions, separators and groups
//! that collapses whole groups into an overflow surface or wraps when space is
//! short. Built entirely on the public component contract.
use crate::shared::{
    adopt::{SameSource, adopt},
    caption::offered_width,
    shares::{Share, distribute},
    support::{Gaps, centered, invalidation, rect},
    surface::measure_in_window,
};
use crate::*;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

/// How a toolbar responds when its groups do not fit the available width.
///
/// Policies may be added, so a match needs a wildcard arm.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub enum ToolbarOverflow {
    /// Whole groups move into an overflow surface behind a trailing "More"
    /// button, starting with groups marked `collapse_first`, then from the
    /// trailing end, never an `essential` group. This is the default.
    #[default]
    Collapse,
    /// Groups wrap onto additional lines; nothing is hidden and no overflow
    /// surface exists. Suitable for local toolbars where a second line is
    /// acceptable.
    Wrap,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ItemKind {
    Group,
    Separator,
    Spacer,
}
/// When an item moves into the overflow surface.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Collapse {
    Never,
    /// Before the other groups.
    First,
    /// In its turn, from the trailing end.
    InTurn,
}
/// What an item is and what decides its place.
struct Item {
    key: String,
    kind: ItemKind,
    collapse: Collapse,
    min_width: Option<Length>,
    shown: Option<ReadSignal<bool>>,
}
impl Item {
    fn new(key: impl Into<String>, kind: ItemKind, collapse: Collapse) -> Self {
        Self {
            key: key.into(),
            kind,
            collapse,
            min_width: None,
            shown: None,
        }
    }
    fn is_group(&self) -> bool {
        self.kind == ItemKind::Group
    }
}
impl SameSource for Item {
    fn is_same(&self, other: &Self) -> bool {
        self.key == other.key
            && self.kind == other.kind
            && self.collapse == other.collapse
            && self.min_width == other.min_width
            && self.shown.is_same(&other.shown)
    }
}

/// One keyed member of a [`Toolbar`]: a group of controls, a separator or a
/// flexible spacer.
///
/// A group's controls are built once and mounted once per key; see
/// [`Toolbar`] for reconciling a changed item set. Collapsing moves the
/// retained group between the strip and the overflow surface with its
/// incarnations, local state and focus intact; only its owner changes. A
/// control whose group moves while it holds a gesture or text draft cancels
/// under the ordinary hiding rules, because the closed overflow surface is
/// hidden. Groups move as units so mutually exclusive controls stay together.
/// Keys are stable sibling keys; `more` and `overflow` are reserved for the
/// toolbar's own children.
#[must_use]
pub struct ToolGroup {
    item: Item,
    controls: Vec<Element>,
}
description_debug!(ToolGroup, key = |group| group.item.key.as_str());
impl ToolGroup {
    /// Creates a group from its controls. They follow the inline family
    /// contract: preferred height is ControlHeight and each control owns its own
    /// Tab stop. Fallible control constructors are resolved by the caller before
    /// the list is built.
    pub fn new(key: impl Into<String>, controls: impl IntoIterator<Item = Element>) -> Self {
        Self {
            item: Item::new(key, ItemKind::Group, Collapse::InTurn),
            controls: controls.into_iter().collect(),
        }
    }
    /// Creates a vertical separator. It follows the group before it into the
    /// overflow surface, where it becomes a horizontal divider. It is hidden
    /// when no visible group follows it on the same surface. Leading and
    /// repeated separators take no space.
    pub fn separator(key: impl Into<String>) -> Self {
        Self {
            item: Item::new(key, ItemKind::Separator, Collapse::Never),
            controls: Vec::new(),
        }
    }
    /// Creates a flexible spacer that absorbs remaining width, so content after
    /// it aligns to the trailing edge. Spacers never collapse.
    pub fn spacer(key: impl Into<String>) -> Self {
        Self {
            item: Item::new(key, ItemKind::Spacer, Collapse::Never),
            controls: Vec::new(),
        }
    }
    /// Binds this group's presence to UI-local state, for contextual groups such
    /// as the options of the selected tool. A group whose binding reads false
    /// takes no space, never collapses into the overflow surface, cannot be
    /// focused and hides under the ordinary hiding rules; a separator directly
    /// after it hides with it. Changes take effect on the next flush without
    /// rebuilding or moving the group.
    pub fn visible_signal(mut self, shown: impl Into<ReadSignal<bool>>) -> Self {
        self.item.shown = Some(shown.into());
        self
    }
    /// Keeps this group in the strip regardless of available width.
    /// Separators and spacers ignore it.
    pub fn essential(mut self) -> Self {
        if self.item.is_group() {
            self.item.collapse = Collapse::Never;
        }
        self
    }
    /// Moves this group into the overflow surface before any other candidate.
    /// Separators and spacers ignore it.
    pub fn collapse_first(mut self) -> Self {
        if self.item.is_group() {
            self.item.collapse = Collapse::First;
        }
        self
    }
    /// Allows this group to shrink below its natural width down to `minimum`
    /// logical pixels before the toolbar collapses groups into the overflow
    /// surface (or wraps groups to another line under
    /// [`ToolbarOverflow::Wrap`]). Repeated calls replace the minimum;
    /// separators and spacers ignore it.
    ///
    /// When the toolbar has room, the group keeps its natural width (a short
    /// label never expands up to `minimum`). When space is tight, shrinkable
    /// groups absorb the shortfall in proportion to their shrinkable room down
    /// to their effective floor — at least `minimum`, the group's ungrown
    /// controls plus gaps, and its hard minimum, capped at natural width —
    /// before any group collapses or wraps; if a later collapse frees width,
    /// remaining shrinkable groups widen back toward their natural width
    /// before spacers absorb leftover space.
    ///
    /// For a single-control group without an explicit [`Element::with_grow`]
    /// weight, [`Toolbar::new`] automatically applies `with_grow(1)` so a
    /// [`Label`](crate::Label) with [`TextOverflow::Ellipsis`] or
    /// [`TextOverflow::MiddleEllipsis`] shortens cleanly. Multi-control
    /// shrinkable groups must mark at least one control with
    /// [`Element::with_grow`], or [`Toolbar::new`] returns
    /// [`LayoutError::InvalidChild`]. Combine freely with [`Self::essential`]
    /// or [`Self::collapse_first`].
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{Element, Label, Length, Runtime, TextOverflow, ToolGroup, Toolbar};
    /// let ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let toolbar = Toolbar::new(&ui, [
    ///     ToolGroup::new("title", [
    ///         Element::new("name", Label::new("Pattern 30").overflow(TextOverflow::Ellipsis)),
    ///     ])
    ///     .shrink_to(Length::new(80.0)?)
    ///     .essential(),
    /// ])?;
    /// # let _ = toolbar;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn shrink_to(mut self, minimum: Length) -> Self {
        if self.item.is_group() {
            self.item.min_width = Some(minimum);
        }
        self
    }
}

/// Which groups an owner shows, as of its last update.
#[derive(Clone, PartialEq)]
struct Shown {
    /// Every group's own presence binding.
    present: Vec<bool>,
    /// [`Shared::vacant`].
    vacant: Vec<bool>,
}
impl Shown {
    fn all(count: usize) -> Self {
        Self {
            present: vec![true; count],
            vacant: vec![false; count],
        }
    }
    /// Carries the state over to new metadata by key.
    fn remap(&self, next: &Shared, previous: &Shared) -> Self {
        Self {
            present: next.remap(previous, &self.present, true),
            vacant: next.remap(previous, &self.vacant, false),
        }
    }
}

/// Item metadata the toolbar shares with its overflow surface and "More" button.
///
/// Each description builds its own; reconciliation replaces the mounted one
/// with it, carrying over the open state and the per-item state by key.
struct Shared {
    items: Vec<Item>,
    desired: RefCell<Vec<bool>>,
    /// Groups whose controls showed nothing at the last measurement, by
    /// whichever owner holds them. They take no gap, keep no separator and
    /// never move to the overflow surface.
    vacant: RefCell<Vec<bool>>,
    /// Retained identity of every group, recorded by whichever owner holds it
    /// so the toolbar can move it between them, and carried over by key when
    /// the toolbar is described again.
    ids: RefCell<BTreeMap<String, WidgetId>>,
    /// Open intent of the overflow surface, paired with a revision signal that
    /// wakes `Toolbar::update`. Keeping the flag in a `Cell` lets `Toolbar::update`
    /// clear stale open intent when the toolbar widens or switches to Wrap
    /// without writing a signal during update.
    open: Cell<bool>,
    open_revision: RefCell<Signal<u64>>,
}
impl Shared {
    fn open_revision(&self) -> Signal<u64> {
        self.open_revision.borrow().clone()
    }
    fn set_open(&self, open: bool) -> Result<(), RuntimeError> {
        self.open.set(open);
        let signal = self.open_revision();
        let next = signal.get()?.wrapping_add(1);
        signal.set(next)
    }
    /// Carries per-item state of `previous` over to this metadata by key:
    /// entries of a key that survives with the same kind keep their value, the
    /// others take `fallback`.
    fn remap<T: Clone>(&self, previous: &Self, values: &[T], fallback: T) -> Vec<T> {
        self.items
            .iter()
            .map(|item| {
                previous
                    .index(&item.key)
                    .filter(|index| previous.items[*index].kind == item.kind)
                    .and_then(|index| values.get(index).cloned())
                    .unwrap_or_else(|| fallback.clone())
            })
            .collect()
    }
    /// Whether the item set differs in anything that decides placement.
    fn differs(&self, other: &Self) -> bool {
        self.items.len() != other.items.len()
            || self
                .items
                .iter()
                .zip(&other.items)
                .any(|(mine, theirs)| !mine.is_same(theirs))
    }
    fn index(&self, key: &str) -> Option<usize> {
        self.items.iter().position(|item| item.key == key)
    }
    /// Whether `key` names an item of `kind`.
    fn is_kind(&self, key: &str, kind: ItemKind) -> bool {
        self.index(key)
            .is_some_and(|index| self.items[index].kind == kind)
    }
    /// Records the identity of `child` if it is a group.
    fn hold(&self, child: &ChildInfo) {
        if self.is_kind(child.key(), ItemKind::Group) {
            let id = child.id().clone();
            self.ids.borrow_mut().insert(child.key().to_owned(), id);
        }
    }
    /// Reads every group's presence binding for the current update, beside the
    /// last measured vacancy.
    fn read_shown(&self, cx: &mut UpdateContext) -> Result<Shown, RuntimeError> {
        Ok(Shown {
            present: self
                .items
                .iter()
                .map(|item| item.shown.as_ref().map_or(Ok(true), |shown| cx.read(shown)))
                .collect::<Result<_, _>>()?,
            vacant: self.vacant.borrow().clone(),
        })
    }
    /// Records at measurement whether the group at `index` shows anything.
    fn note_vacancy(&self, index: usize, presence: Presence) {
        self.vacant.borrow_mut()[index] =
            self.items[index].is_group() && presence != Presence::Shown;
    }
    /// Whether an owner shows the item at `index`, on the strip or on the
    /// `overflow` surface. A separator belongs to the preceding group. On either surface it
    /// needs another group after it. Spacers never count as groups.
    fn visible_on(&self, collapsed: &[bool], shown: &Shown, index: usize, overflow: bool) -> bool {
        let group_on_surface =
            |i: usize| self.items[i].is_group() && shown.present[i] && collapsed[i] == overflow;
        match self.items[index].kind {
            ItemKind::Group => group_on_surface(index),
            ItemKind::Spacer => !overflow,
            ItemKind::Separator => {
                let divides = |i: usize| group_on_surface(i) && !shown.vacant[i];
                (0..index)
                    .rev()
                    .find(|&i| self.items[i].kind != ItemKind::Spacer)
                    .is_some_and(divides)
                    && (index + 1..self.items.len()).any(divides)
            }
        }
    }
}

/// The natural and the narrowest measured width of a group, and its height.
#[derive(Clone, Copy, Default)]
struct ItemSize {
    width: f32,
    minimum: f32,
    height: f32,
}

/// One visible strip child assigned to a line: its child and item index.
#[derive(Clone, Copy)]
struct Placement {
    child: usize,
    item: usize,
}

const MORE: &str = "more";
const OVERFLOW: &str = "overflow";

/// The frameless overflow button, named by the application's `configured`
/// label or by the string table's [`StringRole::ToolbarMore`](crate::StringRole::ToolbarMore).
fn more_button(shared: &Rc<Shared>, configured: Option<TextSource>) -> Element {
    let opener = shared.clone();
    let revision = shared.open_revision();
    let label = revision
        .ui_settings()
        .library_text(configured, crate::StringRole::ToolbarMore);
    let more = Button::icon(Icon::MoreHorizontal, label.clone(), move |_| {
        opener.set_open(true)
    })
    .frameless();
    let button = Element::new("button", more).structural();
    let tooltip = Tooltip::new(button, label);
    Element::new(MORE, tooltip).structural()
}

/// A horizontal strip hosting inline controls, icon buttons, separators and
/// groups at ControlHeight, with a SurfaceContainer fill and a PanelBorder line
/// on the edge facing the content.
///
/// Children keep their own Tab stops; the toolbar takes no arrow keys. Groups use
/// IconGap between their controls and ItemGap between groups; separators are
/// vertical dividers with IconGap spacing; a spacer absorbs remaining width.
/// Every child is vertically centered in the ControlHeight band; a taller child
/// is clipped and counted in the `oversized` inspection property rather than
/// growing the strip.
///
/// With [`ToolbarOverflow::Collapse`], groups that do not fit move into an
/// overflow popover behind a frameless "More" button at the trailing edge, whose
/// name and tooltip [`Toolbar::more_label`] can replace. The
/// decision is made from the final allocation during layout and applied in the
/// following update of the same flush, so a resize never presents a half-moved
/// strip. A collapsing group is the same retained subtree moved to the surface,
/// keeping its incarnations, local state and position among its peers; it is
/// hidden while the surface is closed, so an active gesture or text draft in it
/// cancels under the ordinary hiding rules.
/// With [`ToolbarOverflow::Wrap`], groups wrap onto further lines instead.
/// Contextual groups bound with [`ToolGroup::visible_signal`] leave the strip entirely
/// while their binding is false, so one toolbar can present the options of the
/// selected tool without nesting toolbars.
///
/// A group whose controls show nothing (a hidden [`View`], a [`Show`] without its
/// child) takes no gap, keeps no separator and does not collapse. One that
/// empties while it is collapsed is found when the overflow surface opens; use
/// [`ToolGroup::visible_signal`] for a group that comes and goes as a whole.
///
/// Reconciling a new description, for example one with a group added for the
/// current tool, takes its groups, separators and spacers in their new order,
/// along with the overflow policy and edge. Items are matched by key: a
/// surviving group in the strip keeps its controls' identity, local state and
/// focus, a new one mounts and a removed one unmounts. A group collapsed into
/// the overflow surface is matched there and keeps the same state, including a
/// text draft while the surface is open, because the toolbar moved it inside
/// its own subtree (see `Runtime::reparent`). Which groups are collapsed and
/// whether the overflow surface is open are kept by key and then follow the
/// new width.
///
/// The toolbar owns no commands: buttons carry their own activation and toggles
/// their own signals. All elements and the internal open-state signal belong to
/// the creating runtime's UI thread.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::{Button, Element, Icon, Runtime, ToolGroup, Toolbar};
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
/// let toolbar = Toolbar::new(&ui, [
///     ToolGroup::new("transport", [
///         Element::new("play", Button::icon(Icon::PlayArrow, "Play", |_| Ok(())).frameless()),
///         Element::new("stop", Button::icon(Icon::Stop, "Stop", |_| Ok(())).frameless()),
///     ]).essential(),
///     ToolGroup::separator("divider"),
///     ToolGroup::new("edit", [
///         Element::new("undo", Button::icon(Icon::Undo, "Undo", |_| Ok(())).frameless()),
///     ]),
///     ToolGroup::spacer("spacer"),
///     ToolGroup::new("session", [
///         Element::new("save", Button::icon(Icon::Save, "Save", |_| Ok(())).frameless()),
///     ]).collapse_first(),
/// ])?;
/// ui.mount_tree(Element::new("toolbar", toolbar))?;
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[must_use]
pub struct Toolbar {
    children: Vec<Element>,
    shared: Rc<Shared>,
    policy: ToolbarOverflow,
    below: bool,
    applied: Vec<bool>,
    shown: Shown,
    /// Whether the overflow surface is open and has groups to show.
    open: bool,
    sizes: Vec<Cell<ItemSize>>,
    more_width: Cell<Option<f32>>,
    oversized: Cell<usize>,
    lines: Cell<usize>,
}
description_debug!(Toolbar);
impl Toolbar {
    /// Creates a toolbar from ordered groups. `ui` supplies the internal
    /// open-state signal of the overflow surface.
    ///
    /// `ui` is any [`StateOwner`](crate::StateOwner): the
    /// [`Runtime`](crate::Runtime) while the application builds its tree, or
    /// the [`UpdateContext`](crate::UpdateContext) or
    /// [`EventContext`](crate::EventContext) of a component that builds this
    /// while it describes its children.
    ///
    /// # Errors
    /// Returns `LayoutError::InvalidChild` for an empty group, a blank key,
    /// the reserved keys `more` and `overflow`, or a multi-control group with
    /// [`ToolGroup::shrink_to`] where no control has an [`Element::with_grow`]
    /// weight. Duplicate keys are rejected when the element is mounted, like
    /// any sibling keys.
    pub fn new(
        ui: &impl crate::StateOwner,
        groups: impl IntoIterator<Item = ToolGroup>,
    ) -> Result<Self, LayoutError> {
        let mut items = Vec::new();
        let mut strip = Vec::new();
        let mut overflow = Vec::new();
        for ToolGroup { item, mut controls } in groups {
            if item.key.trim().is_empty() || item.key == MORE || item.key == OVERFLOW {
                return Err(LayoutError::InvalidChild);
            }
            let key = item.key.clone();
            match item.kind {
                ItemKind::Group => {
                    if controls.is_empty() {
                        return Err(LayoutError::InvalidChild);
                    }
                    // A control must give up the width a shrinking group does.
                    if item.min_width.is_some() && controls.iter().all(|c| c.grow() == 0) {
                        if controls.len() > 1 {
                            return Err(LayoutError::InvalidChild);
                        }
                        controls = controls.into_iter().map(|c| c.with_grow(1)).collect();
                    }
                    strip.push(Row::new(controls).gap(MetricRole::IconGap).key(key));
                }
                ItemKind::Separator => {
                    let divider = || Divider::new().spacing(MetricRole::IconGap);
                    let upright = divider().orientation(crate::Orientation::Vertical);
                    strip.push(upright.key(key.clone()).structural());
                    // Separators are stateless dividers with a different
                    // orientation in each presentation, so each keeps its own
                    // retained copy instead of moving.
                    overflow.push(divider().key(key).structural());
                }
                ItemKind::Spacer => strip.push(Container::default().key(key)),
            }
            items.push(item);
        }
        let count = items.len();
        let shared = Rc::new(Shared {
            items,
            desired: RefCell::new(vec![false; count]),
            vacant: RefCell::new(vec![false; count]),
            ids: RefCell::new(BTreeMap::new()),
            open: Cell::new(false),
            open_revision: RefCell::new(ui.signal(0_u64)),
        });
        strip.push(more_button(&shared, None));
        strip.push(
            Element::new(
                OVERFLOW,
                OverflowColumn {
                    children: overflow,
                    shared: shared.clone(),
                    applied: vec![false; count],
                    shown: Shown::all(count),
                    frame: Container::transient_frame(),
                },
            )
            .structural(),
        );
        Ok(Self {
            children: strip,
            shared,
            policy: ToolbarOverflow::Collapse,
            below: false,
            applied: vec![false; count],
            shown: Shown::all(count),
            open: false,
            sizes: vec![Cell::default(); count],
            more_width: Cell::new(None),
            oversized: Cell::new(0),
            lines: Cell::new(1),
        })
    }
    /// Selects how groups behave when the strip is narrower than its content.
    /// Default is [`ToolbarOverflow::Collapse`].
    pub fn overflow(mut self, policy: ToolbarOverflow) -> Self {
        self.policy = policy;
        self
    }
    /// Replaces the overflow button's accessible name and tooltip with a
    /// [`TextSource`]: fixed text, a binding the name follows, or a
    /// [`StringRole`](crate::StringRole) of the installed string table. By
    /// default the installed [`UiStrings`](crate::UiStrings) supply
    /// [`StringRole::ToolbarMore`](crate::StringRole::ToolbarMore), `"More"` in
    /// English, and a replaced table relabels it. Only the plain text is used.
    /// Re-describing the toolbar applies a changed label; the same binding or
    /// role keeps the text already read.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{Button, Element, Icon, Runtime, ToolGroup, Toolbar};
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let toolbar = Toolbar::new(&ui, [ToolGroup::new("edit", [Element::new(
    ///     "undo",
    ///     Button::icon(Icon::Undo, "Ångra", |_| Ok(())).frameless(),
    /// )])])?
    /// .more_label("Mer");
    /// ui.mount_tree(Element::new("toolbar", toolbar))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn more_label(mut self, label: impl Into<TextSource>) -> Self {
        let button = more_button(&self.shared, Some(label.into()));
        if let Some(slot) = self.children.iter_mut().find(|child| child.key() == MORE) {
            *slot = button;
        }
        self
    }
    /// Marks the strip as sitting below its content, such as a status bar, so
    /// the PanelBorder line is drawn on its top edge instead of its bottom edge.
    pub fn attached_below(mut self) -> Self {
        self.below = true;
        self
    }
    fn width(&self, index: usize) -> f32 {
        match self.shared.items[index].kind {
            ItemKind::Spacer => 0.0,
            _ => self.sizes[index].get().width,
        }
    }
    /// Smallest strip width for item `index`: natural width for ordinary items,
    /// or `configured_min.max(child_hard_min).min(natural)` for a shrinkable
    /// group.
    fn floor(&self, index: usize) -> f32 {
        let natural = self.width(index);
        match self.shared.items[index].min_width {
            Some(minimum) => minimum
                .get()
                .max(self.sizes[index].get().minimum)
                .min(natural),
            None => natural,
        }
    }
    /// The gap before the item at `index` on a line whose last item with a gap
    /// is `previous`, which then becomes this one.
    fn gap_before(&self, previous: &mut Option<ItemKind>, index: usize, gap: f32) -> f32 {
        if self.shared.vacant.borrow()[index] {
            return 0.0;
        }
        let kind = self.shared.items[index].kind;
        match previous.replace(kind) {
            Some(previous) if ![previous, kind].contains(&ItemKind::Separator) => gap,
            _ => 0.0,
        }
    }
    /// The widths of a line's items that do not get their natural one: a
    /// spacer's share of the spare width, and what a shrinkable group keeps.
    /// `trailing` is the width of a "More" button that ends the line.
    ///
    /// When the natural widths exceed `inner`, shrinkable groups give up width
    /// proportionally to their shrinkable room down to their floor; any space
    /// freed by collapsing other groups is kept by remaining shrinkable groups
    /// up to their natural widths.
    fn resized(
        &self,
        entries: &[Placement],
        inner: f32,
        gap: f32,
        trailing: Option<f32>,
    ) -> Vec<Option<f32>> {
        let mut previous = None;
        let items: f32 = entries
            .iter()
            .map(|entry| self.width(entry.item) + self.gap_before(&mut previous, entry.item, gap))
            .sum();
        let fixed = items
            + match trailing {
                Some(more) => more + if previous.is_none() { 0.0 } else { gap },
                None => 0.0,
            };
        let is_spacer = |entry: &Placement| self.shared.items[entry.item].kind == ItemKind::Spacer;
        let spacers = entries.iter().filter(|entry| is_spacer(entry)).count();
        let deficit = (f64::from(fixed) - f64::from(inner)).max(0.0);
        let rooms = entries
            .iter()
            .enumerate()
            .map(|(index, entry)| {
                let room = f64::from(self.width(entry.item)) - f64::from(self.floor(entry.item));
                Share {
                    index,
                    weight: room,
                    room,
                }
            })
            .filter(|share| share.room > 0.0)
            .collect();
        let (taken, _) = distribute(deficit, entries.len(), rooms);
        entries
            .iter()
            .zip(taken)
            .map(|(entry, taken)| {
                if is_spacer(entry) {
                    Some((inner - fixed).max(0.0) / spacers as f32)
                } else if taken > 0.0 {
                    let natural = f64::from(self.width(entry.item));
                    Some(((natural - taken) as f32).max(self.floor(entry.item)))
                } else {
                    None
                }
            })
            .collect()
    }
    /// Remeasures every visible child inside the ControlHeight band, retaining
    /// natural widths and effective minimum widths (including ungrown siblings
    /// in multi-control shrinkable groups) so hidden or shrunk groups still
    /// take part in overflow and expansion decisions without overflowing into
    /// adjacent groups.
    fn refresh(&self, cx: &MeasureContext<'_>) -> Result<(), RuntimeError> {
        let band = cx.metric(MetricRole::ControlHeight);
        for i in 0..cx.len() {
            let key = cx.key(i)?;
            if key == MORE {
                let size = cx.measure(i, Constraints::new(None, Some(band))?)?;
                self.more_width.set(Some(size.width()));
            } else if key != OVERFLOW
                && let Some(index) = self.shared.index(key)
            {
                let size = cx.measure(i, Constraints::new(None, Some(band))?)?;
                let hard_min = cx.limits(i)?.minimum().width();
                let minimum = match self.shared.items[index].min_width {
                    Some(minimum) => cx
                        .measure(i, Constraints::new(Some(minimum.get()), Some(band))?)?
                        .width()
                        .max(hard_min),
                    None => hard_min,
                };
                self.sizes[index].set(ItemSize {
                    width: size.width(),
                    minimum,
                    height: size.height(),
                });
                self.shared.note_vacancy(index, cx.presence(i)?);
            }
        }
        Ok(())
    }
    /// Whether groups are in the overflow surface, which the "More" button opens.
    fn collapses(&self) -> bool {
        self.policy == ToolbarOverflow::Collapse && self.applied.iter().any(|c| *c)
    }
    /// The groups that may move into the overflow surface.
    fn collapsible(&self) -> Vec<bool> {
        let vacant = self.shared.vacant.borrow();
        self.shared
            .items
            .iter()
            .enumerate()
            .map(|(index, item)| {
                item.collapse != Collapse::Never && self.shown.present[index] && !vacant[index]
            })
            .collect()
    }
    fn more_width(&self, cx: &MeasureContext<'_>) -> f32 {
        self.more_width
            .get()
            .unwrap_or_else(|| cx.metric(MetricRole::ControlHeight))
    }
    /// Total strip content width under a collapse set, including the trailing
    /// "More" button when anything is collapsed. When `shrink` is true,
    /// shrinkable groups contribute their floor rather than their natural width.
    fn total(&self, collapsed: &[bool], gap: f32, more: f32, shrink: bool) -> f32 {
        let mut total = 0.0;
        let mut previous = None;
        for index in 0..self.shared.items.len() {
            if !self.shared.visible_on(collapsed, &self.shown, index, false) {
                continue;
            }
            total += self.gap_before(&mut previous, index, gap);
            total += if shrink {
                self.floor(index)
            } else {
                self.width(index)
            };
        }
        if collapsed.iter().any(|c| *c) {
            total += more + if previous.is_some() { gap } else { 0.0 };
        }
        total
    }
    fn desired(&self, inner: f32, gap: f32, more: f32) -> Vec<bool> {
        let items = &self.shared.items;
        let mut collapsed = vec![false; items.len()];
        if self.policy == ToolbarOverflow::Wrap || self.total(&collapsed, gap, more, true) <= inner
        {
            return collapsed;
        }
        let collapsible = self.collapsible();
        let candidates = |collapse| {
            let collapsible = &collapsible;
            (0..items.len())
                .filter(move |index| collapsible[*index] && items[*index].collapse == collapse)
        };
        let order = candidates(Collapse::First).chain(candidates(Collapse::InTurn).rev());
        for index in order {
            collapsed[index] = true;
            if self.total(&collapsed, gap, more, true) <= inner {
                break;
            }
        }
        collapsed
    }
    /// Records the identity of every group currently owned by the strip, and
    /// moves groups whose collapse state no longer matches their owner.
    ///
    /// Items are visited in order, so each move's insertion index is the number
    /// of preceding items that the receiving owner already holds: earlier items
    /// have reached their final owner before the later ones move.
    fn move_groups(&mut self, cx: &mut UpdateContext) -> Result<bool, RuntimeError> {
        let mut strip: Vec<String> = Vec::new();
        let mut surface = None;
        for child in cx.children() {
            if child.key() == OVERFLOW {
                surface = Some(child.id().clone());
            } else if self.shared.index(child.key()).is_some() {
                strip.push(child.key().to_owned());
                self.shared.hold(child);
            }
        }
        let Some(surface) = surface else {
            return Ok(false);
        };
        let toolbar = cx.id();
        let mut moved = false;
        let mut in_strip = 0;
        let mut in_surface = 0;
        for (item, &collapsed) in self.shared.items.iter().zip(&self.applied) {
            let (on_strip, on_surface) = match item.kind {
                // A separator keeps a retained copy in both presentations.
                ItemKind::Separator => (true, true),
                ItemKind::Spacer => (true, false),
                ItemKind::Group => (!collapsed, collapsed),
            };
            if item.is_group()
                && on_strip != strip.contains(&item.key)
                && let Some(id) = self.shared.ids.borrow().get(&item.key)
            {
                let (parent, position) = if on_surface {
                    (&surface, in_surface)
                } else {
                    (&toolbar, in_strip)
                };
                cx.request_reparent(id, parent, position)?;
                moved = true;
            }
            in_strip += usize::from(on_strip);
            in_surface += usize::from(on_surface);
        }
        Ok(moved)
    }

    /// Assigns visible strip children to lines. Under [`ToolbarOverflow::Wrap`],
    /// shrinkable groups contribute their floor when deciding whether another
    /// group fits on the current line so groups shrink down to their floor
    /// before wrapping onto a new line.
    fn lines(
        &self,
        cx: &MeasureContext<'_>,
        inner: Option<f32>,
        gap: f32,
    ) -> Result<Vec<Vec<Placement>>, RuntimeError> {
        let mut lines: Vec<Vec<Placement>> = vec![Vec::new()];
        let mut x_floor = 0.0;
        let mut previous = None;
        for i in 0..cx.len() {
            let key = cx.key(i)?;
            let Some(index) = self.shared.index(key) else {
                continue;
            };
            let floor = self.floor(index);
            let space = self.gap_before(&mut previous, index, gap);
            if self.policy == ToolbarOverflow::Wrap
                && x_floor > 0.0
                && inner.is_some_and(|inner| x_floor + space + floor > inner)
            {
                lines.push(Vec::new());
                x_floor = 0.0;
            } else {
                x_floor += space;
            }
            x_floor += floor;
            if let Some(line) = lines.last_mut() {
                line.push(Placement {
                    child: i,
                    item: index,
                });
            }
        }
        Ok(lines)
    }
}
impl Component for Toolbar {
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.children)
    }
    /// Takes the new item set, policy and edge. The groups are reconciled
    /// children; this replaces the metadata that places them and keeps, by key,
    /// which groups are collapsed or absent, their measured sizes and whether
    /// the overflow surface is open.
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        let Self {
            children: _,
            shared,
            policy,
            below,
            applied: _,
            shown: _,
            open: _,
            sizes: _,
            more_width: _,
            oversized: _,
            lines: _,
        } = next;
        let previous = &self.shared;
        let layout = shared.differs(previous) || policy != self.policy;
        let desired = shared.remap(previous, &previous.desired.borrow(), false);
        *shared.desired.borrow_mut() = desired;
        let vacant = shared.remap(previous, &previous.vacant.borrow(), false);
        *shared.vacant.borrow_mut() = vacant;
        shared.open.set(previous.open.get());
        *shared.open_revision.borrow_mut() = previous.open_revision();
        // A surviving group keeps its identity wherever it is, a collapsed one
        // in the overflow surface included.
        *shared.ids.borrow_mut() = previous
            .ids
            .borrow()
            .iter()
            .filter(|(key, _)| shared.is_kind(key, ItemKind::Group))
            .map(|(key, id)| (key.clone(), id.clone()))
            .collect();
        self.applied = shared.remap(previous, &self.applied, false);
        self.shown = self.shown.remap(&shared, previous);
        self.sizes = shared.remap(previous, &self.sizes, Cell::default());
        self.shared = shared;
        self.policy = policy;
        invalidation(layout, adopt(&mut self.below, below))
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let _ = cx.read(&self.shared.open_revision())?;
        let shown = self.shared.read_shown(cx)?;
        let desired = self.shared.desired.borrow().clone();
        let mut changed = adopt(&mut self.shown, shown) | adopt(&mut self.applied, desired);
        let collapsed = self.collapses();
        if !collapsed {
            self.shared.open.set(false);
        }
        changed |= adopt(&mut self.open, self.shared.open.get() && collapsed);
        if self.move_groups(cx)? || changed {
            cx.request_layout();
        }
        Ok(())
    }
    fn child_visible(&self, key: &str) -> bool {
        if key == MORE {
            return self.collapses();
        }
        if key == OVERFLOW {
            return self.open;
        }
        self.shared.index(key).is_none_or(|index| {
            self.shared
                .visible_on(&self.applied, &self.shown, index, false)
        })
    }
    fn child_surface(&self, key: &str) -> Option<SurfaceKind> {
        (key == OVERFLOW).then_some(SurfaceKind::Popover)
    }
    fn dismiss_surface(
        &mut self,
        _: &mut EventContext,
        _: SurfaceDismissal,
    ) -> Result<(), RuntimeError> {
        self.shared.set_open(false)?;
        self.open = false;
        Ok(())
    }
    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
        self.refresh(cx)?;
        let pad_x = cx.metric(MetricRole::ControlPaddingX);
        let pad_y = cx.metric(MetricRole::ControlPaddingY);
        let band = cx.metric(MetricRole::ControlHeight);
        let gap = cx.metric(MetricRole::ItemGap);
        let width = match self.policy {
            ToolbarOverflow::Collapse => {
                self.total(&self.collapsible(), gap, self.more_width(cx), true)
            }
            ToolbarOverflow::Wrap => (0..self.shared.items.len())
                .map(|index| self.floor(index))
                .fold(0.0, f32::max),
        };
        Ok(SizeLimits::at_least(Size::new(
            width + 2.0 * pad_x,
            band + 2.0 * pad_y,
        )?))
    }
    fn measure(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        self.refresh(cx)?;
        let pad_x = cx.metric(MetricRole::ControlPaddingX);
        let pad_y = cx.metric(MetricRole::ControlPaddingY);
        let band = cx.metric(MetricRole::ControlHeight);
        let gap = cx.metric(MetricRole::ItemGap);
        let full = self.total(&vec![false; self.shared.items.len()], gap, 0.0, false) + 2.0 * pad_x;
        let width = offered_width(full, available);
        let lines = match self.policy {
            ToolbarOverflow::Collapse => 1,
            ToolbarOverflow::Wrap => self
                .lines(
                    cx,
                    available.width().map(|w| (w - 2.0 * pad_x).max(0.0)),
                    gap,
                )?
                .len()
                .max(1),
        };
        Ok(Size::new(
            width,
            lines as f32 * band + (lines - 1) as f32 * gap + 2.0 * pad_y,
        )?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        let m = cx.measurement();
        self.refresh(m)?;
        let pad_x = m
            .metric(MetricRole::ControlPaddingX)
            .min(size.width() / 2.0);
        let pad_y = m
            .metric(MetricRole::ControlPaddingY)
            .min(size.height() / 2.0);
        let band = m.metric(MetricRole::ControlHeight);
        let gap = m.metric(MetricRole::ItemGap);
        let more = self.more_width(m);
        let inner = (size.width() - 2.0 * pad_x).max(0.0);
        let desired = self.desired(inner, gap, more);
        if desired != self.applied {
            cx.request_update();
        }
        *self.shared.desired.borrow_mut() = desired;
        let more_visible = self.collapses();
        let lines = self.lines(m, Some(inner), gap)?;
        self.lines.set(lines.len().max(1));
        let mut oversized = 0;
        let mut placements: Vec<(usize, Rect)> = Vec::new();
        for (line, entries) in lines.iter().enumerate() {
            let trailing = (more_visible && line + 1 == lines.len()).then_some(more);
            let resized = self.resized(entries, inner, gap, trailing);
            let top = pad_y + line as f32 * (band + gap);
            let mut x = pad_x;
            let mut previous = None;
            for (&Placement { child, item: index }, resized) in entries.iter().zip(resized) {
                let ItemSize { width, height, .. } = self.sizes[index].get();
                x += self.gap_before(&mut previous, index, gap);
                let (width, height) = match resized {
                    None => (width, height),
                    // A spacer has no content to measure at its width.
                    Some(width) if !self.shared.items[index].is_group() => (width, height),
                    Some(width) => {
                        let offered = Constraints::new(Some(width), Some(band))?;
                        (width, m.measure(child, offered)?.height())
                    }
                };
                if height > band {
                    oversized += 1;
                }
                let y = top + centered(band, height);
                placements.push((child, rect(x, y, width, height.min(band))?));
                x += width;
            }
        }
        self.oversized.set(oversized);
        for i in 0..cx.len() {
            let key = m.key(i)?;
            if key == MORE {
                let size_more = m.measure(i, Constraints::new(None, Some(band))?)?;
                let x = (size.width() - pad_x - size_more.width()).max(pad_x);
                let y = pad_y + centered(band, size_more.height());
                placements.push((
                    i,
                    rect(x, y, size_more.width(), size_more.height().min(band))?,
                ));
            } else if key == OVERFLOW {
                let viewport = m.viewport();
                let popup = measure_in_window(m, i)?;
                let width = popup.width().min(viewport.width());
                placements.push((
                    i,
                    rect(
                        (size.width() - width).max(0.0),
                        size.height(),
                        width,
                        popup.height().min(viewport.height()),
                    )?,
                ));
            }
        }
        for (child, bounds) in placements {
            cx.place(child, bounds)?;
        }
        // Either surface can have found a group that emptied or filled.
        if *self.shared.vacant.borrow() != self.shown.vacant {
            cx.request_update();
        }
        Ok(())
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let size = p.size();
        p.with_part(PaintPart::Frame, |p| {
            p.fill_rect(Rect::from_size(size), p.color(ColorRole::SurfaceContainer));
        });
        let thickness = p.metric(MetricRole::BorderWidth).min(size.height());
        let y = if self.below {
            0.0
        } else {
            size.height() - thickness
        };
        p.fill_line(
            Rect::new(0.0, y, size.width(), thickness)?,
            p.color(ColorRole::PanelBorder),
        );
        Ok(())
    }
    fn inspect(&self) -> ComponentDetails {
        let mut d = ComponentDetails::default();
        d.properties.insert(
            "collapsed".into(),
            InspectValue::Number(self.applied.iter().filter(|c| **c).count() as f64),
        );
        d.properties.insert(
            "hidden".into(),
            InspectValue::Number(self.shown.present.iter().filter(|p| !**p).count() as f64),
        );
        d.properties.insert(
            "collapsed_keys".into(),
            InspectValue::List(
                self.shared
                    .items
                    .iter()
                    .enumerate()
                    .filter(|(index, _)| self.applied[*index])
                    .map(|(_, item)| InspectValue::Text(item.key.clone()))
                    .collect(),
            ),
        );
        d.properties
            .insert("overflow_open".into(), InspectValue::Bool(self.open));
        d.properties.insert(
            "policy".into(),
            InspectValue::Text(format!("{:?}", self.policy)),
        );
        d.properties.insert(
            "lines".into(),
            InspectValue::Number(self.lines.get() as f64),
        );
        d.properties.insert(
            "oversized".into(),
            InspectValue::Number(self.oversized.get() as f64),
        );
        d.semantics = Some(Semantics::new(SemanticRole::Toolbar));
        d
    }
}

/// The overflow surface: the collapsed groups themselves, moved here from the
/// strip and stacked vertically, with the separators' horizontal dividers
/// between them. It draws the shared rounded PopupBackground/PanelBorder frame
/// with ControlPaddingX inset and a default cursor, because a promoted surface root
/// cannot move to another owner and the groups must attach directly to it.
struct OverflowColumn {
    children: Vec<Element>,
    shared: Rc<Shared>,
    applied: Vec<bool>,
    shown: Shown,
    frame: Container,
}
impl OverflowColumn {
    /// The size of the group at `index`: its natural one unless that is wider
    /// than `limit`, so the controls of a shrinkable group do not grow to the
    /// width of the surface.
    fn natural(
        cx: &MeasureContext<'_>,
        index: usize,
        limit: Option<f32>,
    ) -> Result<Size, RuntimeError> {
        let natural = cx.measure(index, Constraints::default())?;
        if limit.is_some_and(|limit| natural.width() > limit) {
            return cx.measure(index, Constraints::new(limit, None)?);
        }
        Ok(natural)
    }
}
impl Component for OverflowColumn {
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.children)
    }
    /// Follows the toolbar to the new description's metadata.
    ///
    /// The description lists only the separators' dividers here; collapsed
    /// groups stay, because the toolbar's own description still lists them,
    /// and the next update restores item order if the description changed it.
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        let Self {
            children: _,
            shared,
            applied: _,
            shown: _,
            frame: _,
        } = next;
        self.applied = shared.remap(&self.shared, &self.applied, false);
        self.shown = self.shown.remap(&shared, &self.shared);
        let changed = shared.differs(&self.shared);
        self.shared = shared;
        changed.then_some(Invalidation::Layout)
    }
    fn cursor(&self, _: Point) -> Option<CursorIcon> {
        Some(CursorIcon::Default)
    }
    fn clips_children(&self) -> bool {
        false
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let shown = self.shared.read_shown(cx)?;
        let desired = self.shared.desired.borrow().clone();
        // Record the groups held here, and keep children in item order: a new
        // description may reorder groups that stay collapsed here.
        let mut current: Vec<(usize, WidgetId)> = Vec::new();
        for child in cx.children() {
            let Some(index) = self.shared.index(child.key()) else {
                continue;
            };
            self.shared.hold(child);
            current.push((index, child.id().clone()));
        }
        let mut sorted = current.clone();
        sorted.sort_by_key(|(index, _)| *index);
        let owner = cx.id();
        for (position, (index, id)) in sorted.into_iter().enumerate() {
            if current.get(position).is_some_and(|(at, _)| *at == index) {
                continue;
            }
            cx.request_reparent(&id, &owner, position)?;
            if let Some(from) = current.iter().position(|(at, _)| *at == index) {
                let moved = current.remove(from);
                current.insert(position.min(current.len()), moved);
            }
        }
        if adopt(&mut self.applied, desired) | adopt(&mut self.shown, shown) {
            cx.request_layout();
        }
        Ok(())
    }
    fn child_visible(&self, key: &str) -> bool {
        self.shared.index(key).is_some_and(|index| {
            self.shared
                .visible_on(&self.applied, &self.shown, index, true)
        })
    }
    fn measure(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        let gap = cx.metric(MetricRole::ItemGap);
        let pad = cx.metric(MetricRole::ControlPaddingX);
        let limit = available.width().map(|w| (w - 2.0 * pad).max(0.0));
        let mut width: f32 = 0.0;
        let mut height = 0.0;
        let mut gaps = Gaps::new(gap);
        for i in 0..cx.len() {
            let size = Self::natural(cx, i, limit)?;
            width = width.max(size.width());
            height += size.height();
            let presence = cx.presence(i)?;
            if let Some(index) = self.shared.index(cx.key(i)?) {
                self.shared.note_vacancy(index, presence);
            }
            // A group whose controls show nothing takes no gap.
            height += gaps.before(presence == Presence::Shown);
        }
        Size::new(width + 2.0 * pad, height + 2.0 * pad).map_err(Into::into)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        if *self.shared.desired.borrow() != self.applied
            || *self.shared.vacant.borrow() != self.shown.vacant
        {
            cx.request_update();
        }
        let gap = cx.measurement().metric(MetricRole::ItemGap);
        let pad = cx
            .measurement()
            .metric(MetricRole::ControlPaddingX)
            .min(size.width() / 2.0)
            .min(size.height() / 2.0);
        let inner = (size.width() - 2.0 * pad).max(0.0);
        let mut y = pad;
        let mut gaps = Gaps::new(gap);
        for i in 0..cx.len() {
            let key = cx.measurement().key(i)?;
            let (child, width) = if self.shared.is_kind(key, ItemKind::Separator) {
                let child = cx.measure(i, Constraints::new(Some(inner), None)?)?;
                (child, child.width().max(inner))
            } else {
                let child = Self::natural(cx.measurement(), i, Some(inner))?;
                (child, child.width())
            };
            y += gaps.before(cx.measurement().presence(i)? == Presence::Shown);
            cx.place(i, rect(pad, y, width, child.height())?)?;
            y += child.height();
        }
        Ok(())
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        // The controls' focus outlines may reach over the frame.
        self.frame.paint_surface(p, true)
    }
    fn paint_foreground(&self, p: &mut Painter) -> Result<(), DrawError> {
        self.frame.paint_foreground(p)
    }
    fn inspect(&self) -> ComponentDetails {
        let mut d = self.frame.inspect();
        d.properties.insert(
            "groups".into(),
            InspectValue::Number(self.applied.iter().filter(|c| **c).count() as f64),
        );
        d
    }
}
