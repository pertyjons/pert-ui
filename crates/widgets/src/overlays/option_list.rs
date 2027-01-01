//! The list of rows shared by menus and selects.

use crate::*;
use crate::{
    controls::choice::Options,
    shared::{
        access::{Access, Mode},
        adopt::{adopt, adopt_source},
        axis::Axis,
        caption::{fit_line, measure_line, offered_width, report_fits},
        chrome::{LineAlign, paint_line, rounded},
        control_binding::ValueBinding,
        hover::Motion,
        keys::{SetKey, activation_key},
        press::Press,
        scrollbar::{self, ScrollbarMetrics},
        support::{invalidation, leaf, rect},
        thumb_drag::{ThumbDrag, ThumbInput},
    },
};
use std::{
    cell::{Cell, RefCell},
    ops::Range,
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
    pub(crate) rest: Chosen<T>,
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
pub(crate) type Sideways = Rc<dyn Fn(bool) -> Result<(), RuntimeError>>;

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
    pub(crate) submenus: Submenus,
    pub(crate) extras: Vec<RowExtras>,
    /// Whether any row has a mark, and every label starts after their column.
    pub(crate) marked: bool,
    pub(crate) shortcut_text: RefCell<Vec<Option<TextLayout>>>,
}
impl MenuRows {
    /// Key of the submenu this list's level shows, read without subscribing.
    pub(crate) fn open_key(&self) -> Option<String> {
        self.submenus.level().current()
    }
    /// Takes a new description's rows, keeping the mounted level state and the
    /// shortcuts already read, whose prepared text the next arrangement
    /// refreshes. Returns whether the rows, as opposed to their callbacks,
    /// changed.
    pub(crate) fn adopt(&mut self, next: Self) -> bool {
        let Self {
            keys,
            submenus,
            mut extras,
            marked,
            shortcut_text: _,
        } = next;
        for (key, extra) in keys.iter().zip(&mut extras) {
            let old = self.keys.iter().position(|old| old == key);
            extra.shown = old.and_then(|index| self.extras.get_mut(index)?.shown.take());
        }
        let old_icons = self.extras.iter().map(|extra| extra.reserve_icon);
        let icons = extras.iter().map(|extra| extra.reserve_icon);
        let icons_changed = !old_icons.eq(icons);
        let changed = adopt(&mut self.keys, keys)
            | self.submenus.adopt_rows(submenus)
            | adopt(&mut self.marked, marked)
            | icons_changed;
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
    open: Signal<Option<String>>,
    /// An open key whose row a description removed. Writes are not permitted
    /// during reconciliation, so the key stays in `open` but counts as closed
    /// until the next write, and a row re-added under it does not reopen.
    closed: RefCell<Option<String>>,
}
impl LevelState {
    pub(crate) fn new<S>(like: &Signal<S>) -> Rc<Self> {
        Rc::new(Self::holding(like.sibling(None)))
    }
    /// The state kept in `open`.
    pub(crate) fn holding(open: Signal<Option<String>>) -> Self {
        Self {
            open,
            closed: RefCell::new(None),
        }
    }
    /// The signal that holds the open key.
    pub(crate) fn signal(&self) -> &Signal<Option<String>> {
        &self.open
    }
    fn shown(&self, open: Option<String>) -> Option<String> {
        open.filter(|key| self.closed.borrow().as_ref() != Some(key))
    }
    /// The shown key, subscribing the component.
    pub(crate) fn read(&self, cx: &mut UpdateContext) -> Result<Option<String>, RuntimeError> {
        Ok(self.shown(cx.read(&self.open)?))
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
    /// Closes, until the next write, an open submenu whose key `stays` refuses:
    /// its row is gone or no longer available.
    pub(crate) fn retain(&self, stays: impl FnOnce(&str) -> bool) {
        if let Some(open) = self.current().filter(|open| !stays(open)) {
            *self.closed.borrow_mut() = Some(open);
        }
    }
}
/// A row that opens a submenu.
#[derive(Clone)]
pub(crate) struct Branch {
    pub(crate) key: String,
    pub(crate) permission: crate::Permission,
}
/// The rows of a menu level that open a submenu, and which one is open.
#[derive(Clone)]
pub(crate) struct Submenus {
    level: Slot<Rc<LevelState>>,
    branches: Rc<[Branch]>,
}
impl Submenus {
    pub(crate) fn new(level: Rc<LevelState>, branches: impl Iterator<Item = Branch>) -> Self {
        Self {
            level: Slot::new(level),
            branches: branches.collect(),
        }
    }
    pub(crate) fn level(&self) -> Rc<LevelState> {
        self.level.get()
    }
    pub(crate) fn contains(&self, key: &str) -> bool {
        self.branches.iter().any(|branch| branch.key == key)
    }
    /// The open submenu's key, subscribing the component to it and to its
    /// row's permission. A row that is no longer available closes its submenu,
    /// which then stays closed.
    pub(crate) fn read(&self, cx: &mut UpdateContext) -> Result<Option<String>, RuntimeError> {
        let level = self.level();
        let Some(open) = level.read(cx)? else {
            return Ok(None);
        };
        let row = self.branches.iter().find(|branch| branch.key == open);
        let available = match row {
            Some(row) => row.permission.read(cx)?,
            None => false,
        };
        level.retain(|_| available);
        Ok(available.then_some(open))
    }
    /// Opens the submenu of the row keyed `key`, and returns whether it has
    /// one.
    pub(crate) fn open(&self, key: &str) -> Result<bool, RuntimeError> {
        let opens = self.contains(key);
        if opens {
            self.level().set_open(Some(key.to_owned()))?;
        }
        Ok(opens)
    }
    /// Shows what belongs to the row keyed `key`: its submenu, or none.
    pub(crate) fn rest_on(&self, key: &str) -> Result<(), RuntimeError> {
        let wanted = self.contains(key).then(|| key.to_owned());
        let level = self.level();
        if level.current() == wanted {
            return Ok(());
        }
        level.set_open(wanted)
    }
    /// Takes over the rows of a new description, whose callbacks then act on
    /// this level, and returns whether they changed. The open submenu closes
    /// if its row is gone.
    pub(crate) fn adopt(&mut self, next: Self) -> bool {
        let level = self.level();
        level.retain(|open| next.contains(open));
        next.level.set(level);
        self.adopt_rows(next)
    }
    /// Takes over the rows alone, and returns whether their keys changed.
    fn adopt_rows(&mut self, next: Self) -> bool {
        let mine = self.branches.iter().map(|branch| &branch.key);
        let changed = !mine.eq(next.branches.iter().map(|branch| &branch.key));
        self.branches = next.branches;
        changed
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
        let offset = self.offset.get();
        let row_top = self.top(index);
        let bottom = row_top + self.row.get();
        let lead = if self.headings.borrow().binary_search(&index).is_ok() {
            self.heading.get()
        } else {
            0.0
        };
        if self.row.get() >= height {
            // Not even the row fits: show its top.
            self.offset.set(row_top);
        } else if row_top - lead < offset {
            self.offset.set((row_top - lead).max(bottom - height));
        } else if bottom > offset + height {
            self.offset.set((bottom - height).max(0.0));
        }
        self.clamp(height);
        self.offset.get() != offset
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
    fn rows_between(&self, count: usize, from: f32, to: f32) -> Range<usize> {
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

/// Which of `bands`, each named by the row below it, lie before the `shown` rows
/// or before the first row below them: that band can still reach into the view.
fn bands_before(bands: &[usize], shown: &Range<usize>) -> Range<usize> {
    bands.partition_point(|row| *row < shown.start)..bands.partition_point(|row| *row <= shown.end)
}

/// Paints a menu row's check mark or dot in the mark column of `row`.
fn paint_mark(p: &mut Painter, style: MarkStyle, row: Rect, color: Color) -> Result<(), DrawError> {
    let (top, height) = (row.y(), row.height());
    let left = p.metric(MetricRole::ControlPaddingX);
    let side = p.metric(MetricRole::IconSize).min(height);
    match style {
        MarkStyle::Check => {
            let area = Rect::new(left, top + (height - side) / 2.0, side, side)?;
            p.icon(Icon::Check, area, color)
        }
        MarkStyle::Radio => {
            let dot = side * 0.4;
            let area = Rect::new(
                left + (side - dot) / 2.0,
                top + (height - dot) / 2.0,
                dot,
                dot,
            )?;
            p.fill_shape(area, rounded(dot / 2.0)?, color)
        }
    }
}

/// The bands between a list's rows: the rows preceded by a separator, and the
/// rows preceded by a heading with its text.
type GroupBands<'a> = (Vec<usize>, Vec<(usize, &'a str)>);

pub(crate) struct OptionList<T> {
    options: Options<T>,
    /// Per-option live enablement, by index into `options`. Menus use it so an
    /// action can gray out while its list stays retained.
    pub(crate) enablement: Vec<(usize, crate::Permission)>,
    /// Per-option bound text, by index into `options`, for menu rows whose
    /// label is a binding.
    pub(crate) labels: Vec<LiveLabel>,
    selected: Option<Rc<dyn ValueBinding<T>>>,
    /// The owning control's permissions. While it is read-only an open list
    /// keeps its focus, so it stays open, and refuses every choice.
    pub(crate) access: Access,
    active: Option<T>,
    /// Whether the pointer owns the highlight: it moved over this list, armed
    /// a press on it or scrolled it since the list was last shown, a key took
    /// the highlight or the pointer left. Only then does a move, including the
    /// runtime's refreshed one under a stationary pointer, set the active row.
    pointer_owns: bool,
    motion: Motion,
    /// Its press is on a row.
    press: Press<T>,
    /// A redescription brought new options: once they validate, the update
    /// returns the highlight to the selection. A list that fails validation
    /// keeps its last valid highlight.
    rehighlight: bool,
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
    bar_extents: Cell<ScrollbarMetrics>,
    thumb: ThumbDrag,
}
impl<T: Clone + Eq + 'static> OptionList<T> {
    pub(crate) fn new(
        options: Options<T>,
        selected: Option<Rc<dyn ValueBinding<T>>>,
        on_choose: Chosen<T>,
    ) -> Self {
        Self::with_separators(options, selected, on_choose, Vec::new())
    }
    pub(crate) fn with_separators(
        options: Options<T>,
        selected: Option<Rc<dyn ValueBinding<T>>>,
        on_choose: Chosen<T>,
        separators: Vec<usize>,
    ) -> Self {
        Self {
            options,
            enablement: Vec::new(),
            labels: Vec::new(),
            selected,
            access: Access::default(),
            active: None,
            pointer_owns: false,
            motion: Motion::default(),
            press: Press::default(),
            rehighlight: false,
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
            bar_extents: Cell::new(ScrollbarMetrics::STANDARD),
            thumb: ThumbDrag::default(),
        }
    }
    /// The overlay scrollbar over the rows, while they overflow their
    /// viewport. It lies inside the rows' trailing padding, so no lane is
    /// reserved, and never over a description footer.
    fn bar(&self) -> Option<ScrollbarGeometry> {
        let viewport = self.viewport.get();
        if self.max_offset() <= 0.0 || viewport.height() <= 0.0 {
            return None;
        }
        scrollbar::geometry(
            self.bar_extents.get(),
            Rect::from_size(viewport),
            Axis::Vertical,
            self.geometry.top(self.options.len()),
            self.geometry.offset.get(),
            0.0,
        )
        .ok()
    }
    /// Ends a press on a row, a drag of the scrollbar and a pending rest,
    /// whose pointer and timer the next update releases.
    fn end_input(&mut self) {
        let resting = std::mem::take(&mut self.resting);
        self.rest_dropped |= resting;
        self.press.end_with(resting | self.thumb.drop_held());
    }
    /// Ends it in an update, where the pointer is released at once: what the
    /// update reads next can fail.
    fn stop_input(&mut self, cx: &mut UpdateContext) {
        self.end_input();
        self.press.release_ended(cx);
    }
    fn is_editable(&self) -> bool {
        self.access.mode().is_editable()
    }
    fn is_choosable(&self, value: &T) -> bool {
        self.options
            .iter()
            .any(|option| option.value() == value && option.is_enabled())
    }
    /// The scrollbar, which the pointer passes over while a row is pressed.
    fn free_bar(&self) -> Option<((), ScrollbarGeometry)> {
        self.bar()
            .filter(|_| !self.press.pressed())
            .map(|bar| ((), bar))
    }
    fn paint_bar(&self, p: &mut Painter) {
        self.thumb.paint(p, self.bar().map(|bar| ((), bar)));
    }
    /// The bands a dropdown's list puts between its rows: a heading before
    /// each run of options whose group differs from the option before it,
    /// and a separator where grouped options give way to ungrouped ones. A
    /// menu's separators come from its description, and its rows have no
    /// groups.
    fn group_bands(&self) -> GroupBands<'_> {
        if self.menu.is_some() {
            return (self.geometry.separators.borrow().clone(), Vec::new());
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
        (separators, headings)
    }
    fn heading_height(cx: &MeasureContext<'_>, line: f32) -> f32 {
        line + 1.5 * cx.metric(MetricRole::ControlPaddingY)
    }
    fn description_layouts(
        &self,
        cx: &MeasureContext<'_>,
        width: f32,
    ) -> Result<Vec<Option<TextLayout>>, RuntimeError> {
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

    /// Paints the rows in view and the bands before them. The highlighted row's
    /// `Primary` fill is the whole indication, also of focus: a ring inside it
    /// would only frame the fill.
    fn paint_rows(&self, p: &mut Painter) -> Result<(), DrawError> {
        let top = self.geometry.offset.get();
        let bottom = top + self.viewport.get().height();
        let shown = self.geometry.rows_between(self.options.len(), top, bottom);
        self.paint_separators(p, &shown)?;
        self.paint_headings(p, &shown)?;
        let text = self.text.borrow();
        for (index, text) in text.iter().enumerate().skip(shown.start).take(shown.len()) {
            self.paint_row(p, index, text)?;
        }
        Ok(())
    }
    /// Whether what reaches `height` down from `top` is in the scrolled view.
    fn is_in_view(&self, top: f32, height: f32) -> bool {
        top + height > 0.0 && top < self.viewport.get().height()
    }
    fn paint_separators(&self, p: &mut Painter, shown: &Range<usize>) -> Result<(), DrawError> {
        let geometry = &self.geometry;
        let width = self.viewport.get().width();
        let band = geometry.band.get();
        let separators = geometry.separators.borrow();
        for index in &separators[bands_before(&separators, shown)] {
            let top = geometry.top(*index) - band - geometry.offset.get();
            if !self.is_in_view(top, band) {
                continue;
            }
            let line = p.metric(MetricRole::BorderWidth).min(band);
            p.fill_line(
                rect(0.0, top + (band - line) / 2.0, width, line)?,
                p.color(ColorRole::Divider),
            );
        }
        Ok(())
    }
    fn paint_headings(&self, p: &mut Painter, shown: &Range<usize>) -> Result<(), DrawError> {
        let geometry = &self.geometry;
        let width = self.viewport.get().width();
        let pad = p.metric(MetricRole::ControlPaddingX);
        let heading = geometry.heading.get();
        let headings = geometry.headings.borrow();
        let heading_text = self.heading_text.borrow();
        let range = bands_before(&headings, shown);
        for (index, text) in headings[range.clone()]
            .iter()
            .zip(heading_text.get(range).into_iter().flatten())
        {
            let top = geometry.top(*index) - heading - geometry.offset.get();
            if !self.is_in_view(top, heading) {
                continue;
            }
            // Clipped like a row's label, so the trailing padding that holds
            // the scrollbar stays clear of a long heading.
            let line = Rect::new(
                pad,
                top + p.metric(MetricRole::ControlPaddingY),
                (width - 2.0 * pad).max(0.0),
                text.size().height(),
            )?;
            paint_line(p, text, line, LineAlign::Left, p.color(ColorRole::Muted))?;
        }
        Ok(())
    }
    /// Paints the row at `index`, whose label is `text`.
    fn paint_row(&self, p: &mut Painter, index: usize, text: &TextLayout) -> Result<(), DrawError> {
        let option = &self.options[index];
        let width = self.viewport.get().width();
        let height = self.geometry.row.get();
        let top = self.geometry.top(index) - self.geometry.offset.get();
        if !self.is_in_view(top, height) {
            return Ok(());
        }
        let active = self.active.as_ref() == Some(option.value());
        let row = rect(0.0, top, width, height)?;
        if active {
            p.fill_rect(row, p.color(ColorRole::Primary));
        }
        let usable = self.is_editable() && option.is_enabled();
        let (label, detail) = match (usable, active) {
            (true, true) => (ColorRole::OnPrimary, ColorRole::OnPrimary),
            (true, false) => (ColorRole::OnSurface, ColorRole::Muted),
            (false, _) => (ColorRole::Muted, ColorRole::Muted),
        };
        let color = p.color(label);
        let (left, right) = self.label_span(index, width, p);
        let line = Rect::new(left, top, right - left, height)?;
        paint_line(p, text, line, LineAlign::Left, color)?;
        let Some(menu) = &self.menu else {
            return Ok(());
        };
        if let Some(extra) = menu.extras.get(index)
            && extra.checked
            && let Some(mark) = &extra.mark
        {
            paint_mark(p, mark.style, row, color)?;
        }
        if let Some(Some(shortcut)) = menu.shortcut_text.borrow().get(index) {
            let pad = p.metric(MetricRole::ControlPaddingX);
            let end = (width - pad).max(pad);
            let start = (end - shortcut.size().width()).max(pad);
            let line = Rect::new(start, top, end - start, height)?;
            paint_line(p, shortcut, line, LineAlign::Left, p.color(detail))?;
        }
        Ok(())
    }
    fn max_offset(&self) -> f32 {
        (self.geometry.top(self.options.len()) - self.viewport.get().height()).max(0.0)
    }
    /// The enabled row a page `forward` or back from `current`. Positions are
    /// rows of the flat list, so a page step and the rows it counts agree
    /// however many options are disabled. A disabled row at the page's end
    /// gives way to the next enabled one beyond it, or else the last one
    /// before it.
    fn page_from(&self, current: usize, forward: bool) -> Option<usize> {
        let count = self.options.len();
        self.geometry.count.set(count);
        let page = self.geometry.page(self.viewport.get().height());
        let enabled = |index: &usize| self.options[*index].is_enabled();
        if forward {
            let target = (current + page).min(count.saturating_sub(1));
            (target..count)
                .find(enabled)
                .or_else(|| (0..target).rev().find(enabled))
        } else {
            let target = current.saturating_sub(page);
            (0..count.min(target + 1))
                .rev()
                .find(enabled)
                .or_else(|| (target + 1..count).find(enabled))
        }
    }
    /// Moves the highlight to `value`, and returns whether it was elsewhere.
    fn highlight(&mut self, cx: &mut EventContext, value: &T) -> bool {
        let moved = self.active.as_ref() != Some(value);
        if moved {
            self.active = Some(value.clone());
            cx.invalidate(Invalidation::Paint);
        }
        moved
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
        let left = pad + self.lead(index, metrics);
        let mut right = width - pad;
        if let Some(menu) = &self.menu
            && let Some(Some(shortcut)) = menu.shortcut_text.borrow().get(index)
        {
            right -= shortcut.size().width() + metrics.metric(MetricRole::IconGap);
        }
        (left, right.max(left))
    }
    /// The width before row `index`'s label: a menu's mark column, and the
    /// place of an icon that other rows have.
    fn lead(&self, index: usize, metrics: &impl crate::MetricSource) -> f32 {
        let Some(menu) = &self.menu else {
            return 0.0;
        };
        let reserved = menu.extras.get(index).is_some_and(|row| row.reserve_icon);
        let columns = f32::from(u8::from(menu.marked) + u8::from(reserved));
        columns * (metrics.metric(MetricRole::IconSize) + metrics.metric(MetricRole::IconGap))
    }
    /// The width of a menu's shortcut column, with its separating gap.
    fn trail(&self, cx: &MeasureContext<'_>) -> Result<f32, RuntimeError> {
        let mut widest: f32 = 0.0;
        for extra in self.menu.iter().flat_map(|menu| &menu.extras) {
            if let Some(shown) = &extra.shown {
                let text = cx.text(shown, None, TextStyle::Body)?;
                widest = widest.max(text.size().width() + cx.metric(MetricRole::SectionGap));
            }
        }
        Ok(widest)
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
        self.is_editable()
            && self.active_index().is_some_and(|index| {
                self.options[index].is_enabled()
                    && self
                        .enablement
                        .iter()
                        .filter(|(at, _)| *at == index)
                        .all(|(_, live)| live.get() == Ok(true))
            })
    }
    /// Reads which rows are enabled. That subscribes this list, so a changed
    /// decision reevaluates and repaints it without any polling.
    fn read_enablement(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let mut changed = false;
        for (index, enabled) in &self.enablement {
            let enabled = enabled.read(cx)?;
            if let Some(option) = self.options.get_mut(*index) {
                changed |= option.set_enabled(enabled);
            }
        }
        if changed {
            self.stop_input(cx);
        }
        Ok(())
    }
    /// Reads the bound labels of a menu's rows.
    fn read_labels(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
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
        Ok(())
    }
    /// Reads the marks and shortcuts of a menu's rows.
    fn read_extras(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        for extra in self.menu.iter_mut().flat_map(|menu| &mut menu.extras) {
            if let Some(mark) = &extra.mark {
                extra.checked = (mark.read)(cx)?;
            }
            let shown = match &extra.shortcut {
                None => None,
                Some(Shortcut::Fixed(chord)) => Some(chord.to_string()),
                Some(Shortcut::Live(chords)) => cx.read(chords)?.first().map(ToString::to_string),
            };
            if adopt(&mut extra.shown, shown) {
                cx.request_layout();
            }
        }
        Ok(())
    }
    /// The pointer rests on no row of this level any more. With a submenu
    /// open, the rows it crossed on its way there give the highlight back to
    /// the row that owns the submenu.
    fn pointer_left(&mut self, cx: &mut EventContext) {
        self.end_rest(cx);
        if !std::mem::take(&mut self.pointer_owns) || !self.hover_opens() {
            return;
        }
        let owner = self.menu.as_ref().and_then(|menu| {
            let open = menu.open_key()?;
            let index = menu.keys.iter().position(|key| *key == open)?;
            self.options.get(index)
        });
        if let Some(value) = owner.map(|option| option.value().clone()) {
            self.highlight(cx, &value);
        }
    }
    /// The pointer moved over this list, to the enabled row `over` if there is
    /// one. Its own motion, which `moved` tells from a refresh, takes the
    /// highlight, also over a separator or disabled row; while a key press is
    /// armed the pointer only hovers.
    fn pointer_moved(
        &mut self,
        cx: &mut EventContext,
        moved: bool,
        key_armed: bool,
        over: Option<T>,
    ) -> Result<(), RuntimeError> {
        let steers = cx.pointer_inside() && !key_armed;
        // The row a dropped rest was on, if the pointer is still there.
        let resumed = std::mem::take(&mut self.rest_dropped)
            && self.hover_opens()
            && steers
            && self.active.is_some()
            && over == self.active;
        let mut took = resumed;
        if resumed {
            self.pointer_owns = true;
        }
        if moved && steers {
            took |= !std::mem::replace(&mut self.pointer_owns, true);
        }
        if !self.pointer_owns {
            return Ok(());
        }
        let Some(value) = over else {
            // A separator or a disabled row: the pointer no longer rests on
            // the highlighted row.
            self.end_rest(cx);
            return Ok(());
        };
        let elsewhere = self.highlight(cx, &value);
        // The pointer came to rest on another row, took over the row the
        // keyboard had highlighted, or is back on its row after a rest that
        // ended. A rest that has run its course starts again harmlessly: it
        // asks for what the level already shows.
        if (elsewhere || took || !self.resting) && self.hover_opens() {
            self.begin_rest(cx)?;
        }
        Ok(())
    }
    /// The rows as inspection presents them: a menu's rows are commands that
    /// run, a list's rows are options of a value, and a row that opens a
    /// submenu expands instead of running.
    fn semantic_rows(&self, active: Option<usize>) -> impl Iterator<Item = SemanticItem> {
        let open = self.menu.as_ref().and_then(MenuRows::open_key);
        // A press in the scrollbar's lane drags it and chooses nothing, so a
        // row's pointer rectangle ends where the lane begins.
        let viewport = self.viewport.get();
        let clickable = self.bar().map_or(viewport.width(), |bar| {
            bar.track.x().clamp(0.0, viewport.width())
        });
        self.options.iter().enumerate().map(move |(index, option)| {
            let mut item = option
                .semantic_item()
                .selected(active == Some(index))
                .disabled(!self.is_editable() || !option.is_enabled());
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
                Some(key) if menu.submenus.contains(key) => {
                    let expanded = open.as_ref() == Some(key);
                    item.expanded(expanded).action(if expanded {
                        SemanticAction::Collapse
                    } else {
                        SemanticAction::Expand
                    })
                }
                _ => item.action(SemanticAction::Activate),
            }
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
            mut options,
            enablement,
            mut labels,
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
            | self.options.iter().zip(options.iter()).any(|(a, b)| {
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
        self.end_input();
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
            selected,
            access,
            ..
        } = next;
        let access_changed = self.access.reconcile(access);
        if access_changed && !self.is_editable() {
            self.pointer_owns = false;
            self.end_input();
        }
        let rebound = adopt_source(&mut self.selected, selected);
        let supplied = self
            .selected
            .as_ref()
            .is_some_and(|binding| binding.supplies_options());
        let changed = self.options.reconcile(options, supplied) || rebound;
        if changed {
            // Pending activation belongs to the old description, and the
            // update this schedules chooses the highlight again from the
            // selection.
            self.end_input();
            self.rehighlight = true;
        }
        invalidation(changed, access_changed)
    }
    fn focusable(&self) -> bool {
        // An open menu whose rows are all disabled by live permissions still
        // takes focus while presented, so pointer motion or a press on a
        // disabled row does not leave focus outside its owner and dismiss it.
        self.access.mode().is_available()
            && (self.options.any_enabled() || (self.menu.is_some() && !self.options.is_empty()))
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.press.release_ended(cx);
        let name = if self.menu.is_some() {
            StringRole::MenuItems
        } else {
            StringRole::SelectOptions
        };
        cx.strings()?.text(name).clone_into(&mut self.name);
        self.read_enablement(cx)?;
        self.read_labels(cx)?;
        self.read_extras(cx)?;
        let was_editable = self.is_editable();
        let mut reading = match &self.selected {
            Some(binding) => Some(binding.read(cx)?),
            None => None,
        };
        let supplied = reading.as_mut().and_then(|reading| reading.options.take());
        let mut reveal = self.options.read(cx, supplied)?;
        if reveal {
            self.stop_input(cx);
            cx.request_layout();
        }
        let binding = reading
            .as_ref()
            .map_or(Mode::Editable, |reading| reading.mode);
        self.access.read_with(cx, binding)?;
        if was_editable && !self.is_editable() {
            self.pointer_owns = false;
            self.end_input();
        }
        let selected = reading.map(|reading| reading.value);
        if std::mem::take(&mut self.rehighlight) {
            self.active = None;
            self.pointer_owns = false;
        }
        if self.active.as_ref().is_none_or(|v| !self.is_choosable(v)) {
            reveal = true;
            self.active = selected.filter(|v| self.is_choosable(v)).or_else(|| {
                self.options
                    .iter()
                    .find(|c| c.is_enabled())
                    .map(|c| c.value().clone())
            });
        }
        self.press.settle(cx, true);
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
        self.thumb.reset();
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
            let offered = available.width();
            let t = measure_line(cx, c.content(), None, None, offered, TextStyle::Body)?;
            label = label.max(self.lead(i, cx) + t.width());
            h = h.max(control.height(t.height()));
        }
        // The preferred height holds the first eight rows, or fewer, with the
        // bands before them; how many whole rows show then depends on the
        // bands in view as the list scrolls.
        let shown = self.options.len().clamp(1, 8);
        let (separators, headings) = self.group_bands();
        // Every heading takes the tallest one's height, as arranged.
        let mut tallest: f32 = 0.0;
        for (_, group) in &headings {
            let content = RichText::from(*group);
            let offered = available.width();
            let t = measure_line(cx, &content, None, None, offered, TextStyle::Caption)?;
            label = label.max(t.width());
            tallest = tallest.max(Self::heading_height(cx, t.height()));
        }
        let headed = headings.partition_point(|(index, _)| *index < shown) as f32 * tallest;
        let bands = separators.partition_point(|index| *index < shown);
        let width = cx
            .metric(MetricRole::ControlWidth)
            .max(2.0 * cx.metric(MetricRole::ControlPaddingX) + label + self.trail(cx)?);
        let descriptions = self.description_layouts(cx, available.width().unwrap_or(width))?;
        let footer = Self::footer_height(&descriptions, cx);
        Ok(Size::new(
            offered_width(width, available),
            footer + h * shown as f32 + bands as f32 * cx.metric(MetricRole::ItemGap) + headed,
        )?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, s: Size) -> Result<(), RuntimeError> {
        leaf(cx)?;
        let m = cx.measurement();
        let control = crate::ControlBox::new(m, crate::ControlBoxKind::Framed);
        let mut row = control.minimum_height();
        for c in self.options.iter() {
            let offered = Some(s.width());
            let line = measure_line(m, c.content(), None, None, offered, TextStyle::Body)?;
            row = row.max(control.height(line.height()));
        }
        self.geometry.row.set(row);
        self.geometry.band.set(m.metric(MetricRole::ItemGap));
        let pad = m.metric(MetricRole::ControlPaddingX);
        let mut shortened = Vec::new();
        let (separators, headings) = self.group_bands();
        let line = (s.width() - 2.0 * pad).max(0.0);
        let mut heading_text = Vec::with_capacity(headings.len());
        for (_, group) in &headings {
            let content = RichText::from(*group);
            let (text, shown) = fit_line(m, &content, None, None, line, TextStyle::Caption)?;
            shortened.extend(shown);
            heading_text.push(text);
        }
        // Every heading has the height of the tallest, so `top` needs one.
        let heights = heading_text
            .iter()
            .map(|text| Self::heading_height(m, text.size().height()));
        self.geometry.heading.set(heights.fold(0.0, f32::max));
        self.geometry
            .headings
            .replace(headings.into_iter().map(|(index, _)| index).collect());
        self.geometry.separators.replace(separators);
        self.heading_text.replace(heading_text);
        let descriptions = self.description_layouts(m, s.width())?;
        let footer = Self::footer_height(&descriptions, m)
            .min((s.height() - self.geometry.row.get()).max(0.0));
        *self.descriptions.borrow_mut() = descriptions;
        self.viewport
            .set(Size::new(s.width(), s.height() - footer)?);
        self.bar_extents.set(ScrollbarMetrics::read(m));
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
        let mut texts = Vec::with_capacity(self.options.len());
        for (i, option) in self.options.iter().enumerate() {
            let (left, right) = self.label_span(i, s.width(), m);
            let (fitted, shown) = fit_line(
                m,
                option.content(),
                None,
                None,
                right - left,
                TextStyle::Body,
            )?;
            texts.push(fitted);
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
        // Followed in window coordinates, which stay put while the rows scroll
        // or the list moves under a stationary pointer.
        let moved = self.motion.moved(e);
        if e.kind() == PointerKind::Leave {
            self.pointer_left(cx);
        }
        if !self.is_editable() {
            return Ok(InputOutcome::Ignored);
        }
        if let PointerKind::Press(button) | PointerKind::Release(button) = e.kind()
            && button != PointerButton::Primary
        {
            return Ok(InputOutcome::Ignored);
        }
        // The scrollbar takes the pointer before the rows under it: a press
        // in its lane drags the thumb and chooses nothing.
        let input = self.thumb.pointer(cx, e, self.free_bar())?;
        if self.thumb.is_active(()) {
            // The pointer rests on no row while it is over the scrollbar.
            self.end_rest(cx);
        }
        if let ThumbInput::Scroll((), offset) = input {
            let offset = offset as f32;
            if self.geometry.offset.replace(offset) != offset {
                // A menu branch places an open submenu from the offset.
                cx.invalidate(Invalidation::Layout);
            }
        }
        // Over the bar the pointer highlights no row.
        if input != ThumbInput::Unused || e.kind() == PointerKind::Move && self.thumb.is_active(())
        {
            return Ok(InputOutcome::Handled);
        }
        // While an Enter or Space press has armed activation its release
        // chooses the active row, so the pointer only hovers until the key
        // ends or cancels the gesture.
        let key_armed = self.press.key_armed();
        let over = self.hit(cx, e);
        let (chosen, _) = self.press.pointer_on(cx, e, true, over.clone())?;
        match e.kind() {
            PointerKind::Move => self.pointer_moved(cx, moved, key_armed, over)?,
            PointerKind::Press(PointerButton::Primary) => {
                // A press decides at once what a resting pointer would.
                self.end_rest(cx);
                // A press that arms the gesture highlights its row without a
                // move first, as `Driver::click_item` presses.
                if !key_armed {
                    self.pointer_owns = true;
                    if let Some(value) = over {
                        self.highlight(cx, &value);
                    }
                }
            }
            PointerKind::Release(PointerButton::Primary) => {
                if let Some(value) = chosen {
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
        if !self.is_editable() {
            return Ok(InputOutcome::Ignored);
        }
        let control = keys.control_key(e);
        let plain = keys.chord_modifiers(e) == Modifiers::default();
        let pressed = e.transition == KeyTransition::Pressed;
        // A held scrollbar thumb owns the gesture: Escape ends the drag where
        // it is, as a scroll area's does, and no key chooses a row meanwhile.
        if self.thumb.is_held() {
            if control == KeyCode::Escape && pressed {
                self.thumb.end(cx, self.free_bar());
            }
            return Ok(InputOutcome::Handled);
        }
        // The keyboard decides from here on: a submenu the resting pointer
        // was about to open or close stays as it is, also when the rest is
        // another level's.
        if pressed {
            if let Some(hover) = &self.hover {
                hover.keys.set(hover.keys.get().wrapping_add(1));
            }
            self.end_rest(cx);
        }
        // A key that moves the highlight or acts on it takes the highlight
        // from the pointer first, even when its action then fails: the row a
        // stationary pointer rests on must not replace the keyboard's choice.
        if plain
            && control == KeyCode::ArrowRight
            && let Some(open) = &mut self.on_right
        {
            if pressed {
                self.pointer_owns = false;
                if let Some(active) = &self.active {
                    open(active, cx)?;
                }
            }
            return Ok(InputOutcome::Handled);
        }
        if plain
            && control == KeyCode::ArrowLeft
            && let Some(back) = &mut self.on_left
        {
            if pressed {
                self.pointer_owns = false;
                back(cx)?;
            }
            return Ok(InputOutcome::Handled);
        }
        if activation_key(control) {
            let was_armed = self.press.key_armed();
            let (activated, outcome) = self.press.keyboard(cx, e, keys, true);
            if !was_armed && self.press.key_armed() {
                self.pointer_owns = false;
            }
            if activated && let Some(value) = self.active.clone() {
                (self.on_choose)(&value, cx)?;
            }
            return Ok(outcome);
        }
        // Modified navigation chords are left to command bindings.
        let key = SetKey::of(&[Axis::Vertical], keys, e);
        let pages = plain && matches!(control, KeyCode::PageUp | KeyCode::PageDown);
        if key.is_none() && !pages {
            return Ok(InputOutcome::Ignored);
        }
        if e.transition.is_down() {
            self.pointer_owns = false;
            let current = self.active_index().unwrap_or(0);
            let next = match key {
                Some(key) => key.lead(current, self.options.len(), |index| {
                    self.options[index].is_enabled()
                }),
                None => self.page_from(current, control == KeyCode::PageDown),
            };
            if let Some(next) = next {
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
        // Only the row the pointer still rests on opens or closes a submenu,
        // and only while no key was pressed in the menu since the rest began.
        // A rest that a new description ended has a timer until the update.
        if std::mem::take(&mut self.resting)
            && self.pointer_owns
            && self.hover_opens()
            && self.active_allowed()
            && let (Some(hover), Some(active)) = (&mut self.hover, &self.active)
            && hover.keys.get() == self.rest_keys
        {
            (hover.rest)(active, cx)?;
        }
        Ok(())
    }
    fn hover_changed(&mut self, cx: &mut EventContext, hovered: bool) {
        if !hovered {
            self.thumb.leave(cx);
        }
    }
    fn input_reset(&mut self) {
        self.press.reset();
        self.thumb.drop_held();
        self.pointer_owns = false;
        // The runtime dropped the timer with the rest of the input.
        self.resting = false;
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
            InspectValue::from(self.geometry.offset.get()),
        );
        d.properties.insert(
            "scroll_maximum".into(),
            InspectValue::from(self.max_offset()),
        );
        d.properties.insert(
            "options".into(),
            InspectValue::Number(self.options.len() as f64),
        );
        report_fits(&self.shortened.borrow(), &mut d);
        let active = self.active_index();
        let highlighted = active.map(|index| &self.options[index]);
        if let Some(option) = highlighted {
            d.properties
                .insert("active".into(), InspectValue::Text(option.label().into()));
        }
        let (role, action) = if self.menu.is_some() {
            (SemanticRole::Menu, SemanticAction::Activate)
        } else {
            (SemanticRole::ListBox, SemanticAction::Select)
        };
        let usable = self.is_editable() && self.options.any_enabled();
        d.semantics = Some(
            Semantics::new(role)
                .name(self.name.as_str())
                .value(SemanticValue::Choice {
                    selected: active,
                    count: self.options.len(),
                    label: highlighted.map(|option| option.label().to_owned()),
                    group: highlighted.and_then(Choice::group).map(str::to_owned),
                })
                .items(self.semantic_rows(active))
                .disabled(!self.focusable())
                // A read-only dropdown's open list can only be dismissed.
                .read_only(self.focusable() && self.access.mode().is_read_only())
                .enabled_actions(
                    usable
                        .then_some(action)
                        .into_iter()
                        .chain([SemanticAction::Dismiss]),
                ),
        );
        d
    }
}

#[cfg(test)]
mod tests;
