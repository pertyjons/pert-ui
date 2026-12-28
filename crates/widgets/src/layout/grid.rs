//! A grid of tracks and cells.

use crate::{
    ArrangeContext, Component, Constraints, Element, LayoutError, Length, MeasureContext,
    MetricRole, Presence, Rect, RuntimeError, Size, Spacing, UpdateContext,
    layout::flow::Align,
    shared::{
        adopt::adopt,
        shares::{Share, distribute},
        support::{self, rect},
    },
};
use std::num::NonZeroU16;

/// One grid-column sizing rule. Values are validated at construction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Track(TrackKind);
#[derive(Clone, Copy, Debug, PartialEq)]
enum TrackKind {
    Content,
    Fixed(Length),
    Weight(f32),
}
impl Track {
    /// Sizes to the largest intrinsic child width in the column: the width a
    /// child measures to without a width constraint. The column keeps that
    /// width even when the grid is given less, so it counts toward the grid's
    /// hard minimum width like a fixed extent.
    pub const CONTENT: Self = Self(TrackKind::Content);
    /// Gives the column a logical extent it keeps even when the grid is given
    /// less width; a larger hard child minimum widens it. The extent counts
    /// toward the grid's hard minimum width.
    #[must_use]
    pub const fn fixed(length: Length) -> Self {
        Self(TrackKind::Fixed(length))
    }
    /// Distributes remaining width by a finite strictly positive weight.
    ///
    /// # Errors
    /// [`LayoutError::InvalidWeight`] for any other weight.
    pub fn weighted(weight: f32) -> Result<Self, LayoutError> {
        if !weight.is_finite() || weight <= 0.0 {
            return Err(LayoutError::InvalidWeight);
        }
        Ok(Self(TrackKind::Weight(weight)))
    }
}

/// The narrowest width every column of a [`Grid::equal`] keeps, visible
/// children or not: a fixed length, a live theme measurement, or a theme
/// measurement plus a fixed length.
///
/// A theme role is resolved at every layout, so a density or metric change
/// reaches the grid without describing it again. The fixed part is a
/// logical length like [`Spacing::Fixed`]: it follows DPI and UI zoom but not
/// density, text size or content. A floor that follows text belongs in a
/// component that measures that text, such as a cell's
/// [`Component::measure_limits`]; the grid widens its columns for it.
///
/// `Grid::equal` takes `impl Into<ColumnMinimum>`, so it accepts a
/// [`Length`], a whole number of logical pixels as a `u16`, or a
/// [`MetricRole`] as well as the constructors below.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::{
///     ColumnMinimum, Density, Grid, IntoElement, Label, Length, MetricRole, Row, Runtime,
///     Viewport,
/// };
/// use std::num::NonZeroU16;
/// use std::time::Duration;
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
/// ui.set_viewport(Viewport::new(800.0, 200.0, 1.0)?)?;
/// let four = NonZeroU16::new(4).ok_or("nonzero")?;
/// let two = NonZeroU16::new(2).ok_or("nonzero")?;
/// // A control width from the theme plus room for its readout.
/// let control_cell = ColumnMinimum::metric_plus(MetricRole::ControlWidth, Length::from(46));
/// // A row gives the grid its natural width. It holds two-column menus and
/// // no buttons, yet keeps four button-wide columns.
/// let root = ui.mount_tree(
///     Row::new([Grid::equal(four, control_cell, [
///         Label::new("Shape").key("shape").with_column_span(two),
///         Label::new("Mode").key("mode").with_column_span(two),
///     ])?
///     .gap(Length::from(0))
///     .key("menus")])
///     .key("card"),
/// )?;
/// ui.flush(Duration::ZERO)?;
/// let width = |ui: &Runtime| -> Result<f32, Box<dyn std::error::Error>> {
///     let id = ui.find_descendant(&root, "menus")?.ok_or("mounted")?;
///     Ok(ui.bounds(&id)?.ok_or("laid out")?.width())
/// };
/// let control_width = |ui: &Runtime| -> Result<f32, Box<dyn std::error::Error>> {
///     let theme = ui.theme();
///     Ok(theme.metrics(theme.density()?)?.metric(MetricRole::ControlWidth))
/// };
/// assert_eq!(width(&ui)?, 4.0 * (control_width(&ui)? + 46.0));
/// // A density change reaches the grid without describing it again.
/// ui.theme().set_density(Density::Compact)?;
/// ui.flush(Duration::ZERO)?;
/// assert_eq!(width(&ui)?, 4.0 * (control_width(&ui)? + 46.0));
/// assert_eq!(ColumnMinimum::from(48), ColumnMinimum::fixed(Length::from(48)));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColumnMinimum {
    role: Option<MetricRole>,
    offset: Length,
}
impl ColumnMinimum {
    /// A fixed logical width.
    #[must_use]
    pub const fn fixed(width: Length) -> Self {
        Self {
            role: None,
            offset: width,
        }
    }
    /// The theme's current value of `role`, resolved at every layout.
    #[must_use]
    pub const fn metric(role: MetricRole) -> Self {
        Self::metric_plus(role, Length::ZERO)
    }
    /// The theme's current value of `role`, resolved at every layout, plus
    /// a fixed logical `offset`.
    #[must_use]
    pub const fn metric_plus(role: MetricRole, offset: Length) -> Self {
        Self {
            role: Some(role),
            offset,
        }
    }
    /// The width in logical pixels for this layout. Reading the role
    /// subscribes the grid to it.
    fn resolve(self, cx: &MeasureContext<'_>) -> Result<f32, crate::GeometryError> {
        let metric = self.role.map_or(0.0, |role| cx.metric(role));
        Ok(Length::new(metric + self.offset.get())?.get())
    }
}
impl From<Length> for ColumnMinimum {
    fn from(width: Length) -> Self {
        Self::fixed(width)
    }
}
/// A whole number of logical pixels, as [`ColumnMinimum::fixed`].
impl From<u16> for ColumnMinimum {
    fn from(width: u16) -> Self {
        Self::fixed(Length::from(width))
    }
}
impl From<MetricRole> for ColumnMinimum {
    fn from(role: MetricRole) -> Self {
        Self::metric(role)
    }
}

/// A row-major grid with explicit column tracks and theme item gaps (8 logical pixels at Standard).
///
/// Rows use their tallest child and center shorter cells vertically by default.
/// [`Self::align`] changes placement without changing row heights. Columns
/// preserve declared hard minimum widths; fixed/weighted tracks constrain wrapping.
/// The grid reports the sum of its fixed extents, the intrinsic widths of its
/// content columns, hard child minimums and gaps as its own hard minimum, so a
/// parent such as a `ScrollArea` allocates the width its columns occupy instead
/// of letting them overflow the grid.
/// Weighted columns share spare finite width. With unbounded width, their
/// intrinsic widths determine the total budget, which is distributed by weight
/// before measuring wrapped row heights. Fixed tracks use their declared extent
/// or larger hard child minimum in both measurement and arrangement.
///
/// Column assignment follows the visible children in their logical order.
/// Hidden children occupy no cells, so hiding a single cell shifts later cells
/// between columns. Hide every cell in a complete row before flushing when
/// later label/value pairs must stay in their original columns; hidden cells
/// keep their retained identities and return to their logical positions when shown.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::{Element, Grid, Label, Length, Runtime, Track, Viewport};
/// use std::time::Duration;
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
/// ui.set_viewport(Viewport::new(320.0, 160.0, 1.0)?)?;
/// let grid = ui.mount_tree(Element::new("fields", Grid::new(
///     [Track::fixed(Length::from(120)), Track::fixed(Length::from(120))],
///     [
///         Element::new("first-label", Label::new("First")),
///         Element::new("first-value", Label::new("A")),
///         Element::new("second-label", Label::new("Second")),
///         Element::new("second-value", Label::new("B")),
///     ],
/// )?))?;
/// ui.flush(Duration::ZERO)?;
/// let first_label = ui.find_descendant(&grid, "first-label")?.unwrap();
/// let first_value = ui.find_descendant(&grid, "first-value")?.unwrap();
/// let second_label = ui.find_descendant(&grid, "second-label")?.unwrap();
/// let second_value = ui.find_descendant(&grid, "second-value")?.unwrap();
/// let label_x = ui.bounds(&second_label)?.unwrap().x();
/// let value_x = ui.bounds(&second_value)?.unwrap().x();
/// ui.set_visible(&first_label, false)?;
/// ui.set_visible(&first_value, false)?;
/// ui.flush(Duration::ZERO)?;
/// assert_eq!(ui.bounds(&second_label)?.unwrap().x(), label_x);
/// assert_eq!(ui.bounds(&second_value)?.unwrap().x(), value_x);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// [`Grid::equal`] instead gives every column one width, so separate grids
/// line up, and lets a child span several columns with
/// [`Element::with_column_span`].
///
/// Every child keeps its cell, also with nothing to show, but a row in which no
/// child shows anything takes no row gap.
///
/// Re-describing the grid under the same key applies its alignment, gaps and columns;
/// its children reconcile by key.
#[must_use]
pub struct Grid {
    align: Align,
    row_gap: Option<Spacing>,
    column_gap: Option<Spacing>,
    columns: Columns,
    children: Vec<Element>,
}
/// How a grid sizes its columns.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Columns {
    /// One sizing rule per column.
    Tracks(Vec<Track>),
    /// A shared width of at least `minimum` for `count` columns.
    Equal {
        count: NonZeroU16,
        minimum: ColumnMinimum,
    },
}
description_debug!(Grid);
impl Grid {
    /// Creates a grid with one sizing rule per column.
    ///
    /// # Errors
    /// Returns [`LayoutError::NoTracks`] for an empty track list, and
    /// [`LayoutError::SpanTooWide`] for a child with an
    /// [`Element::with_column_span`] above one: tracks of different widths
    /// have no shared span, so spans need [`Self::equal`].
    pub fn new(
        tracks: impl IntoIterator<Item = Track>,
        children: impl IntoIterator<Item = Element>,
    ) -> Result<Self, LayoutError> {
        let tracks: Vec<_> = tracks.into_iter().collect();
        if tracks.is_empty() {
            return Err(LayoutError::NoTracks);
        }
        let children: Vec<Element> = children.into_iter().collect();
        check_spans(&children, NonZeroU16::MIN)?;
        Ok(Self {
            align: Align::Center,
            row_gap: None,
            column_gap: None,
            columns: Columns::Tracks(tracks),
            children,
        })
    }
    /// Creates a grid of `columns` columns that share one width of at least
    /// `cell_minimum`.
    ///
    /// The columns divide a bounded width equally. Each is at least
    /// `cell_minimum`, a fixed length, a `u16` of logical pixels or a live
    /// theme measurement as [`ColumnMinimum`] describes, and wider where a
    /// child's hard minimum width needs it across the columns it spans;
    /// unbounded, the widest child's intrinsic width spread over its span
    /// sets the width. The grid's hard minimum width is `columns` times the
    /// minimum column width plus the gaps between them, so a parent
    /// allocates it rather than letting the cells overlap. Separate grids
    /// with the same column count, cell minimum and column gap that are
    /// given the same width place their columns on the same lines, which
    /// keeps the sections of a card aligned. The cell minimum holds without
    /// visible children, so a grid of two-column controls, or one whose cells
    /// are all hidden, is at least as wide as a grid of single cells. A grid
    /// that is itself hidden, such as the content of a closed `Collapsible`,
    /// takes no width at all.
    ///
    /// Children fill the rows in order and take the columns of their
    /// [`Element::with_column_span`], one by default. A child whose span does
    /// not fit what is left of the row starts the next row; the cells it
    /// skipped stay empty. Hidden children take no cells; without a visible
    /// child the grid keeps its minimum width and has no height. Row heights
    /// are the tallest child in the row, measured at its spanned width.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{Grid, IntoElement, Label, Length, Runtime, Viewport};
    /// use std::num::NonZeroU16;
    /// use std::time::Duration;
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
    /// ui.set_viewport(Viewport::new(300.0, 200.0, 1.0)?)?;
    /// let three = NonZeroU16::new(3).ok_or("nonzero")?;
    /// let two = NonZeroU16::new(2).ok_or("nonzero")?;
    /// let root = ui.mount_tree(
    ///     Grid::equal(three, Length::from(40), [
    ///         Label::new("Rate").key("rate"),
    ///         Label::new("Depth").key("depth"),
    ///         // Two columns do not fit after two cells, so this starts a row.
    ///         Label::new("Waveform").key("waveform").with_column_span(two),
    ///     ])?
    ///     .gap(Length::from(0))
    ///     .key("lfo"),
    /// )?;
    /// ui.flush(Duration::ZERO)?;
    /// let bounds = |key: &str| -> Result<_, Box<dyn std::error::Error>> {
    ///     let id = ui.find_descendant(&root, key)?.ok_or("mounted")?;
    ///     Ok(ui.bounds(&id)?.ok_or("laid out")?)
    /// };
    /// // Three columns share the 300-pixel width.
    /// assert_eq!(bounds("depth")?.x(), 100.0);
    /// let waveform = bounds("waveform")?;
    /// assert_eq!((waveform.x(), waveform.width()), (0.0, 200.0));
    /// assert!(waveform.y() > bounds("rate")?.y());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Errors
    /// Returns [`LayoutError::SpanTooWide`] for a child that spans more than
    /// `columns` columns. Layout fails with
    /// [`GeometryError::NonFinite`](crate::GeometryError::NonFinite) when the
    /// resolved cell minimum, or the grid's width from it, overflows.
    pub fn equal(
        columns: NonZeroU16,
        cell_minimum: impl Into<ColumnMinimum>,
        children: impl IntoIterator<Item = Element>,
    ) -> Result<Self, LayoutError> {
        let children: Vec<Element> = children.into_iter().collect();
        check_spans(&children, columns)?;
        Ok(Self {
            align: Align::Center,
            row_gap: None,
            column_gap: None,
            columns: Columns::Equal {
                count: columns,
                minimum: cell_minimum.into(),
            },
            children,
        })
    }
    /// Places children vertically within each row. Replaces any earlier choice.
    ///
    /// The default [`Align::Center`] keeps shorter controls at their measured
    /// height. Use [`Align::Start`] for top-aligned descriptions, [`Align::End`]
    /// for bottom alignment or [`Align::Stretch`] for full-height surfaces.
    /// A child with zero measured height fills the row in every alignment.
    /// Widths, column spans and the height of the row stay unchanged.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{Align, Grid, IntoElement, Label, Track};
    /// let grid = Grid::new([Track::fixed(100.into()), Track::fixed(100.into())], [
    ///     Label::new("Name").key("name"), Label::new("Notes").key("value"),
    /// ])?.align(Align::Start);
    /// # Ok::<(), pert_ui::LayoutError>(())
    /// ```
    pub fn align(mut self, align: Align) -> Self {
        self.align = align;
        self
    }
    /// Sets both the row and the column gap to a fixed length or live theme
    /// role, replacing either set before. Default is `MetricRole::ItemGap`.
    pub fn gap(self, gap: impl Into<Spacing>) -> Self {
        let gap = gap.into();
        self.row_gap(gap).column_gap(gap)
    }
    /// Sets the space between rows to a fixed length or live theme role,
    /// replacing an earlier [`Self::gap`] for rows only. Default is
    /// `MetricRole::ItemGap`.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{Grid, IntoElement, Label, Length, Runtime, Viewport};
    /// use std::num::NonZeroU16;
    /// use std::time::Duration;
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
    /// ui.set_viewport(Viewport::new(300.0, 200.0, 1.0)?)?;
    /// let two = NonZeroU16::new(2).ok_or("nonzero")?;
    /// // Columns that touch, with rows 4 pixels apart.
    /// let root = ui.mount_tree(
    ///     Grid::equal(two, Length::from(40), [
    ///         Label::new("Rate").key("rate"),
    ///         Label::new("Depth").key("depth"),
    ///         Label::new("Phase").key("phase"),
    ///     ])?
    ///     .gap(Length::from(0))
    ///     .row_gap(Length::from(4))
    ///     .key("lfo"),
    /// )?;
    /// ui.flush(Duration::ZERO)?;
    /// let bounds = |key: &str| -> Result<_, Box<dyn std::error::Error>> {
    ///     let id = ui.find_descendant(&root, key)?.ok_or("mounted")?;
    ///     Ok(ui.bounds(&id)?.ok_or("laid out")?)
    /// };
    /// let (rate, depth, phase) = (bounds("rate")?, bounds("depth")?, bounds("phase")?);
    /// assert_eq!(depth.x(), rate.x() + rate.width());
    /// assert_eq!(phase.y(), rate.y() + rate.height() + 4.0);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn row_gap(mut self, gap: impl Into<Spacing>) -> Self {
        self.row_gap = Some(gap.into());
        self
    }
    /// Sets the space between columns to a fixed length or live theme role,
    /// replacing an earlier [`Self::gap`] for columns only. Default is
    /// `MetricRole::ItemGap`. It is also the gap inside a child's span and
    /// part of the grid's hard minimum width.
    pub fn column_gap(mut self, gap: impl Into<Spacing>) -> Self {
        self.column_gap = Some(gap.into());
        self
    }
    fn resolved_gaps(&self, cx: &MeasureContext<'_>) -> Gaps {
        let resolve = |gap: Option<Spacing>| {
            gap.unwrap_or(Spacing::Theme(MetricRole::ItemGap))
                .resolve(cx)
        };
        Gaps {
            row: resolve(self.row_gap),
            column: resolve(self.column_gap),
        }
    }
    fn placements(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<(Size, Vec<Rect>), RuntimeError> {
        let mut layout = self.cells(cx)?;
        if !layout.cells.is_empty() {
            self.widen(&mut layout, cx, available.width())?;
        }
        let mut sizes = Vec::with_capacity(cx.len());
        for (index, cell) in layout.cells.iter().enumerate() {
            // The columns decide the wrapping; preferred overflow does not
            // widen them.
            let width = layout.extent(cell.column, cell.span);
            let offered = Constraints::new(Some(width), None)?.with_stretched_width(true);
            sizes.push((width, cx.measure(index, offered)?.height()));
        }
        let rows = layout.rows(cx, |index| Ok(sizes[index].1))?;
        let starts = layout.starts();
        let mut out = Vec::with_capacity(cx.len());
        for (cell, (width, height)) in layout.cells.iter().zip(sizes) {
            let (top, row) = rows.placed[cell.row];
            let x = starts(cell.column);
            out.push(grid_cell(x, top, width, row, height, self.align)?);
        }
        Ok((Size::new(layout.width(), rows.height)?, out))
    }
    /// The size no arrangement goes below: each column keeps its fixed extent,
    /// or for a content column its children's intrinsic widths, and its
    /// children's hard minimum widths, and each row its children's hard minimum
    /// heights, with gaps between them.
    fn minimum(&self, cx: &MeasureContext<'_>) -> Result<Size, RuntimeError> {
        let layout = self.cells(cx)?;
        let rows = layout.rows(cx, |index| Ok(cx.limits(index)?.minimum().height()))?;
        Ok(Size::new(layout.width(), rows.height)?)
    }
    /// The visible children's cells, in columns of their narrowest widths.
    fn cells(&self, cx: &MeasureContext<'_>) -> Result<Cells, RuntimeError> {
        let (count, widest) = match &self.columns {
            Columns::Tracks(tracks) => (tracks.len(), 1),
            Columns::Equal { count, .. } => (usize::from(count.get()), usize::from(count.get())),
        };
        let mut cells = Vec::with_capacity(cx.len());
        let (mut row, mut column) = (0, 0);
        for index in 0..cx.len() {
            // A child another parent describes is not checked by the grid; an
            // oversized span takes what a span can.
            let span = usize::from(cx.column_span(index)?.get()).min(widest);
            if column + span > count {
                row += 1;
                column = 0;
            }
            cells.push(Cell { row, column, span });
            column += span;
        }
        let gaps = self.resolved_gaps(cx);
        let widths = match &self.columns {
            // Without children there is nothing to keep apart.
            Columns::Tracks(_) if cells.is_empty() => Widths::Each(Vec::new()),
            Columns::Tracks(tracks) => {
                let mut widths: Vec<f32> = tracks
                    .iter()
                    .map(|track| match track.0 {
                        TrackKind::Fixed(extent) => extent.get(),
                        TrackKind::Content | TrackKind::Weight(_) => 0.0,
                    })
                    .collect();
                for (index, cell) in cells.iter().enumerate() {
                    // A content column is laid out at its children's intrinsic
                    // widths whatever width the grid is given.
                    let width = if tracks[cell.column].0 == TrackKind::Content {
                        cx.measure(index, Constraints::default())?.width()
                    } else {
                        cx.limits(index)?.minimum().width()
                    };
                    widths[cell.column] = widths[cell.column].max(width);
                }
                Widths::Each(widths)
            }
            Columns::Equal { minimum, .. } => {
                let mut width = minimum.resolve(cx)?;
                for (index, cell) in cells.iter().enumerate() {
                    let minimum = cx.limits(index)?.minimum().width();
                    width = width.max(per_column(minimum, cell.span, gaps.column));
                }
                Widths::Equal { count, width }
            }
        };
        Ok(Cells {
            widths,
            gaps,
            cells,
        })
    }
    /// Widens the columns to share `available`; without a bound, to the
    /// children's intrinsic widths.
    fn widen(
        &self,
        layout: &mut Cells,
        cx: &MeasureContext<'_>,
        available: Option<f32>,
    ) -> Result<(), RuntimeError> {
        let gap = layout.gaps.column;
        match (&self.columns, &mut layout.widths) {
            (Columns::Tracks(tracks), Widths::Each(widths)) => {
                let weights: Vec<Share> = tracks
                    .iter()
                    .enumerate()
                    .filter_map(|(index, track)| match track.0 {
                        TrackKind::Weight(weight) => Some(Share {
                            index,
                            weight: f64::from(weight),
                            room: f64::INFINITY,
                        }),
                        _ => None,
                    })
                    .collect();
                if weights.is_empty() {
                    return Ok(());
                }
                let extra = match available {
                    Some(width) => {
                        let gaps = gap * widths.len().saturating_sub(1) as f32;
                        let used: f64 = widths.iter().map(|width| f64::from(*width)).sum();
                        f64::from(width) - used - f64::from(gaps)
                    }
                    // The intrinsic widths of the weighted columns make up a
                    // finite budget, which their weights then divide.
                    None => {
                        let mut intrinsic = widths.clone();
                        for (index, cell) in layout.cells.iter().enumerate() {
                            if matches!(tracks[cell.column].0, TrackKind::Weight(_)) {
                                let width = cx.measure(index, Constraints::default())?.width();
                                intrinsic[cell.column] = intrinsic[cell.column].max(width);
                            }
                        }
                        intrinsic
                            .iter()
                            .zip(widths.iter())
                            .map(|(intrinsic, width)| f64::from(intrinsic - width))
                            .sum()
                    }
                };
                let (extra, _) = distribute(extra, widths.len(), weights);
                for (width, extra) in widths.iter_mut().zip(extra) {
                    *width += extra as f32;
                }
            }
            (_, Widths::Equal { count, width }) => {
                let shared = match available {
                    Some(available) => per_column(available, *count, gap),
                    None => {
                        let mut widest = 0.0f32;
                        for (index, cell) in layout.cells.iter().enumerate() {
                            let intrinsic = cx.measure(index, Constraints::default())?.width();
                            widest = widest.max(per_column(intrinsic, cell.span, gap));
                        }
                        widest
                    }
                };
                *width = width.max(shared);
            }
            (Columns::Equal { .. }, Widths::Each(_)) => {}
        }
        Ok(())
    }
}
/// Refuses a child whose column span is wider than `widest`.
fn check_spans(children: &[Element], widest: NonZeroU16) -> Result<(), LayoutError> {
    match children.iter().find(|child| child.column_span() > widest) {
        Some(child) => Err(LayoutError::SpanTooWide {
            key: child.key().to_owned(),
            span: child.column_span().get(),
            columns: widest.get(),
        }),
        None => Ok(()),
    }
}

/// A grid's gaps resolved for one measurement pass.
#[derive(Clone, Copy)]
struct Gaps {
    row: f32,
    column: f32,
}

/// Where a visible child goes: its row, its first column and how many it takes.
struct Cell {
    row: usize,
    column: usize,
    span: usize,
}
/// The columns' widths.
enum Widths {
    Each(Vec<f32>),
    Equal { count: usize, width: f32 },
}
/// The rows of one pass.
struct Rows {
    /// Each row's top and height.
    placed: Vec<(f32, f32)>,
    /// The bottom of the last row.
    height: f32,
}
/// The columns and cells of one measurement pass.
struct Cells {
    widths: Widths,
    gaps: Gaps,
    cells: Vec<Cell>,
}
impl Cells {
    /// The width of `span` columns from `column` and the gaps between them.
    fn extent(&self, column: usize, span: usize) -> f32 {
        let columns = match &self.widths {
            Widths::Each(widths) => widths.iter().skip(column).take(span).sum(),
            Widths::Equal { width, .. } => width * span as f32,
        };
        columns + self.gaps.column * span.saturating_sub(1) as f32
    }
    /// Where each column starts.
    fn starts(&self) -> impl Fn(usize) -> f32 {
        let gap = self.gaps.column;
        let (starts, width) = match &self.widths {
            Widths::Each(widths) => {
                let starts = widths.iter().scan(0.0, |next, width| {
                    let start = *next;
                    *next += width + gap;
                    Some(start)
                });
                (starts.collect(), 0.0)
            }
            Widths::Equal { width, .. } => (Vec::new(), *width),
        };
        // Multiplied separately, so the first column is at 0 even when a
        // column and a gap together overflow.
        move |column| {
            starts
                .get(column)
                .copied()
                .unwrap_or(column as f32 * width + column as f32 * gap)
        }
    }
    fn width(&self) -> f32 {
        match &self.widths {
            Widths::Each(widths) => self.extent(0, widths.len()),
            Widths::Equal { count, .. } => self.extent(0, *count),
        }
    }
    /// Stacks the rows, each as tall as the tallest `height` in it. A row has
    /// a gap above it when it has a child to show below another such row.
    fn rows(
        &self,
        cx: &MeasureContext<'_>,
        height: impl Fn(usize) -> Result<f32, RuntimeError>,
    ) -> Result<Rows, RuntimeError> {
        let count = self.cells.last().map_or(0, |cell| cell.row + 1);
        let mut rows = vec![(0.0f32, false); count];
        for (index, cell) in self.cells.iter().enumerate() {
            let (tallest, shows) = &mut rows[cell.row];
            *tallest = tallest.max(height(index)?);
            *shows |= cx.presence(index)? == Presence::Shown;
        }
        let mut placed = Vec::with_capacity(count);
        let (mut y, mut gaps) = (0.0, support::Gaps::new(self.gaps.row));
        for (height, shows) in rows {
            // Gaps only between rows, so a large gap cannot round a row's
            // height away.
            y += gaps.before(shows);
            placed.push((y, height));
            y += height;
        }
        Ok(Rows { placed, height: y })
    }
}
/// The column width at which `span` columns and the gaps between them hold
/// `width`.
fn per_column(width: f32, span: usize, gap: f32) -> f32 {
    (width - gap * (span - 1) as f32) / span as f32
}

fn grid_cell(
    x: f32,
    top: f32,
    width: f32,
    row: f32,
    height: f32,
    align: Align,
) -> Result<Rect, RuntimeError> {
    // A surface without an intrinsic height relies on the cell allocation.
    if height == 0. || align == Align::Stretch {
        return rect(x, top, width, row);
    }
    let extra = row - height;
    let offset = match align {
        Align::Start | Align::Stretch => 0.,
        Align::Center => extra / 2.,
        Align::End => extra,
    };
    rect(x, top + offset, width, height)
}

impl Component for Grid {
    fn presence(&self, children: &[Presence]) -> Presence {
        match (Presence::combined(children), &self.columns) {
            // Equal columns keep their minimum width without content.
            (Presence::Hidden, Columns::Equal { .. }) => Presence::Empty,
            (presence, _) => presence,
        }
    }
    fn reconcile(&mut self, next: Self) -> Option<crate::Invalidation> {
        let Self {
            align,
            row_gap,
            column_gap,
            columns,
            children: _,
        } = next;
        let changed = adopt(&mut self.align, align)
            | adopt(&mut self.row_gap, row_gap)
            | adopt(&mut self.column_gap, column_gap)
            | adopt(&mut self.columns, columns);
        changed.then_some(crate::Invalidation::Layout)
    }
    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<crate::SizeLimits, RuntimeError> {
        Ok(crate::SizeLimits::at_least(self.minimum(cx)?))
    }
    fn clips_children(&self) -> bool {
        false
    }
    fn keyboard_event(
        &mut self,
        _: &mut crate::EventContext,
        _: crate::KeyEvent,
        _: &crate::KeyboardState,
    ) -> Result<crate::InputOutcome, RuntimeError> {
        Ok(crate::InputOutcome::Ignored)
    }
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.children)
    }
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        Ok(self.placements(cx, available)?.0)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        let (_, placements) = self.placements(cx.measurement(), Constraints::bounded(size))?;
        for (index, bounds) in placements.into_iter().enumerate() {
            cx.place_clipped(index, bounds, bounds)?;
        }
        Ok(())
    }
}
