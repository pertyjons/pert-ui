//! Rows, columns and wrapping lines.

use crate::{
    ArrangeContext, Component, Constraints, Element, MeasureContext, MetricRole, Presence, Rect,
    RuntimeError, Size, Spacing, UpdateContext,
    shared::{
        adopt::adopt,
        axis::Axis,
        shares::{Share, distribute},
        support::{Gaps, rect},
    },
};

/// How a component places its children.
#[derive(Clone, Copy, Eq, PartialEq)]
enum Flow {
    /// Along one line, a row or a column.
    Line(Axis),
    /// Along rows that wrap at the offered width.
    Wrap,
}
impl Flow {
    const ROW: Self = Self::Line(Axis::Horizontal);
    const COLUMN: Self = Self::Line(Axis::Vertical);
}

/// Where a [`Row`] or [`Column`] puts its children along its main axis when
/// they leave space over: space that no child with an
/// [`Element::with_grow`] weight takes. Without space over, every choice
/// places like `Start`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Justify {
    /// Children start at the leading edge, left or top; the default.
    #[default]
    Start,
    /// Children are centered as a group.
    Center,
    /// Children end at the trailing edge, right or bottom.
    End,
    /// The first child starts at the leading edge, the last ends at the
    /// trailing edge, and the space over is shared between the gaps. A single
    /// child starts at the leading edge.
    SpaceBetween,
}

/// Cross-axis placement for flows and vertical placement within [`Grid`](crate::Grid) rows.
///
/// A column aligns children within its width. A row aligns them within the
/// height of its tallest child, except that `Stretch` fills the height the row
/// is given: in a column that grows the row, or under a bounded allocation,
/// every child reaches it. `Stretch` gives each child that whole extent, up to
/// the child's own maximum size and never below its minimum.
///
/// A row's own measured height stays that of its tallest child, so stretching
/// fills space a parent allocates without asking for more; a row whose parent
/// gives it only its natural height, as a column that does not grow it does,
/// stretches its children to the tallest of them. Scroll content is given at
/// least the visible height, so a row in a [`ScrollArea`](crate::ScrollArea) fills that.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Align {
    /// At the leading edge: left in a column, top in a row. A column's default.
    Start,
    /// Centered within the row, the default for rows and grids.
    Center,
    /// At the trailing edge: right in a column, bottom in a row.
    End,
    /// Across the whole extent: a column's width, or the height a row is
    /// allocated.
    Stretch,
}

/// The main-axis and cross-axis choices of a row or column.
#[derive(Clone, Copy, PartialEq)]
struct FlowStyle {
    gap: f32,
    justify: Justify,
    align: Align,
}
/// Which children have gaps around them: those with something to show, and in
/// a row or column those with a growth weight, which keep their share of the
/// space.
fn spaced_children(cx: &MeasureContext<'_>, flow: Flow) -> Result<Vec<bool>, RuntimeError> {
    (0..cx.len())
        .map(|index| {
            Ok(cx.presence(index)? == Presence::Shown
                || (flow != Flow::Wrap && cx.grow(index)? > 0))
        })
        .collect()
}
/// The number of gaps between the children of [`spaced_children`].
fn gaps_between(spaced: &[bool]) -> usize {
    spaced
        .iter()
        .filter(|spaced| **spaced)
        .count()
        .saturating_sub(1)
}
fn flow_limits(
    cx: &MeasureContext<'_>,
    flow: Flow,
    gap: f32,
) -> Result<crate::SizeLimits, RuntimeError> {
    let minimums = (0..cx.len())
        .map(|index| Ok(cx.limits(index)?.minimum()))
        .collect::<Result<Vec<_>, RuntimeError>>()?;
    let largest = |axis: Axis| {
        minimums
            .iter()
            .fold(0.0f32, |largest, minimum| largest.max(axis.along(*minimum)))
    };
    let minimum = match flow {
        Flow::Wrap => Size::new(largest(Axis::Horizontal), largest(Axis::Vertical))?,
        Flow::Line(main) => {
            let lengths: f32 = minimums.iter().map(|minimum| main.along(*minimum)).sum();
            let gaps = gap * gaps_between(&spaced_children(cx, flow)?) as f32;
            main.size(lengths + gaps, largest(main.other()))?
        }
    };
    Ok(crate::SizeLimits::at_least(minimum))
}
fn flow_rects(
    cx: &MeasureContext<'_>,
    available: Constraints,
    flow: Flow,
    style: FlowStyle,
) -> Result<(Size, Vec<Rect>), RuntimeError> {
    match flow {
        Flow::Line(main) => line_rects(cx, available, main, style),
        Flow::Wrap => wrapped_rects(cx, available, style.gap),
    }
}

/// Places children in rows that wrap at the offered width, each centered on
/// its row's height.
fn wrapped_rects(
    cx: &MeasureContext<'_>,
    available: Constraints,
    gap: f32,
) -> Result<(Size, Vec<Rect>), RuntimeError> {
    let offered = Constraints::new(available.width(), available.height())?;
    let mut out = Vec::with_capacity(cx.len());
    let mut row_start = 0;
    // Whether this row already holds a child with gaps.
    let mut started = false;
    let (mut x, mut y, mut row_height, mut width, mut height) = (0.0, 0.0, 0.0f32, 0.0f32, 0.0f32);
    for (index, &spaced) in spaced_children(cx, Flow::Wrap)?.iter().enumerate() {
        let size = cx.measure(index, offered)?;
        if spaced && started {
            if offered
                .width()
                .is_some_and(|limit| x + gap + size.width() > limit)
            {
                center_line(&mut out[row_start..], row_height)?;
                row_start = out.len();
                y += row_height + gap;
                x = 0.0;
                row_height = 0.0;
            } else {
                x += gap;
            }
        }
        started |= spaced;
        out.push(rect(x, y, size.width(), size.height())?);
        x += size.width();
        width = width.max(x);
        height = height.max(y + size.height());
        row_height = row_height.max(size.height());
    }
    center_line(&mut out[row_start..], row_height)?;
    Ok((Size::new(width, height)?, out))
}

/// How the natural lengths of a row's or column's children met its bound.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Fit {
    /// They fit, or no bound or no grown child changes them.
    Natural,
    /// Grown children gave up the whole deficit, so the line is exactly its
    /// limit.
    Shrunk,
    /// Grown children gave up what they could, or a fill child narrowed at
    /// its fill height, so the line is what its lengths add up to.
    Uneven,
}

/// The measured children of a row or column.
struct Line {
    /// Each child's extents, after giving up length and before any growth.
    sizes: Vec<Size>,
    /// The natural extent across the line.
    across: f32,
    fit: Fit,
}

/// The lengths of `sizes` and `gaps`, in f64 so that f32 cancellation on huge
/// lengths cannot move them.
fn total(sizes: &[Size], gaps: f32, main: Axis) -> f64 {
    sizes
        .iter()
        .map(|size| f64::from(main.along(*size)))
        .sum::<f64>()
        + f64::from(gaps)
}

/// The final main-axis length of each child that gives some up when `sizes`
/// and `gaps` exceed `limit`. The deficit is taken from the grown children by
/// weight, none below its minimum, so a grown child fills the rest instead of
/// keeping its whole natural length (which for a collection is its whole
/// content).
fn shrink(
    cx: &MeasureContext<'_>,
    sizes: &[Size],
    gaps: f32,
    limit: Option<f32>,
    main: Axis,
) -> Result<(Vec<Option<f32>>, Fit), RuntimeError> {
    let mut shares = Vec::new();
    for (index, size) in sizes.iter().enumerate() {
        let weight = cx.grow(index)?;
        if weight > 0 {
            let minimum = main.along(cx.limits(index)?.minimum());
            shares.push(Share {
                index,
                weight: f64::from(weight),
                room: (f64::from(main.along(*size)) - f64::from(minimum)).max(0.0),
            });
        }
    }
    let deficit = limit.map_or(0.0, |limit| total(sizes, gaps, main) - f64::from(limit));
    if shares.is_empty() || deficit <= 0.0 {
        return Ok((vec![None; sizes.len()], Fit::Natural));
    }
    let (taken, left) = distribute(deficit, sizes.len(), shares);
    let lengths = sizes
        .iter()
        .zip(taken)
        .map(|(size, taken)| {
            // A share that rounds away leaves the child unshrunk, so it is
            // neither measured again nor held at that length.
            let natural = main.along(*size);
            Some((f64::from(natural) - taken) as f32).filter(|length| *length < natural)
        })
        .collect();
    Ok((lengths, if left > 0.0 { Fit::Uneven } else { Fit::Shrunk }))
}

/// Measures a column's children at its width. A child that gives up height
/// keeps the width it was measured at.
fn measure_column(
    cx: &MeasureContext<'_>,
    available: Constraints,
    gaps: f32,
    align: Align,
) -> Result<Line, RuntimeError> {
    let offered = Constraints::new(available.width(), None)?
        .with_stretched_width(align == Align::Stretch && available.stretched_width().is_some());
    let mut sizes = Vec::with_capacity(cx.len());
    let mut across = 0.0f32;
    for index in 0..cx.len() {
        let size = cx.measure(index, offered)?;
        across = across.max(size.width());
        let width = available.width().map_or(Ok(size.width()), |width| {
            let minimum = cx.limits(index)?.minimum().width();
            Ok::<_, RuntimeError>(size.width().min(width).max(minimum))
        })?;
        sizes.push(Size::new(width, size.height())?);
    }
    let (heights, fit) = shrink(cx, &sizes, gaps, available.height(), Axis::Vertical)?;
    for (size, height) in sizes.iter_mut().zip(heights) {
        if let Some(height) = height {
            *size = Size::new(size.width(), height)?;
        }
    }
    Ok(Line { sizes, across, fit })
}

/// Measures a row's children.
///
/// Ordinary children are measured at the offered height and fill children
/// without one; whether the row shrinks, and by how much, is decided once from
/// those natural widths. Each ordinary child that gave up width is measured
/// again at its final width, which gives its height. Fill children are then
/// measured at the tallest resolved height, capped by the offered height: at
/// their final width when they gave some up, and otherwise unbounded, keeping
/// the width they report there.
fn measure_row(
    cx: &MeasureContext<'_>,
    available: Constraints,
    gaps: f32,
) -> Result<Line, RuntimeError> {
    let mut sizes = Vec::with_capacity(cx.len());
    let mut fills = Vec::with_capacity(cx.len());
    for index in 0..cx.len() {
        let fill = cx.fills_row_height(index)?;
        let offered = Constraints::new(None, if fill { None } else { available.height() })?;
        sizes.push(cx.measure(index, offered)?);
        fills.push(fill);
    }
    let (widths, mut fit) = shrink(cx, &sizes, gaps, available.width(), Axis::Horizontal)?;
    for (index, size) in sizes.iter_mut().enumerate() {
        if !fills[index]
            && let Some(width) = widths[index]
        {
            let measured = cx.measure(
                index,
                Constraints::new(Some(width), available.height())?.with_stretched_width(true),
            )?;
            *size = Size::new(width, measured.height())?;
        }
    }
    let tallest = |sizes: &[Size]| {
        sizes
            .iter()
            .fold(0.0f32, |tallest, size| tallest.max(size.height()))
    };
    let height = available
        .height()
        .map_or(tallest(&sizes), |limit| tallest(&sizes).min(limit));
    for (index, size) in sizes.iter_mut().enumerate() {
        if fills[index] {
            let width = widths[index];
            let measured = cx.measure(
                index,
                Constraints::new(width, Some(height))?.with_stretched_width(width.is_some()),
            )?;
            if width.is_none() && measured.width() != size.width() && fit == Fit::Shrunk {
                fit = Fit::Uneven;
            }
            *size = Size::new(width.unwrap_or(measured.width()), measured.height())?;
        }
    }
    Ok(Line {
        across: tallest(&sizes),
        sizes,
        fit,
    })
}

/// Places children along a row or column: measures them, shares spare space
/// among the grown ones, and justifies and aligns the result.
fn line_rects(
    cx: &MeasureContext<'_>,
    available: Constraints,
    main: Axis,
    style: FlowStyle,
) -> Result<(Size, Vec<Rect>), RuntimeError> {
    let spaced = spaced_children(cx, Flow::Line(main))?;
    let between = gaps_between(&spaced);
    let gaps = style.gap * between as f32;
    let Line { sizes, across, fit } = match main {
        Axis::Horizontal => measure_row(cx, available, gaps)?,
        Axis::Vertical => measure_column(cx, available, gaps, style.align)?,
    };
    let limit = main.bound(available);
    let mut lengths: Vec<f32> = sizes.iter().map(|size| main.along(*size)).collect();
    // What the final lengths take of the line.
    let used = match (fit, limit) {
        (Fit::Shrunk, Some(limit)) => f64::from(limit),
        _ => total(&sizes, gaps, main),
    };
    let mut spare = limit.map_or(0.0, |limit| (f64::from(limit) - used).max(0.0));
    let mut growing = Vec::new();
    for (index, length) in lengths.iter().enumerate() {
        let weight = cx.grow(index)?;
        if weight > 0 {
            let maximum = main.bound(cx.limits(index)?.maximum());
            growing.push(Share {
                index,
                weight: f64::from(weight),
                room: maximum.map_or(f64::INFINITY, |maximum| {
                    f64::from((maximum - length).max(0.0))
                }),
            });
        }
    }
    let grows = !growing.is_empty();
    // A line that shrank grows no child back.
    if fit == Fit::Natural {
        let (extra, left) = distribute(spare, lengths.len(), growing);
        for (length, extra) in lengths.iter_mut().zip(extra) {
            *length += extra as f32;
        }
        spare = left;
    }
    let spare = spare as f32;
    let (mut position, spacing) = match style.justify {
        Justify::Start => (0.0, style.gap),
        Justify::Center => (spare / 2.0, style.gap),
        Justify::End => (spare, style.gap),
        Justify::SpaceBetween if between > 0 => (0.0, style.gap + spare / between as f32),
        Justify::SpaceBetween => (0.0, style.gap),
    };
    // A column aligns within its width. A row aligns within its tallest child,
    // except that stretching fills the height the row is given: its
    // allocation when arranged, or a bounded offer while it is measured,
    // which only places children and never changes the row's own size.
    let cross = main.other();
    let cross_extent = if main == Axis::Vertical || style.align == Align::Stretch {
        cross.bound(available).unwrap_or(across)
    } else {
        across
    };
    let mut out = Vec::with_capacity(lengths.len());
    let mut gaps = Gaps::new(spacing);
    for (index, (size, length)) in sizes.iter().zip(&lengths).enumerate() {
        position += gaps.before(spaced[index]);
        let extent = cross.along(*size);
        let (offset, extent) = match style.align {
            Align::Start => (0.0, extent),
            Align::Center => ((cross_extent - extent) / 2.0, extent),
            Align::End => (cross_extent - extent, extent),
            Align::Stretch => {
                let limits = cx.limits(index)?;
                let extent = cross
                    .bound(limits.maximum())
                    .map_or(cross_extent, |maximum| cross_extent.min(maximum))
                    .max(cross.along(limits.minimum()));
                (0.0, extent)
            }
        };
        out.push(main.rect((position, offset), (*length, extent))?);
        position += length;
    }
    // A container that grows or places children by its spare space fills its
    // bounded main axis; otherwise it keeps its natural size.
    let extent = match limit {
        Some(limit) if grows || style.justify != Justify::Start => limit.max(used as f32),
        _ => position,
    };
    Ok((main.size(extent, across)?, out))
}

fn center_line(placements: &mut [Rect], height: f32) -> Result<(), RuntimeError> {
    for bounds in placements {
        let [x, y, width, child_height] = bounds.values();
        *bounds = rect(x, y + (height - child_height) / 2.0, width, child_height)?;
    }
    Ok(())
}

macro_rules! flow_component {
    ($name:ident, $flow:ident, $doc:literal) => {
        #[doc = $doc]
        #[must_use]
        #[derive(Default)]
        pub struct $name {
            children: Vec<Element>,
            gap: Option<Spacing>,
            justify: Justify,
            align: Option<Align>,
        }
        description_debug!($name);
        impl $name {
            /// Collects ordered children; sibling keys must be unique at mounting.
            pub fn new(children: impl IntoIterator<Item = Element>) -> Self {
                Self {
                    children: children.into_iter().collect(),
                    gap: None,
                    justify: Justify::Start,
                    align: None,
                }
            }
            /// Appends one child after those already supplied, before keying the container.
            /// Mounting or reconciling checks all sibling keys together for uniqueness.
            /// Use [`Element::children`] on a keyed element to replace its children.
            pub fn child(mut self, child: Element) -> Self {
                self.children.push(child);
                self
            }
            /// Appends children in iteration order, consuming the iterator now on the UI
            /// thread. Empty input leaves the container unchanged. Mounting or reconciling
            /// checks sibling keys across all additions, including [`Self::new`].
            /// For a list that changes after mounting, see [`crate::Each`].
            ///
            /// ```
            /// use pert_ui_widgets::{Column, IntoElement, Label};
            /// let show_hint = true;
            /// let rows = ["Ada", "Grace"].map(|name| Label::new(name).key(name));
            /// let list = Column::new([Label::new("Guests").key("title")])
            ///     .extend_children(rows)
            ///     .extend_children(show_hint.then(|| Label::new("Invite a guest").key("hint")))
            ///     .child(Label::new("End").key("end"))
            ///     .key("list");
            /// ```
            pub fn extend_children(mut self, children: impl IntoIterator<Item = Element>) -> Self {
                self.children.extend(children);
                self
            }
            /// Overrides the inter-child gap with a fixed length or a live theme role.
            /// Default is `MetricRole::ItemGap`. Wrap uses it for both items and rows.
            pub fn gap(mut self, gap: impl Into<Spacing>) -> Self {
                self.gap = Some(gap.into());
                self
            }
            fn resolved_gap(&self, cx: &MeasureContext<'_>) -> f32 {
                self.gap
                    .unwrap_or(Spacing::Theme(MetricRole::ItemGap))
                    .resolve(cx)
            }
            fn style(&self, cx: &MeasureContext<'_>) -> FlowStyle {
                FlowStyle {
                    gap: self.resolved_gap(cx),
                    justify: self.justify,
                    align: self.align.unwrap_or(match Flow::$flow {
                        Flow::ROW => Align::Center,
                        _ => Align::Start,
                    }),
                }
            }
        }
        impl Component for $name {
            fn reconcile(&mut self, next: Self) -> Option<crate::Invalidation> {
                let changed = adopt(&mut self.gap, next.gap)
                    | adopt(&mut self.justify, next.justify)
                    | adopt(&mut self.align, next.align);
                changed.then_some(crate::Invalidation::Layout)
            }
            fn measure_limits(
                &self,
                cx: &MeasureContext<'_>,
            ) -> Result<crate::SizeLimits, RuntimeError> {
                flow_limits(cx, Flow::$flow, self.resolved_gap(cx))
            }
            fn clips_children(&self) -> bool {
                false
            }
            fn presence(&self, children: &[Presence]) -> Presence {
                Presence::combined(children)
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
                Ok(flow_rects(cx, available, Flow::$flow, self.style(cx))?.0)
            }
            fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
                let (_, placements) = flow_rects(
                    cx.measurement(),
                    Constraints::bounded(size).with_stretched_width(true),
                    Flow::$flow,
                    self.style(cx.measurement()),
                )?;
                for (index, bounds) in placements.into_iter().enumerate() {
                    cx.place(index, bounds)?;
                }
                Ok(())
            }
        }
    };
}
flow_component!(
    Row,
    ROW,
    "One horizontal row with the theme item gap (8 logical pixels at Standard). Children receive the offered height; children opting into Component::fills_row_height contribute their natural height first, then fill the resolved content height up to the offered height. A child with nothing to show takes no gap. Children are vertically centered against the tallest resolved child, aligning labels with taller controls; with Align::Stretch they instead fill the height the row is allocated. Otherwise unused height below the row remains empty; overflow never implicitly wraps. Children with an [`Element::with_grow`] weight share the spare width, and give up width, down to their minimums, when the natural widths overflow a bounded width; a child that gave up width is measured again at its final width."
);
flow_component!(
    Column,
    COLUMN,
    "One vertical column with the theme item gap (8 logical pixels at Standard) and start alignment; allocated widths fit available space while hard minimums and reported overflow are preserved. A child with nothing to show, such as a View its signal hides, a Show without its child or an empty Column, takes no gap unless it has an [`Element::with_grow`] weight."
);
/// The main-axis and cross-axis builders of [`Row`] and [`Column`]; [`Wrap`]
/// keeps its own line placement.
macro_rules! flex_builders {
    ($name:ident, $main:literal, $cross_default:literal) => {
        impl $name {
            #[doc = concat!("Places the children along the ", $main, " when they leave space over; [`Justify::Start`] by default.")]
            ///
            /// Only spare space that no child with an [`Element::with_grow`]
            /// weight takes is placed; with spare space and any choice other
            /// than `Start`, the container fills its bounded main axis.
            pub fn justify(mut self, justify: Justify) -> Self {
                self.justify = justify;
                self
            }
            #[doc = concat!("Places each child across the main axis; ", $cross_default, " by default.")]
            pub fn align(mut self, align: Align) -> Self {
                self.align = Some(align);
                self
            }
        }
    };
}
flex_builders!(
    Row,
    "row's width",
    "[`Align::Center`] within the tallest child's height"
);
flex_builders!(
    Column,
    "column's height",
    "[`Align::Start`] within the column's width"
);

flow_component!(
    Wrap,
    Wrap,
    "Horizontal wrapping flow with theme item/row gaps (8 logical pixels at Standard) and horizontal start alignment. Each line vertically centers its children against that line's tallest child. Exact fits stay on the row; oversized children occupy their own row. Hidden children, and children with nothing to show, consume no space and no gap."
);
