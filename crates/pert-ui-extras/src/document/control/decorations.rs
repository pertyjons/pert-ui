//! Paint layers indexed independently of paragraph preparation.
use super::super::DocumentRevision;
use super::*;
use std::{collections::BTreeMap, sync::Arc};

/// One theme-colored mark in a [DocumentDecorations] batch.
/// Ranges are nonempty, half-open UTF-8 byte ranges in the whole snapshot.
/// Both ends must be grapheme boundaries. LF separators have no ink.
/// A shaped cluster follows the role at its first byte, even if a glyph
/// extends across a color boundary. Only its advance box is tinted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DocumentDecoration {
    /// Tint glyphs inside the range's visual rectangles. Selection takes precedence.
    Foreground(Range<usize>, ColorRole),
    /// Draw a line along the bottom of each visual fragment, even when selected.
    Underline(Range<usize>, ColorRole),
    /// Draw a line through the middle of each visual fragment, even when selected.
    Strikethrough(Range<usize>, ColorRole),
    /// Mark the first visual line of a zero-based paragraph in the leading
    /// gap beside its number. Hidden when numbering is off or space runs out.
    Gutter(usize, ColorRole),
    /// Fill a zero-based logical line (paragraph), including empty lines and
    /// every wrapped row. Spans the viewport and number margin up to the
    /// scrollbar lane, independent of horizontal scroll. The caret line,
    /// gutter marks, selection and text paint above it. Choose a role with
    /// sufficient contrast against the text and line numbers.
    LineBackground(usize, ColorRole),
}

/// Why a whole decoration batch was refused.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum DecorationError {
    /// Empty, reversed, outside the document or splitting a grapheme.
    #[error("invalid decoration byte range {0:?}")]
    InvalidRange(Range<usize>),
    /// Two marks in the same range-based layer (foreground, underline, or
    /// strikethrough) overlap.
    #[error("overlapping decoration byte range {0:?}")]
    Overlap(Range<usize>),
    /// The zero-based paragraph is absent or already marked in this layer.
    #[error("missing or duplicate decoration paragraph {0}")]
    InvalidParagraph(usize),
}

type Span = (Range<usize>, ColorRole);

#[derive(Debug, Default, PartialEq, Eq)]
struct Layers {
    foreground: Vec<Span>,
    underline: Vec<Span>,
    strikethrough: Vec<Span>,
    gutter: BTreeMap<usize, ColorRole>,
    backgrounds: BTreeMap<usize, ColorRole>,
}

/// Immutable paint layers for one exact document revision. Cloning shares
/// storage. The batch keeps no document text and can be prepared off the UI
/// thread. Publish results on the UI thread through [Document::decorations].
#[derive(Clone, Debug, PartialEq, Eq)]
#[must_use]
pub struct DocumentDecorations {
    revision: DocumentRevision,
    layers: Arc<Layers>,
}

impl DocumentDecorations {
    /// Validates and indexes marks in any order. An empty batch clears all
    /// marks. Different layers may overlap. Painting searches each sorted
    /// layer by byte range for each prepared paragraph.
    ///
    /// # Errors
    /// Returns [DecorationError] for an invalid range, overlap within
    /// a layer or a duplicate or missing paragraph. A paragraph accepts
    /// one background and one gutter mark independently.
    pub fn new(
        doc: &TextDocument,
        marks: impl IntoIterator<Item = DocumentDecoration>,
    ) -> Result<Self, DecorationError> {
        let mut layers = Layers::default();
        for mark in marks {
            match mark {
                DocumentDecoration::Foreground(range, role) => {
                    layers.foreground.push((range, role))
                }
                DocumentDecoration::Underline(range, role) => layers.underline.push((range, role)),
                DocumentDecoration::Strikethrough(range, role) => {
                    layers.strikethrough.push((range, role))
                }
                DocumentDecoration::Gutter(i, role)
                | DocumentDecoration::LineBackground(i, role) => {
                    let layer = if matches!(mark, DocumentDecoration::Gutter(..)) {
                        &mut layers.gutter
                    } else {
                        &mut layers.backgrounds
                    };
                    if i >= doc.paragraph_count() || layer.insert(i, role).is_some() {
                        return Err(DecorationError::InvalidParagraph(i));
                    }
                }
            }
        }
        for spans in [
            &mut layers.foreground,
            &mut layers.underline,
            &mut layers.strikethrough,
        ] {
            spans.sort_unstable_by_key(|(r, _)| (r.start, r.end));
            let mut end = 0;
            for (r, _) in spans.iter() {
                if r.start >= r.end
                    || !doc.grapheme_boundary(r.start)
                    || !doc.grapheme_boundary(r.end)
                {
                    return Err(DecorationError::InvalidRange(r.clone()));
                }
                if r.start < end {
                    return Err(DecorationError::Overlap(r.clone()));
                }
                end = r.end;
            }
        }
        Ok(Self {
            revision: doc.revision(),
            layers: Arc::new(layers),
        })
    }

    /// The snapshot this batch describes. Compare with [TextDocument::revision]
    /// before publishing an asynchronous result to avoid replacing newer marks.
    pub fn revision(&self) -> DocumentRevision {
        self.revision.clone()
    }
}

impl Document {
    /// Follows a UI signal of optional marks in either view or edit mode.
    /// The last builder wins. By default nothing is decorated. Setting the
    /// signal to None clears the marks. Updates repaint without changing
    /// shaping, layout, selection or history.
    ///
    /// Marks are hidden during IME projection and whenever the revision
    /// differs. Undo can restore the exact revision and its marks. A stale
    /// publication replaces any previous batch, so check the revision first.
    ///
    /// ```
    /// use pert_ui::{ColorRole, Element, Runtime, Viewport};
    /// use pert_ui_extras::document::{Document, DocumentDecoration::*, DocumentDecorations, TextDocument};
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
    /// ui.set_viewport(Viewport::new(300., 100., 1.)?)?;
    /// let doc = TextDocument::new(r#"{"å": ?}"#)?;
    /// let marks = ui.signal(None);
    /// ui.mount_tree(Element::new("json", Document::view(doc.clone())
    ///     .line_numbers(true).decorations(marks.read_only())))?;
    /// marks.set(Some(DocumentDecorations::new(&doc, [
    ///     Foreground(1..5, ColorRole::Primary),
    ///     Underline(7..8, ColorRole::Error),
    ///     LineBackground(0, ColorRole::SurfaceContainer),
    ///     Gutter(0, ColorRole::Error),
    /// ])?))?;
    /// ui.flush(std::time::Duration::ZERO)?;
    /// ui.paint()?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn decorations(mut self, marks: ReadSignal<Option<DocumentDecorations>>) -> Self {
        self.0.decoration_source = Some(DecorationSource::Bound(marks));
        self
    }

    /// Replaces any fixed or bound marks with a shared immutable batch.
    /// No signal is needed. By default there are no marks. As with
    /// [`Self::decorations`], only the matching revision displays them,
    /// outside IME projection. Redescription replaces the batch with the
    /// document and releases any previous decoration subscription on update.
    ///
    /// ```
    /// use pert_ui::{ColorRole, Element, Runtime};
    /// use pert_ui_extras::document::{Document, DocumentDecoration, DocumentDecorations, TextDocument};
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
    /// let doc = TextDocument::new("Updated")?;
    /// let marks = DocumentDecorations::new(&doc, [
    ///     DocumentDecoration::LineBackground(0, ColorRole::SurfaceContainer),
    /// ])?;
    /// ui.mount_tree(Element::new("code", Document::view(doc).fixed_decorations(marks)))?;
    /// ui.flush(ui.now())?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn fixed_decorations(mut self, marks: DocumentDecorations) -> Self {
        self.0.decoration_source = Some(DecorationSource::Fixed(marks));
        self
    }
}

impl DocumentDecorations {
    pub(super) fn matches(&self, doc: &TextDocument) -> bool {
        self.revision == doc.revision
    }

    pub(super) fn line_background(&self, index: usize) -> Option<ColorRole> {
        self.layers.backgrounds.get(&index).copied()
    }

    pub(super) fn gutter(&self, index: usize) -> Option<ColorRole> {
        self.layers.gutter.get(&index).copied()
    }
}

// Keep only spans crossing this paragraph. Byte offsets stay document-relative.
fn intersecting(spans: &[Span], start: usize, end: usize) -> &[Span] {
    let first = spans.partition_point(|(range, _)| range.end <= start);
    let rest = &spans[first..];
    &rest[..rest.partition_point(|(range, _)| range.start < end)]
}

fn role_at(spans: &[Span], byte: usize) -> Option<ColorRole> {
    let index = spans.partition_point(|(range, _)| range.end <= byte);
    spans
        .get(index)
        .filter(|(range, _)| range.start <= byte)
        .map(|(_, role)| *role)
}

// Adjacent visual clusters can have opposite logical directions.
fn append(runs: &mut Vec<(Rect, Color)>, rect: Rect, color: Color) -> Result<(), GeometryError> {
    if let Some((last, previous)) = runs.last_mut()
        && *previous == color
        && last.y() == rect.y()
        && last.height() == rect.height()
        && last.x() + last.width() >= rect.x()
    {
        *last = last.union(rect)?;
    } else {
        runs.push((rect, color));
    }
    Ok(())
}

impl Row {
    // Shape once. Partition the viewport in visual order, including gaps
    // and overhangs, so a tint never adds a second layer of antialiased ink.
    pub(super) fn paint_text(
        &self,
        p: &mut Painter,
        origin: Point,
        viewport: Rect,
        marks: Option<&DocumentDecorations>,
        selected: Range<usize>,
    ) -> Result<(), DrawError> {
        let base = p.color(ColorRole::OnSurface);
        let mut runs = Vec::new();
        let mut underlines = Vec::new();
        let mut strikethroughs = Vec::new();
        let (foreground, underline, strikethrough) =
            marks.map_or((&[][..], &[][..], &[][..]), |batch| {
                let end = self.start + self.len;
                (
                    intersecting(&batch.layers.foreground, self.start, end),
                    intersecting(&batch.layers.underline, self.start, end),
                    intersecting(&batch.layers.strikethrough, self.start, end),
                )
            });
        if !selected.is_empty()
            || !foreground.is_empty()
            || !underline.is_empty()
            || !strikethrough.is_empty()
        {
            let local = viewport.offset(-origin.x(), -origin.y())?;
            for (bytes, rect) in self.layout.cluster_boxes(local)? {
                let byte = self.start + bytes.start;
                let rect = rect.offset(origin.x(), origin.y())?;
                let role = if selected.contains(&bytes.start) {
                    Some(ColorRole::OnTextSelection)
                } else {
                    role_at(foreground, byte)
                };
                if let Some(role) = role
                    && p.color(role) != base
                {
                    append(&mut runs, rect.intersection(viewport), p.color(role))?;
                }
                if let Some(role) = role_at(underline, byte) {
                    append(&mut underlines, rect, p.color(role))?;
                }
                if let Some(role) = role_at(strikethrough, byte) {
                    append(&mut strikethroughs, rect, p.color(role))?;
                }
            }
        }
        self.paint_runs(p, origin, viewport, base, &runs)?;
        for (rect, color) in underlines {
            paint_horizontal_rule(
                p,
                Rect::new(rect.x(), rect.y() + rect.height() - 1., rect.width(), 1.)?,
                color,
            );
        }
        for (rect, color) in strikethroughs {
            paint_horizontal_rule(
                p,
                Rect::new(rect.x(), rect.y() + rect.height() * 0.5, rect.width(), 1.)?,
                color,
            );
        }
        Ok(())
    }

    fn paint_runs(
        &self,
        p: &mut Painter,
        origin: Point,
        viewport: Rect,
        base: Color,
        runs: &[(Rect, Color)],
    ) -> Result<(), DrawError> {
        if runs.is_empty() {
            return self.layout.paint(p, origin, viewport, base);
        }
        let left = viewport.x();
        let right = left + viewport.width();
        let mut top = viewport.y();
        let mut draw = |x: f32, y: f32, end: f32, bottom: f32, color| -> Result<(), DrawError> {
            if end > x && bottom > y {
                let clip = Rect::new(x, y, end - x, bottom - y)?;
                self.layout.paint(p, origin, clip, color)?;
            }
            Ok(())
        };
        for line in runs.chunk_by(|a, b| a.0.y() == b.0.y() && a.0.height() == b.0.height()) {
            let first = line[0].0;
            let y = first.y().max(top);
            let bottom = first.y() + first.height();
            draw(left, top, right, y, base)?;
            let mut x = left;
            for &(rect, color) in line {
                draw(x, y, rect.x(), bottom, base)?;
                let end = rect.x() + rect.width();
                draw(x.max(rect.x()), y, end, bottom, color)?;
                x = x.max(end);
            }
            draw(x, y, right, bottom, base)?;
            top = top.max(bottom);
        }
        draw(left, top, right, viewport.y() + viewport.height(), base)
    }
}

/// Paints a horizontal decoration rule, falling back to [`Painter::fill_rect`]
/// when the fragment is narrower than its stroke thickness so
/// [`Painter::fill_line`] never treats the horizontal span as line thickness.
fn paint_horizontal_rule(p: &mut Painter, rect: Rect, color: Color) {
    if rect.is_empty() {
        return;
    }
    if rect.width() < rect.height() {
        p.fill_rect(rect, color);
    } else {
        p.fill_line(rect, color);
    }
}

#[cfg(test)]
mod tests {
    use super::paint_horizontal_rule;
    use pert_ui::{
        Color, Component, DrawCommand, DrawError, Element, Painter, Rect, Runtime, RuntimeError,
        UpdateContext, Viewport,
    };

    struct NarrowRule;
    impl Component for NarrowRule {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
            let red = Color::from_srgb8(220, 40, 40, 255);
            paint_horizontal_rule(p, Rect::new(4.0, 10.0, 0.4, 1.0)?, red);
            paint_horizontal_rule(p, Rect::new(4.0, 14.0, 12.0, 1.0)?, red);
            Ok(())
        }
    }

    #[test]
    fn horizontal_rule_guards_short_fragments_against_wrong_axis_snapping() {
        let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
        ui.set_viewport(Viewport::new(64.0, 32.0, 1.0).unwrap())
            .unwrap();
        ui.mount_tree(Element::new("rule", NarrowRule)).unwrap();
        ui.flush(std::time::Duration::ZERO).unwrap();
        let scene = ui.paint().unwrap();
        let red = Color::from_srgb8(220, 40, 40, 255);
        let rects: Vec<Rect> = scene
            .commands()
            .iter()
            .filter_map(|cmd| match cmd {
                DrawCommand::FillRect { rect, color } if *color == red => Some(*rect),
                _ => None,
            })
            .collect();
        assert_eq!(rects.len(), 2);
        assert!(
            rects[0].width() < rects[0].height(),
            "short fragment must keep width < height: {:?}",
            rects[0]
        );
        assert!(
            rects[1].width() > rects[1].height(),
            "ordinary horizontal rule stays wider than tall: {:?}",
            rects[1]
        );
    }
}
