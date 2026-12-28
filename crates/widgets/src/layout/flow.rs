//! Rows, columns and wrapping lines.

use crate::{
    ArrangeContext, Component, Constraints, Element, MeasureContext, MetricRole, Presence, Rect,
    RuntimeError, Size, Spacing, UpdateContext, shared::support::rect,
};

#[derive(Clone, Copy)]
enum Flow {
    Row,
    Column,
    Wrap,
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
                || (!matches!(flow, Flow::Wrap) && cx.grow(index)? > 0))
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
    let mut width = 0.0f32;
    let mut height = 0.0f32;
    let spaced = spaced_children(cx, flow)?;
    for index in 0..cx.len() {
        let min = cx.limits(index)?.minimum();
        width = if matches!(flow, Flow::Row) {
            width + min.width()
        } else {
            width.max(min.width())
        };
        height = if matches!(flow, Flow::Column) {
            height + min.height()
        } else {
            height.max(min.height())
        };
    }
    let gaps = gap * gaps_between(&spaced) as f32;
    if matches!(flow, Flow::Row) {
        width += gaps;
    }
    if matches!(flow, Flow::Column) {
        height += gaps;
    }
    Ok(crate::SizeLimits::at_least(Size::new(width, height)?))
}
fn flow_rects(
    cx: &MeasureContext<'_>,
    available: Constraints,
    flow: Flow,
    style: FlowStyle,
) -> Result<(Size, Vec<Rect>), RuntimeError> {
    let gap = style.gap;
    let spaced = spaced_children(cx, flow)?;
    // A row's children: each one's final allocated width and height, and the
    // shortfall it took from its grown children, if one applied.
    let mut row_sizes = Vec::new();
    let mut row_shortfall = None;
    if matches!(flow, Flow::Row) {
        (row_sizes, row_shortfall) = row_sizes_of(cx, available, gap, &spaced)?;
    }
    let mut out = Vec::with_capacity(cx.len());
    let mut row_start = 0;
    // Whether this line, row or column already holds a child with gaps.
    let mut started = false;
    let (mut x, mut y, mut row_height, mut width, mut height) = (0.0, 0.0, 0.0f32, 0.0f32, 0.0f32);
    for (index, &spaced) in spaced.iter().enumerate() {
        let child_available = match flow {
            Flow::Row => Constraints::new(None, available.height())?,
            Flow::Column => Constraints::new(available.width(), None)?.with_stretched_width(
                style.align == Align::Stretch && available.stretched_width().is_some(),
            ),
            Flow::Wrap => Constraints::new(available.width(), available.height())?,
        };
        let size = if let Some(size) = row_sizes.get(index) {
            *size
        } else {
            cx.measure(index, child_available)?
        };
        let mut lead = if spaced && started { gap } else { 0.0 };
        if matches!(flow, Flow::Wrap)
            && spaced
            && started
            && available
                .width()
                .is_some_and(|limit| x + lead + size.width() > limit)
        {
            center_line(&mut out[row_start..], row_height)?;
            row_start = out.len();
            y += row_height + gap;
            x = 0.0;
            lead = 0.0;
            row_height = 0.0;
        }
        started |= spaced;
        match flow {
            Flow::Column => y += lead,
            _ => x += lead,
        }
        let minimum = cx.limits(index)?.minimum();
        let allocation_width = if matches!(flow, Flow::Column) {
            available.width().map_or(size.width(), |width| {
                size.width().min(width).max(minimum.width())
            })
        } else {
            size.width()
        };
        out.push(rect(x, y, allocation_width, size.height())?);
        width = width.max(x + size.width());
        height = height.max(y + size.height());
        row_height = row_height.max(size.height());
        match flow {
            Flow::Column => y += size.height(),
            _ => x += size.width(),
        }
    }
    if matches!(flow, Flow::Wrap) {
        center_line(&mut out[row_start..], row_height)?;
    }
    let natural = Size::new(width, height)?;
    if matches!(flow, Flow::Wrap) {
        return Ok((natural, out));
    }
    let shortfall = match flow {
        Flow::Column => match available.height() {
            Some(limit) => {
                let heights: Vec<f32> = out.iter().map(|bounds| bounds.height()).collect();
                take_shortfall(cx, &heights, gap, &spaced, limit, Axis::Vertical)?
            }
            None => None,
        },
        _ => row_shortfall,
    };
    let size = flex(cx, available, flow, style, natural, shortfall, &mut out)?;
    Ok((size, out))
}

/// The axis a shortfall is taken along: a row's width or a column's height.
#[derive(Clone, Copy)]
enum Axis {
    Horizontal,
    Vertical,
}

/// One grown child that can give up main-axis length to a shortfall.
struct Shrinkable {
    index: usize,
    length: f64,
    weight: f64,
    minimum: f64,
}

/// What a bounded row or column whose natural lengths overflow took from its
/// grown children.
struct Shortfall {
    /// Each child's final main-axis length where it gave some up.
    lengths: Vec<Option<f32>>,
    /// Whether the whole deficit was taken, so the container is exactly its
    /// limit. A row clears it when a fill child's width changed at its fill
    /// height, since its final allocations then no longer sum to the limit.
    absorbed: bool,
}

/// Takes `deficit` from the grown children by weight, none below its
/// minimum, sharing what a minimum stops again among the others. The
/// arithmetic is in f64 and yields final lengths: a natural length of hundreds
/// of millions of pixels less nearly as much would otherwise lose the few
/// hundred that remain to f32 cancellation.
fn shortfall(mut deficit: f64, count: usize, mut shrinking: Vec<Shrinkable>) -> Shortfall {
    let mut taken = vec![0.0f64; count];
    let mut lengths = vec![0.0f64; count];
    for child in &shrinking {
        lengths[child.index] = child.length;
    }
    let mut absorbed = false;
    while !shrinking.is_empty() {
        let total: f64 = shrinking.iter().map(|child| child.weight).sum();
        // How much each may still give before its minimum.
        let rooms: Vec<f64> = shrinking
            .iter()
            .map(|child| (child.length - taken[child.index] - child.minimum).max(0.0))
            .collect();
        let share = |weight: f64| deficit * (weight / total);
        let capped: Vec<usize> = (0..shrinking.len())
            .filter(|&position| share(shrinking[position].weight) >= rooms[position])
            .collect();
        if capped.is_empty() {
            for child in &shrinking {
                taken[child.index] += share(child.weight);
            }
            absorbed = true;
            break;
        }
        for position in capped.into_iter().rev() {
            let child = shrinking.remove(position);
            taken[child.index] += rooms[position];
            deficit -= rooms[position];
        }
        if deficit <= 0.0 {
            absorbed = true;
            break;
        }
    }
    Shortfall {
        lengths: taken
            .into_iter()
            .zip(lengths)
            .map(|(taken, length)| (taken > 0.0).then_some((length - taken) as f32))
            .collect(),
        absorbed,
    }
}

/// The shortfall of a bounded row or column whose children's natural
/// main-axis `lengths` and gaps exceed `limit`, taken from its grown children;
/// `None` when they fit or no child grows.
fn take_shortfall(
    cx: &MeasureContext<'_>,
    lengths: &[f32],
    gap: f32,
    spaced: &[bool],
    limit: f32,
    axis: Axis,
) -> Result<Option<Shortfall>, RuntimeError> {
    let count = lengths.len();
    let mut shrinking = Vec::new();
    for (index, length) in lengths.iter().enumerate() {
        let weight = cx.grow(index)?;
        if weight > 0 {
            let minimum = cx.limits(index)?.minimum();
            let minimum = match axis {
                Axis::Horizontal => minimum.width(),
                Axis::Vertical => minimum.height(),
            };
            shrinking.push(Shrinkable {
                index,
                length: f64::from(*length),
                weight: f64::from(weight),
                minimum: f64::from(minimum),
            });
        }
    }
    if shrinking.is_empty() {
        return Ok(None);
    }
    let used = lengths.iter().map(|length| f64::from(*length)).sum::<f64>()
        + f64::from(gap) * gaps_between(spaced) as f64;
    let deficit = used - f64::from(limit);
    Ok((deficit > 0.0).then(|| shortfall(deficit, count, shrinking)))
}

/// Measures a row's children and returns each one's final allocated width and
/// height, with the shortfall the row took when its natural widths overflow
/// a bounded width.
///
/// Ordinary children are measured at the offered height and fill children
/// without one; whether the row shrinks, and by how much, is decided once from
/// those natural widths. Each ordinary child that gave up width is measured
/// again at its final width, which gives its height. Fill children are then
/// measured at the tallest resolved height, capped by the offered height: at
/// their final width when they gave some up, and otherwise unbounded, keeping
/// the width they report there.
fn row_sizes_of(
    cx: &MeasureContext<'_>,
    available: Constraints,
    gap: f32,
    spaced: &[bool],
) -> Result<(Vec<Size>, Option<Shortfall>), RuntimeError> {
    let mut sizes = Vec::with_capacity(cx.len());
    let mut fills = Vec::with_capacity(cx.len());
    for index in 0..cx.len() {
        let fill = cx.fills_row_height(index)?;
        let offered = Constraints::new(None, if fill { None } else { available.height() })?;
        sizes.push(cx.measure(index, offered)?);
        fills.push(fill);
    }
    let mut shortfall = match available.width() {
        Some(limit) => {
            let widths: Vec<f32> = sizes.iter().map(|size| size.width()).collect();
            take_shortfall(cx, &widths, gap, spaced, limit, Axis::Horizontal)?
        }
        None => None,
    };
    // A child shrank only when its final width, as the row allocates it, is
    // smaller than its natural width: a share that rounds away leaves it
    // unshrunk, so it is neither measured again nor held at that width.
    if let Some(shortfall) = shortfall.as_mut() {
        for (length, size) in shortfall.lengths.iter_mut().zip(&sizes) {
            if length.is_some_and(|width| width >= size.width()) {
                *length = None;
            }
        }
    }
    let finals = |index: usize| {
        shortfall
            .as_ref()
            .and_then(|shortfall| shortfall.lengths[index])
    };
    for (index, size) in sizes.iter_mut().enumerate() {
        if !fills[index]
            && let Some(width) = finals(index)
        {
            let measured = cx.measure(
                index,
                Constraints::new(Some(width), available.height())?.with_stretched_width(true),
            )?;
            *size = Size::new(width, measured.height())?;
        }
    }
    // The fill offer: the tallest provisional height, capped by the offer.
    let tallest = sizes
        .iter()
        .fold(0.0f32, |tallest, size| tallest.max(size.height()));
    let height = available
        .height()
        .map_or(tallest, |limit| tallest.min(limit));
    let mut kept = true;
    for (index, size) in sizes.iter_mut().enumerate() {
        if fills[index] {
            let width = finals(index);
            let measured = cx.measure(
                index,
                Constraints::new(width, Some(height))?.with_stretched_width(width.is_some()),
            )?;
            *size = match width {
                Some(width) => Size::new(width, measured.height())?,
                None => {
                    kept &= measured.width() == size.width();
                    measured
                }
            };
        }
    }
    if let Some(shortfall) = shortfall.as_mut() {
        shortfall.absorbed &= kept;
    }
    Ok((sizes, shortfall))
}

/// Grows, justifies and aligns the naturally placed children of a row or
/// column, returning the container's size. `shortfall` is what the container
/// took from its grown children when their natural lengths overflow its
/// bounded main axis; a row's `out` already holds its final widths.
fn flex(
    cx: &MeasureContext<'_>,
    available: Constraints,
    flow: Flow,
    style: FlowStyle,
    natural: Size,
    shortfall: Option<Shortfall>,
    out: &mut [Rect],
) -> Result<Size, RuntimeError> {
    let column = matches!(flow, Flow::Column);
    let count = out.len();
    let main = |bounds: &Rect| {
        if column {
            bounds.height()
        } else {
            bounds.width()
        }
    };
    let lengths: Vec<f32> = out.iter().map(main).collect();
    let spaced = spaced_children(cx, flow)?;
    let between = gaps_between(&spaced);
    let gaps = style.gap * between as f32;
    let used = lengths.iter().sum::<f32>() + gaps;
    let limit = if column {
        available.height()
    } else {
        available.width()
    };
    let mut spare = limit.map_or(0.0, |limit| (limit - used).max(0.0));
    // A row that shrank grows no child back. Its spare space, which
    // `Justify` places, is what its final widths leave: none when the whole
    // deficit was taken, and otherwise only what a fill child gave up at its
    // fill height. Both that space and the row's reported width come from
    // the total of its final allocations in f64, as a column's final lengths
    // do, so f32 cancellation on huge widths cannot move them.
    let row_shrank = !column && shortfall.is_some();
    let row_total = row_shrank.then(|| {
        lengths.iter().map(|length| f64::from(*length)).sum::<f64>()
            + f64::from(style.gap) * between as f64
    });
    if let Some(total) = row_total {
        spare = if shortfall
            .as_ref()
            .is_some_and(|shortfall| shortfall.absorbed)
        {
            0.0
        } else {
            limit.map_or(0.0, |limit| (f64::from(limit) - total).max(0.0) as f32)
        };
    }
    let mut extra = vec![0.0f32; count];
    let mut growing = Vec::new();
    for index in 0..count {
        let weight = cx.grow(index)?;
        if weight > 0 {
            let maximum = cx.limits(index)?.maximum();
            let maximum = if column {
                maximum.height()
            } else {
                maximum.width()
            };
            growing.push((index, f32::from(weight), maximum));
        }
    }
    let grows = !growing.is_empty();
    if row_shrank {
        growing.clear();
    }
    // Share the spare space by weight; a child that reaches its maximum takes
    // only its room, and the rest is shared again among the others.
    while spare > 0.0 && !growing.is_empty() {
        let total: f32 = growing.iter().map(|(_, weight, _)| weight).sum();
        // How much more each growing child may take before its maximum.
        let rooms: Vec<f32> = growing
            .iter()
            .map(|(index, _, maximum)| {
                maximum.map_or(f32::INFINITY, |maximum| {
                    (maximum - lengths[*index] - extra[*index]).max(0.0)
                })
            })
            .collect();
        // The weight's fraction first, so a large spare space cannot overflow.
        let share = |weight: f32| spare * (weight / total);
        let capped: Vec<usize> = (0..growing.len())
            .filter(|&position| share(growing[position].1) >= rooms[position])
            .collect();
        if capped.is_empty() {
            for (index, weight, _) in &growing {
                extra[*index] += share(*weight);
            }
            spare = 0.0;
            break;
        }
        for position in capped.into_iter().rev() {
            let (index, _, _) = growing.remove(position);
            extra[index] += rooms[position];
            spare -= rooms[position];
        }
        spare = spare.max(0.0);
    }
    // A bounded row or column whose natural lengths overflow took the deficit
    // from its grown children by weight, none below its minimum, so a grown
    // child fills the rest instead of keeping its whole natural length (which
    // for a collection is its whole content). A row measured each child it
    // shrank again at its final width, so a child that wraps has the height
    // of its new lines; a column's shrunk children keep the widths they were
    // measured at.
    let (shrunk, absorbed) = match shortfall {
        Some(shortfall) => (shortfall.lengths, shortfall.absorbed),
        None => (vec![None; count], false),
    };
    let (start, spacing) = match style.justify {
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
    let cross_extent = match (column, style.align) {
        (true, _) => available.width().unwrap_or(natural.width()),
        (false, Align::Stretch) => available.height().unwrap_or(natural.height()),
        (false, _) => natural.height(),
    };
    let mut position = start;
    let mut started = false;
    for (index, bounds) in out.iter_mut().enumerate() {
        if spaced[index] && std::mem::replace(&mut started, true) {
            position += spacing;
        }
        let length = shrunk[index].unwrap_or(lengths[index] + extra[index]);
        let [_, _, width, height] = bounds.values();
        let cross = if column { width } else { height };
        let maximum = cx.limits(index)?.maximum();
        let maximum = if column {
            maximum.width()
        } else {
            maximum.height()
        };
        let (offset, cross) = match style.align {
            Align::Start => (0.0, cross),
            Align::Center => ((cross_extent - cross) / 2.0, cross),
            Align::End => (cross_extent - cross, cross),
            Align::Stretch => {
                let minimum = cx.limits(index)?.minimum();
                let minimum = if column {
                    minimum.width()
                } else {
                    minimum.height()
                };
                (
                    0.0,
                    maximum
                        .map_or(cross_extent, |maximum| cross_extent.min(maximum))
                        .max(minimum),
                )
            }
        };
        *bounds = if column {
            rect(offset, position, cross, length)?
        } else {
            rect(position, offset, length, cross)?
        };
        position += length;
    }
    // A container that grows or places children by its spare space fills its
    // bounded main axis; otherwise it keeps its natural size.
    let fills = grows || style.justify != Justify::Start;
    // A container that shrank is its limit when the deficit was absorbed (a
    // row's only while every fill child kept its natural width), and
    // otherwise the sum of its final lengths: its floor (ungrown natural
    // lengths, grown minimums, a row's fill widths and the gaps) exceeds the
    // limit, or a row's fill child narrowed at its fill height.
    let placed = if absorbed {
        limit.unwrap_or(used)
    } else if let Some(total) = row_total {
        total as f32
    } else if shrunk.iter().any(Option::is_some) {
        (shrunk
            .iter()
            .zip(&lengths)
            .map(|(shrunk, length)| f64::from(shrunk.unwrap_or(*length)))
            .sum::<f64>()
            + f64::from(style.gap) * between as f64) as f32
    } else {
        used
    };
    let main = match limit {
        Some(limit) if fills => limit.max(placed),
        _ => {
            if column {
                natural.height()
            } else {
                natural.width()
            }
        }
    };
    Ok(if column {
        Size::new(natural.width(), main)?
    } else {
        Size::new(main, natural.height())?
    })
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
                        Flow::Row => Align::Center,
                        _ => Align::Start,
                    }),
                }
            }
        }
        impl Component for $name {
            fn reconcile(&mut self, next: Self) -> Option<crate::Invalidation> {
                let changed = self.gap != next.gap
                    || self.justify != next.justify
                    || self.align != next.align;
                self.gap = next.gap;
                self.justify = next.justify;
                self.align = next.align;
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
    Row,
    "One horizontal row with the theme item gap (8 logical pixels at Standard). Children receive the offered height; children opting into Component::fills_row_height contribute their natural height first, then fill the resolved content height up to the offered height. A child with nothing to show takes no gap. Children are vertically centered against the tallest resolved child, aligning labels with taller controls; with Align::Stretch they instead fill the height the row is allocated. Otherwise unused height below the row remains empty; overflow never implicitly wraps. Children with an [`Element::with_grow`] weight share the spare width, and give up width, down to their minimums, when the natural widths overflow a bounded width; a child that gave up width is measured again at its final width."
);
flow_component!(
    Column,
    Column,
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
