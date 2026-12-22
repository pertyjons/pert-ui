//! Selection lists use the shared anchored surface machinery. The option list
//! here also presents the rows of the menus in [`crate::menu`].
use crate::ActivationState;
use crate::choice_controls::{focus_ring, rounded, validate};
use crate::control_binding::{ValueBinding, same_binding};
use crate::menu::{HoverOpen, MarkStyle, MenuAction, MenuRows, Shortcut, SubmenuOpening};
use crate::support::{activation_key, key_result};
use crate::support::{centered, rect};
use crate::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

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
    source: Option<ReadSignal<Vec<Choice<T>>>>,
    /// Per-option live enablement, by index into `options`. Menus use it so an
    /// action can gray out while its list stays retained.
    pub(crate) enablement: Vec<(usize, crate::Permission)>,
    /// Per-option bound text, by index into `options`, for menu rows whose
    /// label is a binding.
    pub(crate) labels: Vec<LiveLabel>,
    selected: Option<Rc<dyn ValueBinding<T>>>,
    /// False when the owning control was described as disabled: an open list
    /// then refuses choices like a read-only binding does.
    enabled: bool,
    availability: Permission,
    /// The owning dropdown's own restriction on editing.
    editability: Permission,
    editable: bool,
    /// The owning dropdown is enabled and read-only: by its binding or by
    /// `editability`. An open list then keeps its focus, so it stays open,
    /// and refuses every choice.
    read_only: bool,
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
    /// Prepared group headings, in the order of `geometry.headings`.
    heading_text: RefCell<Vec<TextLayout>>,
    pub(crate) geometry: Rc<RowGeometry>,
    descriptions: RefCell<Vec<Option<TextLayout>>>,
    viewport: Cell<Size>,
    /// The scrollbar's theme extents, read at arrangement.
    bar_extents: Cell<crate::scrollbar::ScrollbarMetrics>,
    /// Where a held press grabbed the scrollbar thumb, while it is dragged.
    bar_drag: Option<crate::ScrollbarGrab>,
    /// Whether the pointer is over the scrollbar's lane.
    bar_hover: bool,
}
impl<T: Clone + Eq + 'static> OptionList<T> {
    fn new(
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
            heading_text: RefCell::new(Vec::new()),
            geometry: Rc::new(RowGeometry {
                separators: RefCell::new(separators),
                ..RowGeometry::default()
            }),
            descriptions: RefCell::default(),
            viewport: Cell::new(Size::ZERO),
            bar_extents: Cell::new(crate::scrollbar::ScrollbarMetrics::STANDARD),
            bar_drag: None,
            bar_hover: false,
        }
    }
    /// The overlay scrollbar over the rows, while they overflow their
    /// viewport. It lies inside the rows' trailing padding, so no lane is
    /// reserved, and never over a description footer.
    fn bar(&self) -> Option<crate::scrollbar::ScrollbarGeometry> {
        let viewport = self.viewport.get();
        if self.max_offset() <= 0.0 || viewport.height() <= 0.0 {
            return None;
        }
        crate::scrollbar::geometry(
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
        let lead = if self.menu.as_ref().is_some_and(MenuRows::marked) {
            p.metric(MetricRole::IconSize) + p.metric(MetricRole::IconGap)
        } else {
            0.0
        };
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
            let label_x = pad + lead + Self::icon_indent(extra, p);
            let label_right = match shortcut {
                Some(shortcut) => {
                    (size.width() - pad - shortcut.size().width() - p.metric(MetricRole::IconGap))
                        .max(label_x)
                }
                None => (size.width() - pad).max(label_x),
            };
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
    fn icon_indent(
        extra: Option<&crate::menu::RowExtras>,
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
        if !crate::support::same_optional(&self.source, &source) {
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
            width,
            footer + h * shown as f32 + bands as f32 * cx.metric(MetricRole::ItemGap) + headed,
        )?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, s: Size) -> Result<(), RuntimeError> {
        if !cx.is_empty() {
            return Err(LayoutError::InvalidChild.into());
        }
        let texts: Vec<_> = self
            .options
            .iter()
            .map(|c| {
                cx.measurement()
                    .rich_text(c.content(), None, TextStyle::Body)
            })
            .collect::<Result<_, _>>()?;
        let m = cx.measurement();
        let control = crate::ControlBox::new(m, crate::ControlBoxKind::Framed);
        self.geometry
            .row
            .set(texts.iter().fold(control.minimum_height(), |h, t| {
                h.max(control.height(t.size().height()))
            }));
        self.geometry.band.set(m.metric(MetricRole::ItemGap));
        if let Some((separators, headings)) = self.group_bands() {
            let texts: Vec<_> = headings
                .iter()
                .map(|(_, group)| m.text(group, None, TextStyle::Caption))
                .collect::<Result<_, _>>()?;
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
            .set(crate::scrollbar::ScrollbarMetrics::read(m));
        *self.text.borrow_mut() = texts;
        if let Some(menu) = &self.menu {
            let shortcuts = menu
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
/// What a Select list commits to, shared by the anchor that opens the list and
/// the list's choice callback, so reconciling the anchor retargets both.
type SelectHandler<T> = Box<dyn FnMut(&mut EventContext, &T) -> Result<(), RuntimeError>>;
struct SelectTarget<T> {
    on_change: RefCell<Option<SelectHandler<T>>>,
    /// The host's edit this dropdown reports into ([`Select::session`]).
    session: RefCell<Option<EditorAttachment>>,
    /// The edit attached when the list opened: its choice completes that edit,
    /// not one the host began after reattaching the anchor.
    opened: RefCell<Option<EditorAttachment>>,
    /// A parameter dropdown ignores sessions: a refused submission and an
    /// unchanged choice look alike.
    parameter: Cell<bool>,
    binding: RefCell<Rc<dyn ValueBinding<T>>>,
    /// The revision observed when the list opened. `None` after the anchor was
    /// rebound while the list was open: a choice from that list only closes it.
    observed: Cell<Option<Revision>>,
}
struct SelectAnchor<T> {
    value: Rc<dyn ValueBinding<T>>,
    /// The description's own restriction on editing.
    editability: Permission,
    editable: bool,
    /// Shown and focusable, never opened: the bound parameter is read-only
    /// or `editability` denies.
    read_only: bool,
    revision: Revision,
    target: Rc<SelectTarget<T>>,
    options: Vec<Choice<T>>,
    source: Option<ReadSignal<Vec<Choice<T>>>>,
    open: Signal<bool>,
    enabled: bool,
    availability: Permission,
    input: ActivationState,
    /// A press that reconciliation ended, whose pointer the next update
    /// releases.
    cancel_pending: bool,
    prepared: RefCell<Option<TextLayout>>,
    /// The shown value with its trailing chevron.
    text: RichText,
    /// The shown value alone, prepared on its own when a framed anchor is
    /// too narrow for `text` and paints its chevron apart, so a caption of
    /// several lines cannot bring a second chevron into view.
    shown: RichText,
    /// The bound value as last presented. A failed update keeps it, so
    /// inspection reports the selection the anchor shows rather than a value
    /// whose options did not validate.
    presented: Option<T>,
    inline: bool,
    /// An inline anchor's caption, from `InlineSelect::label`.
    label: Caption,
    /// A choice parameter's name, the accessible name without a label.
    parameter_name: Option<String>,
    hint: Option<String>,
    /// Shown for a value that none of the options holds; by default the
    /// installed string table's [`StringRole::SelectPlaceholder`](crate::StringRole::SelectPlaceholder).
    placeholder: TextSource,
    caption: RefCell<Option<TextLayout>>,
    /// Prepared trailing chevron used when a framed anchor is narrower than
    /// its full caption.
    chevron: RefCell<Option<TextLayout>>,
    /// The colors the last paint used, which inspection reports.
    painted: RefCell<Option<crate::controls::Painted>>,
}
impl<T: Clone + Eq + 'static> SelectAnchor<T> {
    /// Whether the user may open the list and choose.
    fn interactive(&self) -> bool {
        self.enabled && self.editable && self.options.iter().any(Choice::is_enabled)
    }
    /// Enabled and showing a read-only parameter: the value is presented
    /// at full contrast and takes focus, and the list does not open.
    fn shows_read_only(&self) -> bool {
        self.enabled && self.read_only && self.options.iter().any(Choice::is_enabled)
    }
    /// The keys a closed trigger with a session keeps: Escape cancels the
    /// edit and an unmodified Tab confirms it unchanged, each reported once.
    /// `None` leaves the key to ordinary handling, as for an armed press.
    fn session_key(
        &mut self,
        e: KeyEvent,
        control: KeyCode,
        keys: &KeyboardState,
    ) -> Option<InputOutcome> {
        let session = self.target.session.borrow().clone()?;
        if !matches!(
            e.transition,
            KeyTransition::Pressed | KeyTransition::Repeated
        ) {
            return None;
        }
        let pressed = e.transition == KeyTransition::Pressed;
        let modifiers = keys.modifiers();
        match control {
            KeyCode::Escape if !self.input.pressed() => {
                if pressed {
                    session.report(EditorTrigger::Escape, EditorOutcome::Cancelled);
                }
                Some(InputOutcome::Handled)
            }
            KeyCode::Tab if !(modifiers.control || modifiers.alt || modifiers.super_key) => {
                if pressed {
                    session.report(
                        EditorTrigger::Tab {
                            direction: if modifiers.shift {
                                crate::FocusDirection::Backward
                            } else {
                                crate::FocusDirection::Forward
                            },
                        },
                        EditorOutcome::Unchanged,
                    );
                }
                Some(InputOutcome::Handled)
            }
            _ => None,
        }
    }
    fn open_list(&self) -> Result<(), RuntimeError> {
        self.target.observed.set(Some(self.revision));
        *self.target.opened.borrow_mut() = self.target.session.borrow().clone();
        self.open.set(true)?;
        Ok(())
    }
    /// The widest value presentation the inline anchor must reserve.
    fn reserved_width(&self, cx: &MeasureContext<'_>) -> Result<f32, RuntimeError> {
        if let Some(hint) = &self.hint {
            let text = RichText::from(hint.clone()).trailing_icon(Icon::ChevronDown);
            return Ok(cx.rich_text(&text, None, TextStyle::Body)?.size().width());
        }
        let mut width: f32 = cx
            .rich_text(&self.text, None, TextStyle::Body)?
            .size()
            .width();
        for option in &self.options {
            let text = option.presented().trailing_icon(Icon::ChevronDown);
            width = width.max(cx.rich_text(&text, None, TextStyle::Body)?.size().width());
        }
        Ok(width)
    }
    fn caption_width(&self, cx: &MeasureContext<'_>) -> Result<f32, RuntimeError> {
        if self.label.text().is_empty() {
            return Ok(0.0);
        }
        Ok(cx
            .rich_text(&self.label.display(), None, TextStyle::Caption)?
            .size()
            .width()
            + cx.metric(MetricRole::IconGap))
    }
}
impl<T: Clone + Eq + 'static> Component for SelectAnchor<T> {
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        let Self {
            value,
            options,
            source,
            enabled: _,
            availability,
            inline,
            label,
            hint,
            placeholder,
            editability,
            editable: _,
            read_only: _,
            revision: _,
            // The retained list's callback and popover share these.
            target,
            open: _,
            input: _,
            cancel_pending: _,
            prepared: _,
            text: _,
            shown: _,
            presented: _,
            caption: _,
            chevron: _,
            // Paint metadata stays with the mounted anchor.
            painted: _,
            parameter_name: _,
        } = next;
        *self.target.on_change.borrow_mut() = target.on_change.borrow_mut().take();
        *self.target.session.borrow_mut() = target.session.borrow_mut().take();
        // The wrapper type fixes the presentation; it never changes here.
        debug_assert_eq!(inline, self.inline);
        let mut invalidation = None;
        if !same_binding(&self.value, &value) {
            // Cancel pending activation, and refuse a choice from a list opened
            // on the old target instead of committing it to the new one.
            self.cancel_pending |= self.input.pressed();
            self.input.reset();
            self.value = value.clone();
            *self.target.binding.borrow_mut() = value;
            self.target.observed.set(None);
            self.revision = Revision::INITIAL;
            invalidation = Some(Invalidation::Layout);
        }
        if !crate::support::same_optional(&self.source, &source) {
            self.source = source;
            invalidation = Some(Invalidation::Layout);
        }
        if self.source.is_none() && !self.value.supplies_options() && self.options != options {
            self.options = options;
            invalidation = Some(Invalidation::Layout);
        }
        let caption_changed = self.label.reconcile(label);
        if caption_changed || hint != self.hint {
            self.hint = hint;
            invalidation = Some(Invalidation::Layout);
        }
        if !placeholder.same_as(&self.placeholder) {
            // The shown text is chosen again in the update this schedules.
            self.placeholder = placeholder;
            invalidation = Some(Invalidation::Layout);
        }
        if !self.availability.same_as(&availability) {
            if let Some(enabled) = availability.fixed() {
                self.enabled = enabled;
                if !enabled {
                    // The update this schedules releases a held pointer.
                    self.cancel_pending |= self.input.pressed();
                    self.input.reset();
                }
            }
            self.availability = availability;
            invalidation = invalidation.max(Some(Invalidation::Paint));
        }
        if !self.editability.same_as(&editability) {
            if editability.fixed() == Some(false) {
                // The binding's reading follows at update; a fixed denial
                // ends armed input now, and that update releases its pointer.
                self.read_only |= self.editable;
                self.editable = false;
                self.cancel_pending |= self.input.pressed();
                self.input.reset();
            }
            self.editability = editability;
            invalidation = invalidation.max(Some(Invalidation::Paint));
        }
        invalidation
    }
    fn hover_changed(&mut self, cx: &mut EventContext, hovered: bool) {
        if !hovered && self.input.hovered() {
            self.input.set_hovered(false);
            cx.invalidate(Invalidation::Paint);
        }
    }
    fn focusable(&self) -> bool {
        self.interactive() || self.shows_read_only()
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let enabled = self.availability.read_paint(cx)?;
        let editable = self.editability.read_paint(cx)?;
        let reading = self.value.read(cx)?.restricted(editable);
        let mut options = reading.options;
        if let Some(source) = &self.source {
            // Only signal-bound descriptions have an independent option source.
            options = Some(cx.read(source)?);
        }
        if let Some(options) = options {
            validate(&options)?;
            if self.options != options {
                self.options = options;
                cx.request_layout();
            }
        }
        self.enabled = enabled;
        self.editable = reading.editable;
        self.read_only = reading.read_only;
        if std::mem::take(&mut self.cancel_pending) {
            // Whatever is armed now loses the pointer with the ended press.
            cx.cancel_input();
            self.input.reset();
        }
        if !self.enabled || !self.editable {
            if self.input.pressed() {
                cx.cancel_input();
            }
            self.input.reset();
        }
        self.revision = reading.revision;
        if self.label.update(cx)? {
            cx.request_layout();
        }
        // The name is not drawn; inspection reads it at the next snapshot.
        self.parameter_name = reading.name;
        let value = reading.value;
        let shown = match self.options.iter().find(|c| c.value() == &value) {
            Some(choice) => choice.presented(),
            // A binding or role is read, and so subscribed, only while shown.
            None => self.placeholder.read(cx)?,
        };
        self.presented = Some(value);
        let text = shown.clone().trailing_icon(Icon::ChevronDown);
        if self.text != text {
            self.text = text;
            self.shown = shown;
            cx.request_layout();
        }
        self.input.set_focused(cx.focused());
        Ok(())
    }

    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
        let min_width = if self.inline {
            0.0
        } else {
            cx.metric(MetricRole::ControlWidth)
        };
        Ok(SizeLimits::at_least(Size::new(
            min_width,
            cx.metric(MetricRole::ControlHeight),
        )?))
    }
    fn measure(&self, cx: &MeasureContext<'_>, a: Constraints) -> Result<Size, RuntimeError> {
        let _ = a;
        if self.inline {
            let control = crate::ControlBox::new(cx, crate::ControlBoxKind::Inline);
            let line = cx.rich_text(&self.text, None, TextStyle::Body)?.size();
            return Ok(Size::new(
                control.width(self.caption_width(cx)? + self.reserved_width(cx)?),
                control.height(line.height()),
            )?);
        }
        let t = cx.rich_text(&self.text, None, TextStyle::Body)?.size();
        Ok(Size::new(
            (t.width() + 2.0 * cx.metric(MetricRole::ControlPaddingX))
                .max(cx.metric(MetricRole::ControlWidth)),
            crate::ControlBox::new(cx, crate::ControlBoxKind::Framed).height(t.height()),
        )?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, s: Size) -> Result<(), RuntimeError> {
        if !cx.is_empty() {
            return Err(LayoutError::InvalidChild.into());
        }
        let mut prepared = cx
            .measurement()
            .rich_text(&self.text, None, TextStyle::Body)?;
        let inner = crate::ControlBox::new(cx, crate::ControlBoxKind::Framed).content_rect(s)?;
        *self.chevron.borrow_mut() = if !self.inline && prepared.size().width() > inner.width() {
            // The chevron is painted apart at the trailing edge, so the
            // caption is prepared without its own.
            prepared = cx
                .measurement()
                .rich_text(&self.shown, None, TextStyle::Body)?;
            Some(cx.measurement().rich_text(
                &RichText::new().icon(Icon::ChevronDown),
                None,
                TextStyle::Body,
            )?)
        } else {
            None
        };
        *self.prepared.borrow_mut() = Some(prepared);
        *self.caption.borrow_mut() = if self.inline && !self.label.text().is_empty() {
            Some(
                cx.measurement()
                    .rich_text(&self.label.display(), None, TextStyle::Caption)?,
            )
        } else {
            None
        };
        Ok(())
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        e: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        if !self.interactive()
            || matches!(e.kind(),PointerKind::Press(b)|PointerKind::Release(b) if b!=PointerButton::Primary)
            || matches!(e.kind(), PointerKind::Scroll(_) | PointerKind::Pinch(_))
        {
            return Ok(InputOutcome::Ignored);
        }
        if self.input.pointer(cx, e)? {
            self.open_list()?;
        }
        Ok(InputOutcome::Handled)
    }
    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        e: KeyEvent,
        keys: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        let control = keys.control_key(e);
        if !self.interactive() {
            return Ok(InputOutcome::Ignored);
        }
        if let Some(outcome) = self.session_key(e, control, keys) {
            return Ok(outcome);
        }
        if e.requests_context_menu(keys.modifiers()) {
            // The list is this control's menu, so the keyboard context-menu
            // request opens it rather than bubbling to an enclosing ContextMenu.
            if e.transition == KeyTransition::Pressed {
                self.open_list()?;
            }
            Ok(InputOutcome::Handled)
        } else if activation_key(control) {
            let result = key_result(control, self.input.pressed(), cx.modifiers());
            if self.input.keyboard(cx, e, control) {
                self.open_list()?;
            }
            Ok(result)
        } else if matches!(control, KeyCode::ArrowDown | KeyCode::ArrowUp)
            && keys.chord_modifiers(e) == Modifiers::default()
        {
            if e.transition == KeyTransition::Pressed {
                self.open_list()?;
            }
            Ok(InputOutcome::Handled)
        } else {
            Ok(InputOutcome::Ignored)
        }
    }
    fn text_key_event(
        &mut self,
        _: &mut EventContext,
        input: CommandKeyInput,
        transition: KeyTransition,
        keys: &KeyboardState,
    ) -> Result<TextKeyOutcome, RuntimeError> {
        // With a session the closed trigger keeps Escape and Tab ahead of
        // surfaces and capture bindings; otherwise it is no editor.
        let event = input.editing_event(transition);
        if self.interactive()
            && matches!(input.physical, KeyCode::Escape | KeyCode::Tab)
            && self.session_key(event, input.physical, keys) == Some(InputOutcome::Handled)
        {
            return Ok(TextKeyOutcome::Handled);
        }
        Ok(TextKeyOutcome::NotAnEditor)
    }
    fn tab_navigation(
        &mut self,
        _: &mut EventContext,
        direction: crate::FocusDirection,
        transition: crate::KeyTransition,
    ) -> Result<InputOutcome, RuntimeError> {
        let Some(session) = self.target.session.borrow().clone() else {
            return Ok(InputOutcome::Ignored);
        };
        if transition == crate::KeyTransition::Pressed {
            session.report(EditorTrigger::Tab { direction }, EditorOutcome::Unchanged);
        }
        Ok(InputOutcome::Handled)
    }
    fn input_reset(&mut self) {
        self.input.reset();
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let s = p.size();
        let rect = Rect::from_size(s);
        if self.inline {
            if self.input.hovered() && self.interactive() {
                p.fill_shape(
                    rect,
                    rounded(p.metric(MetricRole::CornerRadius))?,
                    p.color(ColorRole::SurfaceHover),
                )?;
            }
            let caption = self.caption.borrow();
            let prepared = self.prepared.borrow();
            let (above, below) = [caption.as_ref(), prepared.as_ref()]
                .into_iter()
                .flatten()
                .filter_map(TextLayout::first_line_box)
                .fold((0.0_f32, 0.0_f32), |(above, below), (a, b)| {
                    (above.max(a), below.max(b))
                });
            let baseline = (s.height() - above - below).max(0.0) / 2.0 + above;
            let mut x = p.metric(MetricRole::ControlPaddingX) * 0.5;
            if let Some(caption) = caption.as_ref() {
                caption.paint(
                    p,
                    crate::Point::new(x, baseline - caption.first_baseline().unwrap_or(0.0))?,
                    p.color(ColorRole::Muted),
                )?;
                x += caption.size().width() + p.metric(MetricRole::IconGap);
            }
            if let Some(text) = prepared.as_ref() {
                let area = Rect::new(x, 0.0, (s.width() - x).max(0.0), s.height())?;
                let y = baseline - text.first_baseline().unwrap_or(0.0);
                let color = p.color(if self.focusable() {
                    ColorRole::OnSurface
                } else {
                    ColorRole::Muted
                });
                p.with_clip(area, |p| text.paint(p, crate::Point::new(x, y)?, color))?;
            }
            if self.input.focused() {
                focus_ring(p, rect)?;
            }
            self.painted.replace(None);
            return Ok(());
        }
        // A disabled anchor uses the inactive-control frame a disabled Button
        // uses, not only muted text.
        let mut painted = crate::controls::control_frame(
            p,
            rect,
            if !self.interactive() {
                PaintRole::SelectFrameDisabled
            } else if self.input.hovered() {
                PaintRole::SelectFrameHover
            } else {
                PaintRole::SelectFrame
            },
            // The caption is drawn before this control's focus ring.
            false,
        )?;
        if let Some(text) = self.prepared.borrow().as_ref() {
            // A read-only value sits on the inactive frame at the text's
            // full contrast.
            let foreground = p.color(if self.interactive() {
                ColorRole::OnButton
            } else if self.shows_read_only() {
                ColorRole::OnSurface
            } else {
                ColorRole::Muted
            });
            let inner = crate::ControlBox::new(p, crate::ControlBoxKind::Framed).content_rect(s)?;
            let clip = Rect::new(inner.x(), 0.0, inner.width(), s.height())?;
            if let Some(chevron) = self.chevron.borrow().as_ref() {
                if clip.width() > 0.0 {
                    // Keep the trailing chevron visible at narrow widths and
                    // clip the caption before it, matching MultiSelect.
                    let chevron_x =
                        (clip.x() + clip.width() - chevron.size().width()).max(clip.x());
                    let text_w = (chevron_x - p.metric(MetricRole::IconGap) - clip.x()).max(0.0);
                    if text_w > 0.0 {
                        let area = Rect::new(clip.x(), 0.0, text_w, s.height())?;
                        p.with_clip(area, |p| {
                            text.paint(
                                p,
                                crate::Point::new(
                                    clip.x(),
                                    centered(s.height(), text.size().height()),
                                )?,
                                foreground,
                            )
                        })?;
                    }
                    p.with_clip(clip, |p| {
                        chevron.paint(
                            p,
                            crate::Point::new(
                                chevron_x,
                                centered(s.height(), chevron.size().height()),
                            )?,
                            foreground,
                        )
                    })?;
                }
            } else {
                p.with_clip(clip, |p| {
                    text.paint(
                        p,
                        crate::Point::new(clip.x(), centered(s.height(), text.size().height()))?,
                        foreground,
                    )
                })?;
            }
            painted.foreground = Some(foreground);
        }
        if self.input.focused() {
            focus_ring(p, rect)?;
        }
        // Recorded once every paint operation succeeded, so a failed paint
        // leaves the previous record.
        self.painted.replace(Some(painted));
        Ok(())
    }
    fn inspect(&self) -> ComponentDetails {
        let mut d = ComponentDetails::default();
        // A framed anchor's colors as last painted; an inline anchor paints
        // no frame and reports none.
        crate::controls::Painted::report(self.painted.borrow().as_ref(), &mut d.box_model);
        d.properties
            .insert("text".into(), InspectValue::Text(self.text.plain_text()));
        if self.inline {
            d.properties.insert(
                "label".into(),
                InspectValue::Text(self.label.text().to_owned()),
            );
        }
        d.validation.interactive = self.interactive();
        d.properties
            .insert("enabled".into(), InspectValue::Bool(self.focusable()));
        d.properties.insert(
            "read_only".into(),
            InspectValue::Bool(self.shows_read_only()),
        );
        let chosen = self
            .options
            .iter()
            .position(|c| self.presented.as_ref() == Some(c.value()));
        let open = self.open.get().unwrap_or(false);
        d.semantics = Some(
            Semantics::new(SemanticRole::ComboBox)
                .name(if self.label.text().is_empty() {
                    self.parameter_name.as_deref().unwrap_or_default()
                } else {
                    self.label.text()
                })
                .value(SemanticValue::Choice {
                    selected: chosen,
                    count: self.options.len(),
                    label: chosen.map(|index| self.options[index].label().to_owned()),
                    group: chosen
                        .and_then(|index| self.options[index].group())
                        .map(str::to_owned),
                })
                .items(self.options.iter().enumerate().map(|(index, option)| {
                    option
                        .semantic_item()
                        .selected(chosen == Some(index))
                        .disabled(!self.interactive() || !option.is_enabled())
                        .action(SemanticAction::Select)
                }))
                .expanded(open)
                .read_only(self.shows_read_only())
                .disabled(!self.focusable())
                .actions(self.interactive().then_some(if open {
                    SemanticAction::Collapse
                } else {
                    SemanticAction::Expand
                })),
        );
        d
    }
}
/// A typed dropdown selector with retained options and standard popup ownership.
///
/// Unmodified Enter/Space, an unmodified Up/Down arrow, the ContextMenu (Menu) key or
/// Shift+F10 opens the list; the last two are the keyboard context-menu request
/// ([`KeyEvent::requests_context_menu`]), which the control consumes instead of
/// letting it bubble to an enclosing `ContextMenu`. Unmodified arrows/Home/End/Page
/// keys move the highlight without changing the value; modified chords of these
/// keys are left to command bindings; matched unmodified Enter/Space release or a primary
/// click commits once and closes. Escape/outside press cancel. Disabled options
/// are skipped. Values are stable application identities, never display indices.
/// The list's preferred height holds its first eight options, or all of
/// fewer, with the group headings and dividers before them, and the list
/// scrolls beyond that; since headings and dividers take room, the number of
/// whole options in view varies as it scrolls. Unknown external values show a
/// placeholder without rewriting state. [`Self::new`] binds a local signal;
/// [`Select::for_parameter`] binds a choice parameter, whose specification
/// supplies the options. The tentative highlight is local navigation, never
/// host audition: choosing a different option is one begin/commit pair at the
/// revision observed when the list opened, so a revision change while the list
/// is open refuses the choice instead of retargeting it. Choosing the current
/// option only closes the list. Re-describing the dropdown under the same key
/// applies its options and binding; a list opened before the binding changed
/// only closes when chosen from. Escape is consumed only while it cancels an
/// armed activation.
///
/// The highlight follows the [`Menu`](crate::Menu) rules for which input owns
/// it. The list opens on the selected option even beneath a stationary
/// pointer. Actual pointer motion over it, including over a disabled option,
/// a primary press on a row or a wheel that scrolls it hands the highlight to
/// the pointer. Each handled press or OS repeat of Up, Down, Home, End or a
/// Page key takes it back. Key releases, modified navigation and ignored keys do
/// not, so motion while a navigation key is still held takes it again until
/// that key's next repeat. An Enter or Space press that arms activation also
/// takes it; until that key's release or a cancellation such as Escape,
/// pointer input only hovers and only the keyboard moves the highlight, so
/// the release chooses the keyboard's option. While a primary pointer press is
/// armed, Enter and Space neither arm nor take the highlight. A repeated
/// report of the pointer's window position, compared exactly in logical
/// coordinates and including re-entry into the window exactly where it left,
/// is no motion; after the window's scale factor changes, the first native
/// report of an unmoved pointer can count as motion. New options from a
/// redescription return the highlight to the selection once they validate, so
/// invalid ones keep the last valid highlight, while options a bound source
/// changes keep a pointer-owned highlight on the row under the pointer. Page
/// keys step by the options wholly in view, counted in the list's order with
/// disabled ones; a disabled option at the end of the step gives way to the
/// next enabled one beyond it, or the last one before it.
///
/// The list is an anchored surface and follows the popover placement rule: it
/// needs room above or below the control. Mounted directly as a root the control
/// is allocated the whole viewport, so the list is refused with
/// [`SurfaceDismissal::NoSpace`]; mount it inside a layout container.
///
/// # Inspection and tests
///
/// This composite exposes `control` (the ComboBox anchor) and `options` (the
/// ListBox) through [`Runtime::find_exposed_part`] and
/// [`Driver::exposed_part`](crate::testing::Driver::exposed_part). The anchor's
/// choice value describes the selection it shows: after a binding whose options
/// fail validation it keeps the last valid one, as its caption does. The open
/// list's items have visible pointer rectangles, clipped to its viewport and
/// ending where the scrollbar's lane begins; offscreen options have no bounds. Wheel input, keyboard navigation or the list's overlay
/// scrollbar, shown while the options overflow and dragged by its thumb,
/// scrolls them into view; a press in the bar's lane chooses nothing.
/// Querying a closed list does not open it, and reveal refuses it. These names
/// leave application and workspace paths unchanged. [`InlineSelect`] follows
/// the same contract.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::prelude::*;
/// use pert_ui::testing::*;
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
/// ui.set_viewport(Viewport::new(400.0, 300.0, 1.0)?)?;
/// let value = ui.signal(0_u8);
/// let root = ui.mount_tree(Column::new([
///     Select::new(&ui, value.clone(), [Choice::new(0, "A"), Choice::new(1, "B")])?
///         .key("mode"),
/// ]).key("root"))?;
/// let mut driver = Driver::new(&mut ui);
/// driver.settle()?;
/// let select = driver.find(&root, &["mode"])?;
/// let control = driver.exposed_part(&select, "control")?;
/// let options = driver.exposed_part(&select, "options")?;
/// driver.click(&control)?;
/// driver.click_item(&options, 1)?;
/// assert_eq!(value.get()?, 1);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[must_use]
pub struct Select<T> {
    popover: Popover,
    /// Shared with the anchor and the list's choose callback.
    target: Rc<SelectTarget<T>>,
    anchor: Option<SelectAnchor<T>>,
    list: Option<OptionList<T>>,
}
description_debug!(Select<T>);
impl<T: Clone + Eq + 'static> Select<T> {
    /// Creates a closed dropdown. `ui` supplies
    /// internal UI-local open state; the selection must belong to the same runtime.
    ///
    /// `ui` is any [`StateOwner`](crate::StateOwner): the
    /// [`Runtime`](crate::Runtime) while the application builds its tree, or
    /// the [`UpdateContext`](crate::UpdateContext) or
    /// [`EventContext`](crate::EventContext) of a component that builds this
    /// while it describes its children.
    ///
    /// # Errors
    /// Returns [`ChoiceError::DuplicateValue`] when two options have equal values.
    pub fn new(
        ui: &impl crate::StateOwner,
        value: impl Into<Signal<T>>,
        options: impl IntoIterator<Item = Choice<T>>,
    ) -> Result<Self, ChoiceError> {
        let value: Signal<T> = value.into();
        let options: Vec<_> = options.into_iter().collect();
        validate(&options)?;
        Ok(Self::with_binding(ui, Rc::new(value), options))
    }
    fn with_binding(
        ui: &impl crate::StateOwner,
        value: Rc<dyn ValueBinding<T>>,
        options: Vec<Choice<T>>,
    ) -> Self {
        let open = ui.signal(false);
        let close = open.clone();
        let target = Rc::new(SelectTarget {
            on_change: RefCell::new(None),
            session: RefCell::new(None),
            opened: RefCell::new(None),
            parameter: Cell::new(false),
            binding: RefCell::new(value.clone()),
            observed: Cell::new(Some(Revision::INITIAL)),
        });
        let chooser = target.clone();
        let list = OptionList::new(
            options.clone(),
            Some(value.clone()),
            Box::new(move |value, cx| {
                // Release the borrow before application code can run.
                let binding = chooser.binding.borrow().clone();
                let changed = match chooser.observed.get() {
                    Some(observed) => binding.choose(cx, value.clone(), observed)?,
                    None => false,
                };
                close.set(false)?;
                // Reported before the application's callback runs, so a
                // failing callback cannot lose the completion.
                let opened = chooser.opened.borrow_mut().take();
                if let Some(session) = opened {
                    session.report(
                        EditorTrigger::Choice,
                        if changed {
                            EditorOutcome::Saved
                        } else {
                            EditorOutcome::Unchanged
                        },
                    );
                }
                if changed {
                    let handler = chooser.on_change.borrow_mut().take();
                    if let Some(mut handler) = handler {
                        let result = handler(cx, value);
                        chooser.on_change.borrow_mut().get_or_insert(handler);
                        result?;
                    }
                }
                Ok(())
            }),
        );
        let anchor = SelectAnchor {
            value,
            editability: Permission::allowed(),
            editable: true,
            read_only: false,
            revision: Revision::INITIAL,
            target,
            options,
            source: None,
            open: open.clone(),
            enabled: true,
            availability: Permission::allowed(),
            input: ActivationState::default(),
            cancel_pending: false,
            prepared: RefCell::new(None),
            text: RichText::new(),
            shown: RichText::new(),
            presented: None,
            inline: false,
            label: Caption::new(""),
            hint: None,
            placeholder: TextSource::from(crate::StringRole::SelectPlaceholder),
            caption: RefCell::new(None),
            chevron: RefCell::new(None),
            painted: RefCell::new(None),
            parameter_name: None,
        };
        Self {
            popover: Popover::empty(open),
            target: anchor.target.clone(),
            anchor: Some(anchor),
            list: Some(list),
        }
    }
    /// Reports a successful user write or remote proposal submission immediately
    /// after closing the list. Same-value choices, refused edits, application writes
    /// and authority responses do not call it. Failure propagates without rollback
    /// or replay. Redescription replaces the handler without closing the list.
    /// The context belongs to the closing list; work queued with
    /// [`EventContext::defer`] runs after the list has closed.
    ///
    /// Timing class: [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input).
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{Choice, Select, Runtime};
    /// let ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let chosen = ui.signal("a");
    /// let submitted = ui.signal("a");
    /// let control = Select::new(&ui, chosen, [Choice::new("a", "A"), Choice::new("b", "B")])?
    ///     .on_change(move |_, value| submitted.set(*value));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn on_change(
        self,
        handler: impl FnMut(&mut EventContext, &T) -> Result<(), RuntimeError> + 'static,
    ) -> Self {
        if let Some(anchor) = &self.anchor {
            *anchor.target.on_change.borrow_mut() = Some(Box::new(handler));
        }
        self
    }
    /// Makes this dropdown the editor of a host's
    /// [`EditorSession`](crate::EditorSession), such as a table cell's: it
    /// attaches to the edit open now, so the host calls
    /// [`EditorSession::begin`](crate::EditorSession::begin) first, and
    /// reports each completion once. The edit's start does not apply to a
    /// dropdown.
    ///
    /// - A choice in the open list, by key or click, reports
    ///   [`EditorTrigger::Choice`](crate::EditorTrigger::Choice) with
    ///   `Saved`, or `Unchanged` for the current option, before `on_change`
    ///   runs.
    /// - On the closed trigger Escape reports `Cancelled` and an unmodified
    ///   Tab or Shift+Tab reports `Unchanged`; the dropdown keeps both keys,
    ///   ahead of surfaces and capture bindings. Enter, Space and the arrows
    ///   open the list as without a session.
    /// - In the open list Escape closes the list only, and Tab keeps its
    ///   behavior there.
    /// - Focus leaving the dropdown and its list reports `FocusLeft`,
    ///   `Unchanged`; moving between them is no departure.
    ///
    /// A choice completes the edit that was open when the list opened, so
    /// a list left open across a new edit cannot end that edit.
    ///
    /// A dropdown made with [`Self::for_parameter`] ignores the session and
    /// keeps its ordinary keys: its refused submission cannot be told from
    /// an unchanged choice. Replaces an earlier session.
    pub fn session(self, session: &crate::EditorSession) -> Self {
        if !self.target.parameter.get() {
            *self.target.session.borrow_mut() = Some(session.attach());
        }
        self
    }
    /// Creates a closed dropdown over reactive options; `ui` owns its open state.
    /// The value, options and owner must belong to the mounted runtime. Bindings
    /// are read during update, not construction; foreign bindings fail with
    /// [`RuntimeError::ForeignRuntime`]. Duplicate options fail with
    /// [`RuntimeError::Choice`] holding [`crate::ChoiceError::DuplicateValue`],
    /// preserving the last valid list (initially empty). Changed options cancel
    /// list activation and retain selection by value. Redescription replaces
    /// the value binding and option source, with the usual dropdown lifecycle.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{Choice, Element, Runtime, Select};
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
    /// let value = ui.signal(1);
    /// let options = ui.signal(vec![Choice::new(1, "One")]);
    /// ui.mount_tree(Element::new("choice", Select::bound(&ui, value, options.read_only())))?;
    /// ui.flush(std::time::Duration::ZERO)?;
    /// # Ok::<(), pert_ui::RuntimeError>(())
    /// ```
    pub fn bound(
        ui: &impl crate::StateOwner,
        value: impl Into<Signal<T>>,
        options: impl Into<ReadSignal<Vec<Choice<T>>>>,
    ) -> Self {
        let value: Signal<T> = value.into();
        let options: ReadSignal<Vec<Choice<T>>> = options.into();
        let mut select = Self::with_binding(ui, Rc::new(value), Vec::new());
        if let Some(anchor) = &mut select.anchor {
            anchor.source = Some(options.clone());
        }
        if let Some(list) = &mut select.list {
            list.source = Some(options);
        }
        select
    }
    /// Excludes the anchor from automatic focus and user activation. A list
    /// that is open when a redescription disables the dropdown stays open but
    /// refuses choices and shows its rows disabled, as it does for a read-only
    /// binding; Escape and an outside press still close it.
    pub fn disabled(self) -> Self {
        self.enabled(false)
    }
    /// Restricts activation and automatic focus with a fixed or reactive permission.
    /// Repeated calls combine restrictions, and parameter editability remains an
    /// additional restriction. Bound revocation cancels armed input at update;
    /// an open list remains visible but refuses choices until reenabled or dismissed.
    /// Same-key redescription replaces the permission; fixed denial cancels
    /// immediately. Bindings must belong to the mounted runtime.
    pub fn enabled(mut self, permission: impl Into<Permission>) -> Self {
        let permission = permission.into();
        if let Some(anchor) = &mut self.anchor {
            anchor.availability = anchor.availability.clone().and(permission.clone());
            if let Some(enabled) = anchor.availability.fixed() {
                anchor.enabled = enabled;
            }
        }
        if let Some(list) = &mut self.list {
            list.availability = list.availability.clone().and(permission);
            if let Some(enabled) = list.availability.fixed() {
                list.enabled = enabled;
                list.editable &= enabled;
                list.read_only &= enabled;
            }
        }
        self
    }
    /// Shows the value without letting the user open the list. Equivalent
    /// to `editable(false)`; a later permission cannot lift it.
    pub fn read_only(self) -> Self {
        self.editable(false)
    }
    /// Restricts editing with a fixed or reactive permission; editable by
    /// default. Repeated calls combine restrictions; every condition must
    /// allow, and same-key redescription replaces the permission with the
    /// new description's.
    ///
    /// While editing is denied the dropdown is read-only, exactly as a
    /// read-only parameter makes it: the anchor stays a Tab stop, shows its
    /// value at the text's contrast, takes no hover or pressed state, does
    /// not open, leaves its keys to the enclosing commands and reports
    /// `read_only` rather than `disabled`. Revoking it, observed at the next
    /// update, cancels armed input; a fixed denial in a redescription
    /// cancels at once. A list that is open then stays open and keeps the
    /// focus, shows its rows disabled and refuses choices until editing is
    /// allowed again or it is dismissed. The binding's own editability
    /// remains an additional restriction, and an unavailable binding or
    /// revoked [`Self::enabled`] still makes the dropdown unavailable. A
    /// binding from another runtime fails the update with
    /// [`RuntimeError::ForeignRuntime`].
    pub fn editable(mut self, permission: impl Into<Permission>) -> Self {
        let permission = permission.into();
        if let Some(anchor) = &mut self.anchor {
            anchor.editability = anchor.editability.clone().and(permission.clone());
            if anchor.editability.fixed() == Some(false) {
                anchor.editable = false;
                anchor.read_only = true;
            }
        }
        if let Some(list) = &mut self.list {
            list.editability = list.editability.clone().and(permission);
            if list.editability.fixed() == Some(false) {
                list.editable = false;
                list.read_only = list.enabled;
            }
        }
        self
    }
    /// Replaces the text shown for a value that none of the options holds,
    /// for example with a prompt of the application's own. Without it the
    /// installed [`UiStrings`](crate::UiStrings) supply
    /// [`StringRole::SelectPlaceholder`](crate::StringRole::SelectPlaceholder),
    /// `"Select…"` in English. The value
    /// itself is never rewritten. Re-describing the dropdown applies a changed
    /// placeholder.
    ///
    /// The placeholder is a [`TextSource`]: fixed plain or rich text, a
    /// binding the anchor follows, or a [`StringRole`](crate::StringRole) that
    /// follows the installed string table, as the default does. It is read in
    /// the anchor's update while it is shown; describing the dropdown again
    /// with the same source keeps the text already read.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{Choice, Column, Element, Runtime, Select};
    /// use std::time::Duration;
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
    /// let unit = ui.signal("none");
    /// let select = Select::new(&ui, unit, [Choice::new("ms", "Millisekunder")])?
    ///     .placeholder("Välj…");
    /// ui.mount_tree(Element::new("form", Column::new([Element::new("unit", select)])))?;
    /// ui.flush(Duration::ZERO)?;
    /// let text = ui.inspect().components.into_iter().find(|c| c.key == "select")
    ///     .and_then(|c| c.details.properties.get("text").cloned());
    /// assert_eq!(text, Some(pert_ui::InspectValue::Text("Välj…".into())));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn placeholder(mut self, placeholder: impl Into<TextSource>) -> Self {
        if let Some(anchor) = &mut self.anchor {
            anchor.placeholder = placeholder.into();
        }
        self
    }
}
impl Select<ChoiceId> {
    /// Creates a closed dropdown bound to a choice parameter; the specification
    /// supplies options, labels and order, and replacing it updates the list.
    /// A read-only parameter is shown and takes focus, and its list does not
    /// open. The anchor is disabled while the parameter is unavailable or
    /// has a delivery fault, or its remote authority is pending, unknown or
    /// disconnected. `ui` supplies internal UI-local open state and must
    /// own the parameter. The specification's name is the anchor's
    /// accessible name and follows a replaced specification, as for
    /// [`RadioGroup::for_parameter`](crate::RadioGroup::for_parameter).
    ///
    /// `ui` is any [`StateOwner`](crate::StateOwner): the
    /// [`Runtime`](crate::Runtime) while the application builds its tree, or
    /// the [`UpdateContext`](crate::UpdateContext) or
    /// [`EventContext`](crate::EventContext) of a component that builds this
    /// while it describes its children.
    pub fn for_parameter(ui: &impl crate::StateOwner, parameter: Parameter<ChoiceId>) -> Self {
        let select = Self::with_binding(ui, Rc::new(parameter), Vec::new());
        select.target.parameter.set(true);
        select
    }
}
impl<T: Clone + Eq + 'static> Component for Select<T> {
    fn reconcile(&mut self, _next: Self) -> Option<Invalidation> {
        // The anchor and the list carry the description and reconcile as
        // children; the retained popover keeps whether the list is open.
        None
    }
    fn take_children(&mut self) -> Vec<Element> {
        if let (Some(anchor), Some(list)) = (self.anchor.take(), self.list.take()) {
            self.popover.set_list_content(
                Element::new("select", anchor)
                    .structural()
                    .expose_part("control"),
                Element::new("options", list)
                    .structural()
                    .expose_part("options"),
            );
        }
        self.popover.take_children()
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.popover.update(cx)
    }
    fn focus_within_changed(
        &mut self,
        _: &mut EventContext,
        within: bool,
    ) -> Result<(), RuntimeError> {
        // Moving between the trigger and its own list stays within.
        if !within && let Some(session) = self.target.session.borrow().as_ref() {
            session.report(EditorTrigger::FocusLeft, EditorOutcome::Unchanged);
        }
        Ok(())
    }
    fn child_visible(&self, key: &str) -> bool {
        self.popover.child_visible(key)
    }
    fn child_surface(&self, key: &str) -> Option<SurfaceKind> {
        self.popover.child_surface(key)
    }
    fn dismiss_surface(
        &mut self,
        cx: &mut EventContext,
        r: SurfaceDismissal,
    ) -> Result<(), RuntimeError> {
        self.popover.dismiss_surface(cx, r)
    }
    fn measure(&self, cx: &MeasureContext<'_>, a: Constraints) -> Result<Size, RuntimeError> {
        self.popover.measure(cx, a)
    }
    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
        self.popover.measure_limits(cx)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, s: Size) -> Result<(), RuntimeError> {
        crate::popover::arrange_select(cx, s)
    }
    fn keyboard_event(
        &mut self,
        _: &mut EventContext,
        _: KeyEvent,
        _: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        Ok(InputOutcome::Ignored)
    }
    fn inspect(&self) -> ComponentDetails {
        // The anchor is the combo box; this owner only hosts its surface.
        let mut details = self.popover.inspect();
        details.semantics = None;
        details
    }
}

/// An inline dropdown: a caption, the current choice and a chevron on one
/// ControlHeight row without a field frame, opening the [`Select`] list.
///
/// The secondary caption uses [`TextStyle::Caption`]; the choice uses
/// [`TextStyle::Body`]. They share one text baseline.
///
/// The anchor reserves the widest option, or an explicit [`Self::width_hint`], so
/// changing the value never moves neighbors. Hover shows `SurfaceHover`; rest is
/// frameless like other toolbar content. Unmodified Enter/Space, an arrow, the Menu key
/// or Shift+F10 opens the list, as `Select` does; the closed anchor never
/// changes the committed value, so scrolling past a toolbar cannot change a
/// setting. Tentative highlight
/// versus committed selection, retained list scrolling, dynamic choices,
/// disabled entries and unknown-value placeholders follow [`Select`].
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::{Choice, Element, FocusDirection, InlineSelect, KeyAction, KeyCode, Runtime};
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
/// let snap = ui.signal("1/4");
/// let select = InlineSelect::new(&ui, snap.clone(),
///     [Choice::new("1/4", "1/4"), Choice::new("1/8", "1/8")])?.label("Snap");
/// ui.mount_tree(Element::new("snap", select))?;
/// ui.focus_next(FocusDirection::Forward)?; // the anchor is the first Tab stop
/// ui.key_input(KeyCode::ArrowDown, KeyAction::Press)?; // opens the list
/// assert_eq!(snap.get()?, "1/4"); // nothing committed until chosen
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// Re-describing the dropdown under the same key follows [`Select`].
#[must_use]
pub struct InlineSelect<T>(Select<T>);
description_debug!(InlineSelect<T>);
impl<T: Clone + Eq + 'static> InlineSelect<T> {
    /// Creates a closed inline dropdown.
    ///
    /// `ui` is any [`StateOwner`](crate::StateOwner): the
    /// [`Runtime`](crate::Runtime) while the application builds its tree, or
    /// the [`UpdateContext`](crate::UpdateContext) or
    /// [`EventContext`](crate::EventContext) of a component that builds this
    /// while it describes its children.
    ///
    /// # Errors
    /// Returns [`ChoiceError::DuplicateValue`] when two options have equal values.
    pub fn new(
        ui: &impl crate::StateOwner,
        value: impl Into<Signal<T>>,
        options: impl IntoIterator<Item = Choice<T>>,
    ) -> Result<Self, ChoiceError> {
        let value: Signal<T> = value.into();
        let mut select = Select::new(ui, value, options)?;
        if let Some(anchor) = &mut select.anchor {
            anchor.inline = true;
        }
        Ok(Self(select))
    }
    /// Sets the leading caption, empty by default. Its plain text is the
    /// anchor's accessible name; without a caption, or with an empty one, a
    /// dropdown made with [`Self::for_parameter`] is named after the parameter.
    ///
    /// The caption is a [`TextSource`]: fixed plain or rich text, or a binding
    /// the row follows. A binding is read in the anchor's update and
    /// remeasures it when it changes; describing the row again with the same
    /// binding keeps the text already read.
    pub fn label(mut self, label: impl Into<TextSource>) -> Self {
        if let Some(anchor) = &mut self.0.anchor {
            anchor.label = Caption::new(label);
        }
        self
    }
    /// Reserves width for this example text instead of the widest option.
    pub fn width_hint(mut self, hint: impl Into<String>) -> Self {
        if let Some(anchor) = &mut self.0.anchor {
            anchor.hint = Some(hint.into());
        }
        self
    }
    /// Creates a closed inline dropdown over reactive options, with the owner,
    /// validation and redescription rules of [`Select::bound`].
    pub fn bound(
        ui: &impl crate::StateOwner,
        value: impl Into<Signal<T>>,
        options: impl Into<ReadSignal<Vec<Choice<T>>>>,
    ) -> Self {
        let value: Signal<T> = value.into();
        let options: ReadSignal<Vec<Choice<T>>> = options.into();
        let mut select = Select::bound(ui, value, options);
        if let Some(anchor) = &mut select.anchor {
            anchor.inline = true;
        }
        Self(select)
    }
    /// Replaces the text shown for an unknown value, as [`Select::placeholder`]:
    /// fixed or rich text, a binding or a string-table role.
    pub fn placeholder(mut self, placeholder: impl Into<TextSource>) -> Self {
        self.0 = self.0.placeholder(placeholder);
        self
    }
    /// Excludes the anchor from automatic focus and user activation, with the
    /// open-list rules of [`Select::disabled`].
    pub fn disabled(self) -> Self {
        self.enabled(false)
    }
    /// Reports successful user writes or remote submissions as [`Select::on_change`].
    /// Runs after closing; errors do not undo the write. The callback context belongs
    /// to the closing list; work queued with [`EventContext::defer`] runs after it
    /// has closed.
    ///
    /// Timing class: [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input).
    pub fn on_change(
        mut self,
        handler: impl FnMut(&mut EventContext, &T) -> Result<(), RuntimeError> + 'static,
    ) -> Self {
        self.0 = self.0.on_change(handler);
        self
    }
    /// Restricts activation and focus, using the permission composition,
    /// cancellation and open-list rules of [`Select::enabled`].
    pub fn enabled(mut self, permission: impl Into<Permission>) -> Self {
        self.0 = self.0.enabled(permission);
        self
    }
    /// Shows the value without letting the user open the list. Equivalent
    /// to `editable(false)`; a later permission cannot lift it.
    pub fn read_only(self) -> Self {
        self.editable(false)
    }
    /// Restricts editing with a fixed or reactive permission, with the
    /// read-only presentation, composition, cancellation and open-list rules
    /// of [`Select::editable`].
    pub fn editable(mut self, permission: impl Into<Permission>) -> Self {
        self.0 = self.0.editable(permission);
        self
    }
}
impl InlineSelect<ChoiceId> {
    /// Creates a closed inline dropdown bound to a choice parameter, with the
    /// rules of [`Select::for_parameter`]. A caption from [`Self::label`]
    /// replaces the specification's name as the accessible name.
    ///
    /// `ui` is any [`StateOwner`](crate::StateOwner): the
    /// [`Runtime`](crate::Runtime) while the application builds its tree, or
    /// the [`UpdateContext`](crate::UpdateContext) or
    /// [`EventContext`](crate::EventContext) of a component that builds this
    /// while it describes its children.
    pub fn for_parameter(ui: &impl crate::StateOwner, parameter: Parameter<ChoiceId>) -> Self {
        let mut select = Select::for_parameter(ui, parameter);
        if let Some(anchor) = &mut select.anchor {
            anchor.inline = true;
        }
        Self(select)
    }
}
impl<T: Clone + Eq + 'static> Component for InlineSelect<T> {
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        self.0.reconcile(next.0)
    }
    fn take_children(&mut self) -> Vec<Element> {
        self.0.take_children()
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.0.update(cx)
    }
    fn child_visible(&self, key: &str) -> bool {
        self.0.child_visible(key)
    }
    fn child_surface(&self, key: &str) -> Option<SurfaceKind> {
        self.0.child_surface(key)
    }
    fn dismiss_surface(
        &mut self,
        cx: &mut EventContext,
        r: SurfaceDismissal,
    ) -> Result<(), RuntimeError> {
        self.0.dismiss_surface(cx, r)
    }
    fn measure(&self, cx: &MeasureContext<'_>, a: Constraints) -> Result<Size, RuntimeError> {
        self.0.measure(cx, a)
    }
    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
        self.0.measure_limits(cx)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, s: Size) -> Result<(), RuntimeError> {
        self.0.arrange(cx, s)
    }
    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        e: KeyEvent,
        k: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        self.0.keyboard_event(cx, e, k)
    }
    fn inspect(&self) -> ComponentDetails {
        self.0.inspect()
    }
}

#[cfg(test)]
mod row_geometry_tests {
    use super::*;

    fn rows(count: usize) -> RowGeometry {
        let geometry = RowGeometry::default();
        geometry.row.set(20.0);
        geometry.count.set(count);
        geometry
    }

    #[test]
    fn the_first_arrangement_applies_a_reveal_and_the_next_keeps_it() {
        let geometry = rows(30);
        geometry.reveal.set(Some(12));
        // The branch arranges first and places a submenu from this offset.
        geometry.settle(100.0);
        let placed = geometry.offset.get();
        assert_eq!(placed, 13.0 * 20.0 - 100.0);
        // The list arranges after it and must not move the rows again.
        geometry.settle(100.0);
        assert_eq!(geometry.offset.get(), placed);
    }

    #[test]
    fn a_reveal_waits_until_the_rows_are_measured() {
        let geometry = rows(30);
        geometry.row.set(0.0);
        geometry.reveal.set(Some(12));
        geometry.settle(100.0);
        assert_eq!(geometry.offset.get(), 0.0);
        geometry.row.set(20.0);
        geometry.settle(100.0);
        assert_eq!(geometry.offset.get(), 160.0);
    }

    /// Rows of 20 with a heading band of `heading` before each of `headings`.
    fn grouped(count: usize, headings: Vec<usize>, heading: f32) -> RowGeometry {
        let geometry = rows(count);
        geometry.heading.set(heading);
        *geometry.headings.borrow_mut() = headings;
        geometry
    }

    #[test]
    fn revealing_upward_shows_the_row_before_its_heading() {
        // Each heading is taller than the 40-point viewport.
        let geometry = grouped(10, vec![0, 5], 50.0);
        geometry.offset.set(260.0);
        assert!(geometry.reveal_row(5, 40.0));
        let (top, offset) = (geometry.top(5), geometry.offset.get());
        assert!(
            top >= offset && top + 20.0 <= offset + 40.0,
            "row 5 at {top} in a view from {offset}"
        );
        // Home: the first row whole, under as much of its heading as fits.
        geometry.reveal_row(0, 40.0);
        assert_eq!(geometry.offset.get(), 50.0 + 20.0 - 40.0);
        // With room for both, the whole heading comes along.
        geometry.offset.set(200.0);
        geometry.reveal_row(0, 100.0);
        assert_eq!(geometry.offset.get(), 0.0);
        // A viewport lower than a row shows the row's top.
        geometry.reveal_row(5, 10.0);
        assert_eq!(geometry.offset.get(), geometry.top(5));
    }

    #[test]
    fn positions_with_a_heading_before_every_row_follow_the_bands() {
        let count = 1000;
        let geometry = grouped(count, (0..count).collect(), 15.0);
        for index in [0, 1, 499, 999] {
            let top = index as f32 * 35.0 + 15.0;
            assert_eq!(geometry.top(index), top);
            assert_eq!(geometry.index_at(top + 5.0, count), Some(index));
            assert_eq!(geometry.index_at(top - 5.0, count), None, "over a heading");
        }
        assert_eq!(geometry.top(count), count as f32 * 35.0);
        assert_eq!(geometry.index_at(count as f32 * 35.0, count), None);
        // Row 10's heading at the top of a 100-point view leaves rows 10 and
        // 11 whole; row 12 ends past the view.
        geometry.count.set(count);
        geometry.offset.set(geometry.top(10) - 15.0);
        assert_eq!(geometry.page(100.0), 2);
        let offset = geometry.offset.get();
        assert_eq!(geometry.rows_between(count, offset, offset + 100.0), 10..13);
    }

    #[test]
    fn settling_without_a_request_only_keeps_the_offset_inside_the_rows() {
        let geometry = rows(10);
        geometry.offset.set(500.0);
        geometry.settle(100.0);
        assert_eq!(geometry.offset.get(), 100.0);
        geometry.offset.set(40.0);
        geometry.settle(100.0);
        assert_eq!(geometry.offset.get(), 40.0, "a wheel scroll is kept");
    }
}

#[cfg(test)]
mod inline_typography_tests {
    use super::*;
    use std::{cell::Cell, rc::Rc, time::Duration};

    struct BaselineProbe(Rc<Cell<[f32; 3]>>);
    impl Component for BaselineProbe {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
            Ok(Size::new(200.0, 32.0)?)
        }
        fn arrange(&self, cx: &mut ArrangeContext<'_>, _: Size) -> Result<(), RuntimeError> {
            let measure = cx.measurement();
            let caption = measure.text("Snap", None, TextStyle::Caption)?;
            let value = measure.rich_text(
                &RichText::from("1/16").trailing_icon(Icon::ChevronDown),
                None,
                TextStyle::Body,
            )?;
            self.0.set([
                caption.first_baseline().unwrap(),
                value.first_baseline().unwrap(),
                value.size().height() - caption.size().height(),
            ]);
            Ok(())
        }
        fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
            p.text("Snap", None, TextStyle::Caption)?.paint(
                p,
                crate::Point::ZERO,
                p.color(ColorRole::Warning),
            )?;
            p.rich_text(
                &RichText::from("1/16").trailing_icon(Icon::ChevronDown),
                None,
                TextStyle::Body,
            )?
            .paint(p, crate::Point::new(100.0, 0.0)?, p.color(ColorRole::Error))
        }
    }

    #[test]
    fn inline_choice_has_a_smaller_caption_on_the_value_baseline() {
        let mut ui = crate::noto_runtime();
        ui.set_viewport(Viewport::new(500.0, 80.0, 1.0).unwrap())
            .unwrap();
        let snap = ui.signal("1/16");
        let baselines = Rc::new(Cell::new([0.0; 3]));
        ui.mount_tree(Element::new(
            "root",
            Row::new([
                Element::new("probe", BaselineProbe(baselines.clone())),
                Element::new(
                    "select",
                    InlineSelect::new(&ui, snap, [Choice::new("1/16", "1/16")])
                        .unwrap()
                        .label("Snap"),
                ),
            ]),
        ))
        .unwrap();
        ui.flush(Duration::ZERO).unwrap();
        let palette = ui.theme().palette(ThemeMode::Dark).unwrap();
        let mut caption = None;
        let mut value = None;
        let mut reference_caption = None;
        let mut reference_value = None;
        for command in ui.paint().unwrap().commands() {
            if let DrawCommand::DrawMask {
                rect,
                paint: Paint::Solid(color),
                ..
            } = command
            {
                if *color == palette.color(ColorRole::Muted) {
                    caption = Some(*rect);
                } else if *color == palette.color(ColorRole::OnSurface) {
                    value =
                        Some(value.map_or(
                            *rect,
                            |prior: Rect| {
                                if rect.x() < prior.x() { *rect } else { prior }
                            },
                        ));
                } else if *color == palette.color(ColorRole::Warning) {
                    reference_caption = Some(*rect);
                } else if *color == palette.color(ColorRole::Error) {
                    reference_value = Some(reference_value.map_or(*rect, |prior: Rect| {
                        if rect.x() < prior.x() { *rect } else { prior }
                    }));
                }
            }
        }
        let [caption_offset, value_offset, size_difference] = baselines.get();
        assert!(size_difference > 0.0, "the choice uses larger body text");
        let caption = caption.unwrap();
        let value = value.unwrap();
        let caption_base = caption.y() - reference_caption.unwrap().y() + caption_offset;
        let value_base = value.y() - reference_value.unwrap().y() + value_offset;
        assert!(
            (caption_base - value_base).abs() < 0.01,
            "caption baseline {caption_base}, value baseline {value_base}"
        );
    }
}

#[cfg(test)]
mod paint_failure_tests {
    use crate::choice_controls::faults;
    use crate::*;
    use std::time::Duration;

    fn background(ui: &Runtime, id: &WidgetId) -> Option<[f32; 4]> {
        let inspection = ui.inspection_id(id).unwrap();
        ui.inspect()
            .components
            .into_iter()
            .find(|component| component.id == inspection)
            .and_then(|component| component.details.box_model.background?.solid_color())
    }

    /// The descendant of `control` (or itself) that reports a painted frame.
    fn framed(ui: &Runtime, control: WidgetId) -> WidgetId {
        let mut pending = vec![control];
        while let Some(id) = pending.pop() {
            if background(ui, &id).is_some() {
                return id;
            }
            pending.extend(ui.children(&id).unwrap());
        }
        panic!("no framed anchor");
    }

    /// A paint that fails after the frame, at the focus ring, leaves the
    /// colors of the last successful paint, for both dropdown anchors.
    #[test]
    fn a_failed_paint_keeps_the_anchors_previous_record() {
        for key in ["single", "multi"] {
            let mut ui = crate::noto_runtime();
            ui.set_viewport(Viewport::new(400.0, 200.0, 1.0).unwrap())
                .unwrap();
            let choices = || [Choice::new(0_u32, "Low"), Choice::new(1, "High")];
            let single = ui.signal(0_u32);
            let several = ui.signal(vec![0_u32]);
            let control = if key == "single" {
                Select::new(&ui, single, choices()).unwrap().key(key)
            } else {
                MultiSelect::new(&ui, several, choices()).unwrap().key(key)
            };
            let root = ui.mount_tree(control).unwrap();
            ui.flush(Duration::ZERO).unwrap();
            ui.paint().unwrap();
            let anchor = framed(&ui, root);
            let before = background(&ui, &anchor);
            // A new button color and a focus ring whose stroke fails.
            let ring = Color::from_srgb8(1, 2, 3, 255);
            let button = Color::from_srgb8(91, 23, 51, 255);
            for mode in [ThemeMode::Dark, ThemeMode::Light] {
                ui.theme()
                    .set_color(mode, ColorRole::FocusRing, ring)
                    .unwrap();
                ui.theme()
                    .set_color(mode, ColorRole::Button, button)
                    .unwrap();
            }
            ui.focus(&anchor).unwrap();
            ui.flush(ui.now()).unwrap();
            let failing = faults::fail_strokes_in(ring);
            assert!(ui.paint().is_err(), "{key}: the focus ring fails");
            assert_eq!(
                background(&ui, &anchor),
                before,
                "{key}: the record is kept"
            );
            drop(failing);
            ui.paint().unwrap();
            assert_eq!(
                background(&ui, &anchor),
                Some(button.channels()),
                "{key}: a successful paint records"
            );
        }
    }
}
