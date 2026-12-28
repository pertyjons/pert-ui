//! A horizontal strip of inline controls, icon actions, separators and groups
//! that collapses whole groups into an overflow surface or wraps when space is
//! short. Built entirely on the public component contract.
use crate::shared::support::rect;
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
    key: String,
    kind: ItemKind,
    controls: Vec<Element>,
    essential: bool,
    collapse_first: bool,
    min_width: Option<Length>,
    shown: Option<ReadSignal<bool>>,
}
description_debug!(ToolGroup, key = |group| group.key.as_str());
impl ToolGroup {
    /// Creates a group from its controls. They follow the inline family
    /// contract: preferred height is ControlHeight and each control owns its own
    /// Tab stop. Fallible control constructors are resolved by the caller before
    /// the list is built.
    pub fn new(key: impl Into<String>, controls: impl IntoIterator<Item = Element>) -> Self {
        Self {
            key: key.into(),
            kind: ItemKind::Group,
            controls: controls.into_iter().collect(),
            essential: false,
            collapse_first: false,
            min_width: None,
            shown: None,
        }
    }
    /// Creates a vertical separator. It follows the group before it into the
    /// overflow surface, where it becomes a horizontal divider. It is hidden
    /// when no visible group follows it on the same surface. Leading and
    /// repeated separators take no space.
    pub fn separator(key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            kind: ItemKind::Separator,
            controls: Vec::new(),
            essential: true,
            collapse_first: false,
            min_width: None,
            shown: None,
        }
    }
    /// Creates a flexible spacer that absorbs remaining width, so content after
    /// it aligns to the trailing edge. Spacers never collapse.
    pub fn spacer(key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            kind: ItemKind::Spacer,
            controls: Vec::new(),
            essential: true,
            collapse_first: false,
            min_width: None,
            shown: None,
        }
    }
    /// Binds this group's presence to UI-local state, for contextual groups such
    /// as the options of the selected tool. A group whose binding reads false
    /// takes no space, never collapses into the overflow surface, cannot be
    /// focused and hides under the ordinary hiding rules; a separator directly
    /// after it hides with it. Changes take effect on the next flush without
    /// rebuilding or moving the group.
    pub fn visible_signal(mut self, shown: impl Into<ReadSignal<bool>>) -> Self {
        let shown: ReadSignal<bool> = shown.into();
        self.shown = Some(shown);
        self
    }
    /// Keeps this group in the strip regardless of available width.
    /// Separators and spacers ignore it.
    pub fn essential(mut self) -> Self {
        if self.kind == ItemKind::Group {
            self.essential = true;
            self.collapse_first = false;
        }
        self
    }
    /// Moves this group into the overflow surface before any other candidate.
    /// Separators and spacers ignore it.
    pub fn collapse_first(mut self) -> Self {
        if self.kind == ItemKind::Group {
            self.essential = false;
            self.collapse_first = true;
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
        if self.kind == ItemKind::Group {
            self.min_width = Some(minimum);
        }
        self
    }
}

struct Meta {
    key: String,
    kind: ItemKind,
    essential: bool,
    collapse_first: bool,
    min_width: Option<Length>,
    shown: Option<ReadSignal<bool>>,
}
/// Item metadata the toolbar shares with its overflow surface and "More" button.
///
/// Each description builds its own; reconciliation replaces the mounted one
/// with it, carrying over the open state and the per-item state by key.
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

struct Shared {
    items: Vec<Meta>,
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
            || self.items.iter().zip(&other.items).any(|(a, b)| {
                a.key != b.key
                    || a.kind != b.kind
                    || a.essential != b.essential
                    || a.collapse_first != b.collapse_first
                    || a.min_width != b.min_width
                    || !crate::shared::support::same_optional(&a.shown, &b.shown)
            })
    }
    fn index(&self, key: &str) -> Option<usize> {
        self.items.iter().position(|item| item.key == key)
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
            self.items[index].kind == ItemKind::Group && presence != Presence::Shown;
    }
    /// A separator belongs to the preceding group. On either surface it
    /// needs another group after it. Spacers never count as groups.
    fn visible_on(&self, collapsed: &[bool], shown: &Shown, index: usize, overflow: bool) -> bool {
        let group_on_surface = |i: usize| {
            self.items[i].kind == ItemKind::Group && shown.present[i] && collapsed[i] == overflow
        };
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

    fn hidden(&self, collapsed: &[bool], shown: &Shown, index: usize) -> bool {
        !self.visible_on(collapsed, shown, index, false)
    }

    fn overflowed(&self, collapsed: &[bool], shown: &Shown, index: usize) -> bool {
        self.visible_on(collapsed, shown, index, true)
    }
}

/// One visible strip child assigned to a line: its child index, item index and
/// measured size.
#[derive(Clone, Copy)]
struct Placement {
    child: usize,
    item: usize,
    width: f32,
    height: f32,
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
    present: Shown,
    shown: bool,
    widths: Vec<Cell<f32>>,
    min_widths: Vec<Cell<f32>>,
    heights: Vec<Cell<f32>>,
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
        for mut group in groups {
            if group.key.trim().is_empty() || group.key == MORE || group.key == OVERFLOW {
                return Err(LayoutError::InvalidChild);
            }
            match group.kind {
                ItemKind::Group => {
                    if group.controls.is_empty() {
                        return Err(LayoutError::InvalidChild);
                    }
                    if group.min_width.is_some() {
                        if group.controls.len() == 1 {
                            if group.controls[0].grow() == 0 {
                                let sole = group.controls.remove(0).with_grow(1);
                                group.controls.push(sole);
                            }
                        } else if group.controls.iter().all(|c| c.grow() == 0) {
                            return Err(LayoutError::InvalidChild);
                        }
                    }
                    strip.push(Element::new(
                        group.key.clone(),
                        Row::new(group.controls).gap(MetricRole::IconGap),
                    ));
                }
                ItemKind::Separator => {
                    strip.push(
                        Element::new(
                            group.key.clone(),
                            Divider::new()
                                .orientation(crate::Orientation::Vertical)
                                .spacing(MetricRole::IconGap),
                        )
                        .structural(),
                    );
                    // Separators are stateless dividers with a different
                    // orientation in each presentation, so each keeps its own
                    // retained copy instead of moving.
                    overflow.push(
                        Element::new(
                            group.key.clone(),
                            Divider::new().spacing(MetricRole::IconGap),
                        )
                        .structural(),
                    );
                }
                ItemKind::Spacer => {
                    strip.push(Element::new(group.key.clone(), Container::default()));
                }
            }
            items.push(Meta {
                key: group.key,
                kind: group.kind,
                essential: group.essential,
                collapse_first: group.collapse_first,
                min_width: group.min_width,
                shown: group.shown,
            });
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
                    present: Shown::all(count),
                    pending_background: Cell::default(),
                    painted_background: RefCell::default(),
                    painted_border: Cell::new(None),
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
            present: Shown::all(count),
            shown: false,
            widths: (0..count).map(|_| Cell::new(0.0)).collect(),
            min_widths: (0..count).map(|_| Cell::new(0.0)).collect(),
            heights: (0..count).map(|_| Cell::new(0.0)).collect(),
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
            _ => self.widths[index].get(),
        }
    }
    /// Smallest strip width for item `index`: natural width for ordinary items,
    /// or `configured_min.max(child_hard_min).min(natural)` for a shrinkable
    /// group.
    fn floor(&self, index: usize) -> f32 {
        let natural = self.width(index);
        match self.shared.items[index].min_width {
            Some(minimum) => minimum.get().max(self.min_widths[index].get()).min(natural),
            None => natural,
        }
    }
    fn gap_between(&self, previous: ItemKind, next: ItemKind, gap: f32) -> f32 {
        if previous == ItemKind::Separator || next == ItemKind::Separator {
            0.0
        } else {
            gap
        }
    }
    /// The gap before the item at `index` on a line whose last item with a gap
    /// is `previous`, which then becomes this one.
    fn gap_before(&self, previous: &mut Option<ItemKind>, index: usize, gap: f32) -> f32 {
        if self.shared.vacant.borrow()[index] {
            return 0.0;
        }
        let kind = self.shared.items[index].kind;
        previous
            .replace(kind)
            .map_or(0.0, |previous| self.gap_between(previous, kind, gap))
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
                let min_w = match self.shared.items[index].min_width {
                    Some(minimum) => cx
                        .measure(i, Constraints::new(Some(minimum.get()), Some(band))?)?
                        .width()
                        .max(hard_min),
                    None => hard_min,
                };
                self.widths[index].set(size.width());
                self.min_widths[index].set(min_w);
                self.heights[index].set(size.height());
                self.shared.note_vacancy(index, cx.presence(i)?);
            }
        }
        Ok(())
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
            if self.shared.hidden(collapsed, &self.present, index) {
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
        let items_vacant = self.shared.vacant.borrow();
        let mut collapsed = vec![false; items.len()];
        if self.policy == ToolbarOverflow::Wrap || self.total(&collapsed, gap, more, true) <= inner
        {
            return collapsed;
        }
        let candidate = |index: usize, item: &Meta| {
            item.kind == ItemKind::Group && self.present.present[index] && !items_vacant[index]
        };
        let first: Vec<usize> = items
            .iter()
            .enumerate()
            .filter(|(index, item)| candidate(*index, item) && item.collapse_first)
            .map(|(index, _)| index)
            .collect();
        let rest = items
            .iter()
            .enumerate()
            .rev()
            .filter(|(index, item)| {
                candidate(*index, item) && !item.essential && !first.contains(index)
            })
            .map(|(index, _)| index);
        let order: Vec<usize> = first.iter().copied().chain(rest).collect();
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
                self.shared
                    .ids
                    .borrow_mut()
                    .insert(child.key().to_owned(), child.id().clone());
            }
        }
        let Some(surface) = surface else {
            return Ok(false);
        };
        let toolbar = cx.id();
        let mut moved = false;
        let mut in_strip = 0;
        let mut in_surface = 0;
        for index in 0..self.shared.items.len() {
            let item = &self.shared.items[index];
            let collapsed = item.kind == ItemKind::Group && self.applied[index];
            match item.kind {
                // A separator keeps a retained copy in both presentations.
                ItemKind::Separator => {
                    in_strip += 1;
                    in_surface += 1;
                    continue;
                }
                ItemKind::Spacer => {
                    in_strip += 1;
                    continue;
                }
                ItemKind::Group => {}
            }
            // A group belongs to the strip exactly while it is not collapsed.
            let misplaced = collapsed == strip.contains(&item.key);
            let id = self.shared.ids.borrow().get(&item.key).cloned();
            if let Some(id) = id
                && misplaced
            {
                let (parent, position) = if collapsed {
                    (&surface, in_surface)
                } else {
                    (&toolbar, in_strip)
                };
                cx.request_reparent(&id, parent, position)?;
                moved = true;
            }
            if collapsed {
                in_surface += 1;
            } else {
                in_strip += 1;
            }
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
            let width = self.width(index);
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
                    width,
                    height: self.heights[index].get(),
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
            present: _,
            shown: _,
            widths: _,
            min_widths: _,
            heights: _,
            more_width: _,
            oversized: _,
            lines: _,
        } = next;
        let previous = &self.shared;
        let layout = shared.differs(previous) || policy != self.policy;
        let paint = below != self.below;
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
            .filter(|(key, _)| {
                shared.index(key).is_some_and(|index| {
                    shared.items[index].kind == ItemKind::Group
                        && previous
                            .index(key)
                            .is_some_and(|old| previous.items[old].kind == ItemKind::Group)
                })
            })
            .map(|(key, id)| (key.clone(), id.clone()))
            .collect();
        self.applied = shared.remap(previous, &self.applied, false);
        self.present = self.present.remap(&shared, previous);
        let sizes = |cells: &[Cell<f32>]| -> Vec<Cell<f32>> {
            let values: Vec<f32> = cells.iter().map(Cell::get).collect();
            shared
                .remap(previous, &values, 0.0)
                .into_iter()
                .map(Cell::new)
                .collect()
        };
        self.widths = sizes(&self.widths);
        self.min_widths = sizes(&self.min_widths);
        self.heights = sizes(&self.heights);
        self.shared = shared;
        self.policy = policy;
        self.below = below;
        if layout {
            Some(Invalidation::Layout)
        } else if paint {
            Some(Invalidation::Paint)
        } else {
            None
        }
    }
    fn keyboard_event(
        &mut self,
        _: &mut EventContext,
        _: KeyEvent,
        _: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        Ok(InputOutcome::Ignored)
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let _ = cx.read(&self.shared.open_revision())?;
        let present = self.shared.read_shown(cx)?;
        let desired = self.shared.desired.borrow().clone();
        let mut changed = false;
        if present != self.present {
            self.present = present;
            changed = true;
        }
        if desired != self.applied {
            self.applied = desired;
            changed = true;
        }
        let collapsed = self.policy == ToolbarOverflow::Collapse && self.applied.iter().any(|c| *c);
        if !collapsed {
            self.shared.open.set(false);
        }
        let shown = self.shared.open.get() && collapsed;
        if shown != self.shown {
            self.shown = shown;
            changed = true;
        }
        if self.move_groups(cx)? || changed {
            cx.request_layout();
        }
        Ok(())
    }
    fn child_visible(&self, key: &str) -> bool {
        if key == MORE {
            return self.policy == ToolbarOverflow::Collapse && self.applied.iter().any(|c| *c);
        }
        if key == OVERFLOW {
            return self.shown;
        }
        self.shared
            .index(key)
            .is_none_or(|index| !self.shared.hidden(&self.applied, &self.present, index))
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
        self.shown = false;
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
                let all: Vec<bool> = self
                    .shared
                    .items
                    .iter()
                    .enumerate()
                    .map(|(index, item)| {
                        item.kind == ItemKind::Group
                            && !item.essential
                            && self.present.present[index]
                            && !self.shared.vacant.borrow()[index]
                    })
                    .collect();
                self.total(&all, gap, self.more_width(cx), true)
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
        let width = available.width().map_or(full, |w| w.min(full));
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
        if *self.shared.desired.borrow() != desired {
            *self.shared.desired.borrow_mut() = desired.clone();
        }
        if desired != self.applied {
            cx.request_update();
        }
        let more_visible =
            self.policy == ToolbarOverflow::Collapse && self.applied.iter().any(|c| *c);
        let lines = self.lines(m, Some(inner), gap)?;
        self.lines.set(lines.len().max(1));
        let mut oversized = 0;
        let mut placements: Vec<(usize, Rect)> = Vec::new();
        for (line, entries) in lines.iter().enumerate() {
            let mut before = None;
            let fixed: f32 = entries
                .iter()
                .map(|entry| entry.width + self.gap_before(&mut before, entry.item, gap))
                .sum::<f32>()
                + if more_visible && line + 1 == lines.len() {
                    more + if before.is_none() { 0.0 } else { gap }
                } else {
                    0.0
                };
            let spacers = entries
                .iter()
                .filter(|e| self.shared.items[e.item].kind == ItemKind::Spacer)
                .count();
            let spare = if spacers > 0 {
                (inner - fixed).max(0.0) / spacers as f32
            } else {
                0.0
            };
            // When the line's natural widths exceed `inner`, shrinkable groups
            // give up width proportionally to their shrinkable room down to
            // their floor; any space freed by collapsing other groups is kept
            // by remaining shrinkable groups up to their natural widths.
            let mut allocated: Vec<f32> = entries.iter().map(|e| e.width).collect();
            let deficit = (f64::from(fixed) - f64::from(inner)).max(0.0);
            if deficit > 0.0 {
                let mut total_room = 0.0f64;
                let rooms: Vec<f64> = entries
                    .iter()
                    .map(|e| {
                        let room = (f64::from(e.width) - f64::from(self.floor(e.item))).max(0.0);
                        total_room += room;
                        room
                    })
                    .collect();
                if total_room > 0.0 {
                    let take_ratio = (deficit / total_room).min(1.0);
                    for (slot, (entry, room)) in allocated.iter_mut().zip(entries.iter().zip(rooms))
                    {
                        if room > 0.0 {
                            let floor = self.floor(entry.item);
                            *slot =
                                ((f64::from(entry.width) - room * take_ratio) as f32).max(floor);
                        }
                    }
                }
            }
            let top = pad_y + line as f32 * (band + gap);
            let mut x = pad_x;
            let mut previous = None;
            for (
                &Placement {
                    child,
                    item: index,
                    width: natural_width,
                    height,
                },
                alloc_width,
            ) in entries.iter().zip(allocated)
            {
                let kind = self.shared.items[index].kind;
                x += self.gap_before(&mut previous, index, gap);
                let width = if kind == ItemKind::Spacer {
                    spare
                } else {
                    alloc_width
                };
                let height = if kind == ItemKind::Group && width < natural_width {
                    m.measure(child, Constraints::new(Some(width), Some(band))?)?
                        .height()
                } else {
                    height
                };
                if height > band {
                    oversized += 1;
                }
                let y = top + (band - height.min(band)) / 2.0;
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
                let y = pad_y + (band - size_more.height().min(band)) / 2.0;
                placements.push((
                    i,
                    rect(x, y, size_more.width(), size_more.height().min(band))?,
                ));
            } else if key == OVERFLOW {
                let viewport = m.viewport();
                let popup = m.measure(
                    i,
                    Constraints::new(Some(viewport.width()), Some(viewport.height()))?,
                )?;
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
        if *self.shared.vacant.borrow() != self.present.vacant {
            cx.request_update();
        }
        Ok(())
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let size = p.size();
        p.fill_rect(Rect::from_size(size), p.color(ColorRole::SurfaceContainer));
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
            InspectValue::Number(self.present.present.iter().filter(|p| !**p).count() as f64),
        );
        d.properties.insert(
            "collapsed_keys".into(),
            InspectValue::List(
                self.shared
                    .items
                    .iter()
                    .enumerate()
                    .filter(|(index, item)| item.kind == ItemKind::Group && self.applied[*index])
                    .map(|(_, item)| InspectValue::Text(item.key.clone()))
                    .collect(),
            ),
        );
        d.properties
            .insert("overflow_open".into(), InspectValue::Bool(self.shown));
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
    present: Shown,
    pending_background: Cell<Option<Paint>>,
    painted_background: RefCell<Option<Paint>>,
    painted_border: Cell<Option<(f32, Color)>>,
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
            present: _,
            pending_background: _,
            painted_background: _,
            painted_border: _,
        } = next;
        self.applied = shared.remap(&self.shared, &self.applied, false);
        self.present = self.present.remap(&shared, &self.shared);
        let changed = shared.differs(&self.shared);
        self.shared = shared;
        changed.then_some(Invalidation::Layout)
    }
    fn cursor(&self, _: Point) -> Option<CursorIcon> {
        Some(CursorIcon::Default)
    }
    fn keyboard_event(
        &mut self,
        _: &mut EventContext,
        _: KeyEvent,
        _: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        Ok(InputOutcome::Ignored)
    }
    fn clips_children(&self) -> bool {
        false
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let present = self.shared.read_shown(cx)?;
        let desired = self.shared.desired.borrow().clone();
        // Record the groups held here, and keep children in item order: a new
        // description may reorder groups that stay collapsed here.
        let mut current: Vec<(usize, WidgetId)> = Vec::new();
        for child in cx.children() {
            let Some(index) = self.shared.index(child.key()) else {
                continue;
            };
            if self.shared.items[index].kind == ItemKind::Group {
                self.shared
                    .ids
                    .borrow_mut()
                    .insert(child.key().to_owned(), child.id().clone());
            }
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
        if desired != self.applied || present != self.present {
            self.applied = desired;
            self.present = present;
            cx.request_layout();
        }
        Ok(())
    }
    fn child_visible(&self, key: &str) -> bool {
        self.shared
            .index(key)
            .is_some_and(|index| self.shared.overflowed(&self.applied, &self.present, index))
    }
    fn measure(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        let gap = cx.metric(MetricRole::ItemGap);
        let pad = cx.metric(MetricRole::ControlPaddingX);
        let limit = available.width().map(|w| (w - 2.0 * pad).max(0.0));
        let unbounded = Constraints::new(None, None)?;
        let mut width: f32 = 0.0;
        let mut height = 0.0;
        let mut started = false;
        for i in 0..cx.len() {
            // Measure groups at their natural width first so a shrinkable group's
            // `with_grow` children do not expand the overflow popup to the whole
            // viewport width; only clamp when natural width exceeds the offer.
            let natural = cx.measure(i, unbounded)?;
            let size = match limit {
                Some(limit) if natural.width() > limit => {
                    cx.measure(i, Constraints::new(Some(limit), None)?)?
                }
                _ => natural,
            };
            width = width.max(size.width());
            height += size.height();
            let presence = cx.presence(i)?;
            if let Some(index) = self.shared.index(cx.key(i)?) {
                self.shared.note_vacancy(index, presence);
            }
            // A group whose controls show nothing takes no gap.
            if presence == Presence::Shown && std::mem::replace(&mut started, true) {
                height += gap;
            }
        }
        Size::new(width + 2.0 * pad, height + 2.0 * pad).map_err(Into::into)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        if *self.shared.desired.borrow() != self.applied
            || *self.shared.vacant.borrow() != self.present.vacant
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
        let unbounded = Constraints::new(None, None)?;
        let mut y = pad;
        let mut started = false;
        for i in 0..cx.len() {
            let key = cx.measurement().key(i)?;
            let is_separator = self
                .shared
                .index(key)
                .is_some_and(|index| self.shared.items[index].kind == ItemKind::Separator);
            let (child, width) = if is_separator {
                let child = cx.measure(i, Constraints::new(Some(inner), None)?)?;
                (child, child.width().max(inner))
            } else {
                // Keep groups at their natural width unless they exceed `inner`,
                // so a shrinkable single-control group with auto `with_grow(1)`
                // does not stretch across a wider overflow popup.
                let natural = cx.measure(i, unbounded)?;
                if natural.width() > inner {
                    let shrunk = cx.measure(i, Constraints::new(Some(inner), None)?)?;
                    (shrunk, shrunk.width())
                } else {
                    (natural, natural.width())
                }
            };
            if cx.measurement().presence(i)? == Presence::Shown
                && std::mem::replace(&mut started, true)
            {
                y += gap;
            }
            cx.place(i, rect(pad, y, width, child.height())?)?;
            y += child.height();
        }
        Ok(())
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let bounds = Rect::from_size(p.size());
        let shape = crate::shared::chrome::rounded(p.metric(MetricRole::CornerRadius))?;
        p.shadow_shape(
            bounds,
            shape,
            crate::shared::surface::POPUP_SHADOW,
            p.color(ColorRole::Shadow),
        );
        let fill = p.resolve_paint(PaintRole::PopupBackground, bounds);
        if let Some(fill) = &fill {
            p.fill_shape(bounds, shape, fill.clone())?;
        }
        self.pending_background.set(fill);
        Ok(())
    }
    fn paint_foreground(&self, p: &mut Painter) -> Result<(), DrawError> {
        let width = Length::new(p.metric(MetricRole::BorderWidth))?;
        let color = p.color(ColorRole::PanelBorder);
        p.stroke_shape(
            Rect::from_size(p.size()),
            crate::shared::chrome::rounded(p.metric(MetricRole::CornerRadius))?,
            width,
            color,
        )?;
        *self.painted_background.borrow_mut() = self.pending_background.take();
        self.painted_border
            .set((width.get() > 0.).then_some((width.get(), color)));
        Ok(())
    }
    fn inspect(&self) -> ComponentDetails {
        let mut d = ComponentDetails::default();
        d.box_model.background = self.painted_background.borrow().as_ref().map(Into::into);
        d.box_model.border = self
            .painted_border
            .get()
            .map(|(width, color)| BorderInspection {
                width,
                paint: color.into(),
            });
        d.properties.insert(
            "groups".into(),
            InspectValue::Number(self.applied.iter().filter(|c| **c).count() as f64),
        );
        d
    }
}
