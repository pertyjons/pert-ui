//! A grid of tracks and cells.

use crate::{
    ArrangeContext, Component, Constraints, Element, LayoutError, Length, MeasureContext,
    MetricRole, Presence, Rect, RuntimeError, Size, Spacing, UpdateContext, layout::flow::Align,
    shared::support::rect,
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
        if cx.is_empty() {
            return Ok((self.empty(cx)?, Vec::new()));
        }
        match &self.columns {
            Columns::Tracks(tracks) => {
                Self::track_placements(tracks, self.resolved_gaps(cx), cx, available, self.align)
            }
            Columns::Equal { count, minimum } => {
                let cells = EqualCells::new(*count, *minimum, self.resolved_gaps(cx), cx)?;
                cells.placements(cx, available, self.align)
            }
        }
    }
    /// The size without visible children: nothing for tracks, and the
    /// minimum columns with no height for equal columns, which keep their
    /// width while their last child is hidden.
    fn empty(&self, cx: &MeasureContext<'_>) -> Result<Size, RuntimeError> {
        match &self.columns {
            Columns::Tracks(_) => Ok(Size::ZERO),
            Columns::Equal { count, minimum } => {
                let count = f32::from(count.get());
                let width =
                    minimum.resolve(cx)? * count + self.resolved_gaps(cx).column * (count - 1.0);
                Ok(Size::new(width, 0.0)?)
            }
        }
    }
    fn track_placements(
        tracks: &[Track],
        gaps: Gaps,
        cx: &MeasureContext<'_>,
        available: Constraints,
        align: Align,
    ) -> Result<(Size, Vec<Rect>), RuntimeError> {
        let columns = tracks.len();
        let mut widths = vec![0.0f32; columns];
        let mut intrinsic_weights = vec![0.0f32; columns];
        let mut sizes = Vec::with_capacity(cx.len());
        for index in 0..cx.len() {
            let column = index % columns;
            let minimum = cx.limits(index)?.minimum();
            let size = if matches!(tracks[column].0, TrackKind::Content) {
                cx.measure(index, Constraints::default())?
            } else {
                if available.width().is_none() && matches!(tracks[column].0, TrackKind::Weight(_)) {
                    intrinsic_weights[column] = intrinsic_weights[column]
                        .max(cx.measure(index, Constraints::default())?.width());
                }
                minimum
            };
            widths[column] = widths[column].max(size.width());
            sizes.push(size);
        }
        for (width, track) in widths.iter_mut().zip(tracks) {
            if let TrackKind::Fixed(extent) = track.0 {
                *width = width.max(extent.get());
            }
        }
        let between = gaps.column * columns.saturating_sub(1) as f32;
        let base = widths.iter().map(|v| f64::from(*v)).sum::<f64>() + f64::from(between);
        // An unbounded measurement chooses a finite intrinsic budget for
        // weighted columns, then distributes it by the same rule as arrange.
        let intrinsic_extra = widths
            .iter()
            .zip(&intrinsic_weights)
            .map(|(minimum, intrinsic)| f64::from((*intrinsic - *minimum).max(0.0)))
            .sum::<f64>();
        let extra = available
            .width()
            .map_or(intrinsic_extra, |w| (f64::from(w) - base).max(0.0));
        let weights: f64 = tracks
            .iter()
            .map(|t| match t.0 {
                TrackKind::Weight(w) => f64::from(w),
                _ => 0.0,
            })
            .sum();
        if weights > 0.0 {
            for (width, track) in widths.iter_mut().zip(tracks) {
                if let TrackKind::Weight(weight) = track.0 {
                    *width += (extra * f64::from(weight) / weights) as f32;
                }
            }
        }
        // Track width determines wrapping; preferred overflow does not expand
        // fixed/weighted columns. Explicit hard minimums were honored above.
        let mut rows = vec![0.0f32; cx.len().div_ceil(columns)];
        for (index, size) in sizes.iter_mut().enumerate() {
            *size = cx.measure(
                index,
                Constraints::new(Some(widths[index % columns]), None)?.with_stretched_width(true),
            )?;
            rows[index / columns] = rows[index / columns].max(size.height());
        }
        let spaced = spaced_rows(cx, rows.len(), |index| index / columns)?;
        let mut out = Vec::with_capacity(cx.len());
        let mut y = 0.0;
        for (row, height) in rows.iter().enumerate() {
            if spaced[row] {
                y += gaps.row;
            }
            let mut x = 0.0;
            for (column, width) in widths.iter().enumerate() {
                if row * columns + column < cx.len() {
                    out.push(grid_cell(
                        x,
                        y,
                        *width,
                        *height,
                        sizes[row * columns + column].height(),
                        align,
                    )?);
                }
                x += width + gaps.column;
            }
            y += height;
        }
        Ok((Size::new(widths.iter().sum::<f32>() + between, y)?, out))
    }
    /// The size no arrangement goes below: each column keeps its fixed extent,
    /// or for a content column its children's intrinsic widths, and its
    /// children's hard minimum widths, and each row its children's hard minimum
    /// heights, with gaps between them.
    fn minimum(&self, cx: &MeasureContext<'_>) -> Result<Size, RuntimeError> {
        if cx.is_empty() {
            return self.empty(cx);
        }
        match &self.columns {
            Columns::Tracks(tracks) => Self::track_minimum(tracks, self.resolved_gaps(cx), cx),
            Columns::Equal { count, minimum } => {
                EqualCells::new(*count, *minimum, self.resolved_gaps(cx), cx)?.minimum(cx)
            }
        }
    }
    fn track_minimum(
        tracks: &[Track],
        gaps: Gaps,
        cx: &MeasureContext<'_>,
    ) -> Result<Size, RuntimeError> {
        let columns = tracks.len();
        let mut widths: Vec<f32> = tracks
            .iter()
            .map(|track| match track.0 {
                TrackKind::Fixed(extent) => extent.get(),
                TrackKind::Content | TrackKind::Weight(_) => 0.0,
            })
            .collect();
        let mut rows = vec![0.0f32; cx.len().div_ceil(columns)];
        for index in 0..cx.len() {
            let minimum = cx.limits(index)?.minimum();
            let column = index % columns;
            // A content column is laid out at its children's intrinsic widths
            // whatever width the grid is given, as `placements` measures them.
            let width = if matches!(tracks[column].0, TrackKind::Content) {
                cx.measure(index, Constraints::default())?.width()
            } else {
                minimum.width()
            };
            widths[column] = widths[column].max(width);
            rows[index / columns] = rows[index / columns].max(minimum.height());
        }
        // Summed as `placements` sums them, so an arrangement at this minimum
        // fits its own columns exactly.
        let width = widths.iter().sum::<f32>() + gaps.column * columns.saturating_sub(1) as f32;
        let spaced = spaced_rows(cx, rows.len(), |index| index / columns)?;
        let height = rows.iter().sum::<f32>() + gaps.row * gaps_above(&spaced);
        Ok(Size::new(width, height)?)
    }
}
/// Which of `rows` rows have a gap above them: those with a child to show
/// below another such row. `row` gives a child's row.
fn spaced_rows(
    cx: &MeasureContext<'_>,
    rows: usize,
    row: impl Fn(usize) -> usize,
) -> Result<Vec<bool>, RuntimeError> {
    let mut spaced = vec![false; rows];
    for index in 0..cx.len() {
        let spaced = &mut spaced[row(index)];
        *spaced = *spaced || cx.presence(index)? == Presence::Shown;
    }
    if let Some(first) = spaced.iter_mut().find(|spaced| **spaced) {
        *first = false;
    }
    Ok(spaced)
}
/// The number of gaps [`spaced_rows`] found.
fn gaps_above(spaced: &[bool]) -> f32 {
    spaced.iter().filter(|spaced| **spaced).count() as f32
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

/// The resolved geometry of an equal-column grid for one measurement pass.
struct EqualCells {
    count: u16,
    gaps: Gaps,
    /// The narrowest column width: the cell minimum, widened for children's
    /// hard minimum widths across their spans.
    floor: f32,
    /// Each visible child's span, capped at the column count.
    spans: Vec<u16>,
    /// Each visible child's (row, first column).
    cells: Vec<(usize, u16)>,
    rows: usize,
}
impl EqualCells {
    fn new(
        count: NonZeroU16,
        minimum: ColumnMinimum,
        gaps: Gaps,
        cx: &MeasureContext<'_>,
    ) -> Result<Self, RuntimeError> {
        let count = count.get();
        let mut spans = Vec::with_capacity(cx.len());
        let mut cells = Vec::with_capacity(cx.len());
        let mut floor = minimum.resolve(cx)?;
        let (mut row, mut column) = (0usize, 0u16);
        for index in 0..cx.len() {
            // A child another parent describes is not checked by the grid; an
            // oversized span takes the whole row.
            let span = cx.column_span(index)?.get().min(count);
            if u32::from(column) + u32::from(span) > u32::from(count) {
                row += 1;
                column = 0;
            }
            cells.push((row, column));
            spans.push(span);
            column += span;
            floor = floor.max(Self::per_column(
                cx.limits(index)?.minimum().width(),
                span,
                gaps.column,
            ));
        }
        Ok(Self {
            count,
            gaps,
            floor,
            spans,
            cells,
            rows: row + 1,
        })
    }
    /// The column width at which `span` columns and their inner gaps hold
    /// `width`.
    fn per_column(width: f32, span: u16, gap: f32) -> f32 {
        (width - gap * f32::from(span - 1)) / f32::from(span)
    }
    fn extent(&self, column: f32, span: u16) -> f32 {
        column * f32::from(span) + self.gaps.column * f32::from(span - 1)
    }
    fn minimum(&self, cx: &MeasureContext<'_>) -> Result<Size, RuntimeError> {
        let mut rows = vec![0.0f32; self.rows];
        for (index, (row, _)) in self.cells.iter().enumerate() {
            rows[*row] = rows[*row].max(cx.limits(index)?.minimum().height());
        }
        let spaced = spaced_rows(cx, self.rows, |index| self.cells[index].0)?;
        let height = rows.iter().sum::<f32>() + self.gaps.row * gaps_above(&spaced);
        Ok(Size::new(self.extent(self.floor, self.count), height)?)
    }
    fn placements(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
        align: Align,
    ) -> Result<(Size, Vec<Rect>), RuntimeError> {
        let column = match available.width() {
            Some(width) => Self::per_column(width, self.count, self.gaps.column),
            None => {
                let mut widest = 0.0f32;
                for (index, span) in self.spans.iter().enumerate() {
                    let intrinsic = cx.measure(index, Constraints::default())?.width();
                    widest = widest.max(Self::per_column(intrinsic, *span, self.gaps.column));
                }
                widest
            }
        }
        .max(self.floor);
        let mut heights = vec![0.0f32; self.rows];
        let mut sizes = Vec::with_capacity(cx.len());
        for (index, span) in self.spans.iter().enumerate() {
            let width = self.extent(column, *span);
            let size = cx.measure(
                index,
                Constraints::new(Some(width), None)?.with_stretched_width(true),
            )?;
            let row = self.cells[index].0;
            heights[row] = heights[row].max(size.height());
            sizes.push((width, size.height()));
        }
        // Gaps only between rows, and the bottom of the last row as the
        // height, so a large gap cannot round a row's height away.
        let spaced = spaced_rows(cx, self.rows, |index| self.cells[index].0)?;
        let mut tops = Vec::with_capacity(self.rows);
        let mut y = 0.0;
        for (row, height) in heights.iter().enumerate() {
            if spaced[row] {
                y += self.gaps.row;
            }
            tops.push(y);
            y += height;
        }
        let mut out = Vec::with_capacity(cx.len());
        for (index, (row, first)) in self.cells.iter().enumerate() {
            let first = f32::from(*first);
            // Multiplied separately, so the first column is at 0 even when a
            // column and a gap together overflow.
            let x = first * column + first * self.gaps.column;
            let (width, height) = sizes[index];
            out.push(grid_cell(
                x,
                tops[*row],
                width,
                heights[*row],
                height,
                align,
            )?);
        }
        Ok((Size::new(self.extent(column, self.count), y)?, out))
    }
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
        let changed = self.align != align
            || self.row_gap != row_gap
            || self.column_gap != column_gap
            || self.columns != columns;
        self.align = align;
        self.row_gap = row_gap;
        self.column_gap = column_gap;
        self.columns = columns;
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
