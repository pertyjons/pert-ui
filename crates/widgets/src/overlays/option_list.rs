//! The list of rows shared by menus and selects.

use crate::*;
use crate::{
    ActivationState,
    controls::choice::validate,
    shared::{
        caption::{fit_line, report_fits},
        chrome::rounded,
        control_binding::{ValueBinding, same_binding},
        keys::{activation_key, key_result},
        support::rect,
    },
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

/// How a row that opens a submenu responds to the pointer, chosen for a whole
/// menu with [`Menu::submenu_opening`], [`ContextMenu::submenu_opening`] or
/// [`MenuBar::submenu_opening`](crate::MenuBar::submenu_opening).
///
/// Either way a click on the row, Enter, Space and Right open its submenu at
/// once, and Left closes it; the setting only decides whether the pointer
/// resting on a row is enough.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::{Menu, MenuItem, Runtime, SubmenuOpening};
/// let ui = Runtime::with_fonts(pert_ui::FontSource::none());
/// let menu = Menu::new(&ui, "File", vec![
///     MenuItem::submenu("recent", "Recent", vec![
///         MenuItem::new("first", "first.txt", |_| Ok(())),
///     ]),
/// ])?
/// // Submenus wait for a click instead of opening under a resting pointer.
/// .submenu_opening(SubmenuOpening::Click);
/// # let _ = menu;
/// # Ok::<(), pert_ui::ChoiceError>(())
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SubmenuOpening {
    /// The default. A submenu opens once the pointer has rested on its row
    /// for [`SubmenuOpening::HOVER_DELAY`], and an open submenu closes once
    /// the pointer has rested that long on another row of the same level.
    /// Rows the pointer only crosses change nothing, so the pointer can move
    /// diagonally into an open submenu; when it leaves the level's rows, the
    /// highlight returns to the row whose submenu is open. Only pointer
    /// motion that takes the highlight counts: a menu opened by key over a
    /// stationary pointer opens no submenu. A rest ends without effect when
    /// the pointer moves on to a separator, a disabled row or the scrollbar,
    /// when a key is pressed at any level of the menu, and when the row is
    /// no longer enabled as the delay ends.
    #[default]
    Hover,
    /// The pointer only highlights rows. A submenu opens by a click on its
    /// row or by key, and stays open until another one is opened, a key
    /// closes it or the menu closes.
    Click,
}
impl SubmenuOpening {
    /// How long the pointer rests on a row before [`Self::Hover`] opens or
    /// closes a submenu: 250 milliseconds.
    pub const HOVER_DELAY: Duration = Duration::from_millis(250);
}
/// What a menu level's list does about the row the pointer rests on.
pub(crate) struct HoverOpen<T> {
    /// The owning menu's setting, shared by every level of its description.
    pub(crate) opening: Rc<Cell<SubmenuOpening>>,
    /// Counts the key presses any level of the chain has taken. A rest that
    /// began before a press is void: the keyboard decided since, possibly in
    /// a submenu this level's timer knows nothing about.
    pub(crate) keys: Rc<Cell<u64>>,
    /// Shows the rested row's submenu, or closes the level's open one when
    /// the row has none.
    pub(crate) rest: crate::overlays::option_list::Chosen<T>,
}

pub(crate) type MenuAction = Box<dyn FnMut(&mut EventContext) -> Result<(), RuntimeError>>;
pub(crate) type ReceiptSink =
    Box<dyn FnMut(&mut EventContext, CommandReceipt) -> Result<(), RuntimeError>>;
/// A settings row's own write: the new checked state, or `None` when it wrote
/// nothing (a radio row whose value was already selected).
pub(crate) type SettingWrite = Box<dyn FnMut() -> Result<Option<bool>, RuntimeError>>;
pub(crate) type ChangeHandler = Box<dyn FnMut(&mut EventContext, bool) -> Result<(), RuntimeError>>;
type MarkRead = Box<dyn Fn(&mut UpdateContext) -> Result<bool, RuntimeError>>;
pub(crate) type ChainClose = Rc<dyn Fn(&mut EventContext) -> Result<(), RuntimeError>>;
pub(crate) type Sideways = Rc<dyn Fn(isize) -> Result<(), RuntimeError>>;

/// How a menu row presents its two-state mark.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum MarkStyle {
    /// An independent on/off setting, drawn as a check mark.
    Check,
    /// One of several exclusive settings, drawn as a dot.
    Radio,
}
pub(crate) struct Mark {
    pub(crate) style: MarkStyle,
    pub(crate) read: MarkRead,
}
/// A shortcut shown in a menu row: fixed, or following a command's aliases.
pub(crate) enum Shortcut {
    Fixed(KeyChord),
    Live(ReadSignal<Vec<KeyChord>>),
}
/// Per-row presentation beyond the rich label.
pub(crate) struct RowExtras {
    /// Reserve the space other rows already include in their rich labels.
    pub(crate) reserve_icon: bool,
    pub(crate) shortcut: Option<Shortcut>,
    pub(crate) shown: Option<String>,
    pub(crate) mark: Option<Mark>,
    pub(crate) checked: bool,
}
/// What a menu's list knows beyond its rows: which rows open a submenu, which
/// submenu is open, and each row's shortcut and mark, so inspection can describe
/// commands and branches.
pub(crate) struct MenuRows {
    pub(crate) keys: Vec<String>,
    pub(crate) branches: Vec<String>,
    pub(crate) level: Slot<Rc<LevelState>>,
    pub(crate) extras: Vec<RowExtras>,
    pub(crate) shortcut_text: RefCell<Vec<Option<TextLayout>>>,
}
impl MenuRows {
    pub(crate) fn marked(&self) -> bool {
        self.extras.iter().any(|extra| extra.mark.is_some())
    }
    /// Key of the submenu this list's level shows, read without subscribing.
    pub(crate) fn open_key(&self) -> Option<String> {
        self.level.get().current()
    }
    /// Takes a new description's rows, keeping the mounted level state and the
    /// prepared shortcut text, which the next arrangement refreshes. Returns
    /// whether the rows, as opposed to their callbacks, changed.
    pub(crate) fn adopt(&mut self, next: Self) -> bool {
        let Self {
            keys,
            branches,
            level: _,
            extras,
            shortcut_text: _,
        } = next;
        let changed = self.keys != keys
            || self.branches != branches
            || self
                .extras
                .iter()
                .zip(&extras)
                .any(|(a, b)| a.reserve_icon != b.reserve_icon);
        self.keys = keys;
        self.branches = branches;
        self.extras = extras;
        changed
    }
}

/// A value the callbacks of one menu description share, which reconciliation
/// points at the mounted menu's value.
///
/// Every component of a menu takes the callbacks of a new description when it
/// is reconciled, while the mounted menu keeps its open state. Callbacks
/// therefore reach state through a slot: the mounted owner points the new
/// description's slot at its own state, so callbacks built by any description
/// act on the one mounted menu.
pub(crate) struct Slot<T>(Rc<RefCell<T>>);
impl<T> Clone for Slot<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}
impl<T: Clone> Slot<T> {
    pub(crate) fn new(value: T) -> Self {
        Self(Rc::new(RefCell::new(value)))
    }
    pub(crate) fn get(&self) -> T {
        self.0.borrow().clone()
    }
    pub(crate) fn set(&self, value: T) {
        *self.0.borrow_mut() = value;
    }
}

/// Which submenu one menu level shows.
///
/// Keyed rather than positional, so an open submenu survives rows being added,
/// removed or reordered around its row.
pub(crate) struct LevelState {
    pub(crate) open: Signal<Option<String>>,
    /// An open key whose row a description removed. Writes are not permitted
    /// during reconciliation, so the key stays in `open` but counts as closed
    /// until the next write, and a row re-added under it does not reopen.
    closed: RefCell<Option<String>>,
}
impl LevelState {
    pub(crate) fn new<S>(like: &Signal<S>) -> Rc<Self> {
        Rc::new(Self {
            open: like.sibling(None),
            closed: RefCell::new(None),
        })
    }
    /// The shown key among `open`, a value of the open-state signal.
    pub(crate) fn shown(&self, open: Option<String>) -> Option<String> {
        open.filter(|key| self.closed.borrow().as_ref() != Some(key))
    }
    /// The shown key, read without subscribing.
    pub(crate) fn current(&self) -> Option<String> {
        self.shown(self.open.get().ok().flatten())
    }
    /// Opens the submenu keyed `key`, or closes the open one.
    pub(crate) fn set_open(&self, key: Option<String>) -> Result<(), RuntimeError> {
        let stale = self.closed.borrow_mut().take();
        if stale.is_some() && stale == key {
            // The signal still holds this key; clear it first so the level is
            // notified that its submenu opens.
            self.open.set(None)?;
        }
        self.open.set(key)
    }
    /// Closes, until the next write, an open submenu whose row is not among
    /// `branches`.
    pub(crate) fn retain(&self, branches: &[String]) {
        if let Some(open) = self.current()
            && !branches.contains(&open)
        {
            *self.closed.borrow_mut() = Some(open);
        }
    }
}

pub(crate) type Chosen<T> = Box<dyn FnMut(&T, &mut EventContext) -> Result<(), RuntimeError>>;
/// Row positions of an option list. A menu branch shares them to place a
/// submenu beside its row; a separator or a group heading adds a band before
/// its row.
#[derive(Default)]
pub(crate) struct RowGeometry {
    row: Cell<f32>,
    band: Cell<f32>,
    /// Height of a group heading's band.
    heading: Cell<f32>,
    pub(crate) offset: Cell<f32>,
    /// Indices of the rows preceded by a separator band, ascending and never 0.
    /// A reconciled menu list takes a new description's separators; a
    /// dropdown's list derives them from its options' groups at arrangement.
    separators: RefCell<Vec<usize>>,
    /// Indices of the rows preceded by a group heading, ascending, never
    /// shared with a separator. Only a dropdown's list has headings.
    headings: RefCell<Vec<usize>>,
    /// Number of rows, whose total extent bounds the offset.
    count: Cell<usize>,
    /// A row the list asked to scroll into view at the next arrangement.
    reveal: Cell<Option<usize>>,
}
impl RowGeometry {
    /// Scrolls row `index` into a viewport of `height`; returns whether the
    /// offset changed. The row comes first: it is shown whole where it fits,
    /// and the first row of a group brings as much of its heading as fits
    /// above it, so a heading never takes the room of its row.
    fn reveal_row(&self, index: usize, height: f32) -> bool {
        let before = self.offset.get();
        let row_top = self.top(index);
        let bottom = row_top + self.row.get();
        let lead = if self.headings.borrow().binary_search(&index).is_ok() {
            self.heading.get()
        } else {
            0.0
        };
        let offset = self.offset.get();
        if self.row.get() >= height {
            // Not even the row fits: show its top.
            if row_top != offset {
                self.offset.set(row_top);
            }
        } else if row_top - lead < offset {
            self.offset.set((row_top - lead).max(bottom - height));
        } else if bottom > offset + height {
            self.offset.set((bottom - height).max(0.0));
        }
        self.clamp(height);
        self.offset.get() != before
    }
    /// The first of the `count` rows for which `past` holds, or `count`.
    /// Rows run downward, so `past` must turn true at some row and stay
    /// true below it; a binary search over the rows then finds it.
    fn first_row(count: usize, past: impl Fn(usize) -> bool) -> usize {
        let (mut low, mut high) = (0, count);
        while low < high {
            let middle = low + (high - low) / 2;
            if past(middle) {
                high = middle;
            } else {
                low = middle + 1;
            }
        }
        low
    }
    /// The rows of `count` that reach into the band from `from` to `to`
    /// unscrolled: the first row whose bottom is below `from`, up to the
    /// first row whose top is at or below `to`.
    fn rows_between(&self, count: usize, from: f32, to: f32) -> std::ops::Range<usize> {
        let row = self.row.get();
        let start = Self::first_row(count, |index| self.top(index) + row > from);
        let end = Self::first_row(count, |index| self.top(index) >= to).max(start);
        start..end
    }
    fn clamp(&self, height: f32) {
        let most = (self.top(self.count.get()) - height).max(0.0);
        self.offset.set(self.offset.get().clamp(0.0, most));
    }
    /// Applies a requested reveal for a viewport of `height`, then keeps the
    /// offset inside the rows. Whichever arrangement comes first applies it: a
    /// menu branch, which places the list at its own size and an open submenu
    /// from the offset, or the list itself. Before the rows were ever measured
    /// the request waits for the list's own arrangement; no submenu can be open
    /// from rows nobody has seen.
    pub(crate) fn settle(&self, height: f32) {
        if self.row.get() > 0.0
            && let Some(index) = self.reveal.take()
        {
            self.reveal_row(index, height);
        }
        self.clamp(height);
    }
    /// Unscrolled top of a row; the top of the row count is the list's height.
    /// The bands are ascending, so counting the ones before a row is a binary
    /// search, and a list with a heading before every row stays cheap.
    pub(crate) fn top(&self, index: usize) -> f32 {
        let before =
            |bands: &RefCell<Vec<usize>>| bands.borrow().partition_point(|s| *s <= index) as f32;
        index as f32 * self.row.get()
            + before(&self.separators) * self.band.get()
            + before(&self.headings) * self.heading.get()
    }
    /// The number of rows wholly inside a viewport of `height` at the current
    /// offset, at least one: the step of PageUp and PageDown.
    fn page(&self, height: f32) -> usize {
        let (offset, row) = (self.offset.get(), self.row.get());
        let count = self.count.get();
        let first = Self::first_row(count, |index| self.top(index) >= offset);
        let end = Self::first_row(count, |index| self.top(index) + row > offset + height);
        end.saturating_sub(first).max(1)
    }
    /// The row under an unscrolled vertical position; none over a band.
    fn index_at(&self, y: f32, count: usize) -> Option<usize> {
        let row = self.row.get();
        let index = Self::first_row(count, |index| self.top(index) + row > y);
        (index < count && y >= self.top(index)).then_some(index)
    }
}
/// A menu row's bound text and the decorations drawn around it.
pub(crate) struct LiveLabel {
    pub(crate) index: usize,
    pub(crate) text: TextSource,
    pub(crate) leading: Option<IconSource>,
    pub(crate) submenu: bool,
    /// The text last read from the binding, kept across redescriptions with
    /// the same binding.
    pub(crate) read: Option<RichText>,
}
impl LiveLabel {
    /// The row's content: `text` with its leading icon and submenu chevron.
    fn compose(&self, text: RichText) -> RichText {
        let mut content = text;
        if let Some(icon) = &self.leading {
            content = content.leading_icon(icon.clone());
        }
        if self.submenu {
            content = content.trailing_icon(Icon::ChevronRight);
        }
        content
    }
}

/// A dropdown's derived bands: the rows preceded by a separator, and the
/// rows preceded by a heading with its text.
type GroupBands<'a> = (Vec<usize>, Vec<(usize, &'a str)>);

pub(crate) struct OptionList<T> {
    options: Vec<Choice<T>>,
    pub(crate) source: Option<ReadSignal<Vec<Choice<T>>>>,
    /// Per-option live enablement, by index into `options`. Menus use it so an
    /// action can gray out while its list stays retained.
    pub(crate) enablement: Vec<(usize, crate::Permission)>,
    /// Per-option bound text, by index into `options`, for menu rows whose
    /// label is a binding.
    pub(crate) labels: Vec<LiveLabel>,
    selected: Option<Rc<dyn ValueBinding<T>>>,
    /// False when the owning control was described as disabled: an open list
    /// then refuses choices like a read-only binding does.
    pub(crate) enabled: bool,
    pub(crate) availability: Permission,
    /// The owning dropdown's own restriction on editing.
    pub(crate) editability: Permission,
    pub(crate) editable: bool,
    /// The owning dropdown is enabled and read-only: by its binding or by
    /// `editability`. An open list then keeps its focus, so it stays open,
    /// and refuses every choice.
    pub(crate) read_only: bool,
    active: Option<T>,
    /// Whether the pointer owns the highlight: it moved over this list, armed
    /// a press on it or scrolled it since the list was last shown, a key took
    /// the highlight or the pointer left. Only then does a move, including the runtime's
    /// refreshed one under a stationary pointer, set the active row.
    pointer_owns: bool,
    /// The window position of the last move, refreshed or not, press or leave
    /// this list received, whether or not it was editable. A host move at
    /// the same position is no motion. Never cleared: a list shown again, or
    /// made editable again, compares with it.
    last_pointer: Option<crate::Point>,
    pressed: Option<T>,
    retargeted: bool,
    /// A redescription brought new options: once they validate, the update
    /// returns the highlight to the selection. A list that fails validation
    /// keeps its last valid highlight.
    rehighlight: bool,
    input: ActivationState,
    on_choose: Chosen<T>,
    pub(crate) on_right: Option<Chosen<T>>,
    pub(crate) on_left: Option<MenuAction>,
    /// Present for a menu level: what the row the pointer rests on does about
    /// the level's submenus. The list's timer belongs to it.
    pub(crate) hover: Option<HoverOpen<T>>,
    /// The chain's key-press count when the pending rest began.
    rest_keys: u64,
    /// A rest is pending on the active row.
    resting: bool,
    /// A redescription or an enablement change dropped the pending rest with
    /// the rest of the list's input; the next move over the same row, which
    /// the layout after it refreshes, begins it again.
    rest_dropped: bool,
    /// Present when the rows are menu commands rather than options of a value.
    pub(crate) menu: Option<MenuRows>,
    text: RefCell<Vec<TextLayout>>,
    /// The accessibility name, from the string table.
    name: String,
    /// What the shortened labels and headings show.
    shortened: RefCell<Vec<String>>,
    /// Prepared group headings, in the order of `geometry.headings`.
    heading_text: RefCell<Vec<TextLayout>>,
    pub(crate) geometry: Rc<RowGeometry>,
    descriptions: RefCell<Vec<Option<TextLayout>>>,
    viewport: Cell<Size>,
    /// The scrollbar's theme extents, read at arrangement.
    bar_extents: Cell<crate::shared::scrollbar::ScrollbarMetrics>,
    /// Where a held press grabbed the scrollbar thumb, while it is dragged.
    bar_drag: Option<crate::ScrollbarGrab>,
    /// Whether the pointer is over the scrollbar's lane.
    bar_hover: bool,
}
impl<T: Clone + Eq + 'static> OptionList<T> {
    pub(crate) fn new(
        options: Vec<Choice<T>>,
        selected: Option<Rc<dyn ValueBinding<T>>>,
        on_choose: Chosen<T>,
    ) -> Self {
        Self::with_separators(options, selected, on_choose, Vec::new())
    }
    pub(crate) fn with_separators(
        options: Vec<Choice<T>>,
        selected: Option<Rc<dyn ValueBinding<T>>>,
        on_choose: Chosen<T>,
        separators: Vec<usize>,
    ) -> Self {
        Self {
            options,
            source: None,
            enablement: Vec::new(),
            labels: Vec::new(),
            selected,
            enabled: true,
            availability: Permission::allowed(),
            editability: Permission::allowed(),
            editable: true,
            read_only: false,
            active: None,
            pointer_owns: false,
            last_pointer: None,
            pressed: None,
            retargeted: false,
            rehighlight: false,
            input: ActivationState::default(),
            on_choose,
            on_right: None,
            on_left: None,
            hover: None,
            rest_keys: 0,
            resting: false,
            rest_dropped: false,
            menu: None,
            text: RefCell::new(Vec::new()),
            name: crate::UiStrings::english()
                .text(crate::StringRole::SelectOptions)
                .into(),
            shortened: RefCell::default(),
            heading_text: RefCell::new(Vec::new()),
            geometry: Rc::new(RowGeometry {
                separators: RefCell::new(separators),
                ..RowGeometry::default()
            }),
            descriptions: RefCell::default(),
            viewport: Cell::new(Size::ZERO),
            bar_extents: Cell::new(crate::shared::scrollbar::ScrollbarMetrics::STANDARD),
            bar_drag: None,
            bar_hover: false,
        }
    }
    /// The overlay scrollbar over the rows, while they overflow their
    /// viewport. It lies inside the rows' trailing padding, so no lane is
    /// reserved, and never over a description footer.
    fn bar(&self) -> Option<crate::shared::scrollbar::ScrollbarGeometry> {
        let viewport = self.viewport.get();
        if self.max_offset() <= 0.0 || viewport.height() <= 0.0 {
            return None;
        }
        crate::shared::scrollbar::geometry(
            self.bar_extents.get(),
            Rect::from_size(viewport),
            true,
            self.geometry.top(self.options.len()),
            self.geometry.offset.get(),
            0.0,
        )
        .ok()
    }
    /// Scrolls so the thumb position grabbed at `grab` follows `point`.
    fn drag_bar(&self, cx: &mut EventContext, point: Point, grab: crate::ScrollbarGrab) {
        if let Some(next) = self.bar().and_then(|bar| {
            bar.offset_for_pointer(point, grab)
                .map(|offset| offset as f32)
        }) && self.geometry.offset.replace(next) != next
        {
            // A menu branch places an open submenu from the offset.
            cx.invalidate(Invalidation::Layout);
        }
    }
    /// Ends a scrollbar drag and its emphasis, as every cancellation of the
    /// list's pending input does; returns whether a drag was held, whose
    /// pointer capture the caller then releases.
    fn end_bar_drag(&mut self) -> bool {
        self.bar_hover = false;
        self.bar_drag.take().is_some()
    }
    fn set_bar_hover(&mut self, cx: &mut EventContext, hover: bool) {
        if self.bar_hover != hover {
            self.bar_hover = hover;
            cx.invalidate(Invalidation::Paint);
        }
    }
    fn paint_bar(&self, p: &mut Painter) {
        if let Some(bar) = self.bar() {
            bar.paint(p, self.bar_hover || self.bar_drag.is_some());
        }
    }
    /// The bands a dropdown's list puts between its rows: a heading before
    /// each run of options whose group differs from the option before it,
    /// and a separator where grouped options give way to ungrouped ones. A
    /// menu's separators come from its description and its rows have no
    /// groups, so it gets `None`.
    fn group_bands(&self) -> Option<GroupBands<'_>> {
        if self.menu.is_some() {
            return None;
        }
        let (mut separators, mut headings) = (Vec::new(), Vec::new());
        let mut previous = None;
        for (index, option) in self.options.iter().enumerate() {
            let group = option.group();
            if group != previous {
                match group {
                    Some(label) => headings.push((index, label)),
                    None => separators.push(index),
                }
            }
            previous = group;
        }
        Some((separators, headings))
    }
    fn heading_height(cx: &MeasureContext<'_>, text: &TextLayout) -> f32 {
        text.size().height() + 1.5 * cx.metric(MetricRole::ControlPaddingY)
    }
    fn description_layouts(
        &self,
        cx: &MeasureContext<'_>,
        width: f32,
    ) -> Result<Vec<Option<TextLayout>>, RuntimeError> {
        if !self
            .options
            .iter()
            .any(|option| option.description().is_some())
        {
            return Ok(Vec::new());
        }
        let width = (width - 2.0 * cx.metric(MetricRole::ControlPaddingX)).max(0.0);
        self.options
            .iter()
            .map(|choice| {
                choice
                    .description()
                    .map(|text| cx.text(text, Some(width), TextStyle::Caption))
                    .transpose()
            })
            .collect()
    }

    fn footer_height(descriptions: &[Option<TextLayout>], cx: &MeasureContext<'_>) -> f32 {
        descriptions
            .iter()
            .flatten()
            .map(|text| text.size().height() + 2.0 * cx.metric(MetricRole::ControlPaddingY))
            .fold(0.0, f32::max)
    }

    fn paint_rows(&self, p: &mut Painter) -> Result<(), DrawError> {
        let size = self.viewport.get();
        let geometry = &self.geometry;
        let h = geometry.row.get();
        let offset = geometry.offset.get();
        let pad = p.metric(MetricRole::ControlPaddingX);
        let band = geometry.band.get();
        // Only the rows in view, and the bands before them, are painted. The
        // band before the first row below the view can still reach into it.
        let shown = geometry.rows_between(self.options.len(), offset, offset + size.height());
        let last = shown.end;
        let in_view = |bands: &[usize]| {
            bands.partition_point(|s| *s < shown.start)..bands.partition_point(|s| *s <= last)
        };
        let separators = geometry.separators.borrow();
        for index in &separators[in_view(&separators)] {
            let top = geometry.top(*index) - band - offset;
            if top + band <= 0.0 || top >= size.height() {
                continue;
            }
            let line = p.metric(MetricRole::BorderWidth).min(band);
            p.fill_line(
                rect(0.0, top + (band - line) / 2.0, size.width(), line)?,
                p.color(ColorRole::Divider),
            );
        }
        let heading = geometry.heading.get();
        let headings = geometry.headings.borrow();
        let heading_text = self.heading_text.borrow();
        let range = in_view(&headings);
        for (index, text) in headings[range.clone()]
            .iter()
            .zip(heading_text.get(range).into_iter().flatten())
        {
            let top = geometry.top(*index) - heading - offset;
            if top + heading <= 0.0 || top >= size.height() {
                continue;
            }
            // Clipped like a row's label, so the trailing padding that holds
            // the scrollbar stays clear of a long heading.
            p.with_clip(
                Rect::new(pad, top, (size.width() - 2.0 * pad).max(0.0), heading)?,
                |p| {
                    text.paint(
                        p,
                        crate::Point::new(pad, top + p.metric(MetricRole::ControlPaddingY))?,
                        p.color(ColorRole::Muted),
                    )
                },
            )?;
        }
        let shortcuts = self.menu.as_ref().map(|menu| menu.shortcut_text.borrow());
        for (i, (c, text)) in self
            .options
            .iter()
            .zip(self.text.borrow().iter())
            .enumerate()
            .skip(shown.start)
            .take(shown.len())
        {
            let top = geometry.top(i) - offset;
            if top + h <= 0.0 || top >= size.height() {
                continue;
            }
            let active = self.active.as_ref() == Some(c.value());
            let rect = rect(0.0, top, size.width(), h)?;
            if active {
                p.fill_rect(rect, p.color(ColorRole::Primary));
            }
            let color = p.color(if !self.editable || !c.is_enabled() {
                ColorRole::Muted
            } else if active {
                ColorRole::OnPrimary
            } else {
                ColorRole::OnSurface
            });
            let shortcut = shortcuts
                .as_ref()
                .and_then(|all| all.get(i))
                .and_then(|s| s.as_ref());
            let extra = self.menu.as_ref().and_then(|menu| menu.extras.get(i));
            let (label_x, label_right) = self.label_span(i, size.width(), p);
            p.with_clip(
                Rect::new(label_x, top, (label_right - label_x).max(0.0), h)?,
                |p| {
                    text.paint(
                        p,
                        crate::Point::new(label_x, top + (h - text.size().height()) / 2.0)?,
                        color,
                    )
                },
            )?;
            if let Some(extra) = extra
                && extra.checked
                && let Some(mark) = &extra.mark
            {
                let side = p.metric(MetricRole::IconSize).min(h);
                match mark.style {
                    MarkStyle::Check => p.icon(
                        Icon::Check,
                        Rect::new(pad, top + (h - side) / 2.0, side, side)?,
                        color,
                    )?,
                    MarkStyle::Radio => {
                        let dot = side * 0.4;
                        p.fill_shape(
                            Rect::new(pad + (side - dot) / 2.0, top + (h - dot) / 2.0, dot, dot)?,
                            rounded(dot / 2.0)?,
                            color,
                        )?;
                    }
                }
            }
            if let Some(shortcut) = shortcut {
                let sx = (size.width() - pad - shortcut.size().width()).max(pad);
                p.with_clip(
                    Rect::new(pad, top, (size.width() - 2.0 * pad).max(0.0), h)?,
                    |p| {
                        shortcut.paint(
                            p,
                            crate::Point::new(sx, top + (h - shortcut.size().height()) / 2.0)?,
                            p.color(if active && self.editable && c.is_enabled() {
                                ColorRole::OnPrimary
                            } else {
                                ColorRole::Muted
                            }),
                        )
                    },
                )?;
            }
        }
        // The highlighted row's `Primary` fill is the whole indication, also
        // of focus: a ring inside it would only frame the fill.
        Ok(())
    }
    fn max_offset(&self) -> f32 {
        (self.geometry.top(self.options.len()) - self.viewport.get().height()).max(0.0)
    }
    fn active_index(&self) -> Option<usize> {
        self.active
            .as_ref()
            .and_then(|v| self.options.iter().position(|c| c.value() == v))
    }
    /// Scrolls the active option into view now, from an event; returns whether
    /// the offset changed. A menu branch places its open submenu from the
    /// offset, so a caller that changes it invalidates layout rather than paint.
    fn reveal_active(&self) -> bool {
        self.geometry.count.set(self.options.len());
        match self.active_index() {
            Some(index) => self
                .geometry
                .reveal_row(index, self.viewport.get().height()),
            None => false,
        }
    }
    fn hit(&self, cx: &EventContext, e: PointerEvent) -> Option<T> {
        if !cx.pointer_inside() || self.geometry.row.get() <= 0.0 {
            return None;
        }
        let local = cx.to_local(e.position())?;
        if local.y() >= self.viewport.get().height() {
            return None;
        }
        let index = self
            .geometry
            .index_at(local.y() + self.geometry.offset.get(), self.options.len())?;
        self.options
            .get(index)
            .filter(|o| o.is_enabled())
            .map(|o| o.value().clone())
    }
    /// Where row `index`'s label starts and ends in a list `width` wide:
    /// after the padding, the mark column and an icon's place, and before the
    /// row's prepared shortcut.
    fn label_span(
        &self,
        index: usize,
        width: f32,
        metrics: &impl crate::MetricSource,
    ) -> (f32, f32) {
        let pad = metrics.metric(MetricRole::ControlPaddingX);
        let gap = metrics.metric(MetricRole::IconGap);
        let mut left = pad;
        let mut right = width - pad;
        if let Some(menu) = &self.menu {
            if menu.marked() {
                left += metrics.metric(MetricRole::IconSize) + gap;
            }
            left += Self::icon_indent(menu.extras.get(index), metrics);
            if let Some(Some(shortcut)) = menu.shortcut_text.borrow().get(index) {
                right -= shortcut.size().width() + gap;
            }
        }
        (left, right.max(left))
    }
    fn icon_indent(
        extra: Option<&crate::overlays::option_list::RowExtras>,
        metrics: &impl crate::MetricSource,
    ) -> f32 {
        if extra.is_some_and(|row| row.reserve_icon) {
            metrics.metric(MetricRole::IconSize) + metrics.metric(MetricRole::IconGap)
        } else {
            0.0
        }
    }
    /// Widths a menu adds around its labels: the mark column before them and the
    /// shortcut column, with its separating gap, after them.
    fn columns(&self, cx: &MeasureContext<'_>) -> Result<(f32, f32), RuntimeError> {
        let Some(menu) = &self.menu else {
            return Ok((0.0, 0.0));
        };
        let lead = if menu.marked() {
            cx.metric(MetricRole::IconSize) + cx.metric(MetricRole::IconGap)
        } else {
            0.0
        };
        let mut widest: f32 = 0.0;
        for shown in menu.extras.iter().filter_map(|extra| extra.shown.as_ref()) {
            widest = widest.max(cx.text(shown, None, TextStyle::Body)?.size().width());
        }
        let trail = if widest > 0.0 {
            cx.metric(MetricRole::SectionGap) + widest
        } else {
            0.0
        };
        Ok((lead, trail))
    }
    /// Whether this is a menu level whose submenus a resting pointer opens.
    fn hover_opens(&self) -> bool {
        self.hover
            .as_ref()
            .is_some_and(|hover| hover.opening.get() == SubmenuOpening::Hover)
    }
    /// Begins the pointer's rest on the active row.
    fn begin_rest(&mut self, cx: &EventContext) -> Result<(), RuntimeError> {
        if let Some(hover) = &self.hover {
            self.rest_keys = hover.keys.get();
            self.resting = true;
            cx.set_timer(SubmenuOpening::HOVER_DELAY)?;
        }
        Ok(())
    }
    /// Ends a pending rest without effect.
    fn end_rest(&mut self, cx: &EventContext) {
        if self.hover.is_some() {
            self.resting = false;
            self.rest_dropped = false;
            cx.cancel_timer();
        }
    }
    /// Whether the active row may act now: enabled as last observed and by
    /// its live permission, which a timer reads before the update that
    /// would observe a change.
    fn active_allowed(&self) -> bool {
        self.editable
            && self.active_index().is_some_and(|index| {
                self.options[index].is_enabled()
                    && self
                        .enablement
                        .iter()
                        .filter(|(at, _)| *at == index)
                        .all(|(_, live)| live.get() == Ok(true))
            })
    }
    /// Takes a new description of a menu level's rows: their options, marks,
    /// shortcuts, enablement, separators and callbacks. The callbacks reach the
    /// mounted level through its shared state, which the level's own
    /// reconciliation points at. The highlight is kept while its row survives,
    /// and so are the scroll offset, the measured row height and whether the
    /// pointer owns the highlight: a list the pointer drives follows its
    /// changed rows.
    fn reconcile_menu(&mut self, next: Self) -> Option<Invalidation> {
        let Self {
            options,
            enablement,
            labels,
            on_choose,
            on_right,
            on_left,
            hover,
            menu,
            geometry,
            ..
        } = next;
        let (Some(mine), Some(menu)) = (&mut self.menu, menu) else {
            // A list never changes between presenting options and menu rows.
            return None;
        };
        // A row described with the same bound label keeps the text it read.
        let (mut options, mut labels) = (options, labels);
        for live in &mut labels {
            let retained = self
                .labels
                .iter()
                .find(|old| old.index == live.index && old.text.same_as(&live.text))
                .and_then(|old| old.read.clone());
            if let Some(read) = retained
                && let Some(option) = options.get_mut(live.index)
            {
                option.set_content(live.compose(read.clone()));
                live.read = Some(read);
            }
        }
        let separators = geometry.separators.take();
        let rows_changed = mine.adopt(menu)
            | (*self.geometry.separators.borrow() != separators)
            | (self.options.len() != options.len())
            | self.options.iter().zip(&options).any(|(a, b)| {
                a.value() != b.value()
                    || a.content() != b.content()
                    || a.is_enabled() != b.is_enabled()
            });
        *self.geometry.separators.borrow_mut() = separators;
        self.options = options;
        self.enablement = enablement;
        self.labels = labels;
        self.on_choose = on_choose;
        self.on_right = on_right;
        self.on_left = on_left;
        self.hover = hover;
        if !rows_changed {
            // Marks, shortcuts and enablement are read again in the update
            // this schedules.
            return Some(Invalidation::Paint);
        }
        // Pending activation belongs to the old rows.
        self.retargeted = true;
        self.pressed = None;
        self.input.reset();
        self.end_bar_drag();
        self.geometry.count.set(self.options.len());
        Some(Invalidation::Layout)
    }
}
impl<T: Clone + Eq + 'static> Component for OptionList<T> {
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        if self.menu.is_some() || next.menu.is_some() {
            return self.reconcile_menu(next);
        }
        // A Select list's choice callback commits through the target its
        // anchor retargets, so the retained callback stays valid.
        let Self {
            options,
            source,
            selected,
            enabled: _,
            availability,
            editability,
            ..
        } = next;
        let mut changed = false;
        let mut availability_changed = !self.availability.same_as(&availability);
        if availability_changed {
            if let Some(enabled) = availability.fixed() {
                self.enabled = enabled;
                if !enabled {
                    self.editable = false;
                    self.read_only = false;
                    self.pointer_owns = false;
                    // The update this schedules releases the pointer of a
                    // held row press or thumb.
                    self.retargeted |= self.input.pressed() || self.pressed.is_some();
                    self.pressed = None;
                    self.input.reset();
                    self.retargeted |= self.end_bar_drag();
                }
            }
            self.availability = availability;
        }
        if !self.editability.same_as(&editability) {
            if editability.fixed() == Some(false) {
                // The binding's reading follows at update; a fixed denial
                // ends armed input now and keeps the list's focus.
                self.read_only |= self.editable;
                self.editable = false;
                self.pointer_owns = false;
                // The update this schedules releases the pointer of a held
                // row press or thumb.
                self.retargeted |= self.input.pressed() || self.pressed.is_some();
                self.pressed = None;
                self.input.reset();
                self.retargeted |= self.end_bar_drag();
            }
            self.editability = editability;
            availability_changed = true;
        }
        let same_selected = match (&self.selected, &selected) {
            (Some(a), Some(b)) => same_binding(a, b),
            (None, None) => true,
            _ => false,
        };
        if !same_selected {
            self.selected = selected;
            changed = true;
        }
        if !crate::shared::support::same_optional(&self.source, &source) {
            self.source = source;
            changed = true;
        }
        // Fixed options apply unless the binding or a dynamic source supplies them.
        let supplied = self
            .selected
            .as_ref()
            .is_some_and(|binding| binding.supplies_options());
        if self.source.is_none() && !supplied && self.options != options {
            self.options = options;
            changed = true;
        }
        if !changed {
            return availability_changed.then_some(Invalidation::Paint);
        }
        // Pending activation belongs to the old description, and the update
        // this schedules chooses the highlight again from the selection and
        // releases the pointer of a held row press or scrollbar thumb.
        self.retargeted |= self.input.pressed() || self.pressed.is_some();
        self.pressed = None;
        self.input.reset();
        self.retargeted |= self.end_bar_drag();
        self.rehighlight = true;
        Some(Invalidation::Layout)
    }
    fn focusable(&self) -> bool {
        // An open menu whose rows are all disabled by live permissions still
        // takes focus while presented, so pointer motion or a press on a
        // disabled row does not leave focus outside its owner and dismiss it.
        self.enabled
            && (self.editable || self.read_only)
            && (self.options.iter().any(Choice::is_enabled)
                || (self.menu.is_some() && !self.options.is_empty()))
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        cx.strings()?
            .text(if self.menu.is_some() {
                crate::StringRole::MenuItems
            } else {
                crate::StringRole::SelectOptions
            })
            .clone_into(&mut self.name);
        if std::mem::take(&mut self.retargeted) {
            // Whatever is armed now loses the pointer with the ended press.
            self.rest_dropped |= self.resting;
            cx.cancel_input();
            self.input.reset();
            self.pressed = None;
        }
        let mut reveal = false;
        // Reading here subscribes this list, so a changed decision reevaluates and
        // repaints it without any polling.
        for (index, enabled) in &self.enablement {
            let enabled = enabled.read(cx)?;
            if let Some(option) = self.options.get_mut(*index)
                && option.is_enabled() != enabled
            {
                option.set_enabled(enabled);
                self.pressed = None;
                self.input.reset();
                self.bar_hover = false;
                self.bar_drag = None;
                self.rest_dropped |= self.resting;
                cx.cancel_input();
            }
        }
        for live in &mut self.labels {
            let read = live.text.read(cx)?;
            let content = live.compose(read.clone());
            live.read = Some(read);
            if let Some(option) = self.options.get_mut(live.index)
                && option.content() != &content
            {
                option.set_content(content);
                cx.request_layout();
            }
        }
        if let Some(menu) = &mut self.menu {
            for extra in &mut menu.extras {
                if let Some(mark) = &extra.mark {
                    extra.checked = (mark.read)(cx)?;
                }
                let shown = match &extra.shortcut {
                    None => None,
                    Some(Shortcut::Fixed(chord)) => Some(chord.to_string()),
                    Some(Shortcut::Live(chords)) => {
                        cx.read(chords)?.first().map(ToString::to_string)
                    }
                };
                if shown != extra.shown {
                    extra.shown = shown;
                    cx.request_layout();
                }
            }
        }
        let reading = self
            .selected
            .as_ref()
            .map(|binding| binding.read(cx))
            .transpose()?;
        let enabled = self.availability.read_paint(cx)?;
        let allowed = self.editability.read_paint(cx)?;
        let reading = reading.map(|reading| reading.restricted(allowed));
        let editable = enabled && reading.as_ref().is_none_or(|reading| reading.editable);
        self.read_only = enabled && reading.as_ref().is_some_and(|reading| reading.read_only);
        let (selected, mut options) = match reading {
            Some(reading) => (Some(reading.value), reading.options),
            None => (None, None),
        };
        if let Some(source) = &self.source {
            // Only signal-bound descriptions have an independent option source.
            options = Some(cx.read(source)?);
        }
        if let Some(options) = options {
            validate(&options)?;
            if options != self.options {
                self.options = options;
                reveal = true;
                self.pressed = None;
                self.input.reset();
                self.end_bar_drag();
                cx.cancel_input();
                cx.request_layout();
            }
        }
        if std::mem::take(&mut self.rehighlight) {
            self.active = None;
            self.pointer_owns = false;
        }
        self.enabled = enabled;
        if self.editable && !editable {
            self.pointer_owns = false;
            self.pressed = None;
            self.input.reset();
            self.end_bar_drag();
            cx.cancel_input();
        }
        self.editable = editable;
        if self.active.as_ref().is_none_or(|v| {
            !self
                .options
                .iter()
                .any(|c| c.value() == v && c.is_enabled())
        }) {
            reveal = true;
            self.active = selected
                .filter(|v| {
                    self.options
                        .iter()
                        .any(|c| c.value() == v && c.is_enabled())
                })
                .or_else(|| {
                    self.options
                        .iter()
                        .find(|c| c.is_enabled())
                        .map(|c| c.value().clone())
                });
        }
        self.input.set_focused(cx.focused());
        self.geometry.count.set(self.options.len());
        // Revealed at the next arrangement, where the height the list is shown
        // at is known and before a menu branch places an open submenu.
        if reveal && let Some(index) = self.active_index() {
            self.geometry.reveal.set(Some(index));
            cx.request_layout();
        }
        Ok(())
    }
    fn visibility_changed(&mut self, visible: bool) {
        // A list shown under a stationary pointer keeps its first or selected
        // row until the pointer moves or acts on it.
        self.pointer_owns = false;
        self.end_bar_drag();
        if visible {
            self.active = None;
            self.geometry.offset.set(0.0);
        }
    }
    fn measure(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        let mut label: f32 = 0.0;
        let control = crate::ControlBox::new(cx, crate::ControlBoxKind::Framed);
        let mut h = control.minimum_height();
        for (i, c) in self.options.iter().enumerate() {
            let t = cx.rich_text(c.content(), None, TextStyle::Body)?;
            let extra = self.menu.as_ref().and_then(|menu| menu.extras.get(i));
            label = label.max(Self::icon_indent(extra, cx) + t.size().width());
            h = h.max(control.height(t.size().height()));
        }
        // The preferred height holds the first eight rows, or fewer, with the
        // bands before them; how many whole rows show then depends on the
        // bands in view as the list scrolls.
        let shown = self.options.len().clamp(1, 8);
        let mut headed: f32 = 0.0;
        let bands = match self.group_bands() {
            Some((separators, headings)) => {
                // Every heading takes the tallest one's height, as arranged.
                let mut tallest: f32 = 0.0;
                for (_, group) in &headings {
                    let t = cx.text(group, None, TextStyle::Caption)?;
                    label = label.max(t.size().width());
                    tallest = tallest.max(Self::heading_height(cx, &t));
                }
                let before = headings.iter().filter(|(index, _)| *index < shown).count();
                headed = before as f32 * tallest;
                separators.iter().filter(|index| **index < shown).count()
            }
            None => self
                .geometry
                .separators
                .borrow()
                .iter()
                .filter(|index| **index < shown)
                .count(),
        };
        let (lead, trail) = self.columns(cx)?;
        let width = cx
            .metric(MetricRole::ControlWidth)
            .max(2.0 * cx.metric(MetricRole::ControlPaddingX) + lead + label + trail);
        let descriptions = self.description_layouts(cx, available.width().unwrap_or(width))?;
        let footer = Self::footer_height(&descriptions, cx);
        Ok(Size::new(
            crate::shared::caption::offered_width(width, available),
            footer + h * shown as f32 + bands as f32 * cx.metric(MetricRole::ItemGap) + headed,
        )?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, s: Size) -> Result<(), RuntimeError> {
        if !cx.is_empty() {
            return Err(LayoutError::InvalidChild.into());
        }
        let m = cx.measurement();
        let mut texts: Vec<_> = self
            .options
            .iter()
            .map(|c| m.rich_text(c.content(), None, TextStyle::Body))
            .collect::<Result<_, _>>()?;
        let control = crate::ControlBox::new(m, crate::ControlBoxKind::Framed);
        self.geometry
            .row
            .set(texts.iter().fold(control.minimum_height(), |h, t| {
                h.max(control.height(t.size().height()))
            }));
        self.geometry.band.set(m.metric(MetricRole::ItemGap));
        let pad = m.metric(MetricRole::ControlPaddingX);
        let mut shortened = Vec::new();
        if let Some((separators, headings)) = self.group_bands() {
            let width = (s.width() - 2.0 * pad).max(0.0);
            let texts: Vec<_> = headings
                .iter()
                .map(|(_, group)| {
                    let content = RichText::from(*group);
                    let (text, shown) =
                        fit_line(m, &content, None, None, width, TextStyle::Caption)?;
                    shortened.extend(shown);
                    Ok(text)
                })
                .collect::<Result<_, RuntimeError>>()?;
            // Every heading has the height of the tallest, so `top` needs one.
            self.geometry.heading.set(
                texts
                    .iter()
                    .map(|text| Self::heading_height(m, text))
                    .fold(0.0, f32::max),
            );
            *self.geometry.separators.borrow_mut() = separators;
            *self.geometry.headings.borrow_mut() =
                headings.into_iter().map(|(index, _)| index).collect();
            *self.heading_text.borrow_mut() = texts;
        }
        let descriptions = self.description_layouts(m, s.width())?;
        let footer = Self::footer_height(&descriptions, m)
            .min((s.height() - self.geometry.row.get()).max(0.0));
        *self.descriptions.borrow_mut() = descriptions;
        self.viewport
            .set(Size::new(s.width(), s.height() - footer)?);
        self.bar_extents
            .set(crate::shared::scrollbar::ScrollbarMetrics::read(m));
        if let Some(menu) = &self.menu {
            let shortcuts: Vec<Option<TextLayout>> = menu
                .extras
                .iter()
                .map(|extra| {
                    extra
                        .shown
                        .as_ref()
                        .map(|shown| m.text(shown, None, TextStyle::Body))
                        .transpose()
                })
                .collect::<Result<_, _>>()?;
            *menu.shortcut_text.borrow_mut() = shortcuts;
        }
        // Labels end where painting starts the shortcut or the padding.
        for (i, (text, option)) in texts.iter_mut().zip(&self.options).enumerate() {
            let (left, right) = self.label_span(i, s.width(), m);
            let (fitted, shown) = fit_line(
                m,
                option.content(),
                None,
                None,
                right - left,
                TextStyle::Body,
            )?;
            *text = fitted;
            shortened.extend(shown);
        }
        *self.text.borrow_mut() = texts;
        self.shortened.replace(shortened);
        self.geometry.count.set(self.options.len());
        self.geometry.settle(self.viewport.get().height());
        Ok(())
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        e: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        // Positions are compared in window coordinates, which stay put while
        // the rows scroll or the list moves under a stationary pointer.
        let previous = match e.kind() {
            PointerKind::Move | PointerKind::Press(_) | PointerKind::Leave => {
                self.last_pointer.replace(e.position())
            }
            _ => self.last_pointer,
        };
        if e.kind() == PointerKind::Leave {
            // The pointer rests on no row of this level any more. With a
            // submenu open, the rows it crossed on its way there give the
            // highlight back to the row that owns the submenu.
            self.end_rest(cx);
            if std::mem::take(&mut self.pointer_owns) && self.hover_opens() {
                let owner = self.menu.as_ref().and_then(|menu| {
                    let open = menu.open_key()?;
                    menu.keys.iter().position(|key| *key == open)
                });
                if let Some(option) = owner.and_then(|index| self.options.get(index))
                    && self.active.as_ref() != Some(option.value())
                {
                    self.active = Some(option.value().clone());
                    cx.invalidate(Invalidation::Paint);
                }
            }
        }
        if !self.editable {
            return Ok(InputOutcome::Ignored);
        }
        if matches!(e.kind(),PointerKind::Press(b)|PointerKind::Release(b) if b!=PointerButton::Primary)
        {
            return Ok(InputOutcome::Ignored);
        }
        // The scrollbar takes the pointer before the rows under it: a press
        // in its lane drags the thumb and chooses nothing.
        let local = cx.to_local(e.position());
        if let (Some(grab), Some(point)) = (self.bar_drag, local) {
            match e.kind() {
                PointerKind::Move => {
                    self.drag_bar(cx, point, grab);
                    return Ok(InputOutcome::Handled);
                }
                PointerKind::Release(PointerButton::Primary) => {
                    self.drag_bar(cx, point, grab);
                    self.bar_drag = None;
                    cx.release_pointer();
                    let over = cx.pointer_inside()
                        && self.bar().is_some_and(|bar| bar.track.contains(point));
                    self.bar_hover = over;
                    cx.invalidate(Invalidation::Paint);
                    return Ok(InputOutcome::Handled);
                }
                _ => {}
            }
        }
        let over_bar = !matches!(e.kind(), PointerKind::Leave)
            && !self.input.pressed()
            && !self.input.key_armed()
            && cx.pointer_inside()
            && local.is_some_and(|point| self.bar().is_some_and(|bar| bar.track.contains(point)));
        if matches!(e.kind(), PointerKind::Move | PointerKind::Leave) {
            self.set_bar_hover(cx, over_bar);
        }
        if over_bar {
            // The pointer rests on no row while it is over the scrollbar.
            self.end_rest(cx);
            match (e.kind(), local, self.bar()) {
                (PointerKind::Press(PointerButton::Primary), Some(point), Some(bar)) => {
                    let grab = bar.grab(point);
                    cx.capture_pointer()?;
                    self.bar_drag = Some(grab);
                    self.pressed = None;
                    self.drag_bar(cx, point, grab);
                    cx.invalidate(Invalidation::Paint);
                    return Ok(InputOutcome::Handled);
                }
                // Over the bar the pointer highlights no row.
                (PointerKind::Move, ..) => return Ok(InputOutcome::Handled),
                _ => {}
            }
        }
        // While an Enter or Space press has armed activation its release
        // chooses the active row, so the pointer only hovers until the key
        // ends or cancels the gesture.
        let key_armed = self.input.key_armed();
        let activate = self.input.pointer(cx, e)?;
        match e.kind() {
            PointerKind::Move => {
                // A separator or disabled row under real motion counts too.
                // The row a dropped rest was on, if the pointer is still there.
                let resumed = std::mem::take(&mut self.rest_dropped)
                    && self.hover_opens()
                    && cx.pointer_inside()
                    && !key_armed
                    && self.active.is_some()
                    && self.hit(cx, e) == self.active;
                if resumed {
                    self.pointer_owns = true;
                }
                let mut took = resumed;
                if !e.is_refresh()
                    && previous != Some(e.position())
                    && cx.pointer_inside()
                    && !key_armed
                {
                    took |= !std::mem::replace(&mut self.pointer_owns, true);
                }
                if self.pointer_owns {
                    if let Some(value) = self.hit(cx, e) {
                        let moved = self.active.as_ref() != Some(&value);
                        if moved {
                            self.active = Some(value);
                            cx.invalidate(Invalidation::Paint);
                        }
                        // The pointer came to rest on another row, took over
                        // the row the keyboard had highlighted, or is back on
                        // its row after a rest that ended. A rest that has
                        // run its course starts again harmlessly: it asks
                        // for what the level already shows.
                        if (moved || took || !self.resting) && self.hover_opens() {
                            self.begin_rest(cx)?;
                        }
                    } else {
                        // A separator or a disabled row: the pointer no
                        // longer rests on the highlighted row.
                        self.end_rest(cx);
                    }
                }
            }
            PointerKind::Press(PointerButton::Primary) => {
                // A press decides at once what a resting pointer would.
                self.end_rest(cx);
                self.pressed = self.hit(cx, e);
                // A press that arms the gesture highlights its row without a
                // move first, as `Driver::click_item` presses.
                if !key_armed {
                    self.pointer_owns = true;
                    if let Some(value) = &self.pressed
                        && self.active.as_ref() != Some(value)
                    {
                        self.active = Some(value.clone());
                        cx.invalidate(Invalidation::Paint);
                    }
                }
            }
            PointerKind::Release(PointerButton::Primary) => {
                if let Some(value) = self
                    .pressed
                    .take()
                    .filter(|v| activate && self.hit(cx, e).as_ref() == Some(v))
                {
                    (self.on_choose)(&value, cx)?;
                }
            }
            PointerKind::Scroll(delta) => {
                let offset = &self.geometry.offset;
                let next = (offset.get() + delta.y()).clamp(0.0, self.max_offset());
                // The branch places an open submenu from the offset. Only a
                // wheel that scrolls takes the highlight, so the refresh after
                // it moves the highlight under the pointer; one at the limit
                // leaves the keyboard's row in place.
                if offset.replace(next) != next {
                    if !key_armed {
                        self.pointer_owns = true;
                    }
                    cx.invalidate(Invalidation::Layout);
                }
            }
            _ => {}
        }
        Ok(InputOutcome::Handled)
    }
    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        e: KeyEvent,
        keys: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        if !self.editable {
            return Ok(InputOutcome::Ignored);
        }
        let control = keys.control_key(e);
        // A held scrollbar thumb owns the gesture: Escape ends the drag where
        // it is, as a scroll area's does, and no key chooses a row meanwhile.
        if self.bar_drag.is_some() {
            if control == KeyCode::Escape && e.transition == KeyTransition::Pressed {
                self.end_bar_drag();
                cx.release_pointer();
                let over = cx
                    .pointer_position()
                    .filter(|_| cx.pointer_inside())
                    .and_then(|point| cx.to_local(point))
                    .is_some_and(|point| self.bar().is_some_and(|bar| bar.track.contains(point)));
                self.bar_hover = over;
                cx.invalidate(Invalidation::Paint);
            }
            return Ok(InputOutcome::Handled);
        }
        // The keyboard decides from here on: a submenu the resting pointer
        // was about to open or close stays as it is, also when the rest is
        // another level's.
        if e.transition == KeyTransition::Pressed {
            if let Some(hover) = &self.hover {
                hover.keys.set(hover.keys.get().wrapping_add(1));
            }
            self.end_rest(cx);
        }
        // Modified navigation chords are left to command bindings.
        let plain = keys.chord_modifiers(e) == Modifiers::default();
        if !plain
            && matches!(
                control,
                KeyCode::ArrowUp
                    | KeyCode::ArrowDown
                    | KeyCode::ArrowLeft
                    | KeyCode::ArrowRight
                    | KeyCode::Home
                    | KeyCode::End
                    | KeyCode::PageUp
                    | KeyCode::PageDown
            )
        {
            return Ok(InputOutcome::Ignored);
        }
        // A key that moves the highlight or acts on it takes the highlight
        // from the pointer first, even when its action then fails: the row a
        // stationary pointer rests on must not replace the keyboard's choice.
        if control == KeyCode::ArrowRight && self.on_right.is_some() {
            if e.transition == KeyTransition::Pressed {
                self.pointer_owns = false;
                if let (Some(action), Some(active)) = (&mut self.on_right, &self.active) {
                    action(active, cx)?;
                }
            }
            return Ok(InputOutcome::Handled);
        }
        if control == KeyCode::ArrowLeft && self.on_left.is_some() {
            if e.transition == KeyTransition::Pressed {
                self.pointer_owns = false;
                if let Some(action) = &mut self.on_left {
                    action(cx)?;
                }
            }
            return Ok(InputOutcome::Handled);
        }
        if activation_key(control) {
            let result = key_result(
                control,
                self.input.pressed() || self.pressed.is_some(),
                cx.modifiers(),
            );
            if control == KeyCode::Escape {
                self.pressed = None;
            }
            let was_armed = self.input.key_armed();
            let activate = self.input.keyboard(cx, e, control);
            if !was_armed && self.input.key_armed() {
                self.pointer_owns = false;
            }
            if activate && let Some(value) = self.active.clone() {
                (self.on_choose)(&value, cx)?;
            }
            return Ok(result);
        }
        if !matches!(
            control,
            KeyCode::ArrowUp
                | KeyCode::ArrowDown
                | KeyCode::Home
                | KeyCode::End
                | KeyCode::PageUp
                | KeyCode::PageDown
        ) {
            return Ok(InputOutcome::Ignored);
        }
        if matches!(
            e.transition,
            KeyTransition::Pressed | KeyTransition::Repeated
        ) {
            self.pointer_owns = false;
            let count = self.options.len();
            let enabled = |index: &usize| self.options[*index].is_enabled();
            if let Some(first) = (0..count).find(enabled) {
                // Positions are rows of the flat list, so a page step and the
                // rows it counts agree however many options are disabled.
                let current = self.active_index().filter(enabled).unwrap_or(first);
                let next = match control {
                    KeyCode::Home => Some(first),
                    KeyCode::End => (0..count).rev().find(enabled),
                    KeyCode::ArrowUp => (0..current)
                        .rev()
                        .chain((current..count).rev())
                        .find(enabled),
                    KeyCode::ArrowDown => (current + 1..count).chain(0..=current).find(enabled),
                    _ => {
                        // Only a page key needs the rows in view.
                        self.geometry.count.set(count);
                        let page = self.geometry.page(self.viewport.get().height());
                        // A disabled row at the page's end gives way to the
                        // next enabled one beyond it, or else the last one
                        // before it, which is at worst the current row.
                        if control == KeyCode::PageUp {
                            let target = current.saturating_sub(page);
                            (0..=target)
                                .rev()
                                .find(enabled)
                                .or_else(|| (target + 1..=current).find(enabled))
                        } else {
                            let target = (current + page).min(count - 1);
                            (target..count)
                                .find(enabled)
                                .or_else(|| (current..target).rev().find(enabled))
                        }
                    }
                };
                let next = next.unwrap_or(current);
                self.active = Some(self.options[next].value().clone());
                cx.invalidate(if self.reveal_active() {
                    Invalidation::Layout
                } else {
                    Invalidation::Paint
                });
            }
        }
        Ok(InputOutcome::Handled)
    }
    fn timer_elapsed(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        self.resting = false;
        // Only the row the pointer still rests on opens or closes a submenu,
        // and only while no key was pressed in the menu since the rest began.
        if self.pointer_owns
            && self.hover_opens()
            && self.active_allowed()
            && let (Some(hover), Some(active)) = (&mut self.hover, &self.active)
            && hover.keys.get() == self.rest_keys
        {
            (hover.rest)(active, cx)?;
        }
        Ok(())
    }
    fn input_reset(&mut self) {
        self.input.reset();
        self.pressed = None;
        self.pointer_owns = false;
        // The runtime dropped the timer with the rest of the input.
        self.resting = false;
        self.bar_drag = None;
        self.bar_hover = false;
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let rows = self.viewport.get();
        if rows.height() >= p.size().height() {
            self.paint_rows(p)?;
            self.paint_bar(p);
            return Ok(());
        }
        p.with_clip(Rect::from_size(rows), |p| {
            self.paint_rows(p)?;
            self.paint_bar(p);
            Ok::<(), DrawError>(())
        })?;
        let footer = rect(
            0.0,
            rows.height(),
            rows.width(),
            p.size().height() - rows.height(),
        )?;
        p.with_clip(footer, |p| {
            p.fill_line(
                rect(
                    0.0,
                    rows.height(),
                    rows.width(),
                    p.metric(MetricRole::BorderWidth),
                )?,
                p.color(ColorRole::Divider),
            );
            if let Some(index) = self.active_index()
                && let Some(Some(text)) = self.descriptions.borrow().get(index)
            {
                text.paint(
                    p,
                    Point::new(
                        p.metric(MetricRole::ControlPaddingX),
                        rows.height() + p.metric(MetricRole::ControlPaddingY),
                    )?,
                    p.color(ColorRole::OnSurface),
                )?;
            }
            Ok(())
        })
    }
    fn inspect(&self) -> ComponentDetails {
        let mut d = ComponentDetails::default();
        d.validation.interactive = self.focusable();
        d.properties.insert(
            "scroll_offset".into(),
            InspectValue::Number(self.geometry.offset.get().into()),
        );
        d.properties.insert(
            "scroll_maximum".into(),
            InspectValue::Number(self.max_offset().into()),
        );
        d.properties.insert(
            "options".into(),
            InspectValue::Number(self.options.len() as f64),
        );
        report_fits(&self.shortened.borrow(), &mut d);
        if let Some(c) = self
            .options
            .iter()
            .find(|c| self.active.as_ref() == Some(c.value()))
        {
            d.properties
                .insert("active".into(), InspectValue::Text(c.label().into()));
        }
        let active = self
            .options
            .iter()
            .position(|c| self.active.as_ref() == Some(c.value()));
        // A menu's rows are commands that run; a list's rows are options of a
        // value. A row that opens a submenu expands instead of running.
        let open = self.menu.as_ref().and_then(MenuRows::open_key);
        // A press in the scrollbar's lane drags it and chooses nothing, so a
        // row's pointer rectangle ends where the lane begins.
        let viewport = self.viewport.get();
        let clickable = self.bar().map_or(viewport.width(), |bar| {
            bar.track.x().clamp(0.0, viewport.width())
        });
        let items = self.options.iter().enumerate().map(|(index, option)| {
            let mut item = option
                .semantic_item()
                .selected(active == Some(index))
                .disabled(!self.editable || !option.is_enabled());
            if let Ok(bounds) = rect(
                0.0,
                self.geometry.top(index) - self.geometry.offset.get(),
                clickable,
                self.geometry.row.get(),
            ) {
                let bounds = bounds.intersection(Rect::from_size(viewport));
                if bounds.width() > 0.0 && bounds.height() > 0.0 {
                    item = item.local_bounds(bounds);
                }
            }
            let Some(menu) = &self.menu else {
                return item.action(SemanticAction::Select);
            };
            if let Some(extra) = menu.extras.get(index) {
                if extra.mark.is_some() {
                    item = item.checked(extra.checked);
                }
                if let Some(shown) = &extra.shown {
                    item = item.shortcut(shown.clone());
                }
            }
            match menu.keys.get(index) {
                Some(key) if menu.branches.contains(key) => {
                    let expanded = open.as_ref() == Some(key);
                    item.expanded(expanded).action(if expanded {
                        SemanticAction::Collapse
                    } else {
                        SemanticAction::Expand
                    })
                }
                _ => item.action(SemanticAction::Activate),
            }
        });
        let any_enabled = self.options.iter().any(Choice::is_enabled);
        d.semantics = Some(
            Semantics::new(if self.menu.is_some() {
                SemanticRole::Menu
            } else {
                SemanticRole::ListBox
            })
            .name(self.name.as_str())
            .value(SemanticValue::Choice {
                selected: active,
                count: self.options.len(),
                label: active.map(|index| self.options[index].label().to_owned()),
                group: active
                    .and_then(|index| self.options[index].group())
                    .map(str::to_owned),
            })
            .items(items)
            .disabled(!self.focusable())
            // A read-only dropdown's open list can only be dismissed.
            .read_only(self.focusable() && self.read_only && !self.editable)
            .enabled_actions(
                (self.editable && any_enabled)
                    .then_some(if self.menu.is_some() {
                        SemanticAction::Activate
                    } else {
                        SemanticAction::Select
                    })
                    .into_iter()
                    .chain([SemanticAction::Dismiss]),
            ),
        );
        d
    }
}

#[cfg(test)]
mod tests;
