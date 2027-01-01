//! Shared document viewport and editor event handling.
use super::{ChangeKind, DocumentRevision, TextChange, TextDocument, heights::Heights};
use pert_ui::*;
use std::num::NonZeroU8;
use std::{cell::RefCell, collections::VecDeque, fmt, ops::Range, rc::Rc};
use unicode_segmentation::UnicodeSegmentation;

type SelectionCallback =
    Box<dyn FnMut(DocumentSelection, &TextDocument, ChangeOrigin) -> Result<(), RuntimeError>>;

/// What an observer of the selection was last told.
type Reported = (DocumentRevision, usize, usize, CaretAffinity);

type Callback = Box<dyn FnMut(&TextChange, &TextDocument) -> Result<(), RuntimeError>>;

/// Read-only document input. A fixed value needs no runtime binding.
#[derive(Clone, Debug)]
pub enum DocumentSource {
    /// A snapshot replaced by redescription.
    Fixed(TextDocument),
    /// A live value observed during update.
    Bound(ReadSignal<TextDocument>),
}
impl From<TextDocument> for DocumentSource {
    fn from(v: TextDocument) -> Self {
        Self::Fixed(v)
    }
}
impl From<ReadSignal<TextDocument>> for DocumentSource {
    fn from(v: ReadSignal<TextDocument>) -> Self {
        Self::Bound(v)
    }
}

/// A scrollable, selectable text document. Use [`Self::view`] for a fixed
/// snapshot or a read signal and [`Self::edit`] for a writable signal.
/// Both modes support pointer selection, Shift navigation, page movement,
/// Select All and copying across paragraph boundaries. The view never
/// requests IME input. Switching constructors at the same key discards
/// local history and composition. Changing sources also resets selection
/// and scroll position.
///
/// Edits replace the selected UTF-8 bytes. Paste and committed input normalize
/// CRLF, CR, NEL and Unicode line and paragraph separators to LF. An edit
/// exceeding the document limits leaves the selection and text intact. Local
/// undo and redo retain at most 100 transitions with an 8 MiB accounting
/// budget. A larger edit clears history. An external replacement resets
/// selection, composition and history. Inspection omits document content.
///
/// ```
/// use pert_ui::{Element,Runtime,Viewport};
/// use pert_ui_extras::document::{Document,TextDocument};
/// let mut ui=Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
/// ui.set_viewport(Viewport::new(400.,200.,1.)?)?;
/// let doc=ui.signal(TextDocument::new("")?);
/// let id=ui.mount_tree(Element::new("editor",Document::edit(doc.clone())))?;
/// ui.flush(std::time::Duration::ZERO)?;
/// ui.focus(&id)?;
/// ui.text_input("Hello")?;
/// assert_eq!(doc.get()?.to_string(),"Hello");
/// # Ok::<(),Box<dyn std::error::Error>>(())
/// ```
#[must_use]
pub struct Document(Control);

impl Document {
    /// Observes the committed selection and its snapshot on the UI thread.
    /// Both reading and editing support this callback. The last builder wins.
    /// After layout settles, reports the initial state and source switches
    /// (`Redescription`), external revisions (`Application`) and user movement
    /// or edits (`User`). Reports the latest state once per settled change of
    /// revision, byte endpoints or focus affinity. Preedit is temporary.
    /// Replacing the callback alone does not replay the current selection.
    /// Errors propagate once without rolling back the selection.
    ///
    /// ```
    /// use pert_ui::{Element, Runtime, Viewport};
    /// use pert_ui_extras::document::{Document, TextDocument};
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
    /// ui.set_viewport(Viewport::new(300., 100., 1.)?)?;
    /// let caret = ui.signal(0);
    /// let output = caret.clone();
    /// let doc = ui.signal(TextDocument::new("")?);
    /// let editor = Document::edit(doc).on_selection_change(move |s, _, _| {
    ///     output.set(s.focus_byte())
    /// });
    /// let id = ui.mount_tree(Element::new("editor", editor))?;
    /// ui.flush(std::time::Duration::ZERO)?;
    /// ui.focus(&id)?;
    /// ui.text_input("hi")?;
    /// ui.flush(std::time::Duration::ZERO)?;
    /// assert_eq!(caret.get()?, 2);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn on_selection_change(
        mut self,
        f: impl FnMut(DocumentSelection, &TextDocument, ChangeOrigin) -> Result<(), RuntimeError>
        + 'static,
    ) -> Self {
        self.0.observer = Some(Box::new(f));
        self
    }

    /// Edits `document` immediately on each accepted user change.
    pub fn edit(document: Signal<TextDocument>) -> Self {
        let mut c = Control::new(DocumentSource::Bound(document.read_only()));
        c.writer = Some(document);
        Self(c)
    }
    /// Restricts writes. Revocation cancels composition and drag.
    /// Permissions compose by AND. Selection and copying remain available.
    pub fn editable(mut self, p: impl Into<Permission>) -> Self {
        self.0.edit = self.0.edit.and(p);
        self
    }
    /// Replaces the user-write callback. Runs on the UI thread after
    /// publication and history updates, including undo and redo. It never
    /// runs on a view or for external replacements. An error
    /// propagates without rolling back or replaying the accepted edit.
    pub fn on_change(
        mut self,
        f: impl FnMut(&TextChange, &TextDocument) -> Result<(), RuntimeError> + 'static,
    ) -> Self {
        self.0.callback = Some(Box::new(f));
        self
    }
}
impl Document {
    /// Displays an owned value or a read-only signal. The `editable`
    /// builder cannot grant write authority to this constructor.
    ///
    /// ```
    /// use pert_ui::{Element, Runtime};
    /// use pert_ui_extras::document::{Document, TextDocument};
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let doc = TextDocument::new("one\ntwo")?;
    /// ui.mount_tree(Element::new("read", Document::view(doc)))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn view(document: impl Into<DocumentSource>) -> Self {
        Self(Control::new(document.into()))
    }
}

mod completion;
pub use completion::{CompletionError, CompletionTrigger, DocumentCompletion, word_completions};
mod decorations;
pub use decorations::{DecorationError, DocumentDecoration, DocumentDecorations};
mod controller;
mod layout;
use DocumentSelection as Selection;
pub use controller::DocumentController;
pub use layout::DocumentLayout;

/// A directed selection in a single document snapshot. Both endpoints
/// are UTF-8 byte offsets, including LF separators. Obtain a selection
/// from [`DocumentLayout`]. The default is a caret at byte zero.
#[derive(Clone, Copy, Default, Debug)]
pub struct DocumentSelection {
    anchor: usize,
    focus: usize,
    local: Option<TextSelection>,
    /// Where the last edit ended, when that is inside the grapheme cluster the
    /// caret rests before: what is typed next belongs there, since a virama or
    /// a joiner binds the character before it to the one after. Cleared by
    /// placing the caret.
    insertion: Option<usize>,
}
impl Selection {
    /// Fixed end of the selection.
    pub fn anchor_byte(self) -> usize {
        self.anchor
    }
    /// Moving end of the selection.
    pub fn focus_byte(self) -> usize {
        self.focus
    }
    /// Side of the focus at an ambiguous visual stop.
    pub fn affinity(self) -> CaretAffinity {
        self.local
            .map_or(CaretAffinity::Downstream, |s| s.affinity())
    }
    /// Ordered, half-open range for copying or replacement.
    pub fn range(self) -> Range<usize> {
        self.anchor.min(self.focus)..self.anchor.max(self.focus)
    }
    /// What an edit replaces: the selection, or the place inside a cluster
    /// where the last edit ended.
    fn edit_range(self) -> Range<usize> {
        self.insertion.map_or_else(|| self.range(), |at| at..at)
    }
    /// The caret after an edit of `doc` that ended at `at`.
    fn after_edit(doc: &TextDocument, at: usize) -> Self {
        let caret = snap(doc, at);
        Self {
            insertion: (caret != at).then_some(at),
            ..Self::caret(caret)
        }
    }
    /// Both ends are grapheme boundaries.
    fn between(anchor: usize, focus: usize) -> Self {
        Self {
            anchor,
            focus,
            ..Self::default()
        }
    }
    fn caret(at: usize) -> Self {
        Self::between(at, at)
    }
    fn is_empty(self) -> bool {
        self.anchor == self.focus
    }
    /// Places the focus at `at`, which a paragraph's layout shows as `local`.
    /// The anchor stays when the selection extends and follows otherwise.
    fn focus_on(&mut self, at: usize, local: Option<TextSelection>, extend: bool) {
        *self = Self {
            anchor: if extend { self.anchor } else { at },
            focus: at,
            local,
            insertion: None,
        };
    }
    /// The focus as a caret in its paragraph, whose byte it is at.
    fn caret_in(
        self,
        layout: &ParagraphLayout,
        byte: usize,
    ) -> Result<TextSelection, TextEditError> {
        self.local.map_or_else(|| layout.selection(byte, byte), Ok)
    }
}
struct Row {
    index: usize,
    start: usize,
    len: usize,
    y: f32,
    layout: ParagraphLayout,
    number: Option<ParagraphLayout>,
}
impl Row {
    fn bottom(&self) -> f32 {
        self.y + line_height(&self.layout)
    }
    /// The part of a range of the document that lies in this paragraph.
    fn part_of(&self, range: &Range<usize>) -> Result<TextSelection, RuntimeError> {
        let local = |at: usize| at.saturating_sub(self.start).min(self.len);
        Ok(self
            .layout
            .selection(local(range.start), local(range.end))?)
    }
}
/// What a paragraph takes in the view. Every paragraph moves the next one.
fn line_height(layout: &ParagraphLayout) -> f32 {
    layout.size().height().max(1.)
}
#[derive(Default)]
struct ViewportState {
    rows: Vec<Row>,
    size: Size,
    scroll: f64,
    // The next arrangement shows the end of the document.
    to_end: bool,
    left: f32,
    heights: Heights,
    caret: Option<Rect>,
    reveal: bool,
    // Whether the next reveal also brings the selection's anchor into view.
    reveal_anchor: bool,
    // Width of the filled line number margin, zero without one.
    margin: f32,
    // Left edge of the text viewport: the margin and a gap beside it.
    gutter: f32,
    // Space on either side of the numbers and between the margin and the text.
    number_gap: f32,
    width: Option<f32>,
    style: Option<TextStyle>,
    font: Option<FontFamilyId>,
    total: f64,
    lane: f32,
    bar: f32,
    min_thumb: f32,
    space: f32,
    ime: Option<Rect>,
}
struct Entry {
    before: TextDocument,
    after: TextDocument,
    from: Selection,
    to: Selection,
    change: TextChange,
    bytes: usize,
}
impl Entry {
    /// The state it leads to when redone or undone, and how.
    fn step(&self, redo: bool) -> (TextDocument, Selection, TextChange) {
        let c = self.change.clone();
        if redo {
            let kind = ChangeKind::Redo;
            (self.after.clone(), self.to, TextChange { kind, ..c })
        } else {
            let back = TextChange {
                base: c.result,
                result: c.base,
                removed: c.inserted,
                inserted: c.removed,
                kind: ChangeKind::Undo,
            };
            (self.before.clone(), self.from, back)
        }
    }
}

/// What the width reserved for line numbers depends on.
#[derive(PartialEq)]
struct NumberKey {
    font: FontFamilyId,
    size: f32,
    scale: f64,
    places: usize,
    /// The width of [`DIGIT_PAIRS`], which a font found later changes.
    digits: f32,
}
/// Every digit after every digit.
const DIGIT_PAIRS: &str = "00102030405060708091121314151617181922324252627282933435363738394454647484955657585966768697787988990";
struct Projection {
    doc: TextDocument,
    selection: Selection,
    range: Range<usize>,
    hide: bool,
}
/// Text an input method has not committed yet.
struct Composition {
    /// The view of the committed document, shown again afterwards.
    committed: ViewportState,
    /// The document with the text in place, unless it does not fit there.
    projection: Option<Projection>,
}
/// How much a press selects, and a drag from it extends by.
#[derive(Clone, Copy, PartialEq)]
enum Unit {
    Grapheme,
    Word,
    Line,
}
/// What the held primary button does.
enum Gesture {
    /// Selects text.
    Select {
        /// Where the pointer was last.
        point: Point,
        /// Where the view was scrolled to when the selection last followed it.
        seen: (f64, f32),
        /// What the drag extends by.
        unit: Unit,
        /// The word or line the press selected, which stays selected.
        base: Option<Range<usize>>,
    },
    /// Moves the scroll bar's thumb, held this far below its top.
    Thumb(f32),
}
/// While a drag rests outside the view, it scrolls this often and at most this
/// far at a time, in logical pixels.
const DRAG_SCROLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(16);
const DRAG_SCROLL_STEP: f32 = 48.;
enum DecorationSource {
    Fixed(DocumentDecorations),
    Bound(ReadSignal<Option<DocumentDecorations>>),
}
/// What an update reads for the control.
struct Followed {
    enabled: bool,
    writable: bool,
    doc: TextDocument,
    decorations: Option<DocumentDecorations>,
    /// The range a controller asks to select.
    request: Option<(usize, usize)>,
}
struct Control {
    provider: Option<completion::Provider>,
    completion_limit: Option<NonZeroU8>,
    completion_visible_rows: Option<NonZeroU8>,
    list: RefCell<Option<completion::List>>,
    menu: TextClipboardMenu,
    source: DocumentSource,
    writer: Option<Signal<TextDocument>>,
    decoration_source: Option<DecorationSource>,
    decorations: Option<DocumentDecorations>,
    style: TextStyle,
    wrap: bool,
    line_numbers: bool,
    caret_line: bool,
    controller: Option<DocumentController>,
    // Tells this mount from others that held the same controller.
    owner: Rc<()>,
    enable: Permission,
    edit: Permission,
    enabled: bool,
    writable: bool,
    focused: bool,
    clicks: ClickCounter,
    gesture: Option<Gesture>,
    callback: Option<Callback>,
    observer: Option<SelectionCallback>,
    notifier: Option<Notifier>,
    reported: Option<Reported>,
    origin: ChangeOrigin,
    doc: Option<TextDocument>,
    selection: Selection,
    undo: VecDeque<Entry>,
    redo: Vec<Entry>,
    composition: Option<Composition>,
    cancel_pending: bool,
    dismiss_pending: bool,
    preferred_x: Option<f32>,
    session: Option<u64>,
    view: RefCell<ViewportState>,
    widest_number: RefCell<Option<(NumberKey, [f32; 2])>>,
}

/// The paragraph at `index` as an event handler needs it, laid out within
/// `width`.
fn shaped(
    cx: &EventContext,
    doc: &TextDocument,
    index: usize,
    width: Option<f32>,
    style: TextStyle,
) -> Result<ParagraphLayout, RuntimeError> {
    cx.paragraph(doc.tree.line(index), width, style, direction(doc, index))
}
fn direction(doc: &TextDocument, i: usize) -> ParagraphDirection {
    doc.tree
        .direction(i)
        .unwrap_or(ParagraphDirection::LeftToRight)
}

/// Lays out a document's paragraphs as one arrangement shows them.
struct Paragraphs<'a> {
    cx: &'a MeasureContext<'a>,
    doc: &'a TextDocument,
    wrap: Option<f32>,
    style: TextStyle,
}
impl Paragraphs<'_> {
    fn build(&self, index: usize) -> Result<ParagraphLayout, RuntimeError> {
        let text = self.doc.tree.line(index);
        let direction = direction(self.doc, index);
        self.cx.paragraph(text, self.wrap, self.style, direction)
    }
    /// The paragraph at `index`, whose height replaces the estimate.
    fn measured(
        &self,
        heights: &mut Heights,
        index: usize,
    ) -> Result<ParagraphLayout, RuntimeError> {
        let layout = self.build(index)?;
        heights.set(index, line_height(&layout).into());
        Ok(layout)
    }
    /// Where to scroll to have the top of the paragraph at `index` this far
    /// below the top of the view. That can land below many unmeasured wrapped
    /// paragraphs, so those that fill the distance are measured, backwards.
    fn anchored(
        &self,
        heights: &mut Heights,
        index: usize,
        offset: f64,
    ) -> Result<f64, RuntimeError> {
        let mut needed = offset;
        let mut i = index;
        while needed > 0. && i > 0 {
            i -= 1;
            let layout = self.measured(heights, i)?;
            needed -= f64::from(line_height(&layout));
        }
        Ok(heights.top(index) - offset)
    }
}

/// A visual line that keeps its place on the screen in a reflow.
struct Anchor {
    index: usize,
    /// A byte of the paragraph that lies on the line.
    byte: usize,
    y: f32,
}

impl Control {
    fn new(source: DocumentSource) -> Self {
        Self {
            menu: TextClipboardMenu::default(),
            source,
            writer: None,
            decoration_source: None,
            decorations: None,
            style: TextStyle::Monospace,
            wrap: true,
            line_numbers: false,
            caret_line: false,
            controller: None,
            owner: Rc::default(),
            enable: Permission::allowed(),
            edit: Permission::allowed(),
            enabled: true,
            writable: false,
            focused: false,
            clicks: ClickCounter::default(),
            gesture: None,
            provider: None,
            completion_limit: None,
            completion_visible_rows: None,
            list: RefCell::default(),
            callback: None,
            observer: None,
            notifier: None,
            reported: None,
            origin: ChangeOrigin::Redescription,
            doc: None,
            selection: Selection::default(),
            undo: VecDeque::new(),
            redo: Vec::new(),
            composition: None,
            cancel_pending: false,
            dismiss_pending: false,
            preferred_x: None,
            session: Some(1),
            view: RefCell::default(),
            widest_number: RefCell::default(),
        }
    }
    fn stop_input(&mut self, cx: &EventContext) {
        if self.gesture.is_some() {
            cx.release_pointer();
            cx.cancel_timer();
        }
        self.reset();
    }
    fn can_write(&self) -> Result<bool, RuntimeError> {
        let (Some(signal), Some(doc)) = (&self.writer, &self.doc) else {
            return Ok(false);
        };
        Ok(self.writable
            && self.enable.get()?
            && self.edit.get()?
            && signal.get()?.revision == doc.revision)
    }
    fn reset(&mut self) {
        *self.list.get_mut() = None;
        self.gesture = None;
        self.clicks.reset();
        if let Some(composition) = self.composition.take() {
            self.session = self.session.and_then(|n| n.checked_add(1));
            *self.view.get_mut() = composition.committed;
        }
    }
    fn end_composition(&mut self, cx: &EventContext) {
        if self.composition.is_some() {
            self.stop_input(cx);
            cx.invalidate(Invalidation::Layout);
        }
    }
    fn projection(&self) -> Option<&Projection> {
        self.composition.as_ref()?.projection.as_ref()
    }
    /// Ends everything the person has started: a drag, a composition and what
    /// is open.
    fn cancel_started(&mut self, cx: &mut UpdateContext) {
        if self.menu.visible() {
            self.dismiss_pending = true;
            cx.notifier().request();
        }
        if self.gesture.is_some() {
            cx.cancel_timer();
            cx.cancel_input();
        }
        self.reset();
    }
    fn changes_to(&self, doc: &TextDocument) -> bool {
        let shown = self.doc.as_ref();
        shown.is_none_or(|old| old.revision != doc.revision)
    }
    /// What the document follows, read in one go.
    fn follows(&self, cx: &mut UpdateContext) -> Result<Followed, RuntimeError> {
        let enabled = self.enable.read(cx)?;
        let writable = enabled && self.writer.is_some() && self.edit.read(cx)?;
        let doc = match &self.source {
            DocumentSource::Fixed(doc) => doc.clone(),
            DocumentSource::Bound(s) => cx.read(s)?,
        };
        let decorations = match &self.decoration_source {
            Some(DecorationSource::Fixed(marks)) => Some(marks.clone()),
            Some(DecorationSource::Bound(marks)) => cx.read_paint(marks)?,
            None => None,
        };
        let request = match &self.controller {
            Some(controller) => controller.receive(cx, &self.owner, &self.source, &doc)?,
            None => None,
        };
        Ok(Followed {
            enabled,
            writable,
            doc,
            decorations,
            request,
        })
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.menu.update(cx)?;
        self.notifier = self.observer.as_ref().map(|_| cx.notifier());
        let followed = self.follows(cx);
        // Nothing started goes on with something that cannot be read.
        let ends = std::mem::take(&mut self.cancel_pending)
            || followed.as_ref().map_or(true, |next| {
                self.changes_to(&next.doc)
                    || next.request.is_some()
                    || (!next.enabled && self.enabled)
                    || (!next.writable && self.writable)
            });
        if ends {
            self.cancel_started(cx);
        }
        let Followed {
            enabled,
            writable,
            doc,
            decorations,
            request,
        } = followed?;
        self.decorations = decorations;
        if self.changes_to(&doc) {
            self.origin = if self.doc.is_some() {
                ChangeOrigin::Application
            } else {
                ChangeOrigin::Redescription
            };
            self.reported = None;
            self.preferred_x = None;
            self.selection = Selection::default();
            self.undo.clear();
            self.redo.clear();
            self.view = RefCell::default();
            self.doc = Some(doc)
        }
        if let Some((anchor, focus)) = request {
            self.preferred_x = None;
            self.selection = Selection::between(anchor, focus);
            let v = self.view.get_mut();
            v.reveal = true;
            v.reveal_anchor = true;
            // An unchanged selection is not reported, so its origin must not
            // be left for the next user movement.
            if self.selection_state() != self.reported {
                self.origin = ChangeOrigin::Application;
            }
        }
        self.enabled = enabled;
        self.writable = writable;
        self.focused = cx.focused();
        Ok(())
    }
    fn shown(&self) -> Option<(&TextDocument, Selection)> {
        if let Some(p) = self.projection() {
            Some((&p.doc, p.selection))
        } else {
            Some((self.doc.as_ref()?, self.selection))
        }
    }
    /// Text of the view's own, such as a line number.
    fn plain(&self, cx: &MeasureContext<'_>, text: &str) -> Result<ParagraphLayout, RuntimeError> {
        cx.paragraph(text, None, self.style, ParagraphDirection::LeftToRight)
    }
    /// Advance of the widest number with this many digits, and how far a
    /// digit's ink can pass its advance. Digits can differ in width
    /// and kern against their neighbors, so every pair is measured, once for
    /// each font, size and scale. Kerning that tightens a pair is left out: a
    /// font may apply it to every other pair only.
    fn widest_number(
        &self,
        cx: &MeasureContext<'_>,
        places: usize,
    ) -> Result<[f32; 2], RuntimeError> {
        let width = |number: u8, places: usize| -> Result<f32, RuntimeError> {
            let layout = self.plain(cx, &format!("{number:0places$}"))?;
            Ok(layout.size().width())
        };
        // Prepared each time, from the text cache: a text whose font search is
        // unfinished has to be asked for again.
        let digits = self.plain(cx, DIGIT_PAIRS)?.size().width();
        let key = NumberKey {
            font: cx.font(self.style)?,
            size: cx.metric(self.style.metric()),
            scale: cx.raster_scale(),
            places,
            digits,
        };
        if let Some((old, width)) = &*self.widest_number.borrow()
            && *old == key
        {
            return Ok(*width);
        }
        let mut single = [0_f32; 10];
        let mut overhang = 0_f32;
        for (digit, single) in (0..).zip(&mut single) {
            *single = width(digit, 1)?;
            let painted = cx.text(&digit.to_string(), None, self.style)?.size();
            overhang = overhang.max(painted.width() - *single);
        }
        // The most a digit adds after each possible predecessor.
        let mut added = [[0_f32; 10]; 10];
        for (pair, added) in (0..).zip(added.as_flattened_mut()) {
            let [before, digit] = [pair / 10, pair % 10].map(|d| single[usize::from(d)]);
            *added = (width(pair, 2)? - before).max(digit);
        }
        // The widest number so far that ends in each digit.
        let mut ending = single;
        for _ in 1..places {
            ending = std::array::from_fn(|digit| {
                ending
                    .iter()
                    .zip(&added)
                    .map(|(before, added)| before + added[digit])
                    .fold(0., f32::max)
            });
        }
        let widest = [ending.into_iter().fold(0., f32::max), overhang];
        *self.widest_number.borrow_mut() = Some((key, widest));
        Ok(widest)
    }
    /// The widths of the line number margin, of the margin with the gap beside
    /// it, and of the gap around the numbers. All zero without a margin.
    fn margin(
        &self,
        cx: &MeasureContext<'_>,
        doc: &TextDocument,
        available: f32,
    ) -> Result<(f32, f32, f32), RuntimeError> {
        if !self.line_numbers {
            return Ok((0., 0., 0.));
        }
        // Three digits at least keep the margin still while a short document
        // grows.
        let places = doc.paragraph_count().to_string().len().max(3);
        let [widest, overhang] = self.widest_number(cx, places)?;
        let gap = cx.metric(MetricRole::ItemGap);
        let room = available.max(0.) * 0.5;
        // A cut number would read as another one. The gaps give way first, as
        // far as the ink allows, and numbers that still do not fit are not
        // shown.
        if widest + 3. * overhang > room {
            return Ok((0., 0., 0.));
        }
        let gap = gap.min((room - widest) / 3.).max(overhang);
        Ok((widest + 2. * gap, widest + 3. * gap, gap))
    }
    fn arrange(&self, cx: &MeasureContext<'_>, size: Size) -> Result<(), RuntimeError> {
        let Some((doc, selection)) = self.shown() else {
            return Ok(());
        };
        let mut state = self.view.borrow_mut();
        let v = &mut *state;
        let old_space = v.space;
        let old_room = v.text_width();
        v.lane = cx.metric(MetricRole::ScrollbarLane);
        v.bar = cx.metric(MetricRole::ScrollbarThumb);
        v.min_thumb = cx.metric(MetricRole::ScrollbarMinimumThumb);
        v.space = self.plain(cx, " ")?.size().width();
        (v.margin, v.gutter, v.number_gap) = self.margin(cx, doc, size.width() - v.lane)?;
        let width = (size.width() - v.lane - v.gutter).max(1.);
        let wrap = self.wrap.then_some(width);
        let unit = cx
            .paragraph("", wrap, self.style, ParagraphDirection::LeftToRight)?
            .size()
            .height()
            .max(1.);
        // Two fonts can share the line height and the space width and still
        // wrap differently, so the font is compared by identity.
        let font = Some(cx.font(self.style)?);
        let reflow = wrap != v.width
            || v.heights.estimate != f64::from(unit)
            || v.space != old_space
            || v.style != Some(self.style)
            || v.font != font;
        if wrap.is_some() && v.width.is_none() {
            v.left = 0.;
        }
        v.style = Some(self.style);
        v.font = font;
        let paragraphs = Paragraphs {
            cx,
            doc,
            wrap,
            style: self.style,
        };
        if reflow {
            v.reflow(&paragraphs, selection.focus, unit)?;
        }
        v.size = size;
        v.rows.clear();
        v.caret = None;
        let selection = if self.composition.is_some() && self.projection().is_none() {
            Selection::caret(selection.range().start)
        } else {
            selection
        };
        let revealed = v.reveal;
        let to_end = std::mem::take(&mut v.to_end) && !revealed;
        if revealed {
            let composed_at = self
                .composition
                .as_ref()
                .and_then(|composition| composition.committed.caret)
                .map(|caret| caret.y())
                .filter(|y| (0. ..size.height()).contains(y));
            v.show_selection(&paragraphs, selection, composed_at)?;
            v.reveal = false;
        }
        v.fill_view(&paragraphs, to_end)?;
        let caret_above = self.build_rows(v, &paragraphs, selection, unit)?;
        // A wider view can show more of the line than the old offset did.
        if !self.wrap && !revealed && width > old_room {
            let left = v.left.min(v.horizontal_limit());
            if let Some(caret) = &mut v.caret {
                *caret = caret.offset(v.left - left, 0.)?;
            }
            v.left = left;
        }
        v.ime = Some(v.input_rect(caret_above, unit)?);
        let mut suggestions = self.list.borrow_mut();
        if let Some(list) = suggestions.as_mut()
            && !list.arrange(cx, v, self.style)?
        {
            *suggestions = None;
        }
        Ok(())
    }
    /// Lays out the paragraphs in view and half a view on either side, and
    /// finds the caret among them. Returns whether the caret is above them.
    fn build_rows(
        &self,
        v: &mut ViewportState,
        paragraphs: &Paragraphs<'_>,
        selection: Selection,
        unit: f32,
    ) -> Result<bool, RuntimeError> {
        let doc = paragraphs.doc;
        let (focus, byte) = doc.tree.locate(selection.focus);
        let count = doc.paragraph_count();
        let pad = v.size.height() * 0.5 + 2. * unit;
        let mut first = v.heights.at(v.scroll, count);
        let mut y = (v.heights.top(first) - v.scroll) as f32;
        let mut above = Vec::new();
        while first > 0 && y > -pad {
            first -= 1;
            let layout = paragraphs.build(first)?;
            y -= line_height(&layout);
            above.push(layout);
        }
        let top = y;
        for i in first..count {
            if y >= v.size.height() + pad {
                break;
            }
            let layout = match above.pop() {
                Some(layout) => layout,
                None => paragraphs.build(i)?,
            };
            let height = line_height(&layout);
            v.heights.set(i, height.into());
            if i == focus {
                let caret = selection.caret_in(&layout, byte)?;
                // Hanging spaces on a wrapped RTL line can extend left of
                // the paragraph. Pin before scrolling so an ordinary scroll
                // can still move the caret out of view.
                let [x, top, w, h] = layout.caret(caret)?.values();
                let x = if self.wrap { x.max(0.) } else { x };
                v.caret = Some(Rect::new(v.origin_x() + x, y + top, w, h)?);
            }
            let number = if v.gutter > 0. {
                Some(self.plain(paragraphs.cx, &(i + 1).to_string())?)
            } else {
                None
            };
            v.rows.push(Row {
                number,
                index: i,
                start: doc.tree.start(i),
                len: doc.tree.line(i).len(),
                y,
                layout,
            });
            y += height;
        }
        v.total = v.heights.top(count);
        v.scroll = (v.heights.top(first) - f64::from(top)).max(0.);
        Ok(focus < first)
    }

    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let Some((doc, selection)) = self.shown() else {
            return Ok(());
        };
        let v = &*self.view.borrow();
        let marks = self
            .decorations
            .as_ref()
            .filter(|batch| self.composition.is_none() && batch.matches(doc));
        let margin = Rect::new(0., 0., v.margin, v.size.height())?;
        if v.margin > 0. {
            p.with_part(PaintPart::Frame, |p| {
                p.fill_rect(margin, p.color(ColorRole::SurfaceContainer));
            });
        }
        self.paint_lines(p, v, marks)?;
        if v.margin > 0. {
            p.with_clip(margin, |p| self.paint_numbers(p, v, margin, marks))?;
        }
        let viewport = Rect::new(v.gutter, 0., v.text_width().max(0.), v.size.height())?;
        p.with_clip(viewport, |p| -> Result<(), DrawError> {
            for row in &v.rows {
                self.paint_row(p, v, row, viewport, (doc, selection), marks)?;
            }
            if self.focused
                && self.writable
                && self.projection().is_none_or(|p| !p.hide)
                && let Some(caret) = v.caret
            {
                p.fill_rect(caret, p.color(ColorRole::OnSurface));
            }
            Ok(())
        })?;
        if self.enabled
            && let Some(rect) = v.thumb()?
        {
            let role = if matches!(self.gesture, Some(Gesture::Thumb(_))) {
                ColorRole::ScrollbarThumbHover
            } else {
                ColorRole::ScrollbarThumb
            };
            p.with_part(PaintPart::Handle, |p| p.fill_rect(rect, p.color(role)));
        }
        if let Some(list) = self.list.borrow().as_ref() {
            list.paint(p)?;
        }
        Ok(())
    }
    /// What lies behind whole lines, margin included: the decorations'
    /// backgrounds and the highlight of the caret's line.
    fn paint_lines(
        &self,
        p: &mut Painter,
        v: &ViewportState,
        marks: Option<&DocumentDecorations>,
    ) -> Result<(), DrawError> {
        let right = v.content_right().max(0.);
        let area = Rect::new(0., 0., right, v.size.height())?;
        if let Some(marks) = marks {
            for row in &v.rows {
                let Some(role) = marks.line_background(row.index) else {
                    continue;
                };
                let band = Rect::new(0., row.y, right, line_height(&row.layout))?;
                let band = band.intersection(area);
                if !band.is_empty() {
                    p.fill_rect(band, p.color(role));
                }
            }
        }
        if self.caret_line
            && let Some(caret) = v.caret
        {
            let line = Rect::new(0., caret.y(), right, caret.height())?;
            p.fill_rect(line.intersection(area), p.color(ColorRole::SurfaceHover));
        }
        Ok(())
    }
    /// The line numbers, with the decorations' stripes at the margin's edge.
    fn paint_numbers(
        &self,
        p: &mut Painter,
        v: &ViewportState,
        margin: Rect,
        marks: Option<&DocumentDecorations>,
    ) -> Result<(), DrawError> {
        let ink = p.color(ColorRole::Muted);
        let overhang = self
            .widest_number
            .borrow()
            .as_ref()
            .map_or(0., |(_, [_, overhang])| *overhang);
        for row in &v.rows {
            let Some(number) = &row.number else {
                continue;
            };
            let x = (v.margin - v.number_gap - number.size().width()).max(0.);
            if let Some(role) = marks.and_then(|m| m.gutter(row.index)) {
                let width = (x - overhang).clamp(0., 3.);
                let stripe = Rect::new(0., row.y, width, number.size().height())?;
                let stripe = stripe.intersection(margin);
                if !stripe.is_empty() {
                    p.fill_rect(stripe, p.color(role));
                }
            }
            number.paint(p, Point::new(x, row.y)?, margin, ink)?;
        }
        Ok(())
    }
    /// A paragraph's text with its part of the selection behind it and, while
    /// composing, a line under what is not committed.
    fn paint_row(
        &self,
        p: &mut Painter,
        v: &ViewportState,
        row: &Row,
        viewport: Rect,
        (doc, selection): (&TextDocument, Selection),
        marks: Option<&DocumentDecorations>,
    ) -> Result<(), DrawError> {
        let origin = Point::new(v.origin_x(), row.y)?;
        let range = selection.range();
        let selected = row.part_of(&range)?;
        let mut boxes = if selected.byte_range().is_empty() {
            Vec::new()
        } else {
            row.layout.rectangles(selected)?
        };
        let end = row.start + row.len;
        if range.start <= end && range.end > end {
            // The selected separator, as a space after the text.
            let caret = row.layout.selection(row.len, row.len);
            let caret = row.layout.caret(caret.map_err(RuntimeError::from)?)?;
            let x = if direction(doc, row.index) == ParagraphDirection::RightToLeft {
                caret.x() - v.space
            } else {
                caret.x()
            };
            boxes.push(Rect::new(x, caret.y(), v.space, caret.height())?);
        }
        let highlight = p.color(ColorRole::TextSelection);
        for rect in &boxes {
            p.fill_rect(rect.offset(origin.x(), origin.y())?, highlight);
        }
        row.paint_text(p, origin, viewport, marks, selected.byte_range())?;
        if let Some(projection) = self.projection() {
            let ink = p.color(ColorRole::OnSurface);
            for rect in row.layout.rectangles(row.part_of(&projection.range)?)? {
                let x = rect.x() + origin.x();
                let y = origin.y() + rect.y() + rect.height() - 1.;
                p.fill_rect(Rect::new(x, y, rect.width(), 1.)?, ink);
            }
        }
        Ok(())
    }
}
impl ViewportState {
    /// The visual line to keep in place: the one with the caret, which is at
    /// `byte` of the paragraph at `focus`, or the first one in view when the
    /// caret is out of sight, since that must not pull the view back.
    fn anchor(&self, focus: usize, byte: usize) -> Result<Option<Anchor>, RuntimeError> {
        if self.reveal || self.heights.estimate == 0. {
            return Ok(None);
        }
        let in_view = |c: &Rect| c.y() < self.size.height() && c.y() + c.height() > 0.;
        if let Some(caret) = self.caret.filter(in_view) {
            return Ok(Some(Anchor {
                index: focus,
                byte,
                y: caret.y(),
            }));
        }
        let Some(row) = self.rows.iter().find(|r| r.bottom() > 0.) else {
            return Ok(None);
        };
        let hit = row
            .layout
            .at_point(Point::new(self.left, (-row.y).max(0.))?);
        let start = row
            .layout
            .moved(hit, TextMovement::LineStart, SelectionExtension::Collapse);
        Ok(Some(Anchor {
            index: row.index,
            byte: start.focus_byte(),
            y: row.y + row.layout.caret(start)?.y(),
        }))
    }
    /// Forgets the measured heights, which another width, style or font
    /// changes, and scrolls to keep the anchor in place.
    fn reflow(
        &mut self,
        paragraphs: &Paragraphs<'_>,
        focus: usize,
        unit: f32,
    ) -> Result<(), RuntimeError> {
        let (index, byte) = paragraphs.doc.tree.locate(focus);
        let anchor = self.anchor(index, byte)?;
        self.heights = Heights::default();
        self.heights.estimate = unit.into();
        self.width = paragraphs.wrap;
        if let Some(Anchor { index, byte, y }) = anchor {
            let layout = paragraphs.measured(&mut self.heights, index)?;
            let caret = layout.caret(layout.at_byte(byte, CaretAffinity::Downstream)?)?;
            let offset = f64::from(y - caret.y());
            self.scroll = paragraphs.anchored(&mut self.heights, index, offset)?;
        }
        Ok(())
    }
    /// Scrolls to the selection's focus and, if that is asked for and both fit,
    /// its anchor. `composed_at` is where the caret was when a composition
    /// began, which keeps its line there.
    fn show_selection(
        &mut self,
        paragraphs: &Paragraphs<'_>,
        selection: Selection,
        composed_at: Option<f32>,
    ) -> Result<(), RuntimeError> {
        if std::mem::take(&mut self.reveal_anchor) && !selection.is_empty() {
            self.measure_selected(paragraphs, selection)?;
            let anchor = Selection::caret(selection.anchor);
            self.show_focus(paragraphs, anchor, composed_at)?;
        }
        // The focus comes last and wins if both ends do not fit.
        self.show_focus(paragraphs, selection, composed_at)
    }
    /// Measures what lies between the ends of the selection: estimates there
    /// could place the focus in view when it is not. Stops once the ends cannot
    /// both fit.
    fn measure_selected(
        &mut self,
        paragraphs: &Paragraphs<'_>,
        selection: Selection,
    ) -> Result<(), RuntimeError> {
        let range = selection.range();
        let first = paragraphs.doc.tree.locate(range.start).0;
        let last = paragraphs.doc.tree.locate(range.end).0;
        let mut between = 0.;
        for i in first..=last {
            let layout = paragraphs.measured(&mut self.heights, i)?;
            // An end may contribute as little as one visual line.
            if i != first && i != last {
                between += f64::from(line_height(&layout));
            }
            if between > f64::from(self.size.height()) {
                break;
            }
        }
        Ok(())
    }
    fn show_focus(
        &mut self,
        paragraphs: &Paragraphs<'_>,
        selection: Selection,
        composed_at: Option<f32>,
    ) -> Result<(), RuntimeError> {
        let height = f64::from(self.size.height());
        let width = self.text_width().max(1.);
        let (index, byte) = paragraphs.doc.tree.locate(selection.focus);
        let layout = paragraphs.measured(&mut self.heights, index)?;
        let caret = layout.caret(selection.caret_in(&layout, byte)?)?;
        if let Some(y) = composed_at {
            let offset = f64::from(y - caret.y());
            let scroll = paragraphs.anchored(&mut self.heights, index, offset)?;
            self.scroll = scroll.max(0.);
        }
        let y = self.heights.top(index) + f64::from(caret.y());
        let bottom = y + f64::from(caret.height());
        if bottom > self.scroll + height {
            let offset = height - f64::from(caret.y() + caret.height());
            self.scroll = paragraphs.anchored(&mut self.heights, index, offset)?;
        } else {
            self.scroll = self.scroll.min(y);
        }
        self.left = self.left.min(caret.x()).max(caret.x() + 1. - width).max(0.);
        Ok(())
    }
    /// Keeps the scroll offset within the document, or moves it `to_end`.
    ///
    /// Estimates are one visual line each, so they can place the end of the
    /// document too high and pull the view up. Before the limit applies, the
    /// rows that fill the view are measured, and at the real end the last rows,
    /// so that the view ends exactly there.
    fn fill_view(&mut self, paragraphs: &Paragraphs<'_>, to_end: bool) -> Result<(), RuntimeError> {
        let count = paragraphs.doc.paragraph_count();
        let height = f64::from(self.size.height());
        self.scroll = self.scroll.max(0.);
        if !to_end && self.scroll + height > self.heights.top(count) {
            let mut i = self.heights.at(self.scroll, count);
            while i < count && self.heights.top(i) < self.scroll + height {
                let _measured = paragraphs.measured(&mut self.heights, i)?;
                i += 1;
            }
        }
        if to_end || self.scroll + height > self.heights.top(count) {
            let scroll = paragraphs.anchored(&mut self.heights, count, height)?;
            self.scroll = scroll.max(0.);
        }
        Ok(())
    }
    /// Where the input method's window opens: at the caret or, without one in
    /// sight, at the edge it lies beyond.
    fn input_rect(&self, caret_above: bool, unit: f32) -> Result<Rect, GeometryError> {
        let width = self.text_width().max(1.);
        let height = self.size.height();
        let caret = match self.caret {
            Some(caret) => caret,
            None => {
                let y = if caret_above { 0. } else { height };
                Rect::new(self.gutter, y, 1., unit)?
            }
        };
        let (w, h) = (caret.width().min(width), caret.height().min(height));
        Rect::new(
            caret.x().clamp(self.gutter, self.gutter + width - w),
            caret.y().clamp(0., height - h),
            w,
            h,
        )
    }
    /// Where the scroll bar's lane begins.
    fn content_right(&self) -> f32 {
        self.size.width() - self.lane
    }
    /// Local x of the text's left edge, beside the margin and scrolled.
    fn origin_x(&self) -> f32 {
        self.gutter - self.left
    }
    /// Room for text beside the margin and the scroll bar. Negative where they
    /// leave none.
    fn text_width(&self) -> f32 {
        self.content_right() - self.gutter
    }
    fn horizontal_limit(&self) -> f32 {
        let widths = self.rows.iter().map(|r| r.layout.size().width());
        (widths.fold(0., f32::max) - self.text_width()).max(0.)
    }
    fn vertical_limit(&self) -> f64 {
        (self.total - f64::from(self.size.height())).max(0.)
    }
    /// The row at `y`, or the last one above it.
    fn row_at(&self, y: f32) -> Option<&Row> {
        let below = self.rows.iter().find(|r| r.bottom() > y);
        below.or_else(|| self.rows.last())
    }
    /// The text's x under a press at `x`. One in the margin is at the text's
    /// left edge, not in what is scrolled behind the margin.
    fn pressed_x(&self, x: f32) -> f32 {
        if x < self.gutter {
            0.
        } else {
            x - self.origin_x()
        }
    }
    /// How far `p` is outside the text, along each direction that scrolls.
    fn overshoot(&self, p: Point, wrap: bool) -> [f32; 2] {
        let right = self.content_right().max(0.);
        let across = p.x() - p.x().clamp(self.gutter.min(right), right);
        let along = p.y() - p.y().clamp(0., self.size.height());
        [if wrap { 0. } else { across }, along]
    }
    /// How far the view is scrolled along and across the text.
    fn offset(&self) -> (f64, f32) {
        (self.scroll, self.left)
    }
    /// Scrolls as far as there is anything to show. Whether that moved the view.
    fn scroll_by(&mut self, across: f32, along: f32) -> bool {
        let old = self.offset();
        self.to_end = false;
        self.scroll = (self.scroll + f64::from(along)).clamp(0., self.vertical_limit());
        self.left = (self.left + across).clamp(0., self.horizontal_limit());
        old != self.offset()
    }
    /// Keeps the measured heights of what `change` left as it was.
    fn replaced(&mut self, old: &TextDocument, next: &TextDocument, change: &TextChange) {
        let (first, count) = extent(old, &change.removed);
        let (_, inserted) = extent(next, &change.inserted);
        self.heights.splice(first, count, inserted);
    }
    fn thumb(&self) -> Result<Option<Rect>, GeometryError> {
        let h = self.size.height();
        if self.total <= f64::from(h) || h <= 0. {
            return Ok(None);
        }
        let height = (h * h / self.total as f32).max(self.min_thumb).min(h);
        let y = (h - height) * (self.scroll / (self.total - f64::from(h))).clamp(0., 1.) as f32;
        Ok(Some(Rect::new(
            (self.size.width() - (self.lane + self.bar) * 0.5).max(0.),
            y,
            self.bar,
            height,
        )?))
    }
}

fn normalize(raw: &str) -> Option<std::borrow::Cow<'_, str>> {
    if raw.len() > 3 * TextDocument::MAX_BYTES {
        return None;
    }
    if !raw.contains(['\r', '\u{85}', '\u{2028}', '\u{2029}']) {
        return Some(raw.into());
    }
    let mut result = String::with_capacity(raw.len().min(TextDocument::MAX_BYTES));
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\r' {
            chars.next_if_eq(&'\n');
        }
        let c = match c {
            '\r' | '\u{85}' | '\u{2028}' | '\u{2029}' => '\n',
            _ => c,
        };
        if result.len() + c.len_utf8() > TextDocument::MAX_BYTES {
            return None;
        }
        result.push(c);
    }
    Some(result.into())
}
fn adjacent(doc: &TextDocument, at: usize, forward: bool) -> usize {
    let (i, k) = doc.tree.locate(at);
    let s = doc.tree.line(i);
    if forward {
        (at + s[k..].graphemes(true).next().map_or(1, str::len)).min(doc.len())
    } else {
        at.saturating_sub(s[..k].graphemes(true).next_back().map_or(1, str::len))
    }
}
fn snap(doc: &TextDocument, at: usize) -> usize {
    let (i, k) = doc.tree.locate(at);
    let s = doc.tree.line(i);
    if k == s.len() {
        return at;
    }
    doc.tree.start(i)
        + s.grapheme_indices(true)
            .map(|(n, _)| n)
            .take_while(|&n| n <= k)
            .last()
            .unwrap_or(0)
}
/// The end of a selection that an arrow key to the left (`backward`) or right
/// leaves the caret at. `layout` is that of the focus's paragraph.
fn collapsed(
    doc: &TextDocument,
    layout: &ParagraphLayout,
    selection: Selection,
    backward: bool,
) -> Result<usize, RuntimeError> {
    let range = selection.range();
    let (start, a) = doc.tree.locate(range.start);
    let (end, b) = doc.tree.locate(range.end);
    // In right-to-left text the first byte can be the rightmost.
    let reversed = start == end && {
        let a = layout.caret(layout.selection(a, a)?)?;
        let b = layout.caret(layout.selection(b, b)?)?;
        (a.y(), a.x()) > (b.y(), b.x())
    };
    Ok(if backward != reversed {
        range.start
    } else {
        range.end
    })
}
fn check_boundaries(doc: &TextDocument, anchor: usize, focus: usize) -> Result<(), TextEditError> {
    if doc.grapheme_boundary(anchor) && doc.grapheme_boundary(focus) {
        return Ok(());
    }
    Err(TextEditError::InvalidSelection {
        anchor_byte: anchor,
        focus_byte: focus,
    })
}
fn extent(doc: &TextDocument, range: &Range<usize>) -> (usize, usize) {
    let first = doc.tree.locate(range.start).0;
    (first, doc.tree.locate(range.end).0 - first + 1)
}
impl Control {
    /// Leaves whatever input was going on with `to` selected.
    fn settle(&mut self, cx: &EventContext, to: Selection) {
        self.stop_input(cx);
        self.preferred_x = None;
        self.selection = to;
        cx.invalidate(Invalidation::Layout);
    }
    fn accepted(
        &mut self,
        cx: &EventContext,
        doc: TextDocument,
        to: Selection,
        change: TextChange,
    ) -> Result<(), RuntimeError> {
        self.settle(cx, to);
        let v = self.view.get_mut();
        if let Some(old) = &self.doc {
            v.replaced(old, &doc, &change);
        }
        v.reveal = true;
        self.doc = Some(doc.clone());
        if let Some(f) = &mut self.callback {
            f(&change, &doc)?
        }
        Ok(())
    }
    fn publish(
        &self,
        cx: &EventContext,
        next: &TextDocument,
        change: &TextChange,
    ) -> Result<bool, RuntimeError> {
        let Some(signal) = &self.writer else {
            return Ok(false);
        };
        if !self.can_write()? {
            return Ok(false);
        }
        let (first, n) = extent(next, &change.inserted);
        for i in std::iter::once(first).chain((n > 1).then_some(first + n - 1)) {
            let _prepared = shaped(cx, next, i, self.view.borrow().width, self.style)?;
        }
        signal.set_changed(next.clone())
    }
    fn replace(
        &mut self,
        cx: &EventContext,
        range: Range<usize>,
        text: &str,
    ) -> Result<bool, RuntimeError> {
        if !self.can_write()? {
            return Ok(false);
        }
        let Some(doc) = self.doc.as_ref() else {
            return Ok(false);
        };
        let end = range.start + text.len();
        let Ok((next, change)) = doc.replace(range, text) else {
            return Ok(false);
        };
        let to = Selection::after_edit(&next, end);
        self.commit_edit(cx, next, change, to)
    }

    fn commit_edit(
        &mut self,
        cx: &EventContext,
        next: TextDocument,
        change: Option<TextChange>,
        to: Selection,
    ) -> Result<bool, RuntimeError> {
        let Some(doc) = self.doc.as_ref() else {
            return Ok(false);
        };
        let Some(change) = change else {
            self.settle(cx, to);
            self.view.get_mut().reveal = true;
            return Ok(true);
        };
        if !self.publish(cx, &next, &change)? {
            return Ok(false);
        }
        let charge = |d: &TextDocument, r: &Range<usize>| {
            let (i, n) = extent(d, r);
            d.tree.charge(i, i + n - 1)
        };
        let bytes = charge(doc, &change.removed)
            + charge(&next, &change.inserted)
            + size_of::<Entry>() * 4
            + 128;
        self.redo.clear();
        self.undo.push_back(Entry {
            before: doc.clone(),
            after: next.clone(),
            change: change.clone(),
            from: self.selection,
            to,
            bytes,
        });
        while self.undo.len() > 100 || self.undo.iter().map(|e| e.bytes).sum::<usize>() > 8 << 20 {
            self.undo.pop_front();
        }
        self.accepted(cx, next, to, change)?;
        Ok(true)
    }
    fn restore(&mut self, cx: &EventContext, redo: bool) -> Result<(), RuntimeError> {
        let Some(entry) = (if redo {
            self.redo.last()
        } else {
            self.undo.back()
        }) else {
            return Ok(());
        };
        let (next, to, change) = entry.step(redo);
        if self.publish(cx, &next, &change)? {
            if redo {
                self.undo.extend(self.redo.pop());
            } else {
                self.redo.extend(self.undo.pop_back());
            }
            self.accepted(cx, next, to, change)?;
        }
        Ok(())
    }
    fn command(
        &mut self,
        cx: &EventContext,
        cmd: TextCommand,
    ) -> Result<TextCommandOutcome, RuntimeError> {
        self.dismiss_list(cx);
        use TextCommandOutcome::{Handled, Unavailable};
        let Some(doc) = &self.doc else {
            return Ok(Unavailable);
        };
        if !self.enabled || !self.enable.get()? {
            return Ok(Unavailable);
        }
        if let DocumentSource::Bound(source) = &self.source
            && source.get()?.revision != doc.revision
        {
            return Ok(Unavailable);
        }
        let range = self.selection.edit_range();
        match cmd {
            TextCommand::SelectAll if !doc.is_empty() => {
                self.settle(cx, Selection::between(0, doc.len()));
            }
            TextCommand::Copy | TextCommand::Cut if !range.is_empty() => {
                if cmd == TextCommand::Cut && !self.can_write()? {
                    return Ok(Unavailable);
                }
                let text =
                    doc.slice(range.clone())
                        .map_err(|_| TextEditError::InvalidSelection {
                            anchor_byte: range.start,
                            focus_byte: range.end,
                        })?;
                // Validate before touching the clipboard. A failed clipboard
                // write must also leave the selected text in the document.
                if cmd == TextCommand::Cut && doc.replace(range.clone(), "").is_err() {
                    return Ok(Unavailable);
                }
                cx.set_clipboard_text(&text)?;
                if cmd == TextCommand::Cut && !self.replace(cx, range, "")? {
                    return Ok(Unavailable);
                }
            }
            TextCommand::Paste if self.can_write()? => {
                let raw = match cx.clipboard_text() {
                    Ok(text) => text,
                    Err(RuntimeError::Clipboard(ClipboardError::NoText)) => return Ok(Unavailable),
                    Err(error) => return Err(error),
                };
                let Some(s) = normalize(&raw) else {
                    return Ok(Unavailable);
                };
                if s.is_empty() || !self.replace(cx, range, &s)? {
                    return Ok(Unavailable);
                }
            }
            _ => return Ok(Unavailable),
        }
        Ok(Handled)
    }
    fn compose(&mut self, cx: &EventContext, pre: &TextPreedit) -> Result<(), RuntimeError> {
        if pre.text().is_empty() || !self.can_write()? {
            self.end_composition(cx);
            return Ok(());
        }
        let projection = self.project(pre);
        if let Some(composition) = &mut self.composition {
            composition.projection = projection;
        } else {
            self.stop_input(cx);
            let v = self.view.get_mut();
            let projected = ViewportState {
                size: v.size,
                width: v.width,
                left: v.left,
                ..Default::default()
            };
            self.composition = Some(Composition {
                committed: std::mem::replace(v, projected),
                projection,
            });
        }
        // Projection measurements are temporary. The committed heights and
        // rows stay for cancellation.
        let v = self.view.get_mut();
        v.heights = Heights::default();
        v.reveal = true;
        cx.invalidate(Invalidation::Layout);
        Ok(())
    }
    /// The document with `pre` where it would be inserted.
    fn project(&self, pre: &TextPreedit) -> Option<Projection> {
        let r = self.selection.edit_range();
        let (doc, _) = self.doc.as_ref()?.replace(r.clone(), pre.text()).ok()?;
        let end = r.start + pre.text().len();
        let last = snap(&doc, end);
        let range = snap(&doc, r.start)..if last == end {
            end
        } else {
            adjacent(&doc, last, true)
        };
        let cursor = pre.cursor_byte_range();
        let hide = cursor.is_none();
        let cursor = cursor.unwrap_or(pre.text().len()..pre.text().len());
        let at = |byte| snap(&doc, r.start + byte);
        let selection = Selection::between(at(cursor.start), at(cursor.end));
        Some(Projection {
            doc,
            selection,
            range,
            hide,
        })
    }
    // Walk measured paragraphs so an estimated height above the caret cannot
    // change the destination. Only shape the intervening viewport.
    fn page(&mut self, cx: &EventContext, up: bool, extend: bool) -> Result<(), RuntimeError> {
        self.stop_input(cx);
        let Some(doc) = &self.doc else { return Ok(()) };
        let (mut index, byte) = doc.tree.locate(self.selection.focus);
        let v = self.view.get_mut();
        let build = |i| shaped(cx, doc, i, v.width, self.style);
        let mut layout = build(index)?;
        let caret = layout.caret(self.selection.caret_in(&layout, byte)?)?;
        let height = v.size.height().max(caret.height());
        let distance = if up { -height } else { height };
        let mut y = caret.y() + caret.height() * 0.5 + distance;
        loop {
            let h = line_height(&layout);
            v.heights.set(index, h.into());
            if y < 0. && index > 0 {
                index -= 1;
                layout = build(index)?;
                y += line_height(&layout);
            } else if y >= h && index + 1 < doc.paragraph_count() {
                y -= h;
                index += 1;
                layout = build(index)?;
            } else {
                break;
            }
        }
        let local = layout.at_point(Point::new(*self.preferred_x.get_or_insert(caret.x()), y)?);
        let at = doc.tree.start(index) + local.focus_byte();
        self.selection.focus_on(at, Some(local), extend);
        v.scroll = (v.scroll + f64::from(distance)).max(0.);
        v.reveal = true;
        cx.invalidate(Invalidation::Layout);
        Ok(())
    }
    fn navigate(
        &mut self,
        cx: &EventContext,
        m: TextMovement,
        shift: bool,
    ) -> Result<(), RuntimeError> {
        self.stop_input(cx);
        let Some(doc) = &self.doc else { return Ok(()) };
        let (i, k) = doc.tree.locate(self.selection.focus);
        let width = self.view.borrow().width;
        let build = |i| shaped(cx, doc, i, width, self.style);
        let layout = build(i)?;
        let from = self.selection.caret_in(&layout, k)?;
        let caret = layout.caret(from)?;
        let vertical = matches!(m, TextMovement::Up | TextMovement::Down);
        let backward = matches!(
            m,
            TextMovement::Left | TextMovement::WordLeft | TextMovement::Up
        );
        let horizontal = matches!(
            m,
            TextMovement::Left
                | TextMovement::WordLeft
                | TextMovement::Right
                | TextMovement::WordRight
        );
        let x = self.preferred_x.unwrap_or(caret.x());
        self.preferred_x = vertical.then_some(x);
        let (at, local) = if horizontal && !shift && !self.selection.is_empty() {
            (collapsed(doc, &layout, self.selection, backward)?, None)
        } else if m == TextMovement::Start {
            (0, None)
        } else if m == TextMovement::End {
            (doc.len(), None)
        } else {
            let mut local = layout.moved(from, m, SelectionExtension::Collapse);
            // A movement that stays where it is leaves the paragraph.
            let leaves = if vertical {
                let target = layout.caret(local)?;
                if target.y() != caret.y() {
                    local = layout.at_point(Point::new(x, target.y() + target.height() * 0.5)?);
                }
                target.y() == caret.y()
            } else {
                horizontal && local == from
            };
            let rtl = direction(doc, i) == ParagraphDirection::RightToLeft;
            let previous = backward != (horizontal && rtl);
            let neighbor = if previous {
                i.checked_sub(1)
            } else {
                Some(i + 1).filter(|j| *j < doc.paragraph_count())
            };
            let mut index = i;
            if leaves && let Some(j) = neighbor {
                index = j;
                let other = build(j)?;
                local = if vertical {
                    let y = if previous {
                        other.size().height() - 0.5
                    } else {
                        0.
                    };
                    other.at_point(Point::new(x, y)?)
                } else {
                    let n = if previous { doc.tree.line(j).len() } else { 0 };
                    other.selection(n, n)?
                };
            }
            (doc.tree.start(index) + local.focus_byte(), Some(local))
        };
        self.selection.focus_on(at, local, shift);
        self.view.get_mut().reveal = true;
        cx.invalidate(Invalidation::Layout);
        Ok(())
    }
    fn menu(&self, cx: &EventContext, p: Option<Point>) -> Result<(), RuntimeError> {
        let selected = !self.selection.is_empty();
        let writable = self.can_write()?;
        self.menu.open(cx, p, |c| match c {
            TextCommand::Copy => selected,
            TextCommand::Cut => writable && selected,
            TextCommand::Paste => writable,
            TextCommand::SelectAll => self.doc.as_ref().is_some_and(|d| !d.is_empty()),
            _ => false,
        })
    }
    fn key(&mut self, cx: &EventContext, e: KeyEvent) -> Result<bool, RuntimeError> {
        if !self.enabled || !e.transition.is_down() {
            return Ok(false);
        }
        let m = cx.modifiers();
        if self.list_key(cx, e)? {
            return Ok(true);
        }
        if e.requests_context_menu(m) {
            self.dismiss_list(cx);
            self.menu(cx, None)?;
            return Ok(true);
        }
        let mac = cfg!(target_os = "macos");
        let primary = m.primary() && !m.alt && !(m.super_key && m.control);
        let option = mac && m.alt && !m.control && !m.super_key;
        use KeyCode::*;
        if primary {
            let cmd = match e.code {
                KeyA => Some(TextCommand::SelectAll),
                KeyC => Some(TextCommand::Copy),
                KeyX => Some(TextCommand::Cut),
                KeyV => Some(TextCommand::Paste),
                _ => None,
            };
            if let Some(cmd) = cmd
                && !m.shift
            {
                self.command(cx, cmd)?;
                return Ok(true);
            }
            if self.can_write()? && (e.code == KeyZ || (!mac && e.code == KeyY && !m.shift)) {
                self.restore(cx, m.shift || e.code == KeyY)?;
                return Ok(true);
            }
        }
        let movement = match e.code {
            ArrowLeft if primary && mac => TextMovement::LineStart,
            ArrowRight if primary && mac => TextMovement::LineEnd,
            ArrowUp | Home if primary => TextMovement::Start,
            ArrowDown | End if primary => TextMovement::End,
            ArrowLeft if primary || option => TextMovement::WordLeft,
            ArrowRight if primary || option => TextMovement::WordRight,
            _ if m.alt || m.control || m.super_key => return Ok(false),
            ArrowLeft => TextMovement::Left,
            ArrowRight => TextMovement::Right,
            ArrowUp => TextMovement::Up,
            ArrowDown => TextMovement::Down,
            Home => TextMovement::LineStart,
            End => TextMovement::LineEnd,
            PageUp | PageDown => {
                self.page(cx, e.code == PageUp, m.shift)?;
                return Ok(true);
            }
            Escape
                if self.composition.is_some()
                    || self.gesture.is_some()
                    || !self.selection.is_empty() =>
            {
                self.stop_input(cx);
                self.selection.anchor = self.selection.focus;
                cx.invalidate(Invalidation::Layout);
                return Ok(true);
            }
            Enter if self.can_write()? => {
                self.end_composition(cx);
                self.replace(cx, self.selection.edit_range(), "\n")?;
                return Ok(true);
            }
            Backspace | Delete if self.can_write()? => {
                self.erase(cx, e.code == Delete)?;
                return Ok(true);
            }
            _ => return Ok(false),
        };
        self.dismiss_list(cx);
        self.navigate(cx, movement, m.shift)?;
        Ok(true)
    }
    /// Removes the selection or, without one, the cluster after the caret
    /// (`forward`) or before it. An open list follows what Backspace leaves.
    fn erase(&mut self, cx: &EventContext, forward: bool) -> Result<(), RuntimeError> {
        self.end_composition(cx);
        let Some(doc) = &self.doc else {
            return Ok(());
        };
        let mut range = self.selection.edit_range();
        if range.is_empty() {
            if forward {
                range.end = adjacent(doc, range.end, true);
            } else {
                range.start = adjacent(doc, range.start, false);
            }
        }
        let list = self.list.get_mut().as_ref();
        let refresh = !forward && list.is_some_and(|list| list.selected().is_some());
        if self.replace(cx, range, "")? && refresh {
            self.suggest_after_edit(cx, None)?;
        }
        Ok(())
    }
}

impl Control {
    fn pointer(
        &mut self,
        cx: &EventContext,
        e: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        use InputOutcome::{Handled, Ignored};
        if !self.enabled {
            return Ok(Ignored);
        }
        let Some(p) = cx.to_local(e.position()) else {
            return Ok(Ignored);
        };
        if e.is_refresh() {
            return self.follow(cx, p);
        }
        if self.list_pointer(cx, e, p)? {
            return Ok(Handled);
        }
        if matches!(e.kind(), PointerKind::Press(_)) {
            self.end_composition(cx);
        }
        match e.kind() {
            PointerKind::Press(PointerButton::Secondary)
                if !e.is_outside() && self.gesture.is_none() =>
            {
                self.menu(cx, Some(p))?;
                return Ok(Handled);
            }
            PointerKind::Press(PointerButton::Primary) if !e.is_outside() => {
                self.press(cx, e, p)?
            }
            PointerKind::Move if self.gesture.is_some() => self.drag(cx, e, p)?,
            PointerKind::Release(PointerButton::Primary) if self.gesture.is_some() => {
                self.follow(cx, p)?;
                cx.cancel_timer();
                cx.release_pointer();
                if matches!(self.gesture.take(), Some(Gesture::Thumb(_))) {
                    cx.invalidate(Invalidation::Paint);
                }
                return Ok(Handled);
            }
            PointerKind::Scroll(delta) => {
                if !self.view.get_mut().scroll_by(delta.x(), delta.y()) {
                    return Ok(Ignored);
                }
            }
            _ => return Ok(Ignored),
        }
        cx.invalidate(Invalidation::Layout);
        Ok(Handled)
    }
    /// Takes hold of the scroll bar's thumb or starts to select text.
    fn press(&mut self, cx: &EventContext, e: PointerEvent, p: Point) -> Result<(), RuntimeError> {
        self.preferred_x = None;
        cx.request_focus();
        cx.capture_pointer()?;
        let v = self.view.get_mut();
        if let Some(t) = v.thumb()?
            && p.x() >= v.content_right()
        {
            let grab = p.y() - t.y();
            self.gesture = Some(Gesture::Thumb(grab.clamp(0., t.height())));
            // A press beside the thumb brings it there. One on it leaves the
            // view in place.
            if (0. ..=t.height()).contains(&grab) {
                return Ok(());
            }
        } else {
            self.gesture = Some(Gesture::Select {
                point: p,
                seen: v.offset(),
                unit: Unit::Grapheme,
                base: None,
            });
        }
        self.drag(cx, e, p)
    }
    /// Follows the pointer to `p` with what its button holds.
    fn drag(&mut self, cx: &EventContext, e: PointerEvent, p: Point) -> Result<(), RuntimeError> {
        let v = self.view.get_mut();
        let (point, unit) = match &mut self.gesture {
            None => return Ok(()),
            Some(Gesture::Thumb(grab)) => {
                if let Some(t) = v.thumb()? {
                    let travel = (v.size.height() - t.height()).max(f32::MIN_POSITIVE);
                    let fraction = ((p.y() - *grab) / travel).clamp(0., 1.);
                    // The limit can rest on estimates. The end of the track
                    // means the end of the document, which arrangement finds by
                    // measuring.
                    v.scroll = f64::from(fraction) * v.vertical_limit();
                    v.to_end = fraction == 1.;
                }
                return Ok(());
            }
            Some(Gesture::Select { point, unit, .. }) => (point, unit),
        };
        *point = p;
        if matches!(e.kind(), PointerKind::Press(_)) {
            *unit = match self.clicks.press_event(cx, e).unwrap_or(1) % 3 {
                1 => Unit::Grapheme,
                2 => Unit::Word,
                _ => Unit::Line,
            };
            let x = v.pressed_x(p.x());
            self.select(x, p.y(), cx.modifiers().shift)?;
        } else {
            let x = p.x() - v.origin_x();
            self.select(x, p.y(), true)?;
        }
        let v = self.view.get_mut();
        v.reveal = true;
        if v.overshoot(p, self.wrap) == [0.; 2] {
            cx.cancel_timer();
        } else {
            cx.set_timer(DRAG_SCROLL_INTERVAL)?;
        }
        Ok(())
    }
    /// Extends a drag's selection to what is at its resting pointer once the
    /// view has scrolled, however it was scrolled, and been arranged there.
    fn follow(&mut self, cx: &EventContext, p: Point) -> Result<InputOutcome, RuntimeError> {
        let v = self.view.get_mut();
        match &mut self.gesture {
            Some(Gesture::Select { seen, .. }) if *seen != v.offset() => *seen = v.offset(),
            _ => return Ok(InputOutcome::Ignored),
        }
        let (x, y) = (p.x() - v.origin_x(), p.y().clamp(0., v.size.height()));
        let ends = |s: Selection| (s.anchor, s.focus, s.affinity());
        let before = ends(self.selection);
        self.select(x, y, true)?;
        // A layout can round the offset without anything having moved. Asking
        // for another then would not end.
        if ends(self.selection) != before {
            cx.invalidate(Invalidation::Layout);
        }
        Ok(InputOutcome::Handled)
    }
    /// Selects what the drag extends by at `x` in the text and `y` in the view,
    /// or extends the selection to it.
    fn select(&mut self, x: f32, y: f32, extend: bool) -> Result<(), RuntimeError> {
        let Some(row) = self.view.get_mut().row_at(y) else {
            return Ok(());
        };
        let Some(Gesture::Select { unit, base, .. }) = &mut self.gesture else {
            return Ok(());
        };
        let at = Point::new(x, y - row.y)?;
        let local = match unit {
            Unit::Grapheme => row.layout.at_point(at),
            Unit::Word => row.layout.word_at_point(at),
            Unit::Line => row.layout.selection(0, row.len)?,
        };
        let bytes = local.byte_range();
        let span = (row.start + bytes.start)..(row.start + bytes.end);
        if !extend && *unit != Unit::Grapheme {
            *base = Some(span.clone());
        }
        if let Some(base) = base {
            self.selection = if span.start < base.start {
                Selection::between(base.end, span.start)
            } else {
                Selection::between(base.start, span.end)
            };
        } else {
            let focus = row.layout.at_byte(local.focus_byte(), local.affinity())?;
            let at = row.start + local.focus_byte();
            self.selection.focus_on(at, Some(focus), extend);
        }
        Ok(())
    }
    fn reconcile(&mut self, next: Self) {
        let same = match (&self.source, &next.source) {
            (DocumentSource::Bound(a), DocumentSource::Bound(b)) => a.same_source(b),
            (DocumentSource::Fixed(a), DocumentSource::Fixed(b)) => a.revision == b.revision,
            _ => false,
        };
        if self.writer.is_some() != next.writer.is_some() {
            self.cancel_pending = true;
            self.undo.clear();
            self.redo.clear();
            self.writable = false;
        }
        if !same {
            self.cancel_pending = true;
            self.doc = None;
            self.view = RefCell::default()
        }
        if let Some(old) = &self.controller
            && !next.controller.as_ref().is_some_and(|c| c.same(old))
        {
            old.detach(&self.owner);
        }
        self.controller = next.controller;
        self.source = next.source;
        if let Some(controller) = &self.controller {
            if !same {
                // Another source can hold a clone with the same revision.
                controller.detach(&self.owner);
            }
            controller.attach(&self.owner, &self.source);
        }
        self.writer = next.writer;
        self.decoration_source = next.decoration_source;
        self.edit = next.edit;
        self.enable = next.enable;
        self.style = next.style;
        self.wrap = next.wrap;
        self.line_numbers = next.line_numbers;
        self.caret_line = next.caret_line;
        *self.list.get_mut() = None;
        self.provider = next.provider;
        self.completion_limit = next.completion_limit;
        self.completion_visible_rows = next.completion_visible_rows;
        self.callback = next.callback;
        if self.observer.is_none() || next.observer.is_none() {
            self.reported = None;
            self.origin = ChangeOrigin::Redescription;
        }
        self.observer = next.observer;
    }
    fn selection_state(&self) -> Option<Reported> {
        let s = self.selection;
        Some((
            self.doc.as_ref()?.revision(),
            s.anchor,
            s.focus,
            s.affinity(),
        ))
    }
    fn inspect(&self) -> ComponentDetails {
        let mut d = ComponentDetails::default();
        let v = self.view.borrow();
        if let Some(doc) = &self.doc {
            for (name, n) in [
                ("bytes", doc.len()),
                ("paragraphs", doc.paragraph_count()),
                (
                    "raster_markers",
                    v.rows.iter().map(|r| r.layout.raster_markers()).sum(),
                ),
            ] {
                d.properties
                    .insert(name.into(), InspectValue::Number(n as f64));
            }
            d.properties.insert(
                "selection".into(),
                InspectValue::Text(format!(
                    "{}..{}",
                    self.selection.anchor, self.selection.focus
                )),
            );
            d.properties
                .insert("scroll".into(), InspectValue::Number(v.scroll));
            let shown = |r: &&Row| r.y < v.size.height() && r.bottom() > 0.;
            let mut rows = v.rows.iter().filter(shown);
            if let Some(first) = rows.next() {
                let end = rows.next_back().unwrap_or(first).index + 1;
                d.properties.insert(
                    "visible_paragraphs".into(),
                    InspectValue::Text(format!("{}..{end}", first.index)),
                );
            }
        }
        if let Some(index) = self.list.borrow().as_ref().and_then(|list| list.selected()) {
            d.properties.insert(
                "completion_index".into(),
                InspectValue::Number(index as f64),
            );
        }
        d.semantics = Some(
            Semantics::new(if self.writer.is_some() {
                SemanticRole::MultilineTextInput
            } else {
                SemanticRole::Label
            })
            .read_only(!self.writable),
        );
        d
    }
}

impl fmt::Debug for Document {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Document").finish_non_exhaustive()
    }
}
impl Document {
    /// Replaces the typography. Defaults to monospace.
    pub fn style(mut self, style: TextStyle) -> Self {
        self.0.style = style;
        self
    }
    /// Wraps at the viewport by default. False keeps natural line widths.
    /// In wrapped right-to-left text, spaces hanging past the left edge
    /// share a displayed caret at that edge while keeping distinct offsets.
    pub fn wrap(mut self, wrap: bool) -> Self {
        self.0.wrap = wrap;
        self
    }
    /// Shows one-based line numbers in a margin beside the text, filled with
    /// [`ColorRole::SurfaceContainer`]. Off by default. A wrapped line is numbered once, at its first visual line.
    /// The margin scrolls vertically with the text and stays in place
    /// horizontally. Its width follows the digits of the last line number,
    /// with room for at least three, and takes at most half the width:
    /// the space around the numbers shrinks first, and where the numbers do not
    /// fit, the margin is left out rather than cutting them.
    /// Pressing a number places the caret at the left edge of that visual line.
    pub fn line_numbers(mut self, show: bool) -> Self {
        self.0.line_numbers = show;
        self
    }
    /// Fills the visual line containing the selection's focus with
    /// [`ColorRole::SurfaceHover`], including the line number margin. Off by
    /// default. The fill lies behind the text and the selection and stays
    /// while the document lacks keyboard focus.
    pub fn highlight_caret_line(mut self, highlight: bool) -> Self {
        self.0.caret_line = highlight;
        self
    }
    /// Lets `controller` select and reveal ranges. Replaces an earlier
    /// controller. A redescription without one, or with another, drops a
    /// request the old controller has not delivered.
    pub fn controller(mut self, controller: &DocumentController) -> Self {
        self.0.controller = Some(controller.clone());
        self
    }
    /// Restricts interaction and focus. Permissions compose by AND.
    /// Losing permission cancels active input.
    pub fn enabled(mut self, p: impl Into<Permission>) -> Self {
        self.0.enable = self.0.enable.and(p);
        self
    }
    /// Disables interaction and focus.
    pub fn disabled(self) -> Self {
        self.enabled(false)
    }
}
impl Component for Document {
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        self.0.reconcile(next.0);
        Some(Invalidation::Layout)
    }
    fn focusable(&self) -> bool {
        self.0.enabled
    }
    fn cursor(&self, point: Point) -> Option<CursorIcon> {
        let v = self.0.view.borrow();
        if self
            .0
            .list
            .borrow()
            .as_ref()
            .is_some_and(|list| list.hit(point).is_some())
        {
            return Some(CursorIcon::Pointer);
        }
        self.0.enabled.then_some(
            if point.x() < v.gutter || point.x() >= v.content_right() && v.vertical_limit() > 0. {
                CursorIcon::Default
            } else {
                CursorIcon::Text
            },
        )
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.0.update(cx)
    }
    fn measure(&self, _: &MeasureContext<'_>, c: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(
            c.width().unwrap_or(400.),
            c.height().unwrap_or(240.),
        )?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        self.0.arrange(cx.measurement(), size)?;
        self.0.menu.arrange(cx, size)?;
        if let Some(notifier) = &self.0.notifier
            && self.0.selection_state() != self.0.reported
        {
            notifier.request();
        }
        Ok(())
    }
    fn child_visible(&self, key: &str) -> bool {
        key == "menu" && self.0.menu.visible()
    }
    fn child_surface(&self, key: &str) -> Option<SurfaceKind> {
        (key == "menu").then_some(SurfaceKind::ContextMenu)
    }
    fn deliver_notifications(&mut self, _: &mut EventContext) -> Result<(), RuntimeError> {
        if std::mem::take(&mut self.0.dismiss_pending) {
            self.0.menu.dismiss()?;
        }
        let c = &mut self.0;
        let state = c.selection_state();
        if c.observer.is_some() && c.reported != state {
            c.reported = state;
            let origin = std::mem::replace(&mut c.origin, ChangeOrigin::User);
            if let (Some(callback), Some(doc)) = (&mut c.observer, &c.doc) {
                callback(c.selection, doc, origin)?;
            }
        }
        Ok(())
    }
    fn dismiss_surface(
        &mut self,
        _: &mut EventContext,
        _: SurfaceDismissal,
    ) -> Result<(), RuntimeError> {
        self.0.menu.dismiss()
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        self.0.paint(p)
    }
    fn inspect(&self) -> ComponentDetails {
        self.0.inspect()
    }
    fn text_command(
        &mut self,
        cx: &mut EventContext,
        cmd: TextCommand,
    ) -> Result<TextCommandOutcome, RuntimeError> {
        self.0.command(cx, cmd)
    }
    fn text_input(&mut self, cx: &mut EventContext, text: &str) -> Result<(), RuntimeError> {
        if self.0.can_write()? {
            let composing = self.0.composition.is_some();
            self.0.stop_input(cx);
            cx.invalidate(Invalidation::Layout);
            if !text.is_empty()
                && let Some(text) = normalize(text)
            {
                let accepted = self.0.replace(cx, self.0.selection.edit_range(), &text)?;
                if accepted && !composing {
                    self.0.suggest_after_edit(cx, Some(&text))?;
                }
            }
        }
        Ok(())
    }
    fn text_preedit(
        &mut self,
        cx: &mut EventContext,
        pre: &TextPreedit,
    ) -> Result<(), RuntimeError> {
        self.0.compose(cx, pre)
    }
    fn text_input_state(&self) -> Option<TextInputState> {
        if !self.0.writable {
            return None;
        }
        Some(TextInputState {
            session: self.0.session?,
            caret: self.0.view.borrow().ime?,
        })
    }
    fn text_key_event(
        &mut self,
        cx: &mut EventContext,
        input: CommandKeyInput,
        t: KeyTransition,
        _: &KeyboardState,
    ) -> Result<TextKeyOutcome, RuntimeError> {
        if self.0.key(cx, input.editing_event(t))? {
            return Ok(TextKeyOutcome::Handled);
        }
        let m = cx.modifiers();
        if self.0.writable && input.has_text && !m.super_key && (!m.control || m.alt) && t.is_down()
        {
            return Ok(TextKeyOutcome::InsertText);
        }
        Ok(TextKeyOutcome::Ignored)
    }
    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        e: KeyEvent,
        keys: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        let code = keys.control_key(e);
        if self.0.key(cx, KeyEvent { code, ..e })? {
            return Ok(InputOutcome::Handled);
        }
        Ok(InputOutcome::Ignored)
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        e: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        self.0.pointer(cx, e)
    }
    fn timer_elapsed(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        let c = &mut self.0;
        let Some(Gesture::Select { point, .. }) = &c.gesture else {
            return Ok(());
        };
        let p = *point;
        // A pointer that has left the window gets no refresh after the layout of
        // the last step, so what that brought into view is selected here.
        c.follow(cx, p)?;
        let v = c.view.get_mut();
        let [across, along] = v
            .overshoot(p, c.wrap)
            .map(|d| d.clamp(-DRAG_SCROLL_STEP, DRAG_SCROLL_STEP));
        if v.scroll_by(across, along) {
            cx.invalidate(Invalidation::Layout);
            cx.set_timer(DRAG_SCROLL_INTERVAL)?;
        }
        Ok(())
    }
    fn focus_lost(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        self.0.focused = false;
        self.0.stop_input(cx);
        cx.invalidate(Invalidation::Layout);
        Ok(())
    }
    fn unmounted(&mut self) {
        if let Some(controller) = &self.0.controller {
            controller.detach(&self.0.owner);
        }
    }
    fn visibility_changed(&mut self, visible: bool) {
        if !visible {
            self.0.reset();
            self.0.view.get_mut().rows.clear()
        }
    }
    fn cancel_input(&mut self, cx: &mut EventContext) {
        self.0.reset();
        cx.invalidate(Invalidation::Layout)
    }
    fn input_reset(&mut self) {
        self.0.reset()
    }
}
