//! Snapshot geometry shared with custom components.
use super::*;

/// A UI-thread viewport for a custom component over a fixed snapshot.
/// The owner schedules layout after changing the selection or scroll offset
/// and uses [`Self::replace_selection`] for local edits. Preparation is
/// limited to the viewport, overscan and the requested caret. Heights for
/// unseen paragraphs are estimates. The component owns events and editing.
///
/// ```
/// use pert_ui::{ArrangeContext, Component, Constraints, DrawError, Element,
///     MeasureContext, Painter, Runtime, RuntimeError, Size, UpdateContext, Viewport};
/// use pert_ui_extras::document::{DocumentLayout, TextDocument};
/// struct Excerpt(DocumentLayout);
/// impl Component for Excerpt {
///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
///     fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
///         Ok(Size::new(240., 100.)?)
///     }
///     fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
///         self.0.arrange(cx.measurement(), size)
///     }
///     fn paint(&self, p: &mut Painter) -> Result<(), DrawError> { self.0.paint(p) }
/// }
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
/// ui.set_viewport(Viewport::new(240., 100., 1.)?)?;
/// let mut excerpt = DocumentLayout::new(TextDocument::new("one\ntwo")?);
/// excerpt.select(1, 5)?;
/// assert_eq!(excerpt.selection().range(), 1..5);
/// ui.mount_tree(Element::new("excerpt", Excerpt(excerpt)))?;
/// ui.flush(std::time::Duration::ZERO)?;
/// ui.paint()?;
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[must_use]
pub struct DocumentLayout(Control);

impl fmt::Debug for DocumentLayout {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DocumentLayout")
            .field("selection", &self.selection())
            .finish_non_exhaustive()
    }
}
impl DocumentLayout {
    /// Starts at the beginning, with wrapped monospace text.
    pub fn new(document: TextDocument) -> Self {
        let mut c = Control::new(DocumentSource::Fixed(document.clone()));
        c.doc = Some(document);
        Self(c)
    }
    /// Replaces the selected bytes, retains unaffected cached heights and
    /// requests a caret reveal on the next arrangement. Returns the new
    /// snapshot and change for the owner to publish. The layout itself has
    /// no signal, callback or undo history. A matching replacement only
    /// collapses the selection. Schedule layout after success.
    ///
    /// # Errors
    /// Propagates [`TextDocument::replace`] errors without changing the layout.
    pub fn replace_selection(
        &mut self,
        text: &str,
    ) -> Result<(TextDocument, Option<TextChange>), super::super::TextDocumentError> {
        let DocumentSource::Fixed(doc) = &mut self.0.source else {
            unreachable!("layout has a fixed source")
        };
        let range = self.0.selection.edit_range();
        let (next, change) = doc.replace(range.clone(), text)?;
        if let Some(c) = &change {
            let (i, n) = extent(doc, &c.removed);
            self.0
                .view
                .get_mut()
                .heights
                .splice(i, n, extent(&next, &c.inserted).1);
            // They show the replaced text.
            self.0.view.get_mut().rows.clear();
        }
        self.0.selection = Selection::after_edit(&next, range.start + text.len());
        self.0.preferred_x = None;
        self.0.view.get_mut().reveal = true;
        self.0.doc = Some(next.clone());
        *doc = next.clone();
        Ok((next, change))
    }
    /// Sets the typography used during preparation.
    pub fn style(mut self, style: TextStyle) -> Self {
        self.0.style = style;
        self
    }
    /// Sets whether paragraphs wrap at the available width.
    pub fn wrap(mut self, wrap: bool) -> Self {
        self.0.wrap = wrap;
        self
    }
    /// Shows line numbers as [`Document::line_numbers`] does. Local points
    /// and rectangles then include the margin.
    pub fn line_numbers(mut self, show: bool) -> Self {
        self.0.line_numbers = show;
        self
    }
    /// Fills the focus's visual line as [`Document::highlight_caret_line`] does.
    pub fn highlight_caret_line(mut self, highlight: bool) -> Self {
        self.0.caret_line = highlight;
        self
    }
    /// Prepares the visible rows for the owner's local size in logical pixels.
    ///
    /// # Errors
    /// Propagates paragraph preparation and geometry errors.
    pub fn arrange(&self, cx: &MeasureContext<'_>, size: Size) -> Result<(), RuntimeError> {
        self.0.arrange(cx, size)
    }
    /// Returns the current directed byte range and focus affinity.
    pub fn selection(&self) -> DocumentSelection {
        self.0.selection
    }
    /// Selects grapheme boundaries and requests focus reveal on the next layout.
    ///
    /// # Errors
    /// Rejects out-of-range offsets and positions inside a grapheme.
    pub fn select(&mut self, anchor: usize, focus: usize) -> Result<(), TextEditError> {
        if let Some(doc) = &self.0.doc {
            check_boundaries(doc, anchor, focus)?;
        }
        self.0.preferred_x = None;
        self.0.selection = Selection {
            anchor,
            focus,
            local: None,
            insertion: None,
        };
        self.0.view.get_mut().reveal = true;
        Ok(())
    }
    /// Places the focus at a local logical point using the last arrangement.
    /// Returns false before any rows have been prepared, also between a
    /// [`Self::replace_selection`] that changed the text and the next arrangement.
    ///
    /// # Errors
    /// Returns a geometry error for an unrepresentable relative point.
    pub fn place(
        &mut self,
        p: Point,
        extension: SelectionExtension,
    ) -> Result<bool, GeometryError> {
        let v = self.0.view.get_mut();
        let Some(row) = v
            .rows
            .iter()
            .find(|r| r.y + r.layout.size().height() > p.y())
            .or_else(|| v.rows.last())
        else {
            return Ok(false);
        };
        let x = if extension == SelectionExtension::Collapse && p.x() < v.gutter {
            0.
        } else {
            p.x() - v.origin_x()
        };
        let hit = row.layout.at_point(Point::new(x, p.y() - row.y)?);
        let at = row.start + hit.focus_byte();
        self.0.preferred_x = None;
        let s = &mut self.0.selection;
        s.focus = at;
        s.local = Some(hit);
        s.insertion = None;
        if extension == SelectionExtension::Collapse {
            s.anchor = at;
        }
        v.reveal = true;
        Ok(true)
    }
    /// Moves from the current focus across soft wraps and LF boundaries.
    /// Invalidates the owner for layout.
    ///
    /// # Errors
    /// Propagates paragraph preparation and geometry errors.
    pub fn move_focus(
        &mut self,
        cx: &EventContext,
        movement: TextMovement,
        extension: SelectionExtension,
    ) -> Result<(), RuntimeError> {
        self.0
            .navigate(cx, movement, extension == SelectionExtension::Extend)
    }
    /// Last arranged caret rectangle in local logical pixels, if prepared.
    /// The rectangle can be in overscan outside the viewport.
    pub fn caret(&self) -> Option<Rect> {
        self.0.view.borrow().caret
    }
    /// Last arranged width for text in logical pixels, excluding the
    /// scrollbar lane and the line number margin.
    pub fn text_width(&self) -> f32 {
        let v = self.0.view.borrow();
        (v.size.width() - v.lane - v.gutter).max(0.)
    }
    /// Last arranged scrollbar thumb for pointer hit testing, if needed.
    ///
    /// # Errors
    /// Returns a geometry error for an unrepresentable thumb.
    pub fn scrollbar_thumb(&self) -> Result<Option<Rect>, GeometryError> {
        self.0.view.borrow().thumb()
    }
    /// Current horizontal offset in logical pixels.
    pub fn horizontal_offset(&self) -> f32 {
        self.0.view.borrow().left
    }
    /// Scrolls right by a signed logical distance, limited by the widest
    /// prepared line. The owner schedules a new arrangement.
    ///
    /// # Errors
    /// Returns [`GeometryError::NonFinite`] for a non-finite delta.
    pub fn scroll_horizontal_by(&mut self, delta: f32) -> Result<(), GeometryError> {
        if !delta.is_finite() {
            return Err(GeometryError::NonFinite);
        }
        let v = self.0.view.get_mut();
        v.left = (v.left + delta).clamp(0., v.horizontal_limit());
        v.reveal = false;
        Ok(())
    }
    /// Last vertical scroll offset in logical pixels.
    pub fn scroll_offset(&self) -> f64 {
        self.0.view.borrow().scroll
    }
    /// Scrolls by logical pixels, positive down. Clamps to the measured and
    /// estimated extent. The owner must schedule another arrangement.
    ///
    /// # Errors
    /// Returns [`GeometryError::NonFinite`] for a non-finite delta.
    pub fn scroll_by(&mut self, delta: f64) -> Result<(), GeometryError> {
        if !delta.is_finite() {
            return Err(GeometryError::NonFinite);
        }
        let v = self.0.view.get_mut();
        v.reveal = false;
        let limit = if v.rows.is_empty() {
            f64::MAX
        } else {
            (v.total - f64::from(v.size.height())).max(0.)
        };
        v.scroll = (v.scroll + delta).clamp(0., limit);
        Ok(())
    }
    /// Draws prepared text, selection and scrollbar. The owner can draw its
    /// own caret using [`Self::caret`].
    ///
    /// # Errors
    /// Propagates painter and geometry errors.
    pub fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        self.0.paint(p)
    }
}

impl DocumentLayout {
    /// Replaces the optional marks drawn by [Self::paint]. Schedule a repaint
    /// after changing them. Only marks matching the current revision appear.
    /// Defaults to None. Uses the same layers as [Document::decorations].
    pub fn set_decorations(&mut self, marks: Option<DocumentDecorations>) {
        self.0.decorations = marks;
    }
}
