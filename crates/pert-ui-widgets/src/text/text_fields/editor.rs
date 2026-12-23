//! The editor behind every text field: its state, validation and drafts.

use super::{
    BLINK, RefusalReport, Report, Submit,
    conceal::{CONCEAL_DOT, concealed_offset, concealed_text, revealed_offset},
    draft::DraftAlign,
    menu::FieldMenu,
    modified::ModifiedReporter,
    normalize::{
        EntryError, InputRejection, Normalizer, RejectionReport, SaveReport, normalize_text,
    },
};
use crate::shared::scrollbar;
use crate::*;
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    ops::Range,
    time::Duration,
};
use unicode_segmentation::UnicodeSegmentation;

pub(super) struct Prepared {
    pub(super) layout: TextLayout,
    pub(super) inner: Rect,
    pub(super) origin: [f32; 2],
    pub(super) horizontal: Horizontal,
}
/// An editor's horizontal caret presentation and scroll range over one
/// prepared layout. Arrange and paint compute it with that layout, and the
/// wheel and input state reuse the stored value, so a newer selection is
/// never measured against an older layout's range.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Horizontal {
    /// A wrapping editor's horizontal box in painted-text coordinates, from
    /// zero to the larger of the layout's width and its wrap width. Whitespace
    /// hanging past a wrapped line's end lies outside the layout's width, and
    /// the displayed caret is pinned inside this box instead of scrolling the
    /// text sideways to follow it. `None` when the editor does not wrap.
    pin: Option<f32>,
    /// The largest horizontal scroll offset; the smallest is zero. The extent
    /// is the box for a wrapping editor and the layout's width plus the
    /// caret's otherwise, less the viewport width.
    pub(super) max_scroll: f32,
}
impl Horizontal {
    pub(super) fn new(
        layout: &TextLayout,
        wrap: Option<f32>,
        caret_width: f32,
        viewport: f32,
    ) -> Self {
        let width = layout.size().width();
        let (pin, extent) = match wrap {
            Some(wrap) => (Some(width.max(wrap)), width.max(wrap)),
            None => (None, width + caret_width),
        };
        Self {
            pin,
            max_scroll: (extent - viewport).max(0.0),
        }
    }
    /// The caret as displayed, revealed and anchored for input methods: a
    /// wrapping editor clamps `caret`'s x into its box, less the caret's
    /// width, so consecutive hanging caret stops share the box's end. The
    /// selection itself, selection fills, composition underlines and hit
    /// testing keep the unpinned geometry.
    pub(super) fn caret(self, caret: Rect) -> Result<Rect, crate::GeometryError> {
        let Some(extent) = self.pin else {
            return Ok(caret);
        };
        let [x, y, w, h] = caret.values();
        Rect::new(x.clamp(0.0, (extent - w).max(0.0)), y, w, h)
    }
}
/// An editor's selection in its shown text and, after an edit that ended inside
/// a grapheme cluster, the byte of the real text where it ended. The selection
/// can only rest at the cluster's start, but what is typed next belongs at that
/// byte: a virama or a joiner binds the character before it to the one after.
/// Placing the selection forgets the byte.
#[derive(Default)]
pub(super) struct EditSelection {
    selection: Cell<TextSelection>,
    insertion: Cell<Option<usize>>,
}
impl EditSelection {
    pub(super) fn get(&self) -> TextSelection {
        self.selection.get()
    }
    pub(super) fn set(&self, selection: TextSelection) {
        self.selection.set(selection);
        self.insertion.set(None);
    }
    pub(super) fn insertion(&self) -> Option<usize> {
        self.insertion.get()
    }
    /// Keeps `insertion` with the selection just placed.
    pub(super) fn set_insertion(&self, insertion: Option<usize>) {
        self.insertion.set(insertion);
    }
}
#[derive(Clone)]
pub(super) struct Snapshot<M> {
    pub(super) payload: M,
    pub(super) text: String,
    pub(super) selection: TextSelection,
    /// [`EditSelection::insertion`] beside `selection`.
    pub(super) insertion: Option<usize>,
    /// The selection's offsets are in the concealed form of `text`.
    pub(super) masked: bool,
}

/// What applying permissions changed, so an owner can end its own work.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Availability {
    /// The effective state or the permissions changed.
    pub(super) changed: bool,
    /// The editor was enabled and is not now.
    pub(super) disabled: bool,
    /// The editor accepted edits and does not now.
    pub(super) locked: bool,
}

pub(super) struct Editor<M = ()> {
    pub(super) area: Cell<Option<Rect>>,
    pub(super) bar_extents: Cell<scrollbar::ScrollbarMetrics>,
    pub(super) embedded: bool,
    /// Where a single line shorter than the editing area sits: at its start,
    /// centered, or flush with its end as a right-aligned value display does.
    pub(super) align: DraftAlign,
    pub(super) active: bool,
    pub(super) payload: M,
    value: Option<Signal<String>>,
    pub(super) text: String,
    pub(super) initialized: bool,
    pub(super) multi: bool,
    pub(super) style: TextStyle,
    /// Whether the editor takes focus and input now: `enablement` as last read.
    pub(super) enabled: bool,
    /// Whether edits are refused now: `editability` as last read, or a lock
    /// its owner adds (`owner_lock`).
    pub(super) read_only: bool,
    /// The described availability; see [`Editor::read_permissions`].
    pub(super) enablement: Permission,
    /// The described editability; see [`Editor::read_permissions`].
    pub(super) editability: Permission,
    /// Whether `editability` allowed edits when last read.
    pub(super) editable: bool,
    /// Edits refused by the owner for its own reasons, such as a parameter
    /// that is not editable or a refused bound value.
    pub(super) owner_lock: bool,
    /// Whether an update revoked `enablement` since the owner last asked, for
    /// an owner with pending work to discard, such as a debounced query.
    revoked: bool,
    /// Why the bound value was last refused, while it is refused. The editor then
    /// keeps showing its previous text and accepts no edits until the binding
    /// holds acceptable text again.
    pub(super) rejected: Option<TextEditError>,
    /// External TextArea writes wait for the actual allocation. Retain a
    /// refused candidate for a later width, scale or font change.
    pub(super) area_candidate: Option<String>,
    pub(super) area_result: Cell<Option<Result<(), TextLimit>>>,
    pub(super) clear_area: Cell<bool>,
    pub(super) focused: bool,
    pub(super) submit: Option<Submit>,
    /// The application's commit-time adjustment. A bound editor with one is in
    /// draft mode: edits stay local until a save writes the normalized text.
    pub(super) normalizer: Option<Normalizer<String>>,
    /// Edits stay local without a normalizer; the owner writes the binding
    /// itself, as a debounced search field does when its deadline passes.
    pub(super) deferred: bool,
    /// The bound text as last observed or written, which separates an external
    /// write from the editor's own draft.
    pub(super) observed: String,
    /// Why the last save refused the draft, until the draft changes.
    pub(super) rejection: Option<EntryError>,
    pub(super) report: RejectionReport,
    /// The application's callback after a save wrote the binding.
    pub(super) saved: SaveReport<str>,
    pub(super) selection: EditSelection,
    pub(super) prepared: RefCell<Option<Prepared>>,
    pub(super) scroll: Cell<[f32; 2]>,
    pub(super) reveal: Cell<bool>,
    pub(super) bar_drag: Option<crate::ScrollbarGrab>,
    /// The pointer rests over the scrollbar, presented as draggable.
    pub(super) bar_hover: bool,
    pub(super) hovered: bool,
    pub(super) preedit: Option<(TextPreedit, Range<usize>)>,
    pub(super) ime_session: Option<u64>,
    pub(super) dragging: bool,
    pub(super) clicks: u8,
    /// The pointer's press series; `clicks` cycles through it.
    pub(super) click_series: crate::ClickCounter,
    pub(super) blink: bool,
    pub(super) blink_at: Option<Duration>,
    pub(super) restart_blink: bool,
    pub(super) undo: VecDeque<Snapshot<M>>,
    pub(super) redo: VecDeque<Snapshot<M>>,
    pub(super) menu: Option<FieldMenu>,
    /// Muted hint shown while the text is empty and nothing is composed.
    pub(super) placeholder: Caption,
    /// The application requires a value: semantics report it, and an empty
    /// value is then subject to `min_length`.
    pub(super) required: bool,
    /// Grapheme-counted length limits checked when a draft is saved; either
    /// one puts a bound editor in draft mode.
    pub(super) min_length: Option<usize>,
    pub(super) max_length: Option<usize>,
    /// Shows the grapheme count against the limit inside the field.
    pub(super) counter: bool,
    /// The content is secret: shown as one dot per grapheme, never copied,
    /// composed by an IME, inspected or recorded.
    pub(super) concealed: bool,
    /// A reveal button inside the field shows the concealed text on request.
    pub(super) revealable: bool,
    /// The concealed text is currently shown in the clear.
    pub(super) revealed: bool,
    pub(super) reveal_rect: Cell<Option<Rect>>,
    pub(super) reveal_hover: bool,
    pub(super) counter_rect: Cell<Option<Rect>>,
    /// A clear button at the end of a single-line field empties the text.
    pub(super) clearable: bool,
    pub(super) clear_rect: Cell<Option<Rect>>,
    pub(super) clear_hover: bool,
    /// An icon before the text, presentation only.
    pub(super) leading: Option<IconSource>,
    pub(super) leading_rect: Cell<Option<Rect>>,
    /// Muted text after the editing area, such as a unit; presentation only.
    pub(super) suffix: String,
    pub(super) suffix_rect: Cell<Option<Rect>>,
    /// Paints a mark while an unsaved draft differs from the saved value.
    pub(super) modified_indicator: bool,
    /// The application's callback when the draft starts or stops differing
    /// from the saved value, delivered through `notifier`.
    pub(super) modified: ModifiedReporter,
    notifier: Option<crate::Notifier>,
    /// The table's description of an unsaved draft, read in update.
    pub(super) modified_text: String,
    /// The application's callback when its bound value is refused or the
    /// refusal ends, delivered through `notifier`.
    pub(super) refusal: Option<RefusalReport>,
    /// The refusal last delivered to `refusal`.
    refusal_reported: Option<TextEditError>,
    /// A refusal delivery is requested and not yet made.
    refusal_pending: Cell<bool>,
    /// The report each requested delivery is for, oldest first: one entry per
    /// notifier request, so each delivery makes its own report in order.
    reports: RefCell<std::collections::VecDeque<Report>>,
    /// The host's edit this editor reports into ([`TextField::session`]).
    pub(super) session: Option<EditorAttachment>,
    /// What the save in progress completes, reported once at its outcome.
    pending_trigger: Option<EditorTrigger>,
    /// A start delivery is requested and not yet made.
    start_pending: Cell<bool>,
}

impl<M: Copy + Default + PartialEq> Editor<M> {
    pub(super) fn new(value: Option<Signal<String>>, multi: bool) -> Self {
        // The keys in `FieldMenu::ACTIONS` are distinct constants, so validation
        // cannot fail; `field_menu_is_always_constructible` keeps a later edit
        // from silently leaving a bound editor without its menu.
        let menu = value.as_ref().and_then(|v| FieldMenu::new(v).ok());
        Self {
            payload: M::default(),
            value,
            text: String::new(),
            initialized: false,
            multi,
            style: if multi {
                TextStyle::Monospace
            } else {
                TextStyle::Body
            },
            enabled: true,
            read_only: false,
            enablement: Permission::allowed(),
            editability: Permission::allowed(),
            editable: true,
            owner_lock: false,
            revoked: false,
            rejected: None,
            area_candidate: None,
            area_result: Cell::new(None),
            clear_area: Cell::new(false),
            focused: false,
            submit: None,
            normalizer: None,
            deferred: false,
            observed: String::new(),
            rejection: None,
            report: RejectionReport::default(),
            saved: SaveReport::default(),
            selection: EditSelection::default(),
            prepared: RefCell::new(None),
            area: Cell::new(None),
            bar_extents: Cell::new(scrollbar::ScrollbarMetrics::STANDARD),
            embedded: false,
            align: DraftAlign::Start,
            active: true,
            scroll: Cell::new([0.0; 2]),
            reveal: Cell::new(true),
            bar_drag: None,
            bar_hover: false,
            hovered: false,
            preedit: None,
            ime_session: Some(0),
            dragging: false,
            clicks: 0,
            click_series: crate::ClickCounter::new(),
            blink: true,
            blink_at: None,
            restart_blink: true,
            menu,
            undo: VecDeque::new(),
            redo: VecDeque::new(),
            placeholder: Caption::new(TextSource::default()),
            required: false,
            min_length: None,
            max_length: None,
            counter: false,
            concealed: false,
            revealable: false,
            revealed: false,
            reveal_rect: Cell::new(None),
            reveal_hover: false,
            counter_rect: Cell::new(None),
            clearable: false,
            clear_rect: Cell::new(None),
            clear_hover: false,
            leading: None,
            leading_rect: Cell::new(None),
            suffix: String::new(),
            suffix_rect: Cell::new(None),
            modified_indicator: false,
            modified: ModifiedReporter::default(),
            notifier: None,
            modified_text: String::new(),
            refusal: None,
            refusal_reported: None,
            refusal_pending: Cell::new(false),
            reports: RefCell::new(std::collections::VecDeque::new()),
            session: None,
            pending_trigger: None,
            start_pending: Cell::new(false),
        }
    }
    /// Whether the text is shown as dots: concealed and not revealed.
    pub(super) fn masked(&self) -> bool {
        self.concealed && !self.revealed
    }
    /// `text` as this editor lays it out and selects in it.
    pub(super) fn shown<'a>(&self, text: &'a str) -> std::borrow::Cow<'a, str> {
        if self.masked() {
            std::borrow::Cow::Owned(concealed_text(text))
        } else {
            std::borrow::Cow::Borrowed(text)
        }
    }
    /// A byte offset of `text` as an offset in its shown form.
    pub(super) fn shown_offset(&self, text: &str, real: usize) -> usize {
        if self.masked() {
            concealed_offset(text, real)
        } else {
            real
        }
    }
    /// What an edit replaces: the selection, which lives in the shown text, as
    /// a range of `self.text`, or where the last edit ended inside a cluster.
    pub(super) fn real_range(&self) -> Range<usize> {
        if let Some(at) = self.selection.insertion() {
            return at..at;
        }
        let range = self.selection.get().byte_range();
        if self.masked() {
            revealed_offset(&self.text, range.start)..revealed_offset(&self.text, range.end)
        } else {
            range
        }
    }
    /// What preparing the text a user's edit would leave gave, or `None`
    /// when it would exceed a [`TextLimit`](crate::TextLimit): typed, pasted
    /// or composed text is then refused like an edit past the byte limit,
    /// since valid input into an editor at a limit is not a component
    /// failure. A replacement the application makes reports the error.
    pub(super) fn fitting<T>(prepared: Result<T, RuntimeError>) -> Result<Option<T>, RuntimeError> {
        match prepared {
            Ok(prepared) => Ok(Some(prepared)),
            Err(
                RuntimeError::Text(crate::TextError::TooLarge(_))
                | RuntimeError::TextEdit(crate::TextEditError::TooLarge),
            ) => Ok(None),
            Err(error) => Err(error),
        }
    }
    /// Whether `text` fits this editor's byte and character rules, including
    /// the expanded bullet count of a concealed editor.
    fn check_bound(&self, text: &str) -> Result<(), TextEditError> {
        check_text(text, self.multi)?;
        if self.concealed
            && text
                .graphemes(true)
                .count()
                .saturating_mul(CONCEAL_DOT.len())
                > crate::TextEditError::MAX_TEXT_BYTES
        {
            return Err(TextEditError::TooLarge);
        }
        Ok(())
    }
    /// Whether a length limit is set.
    fn limited(&self) -> bool {
        self.min_length.is_some() || self.max_length.is_some()
    }
    /// Checks a normalized draft against the length limits, counting
    /// grapheme clusters. An empty value is subject to the minimum only when
    /// the editor is required, so an optional field may stay empty.
    /// The refusal message comes from the installed
    /// [`UiStrings`](crate::UiStrings).
    fn check_length(&self, strings: &crate::UiStrings, text: &str) -> Result<(), InputRejection> {
        let count = text.graphemes(true).count();
        if let Some(min) = self.min_length
            && count < min
            && (count > 0 || self.required)
        {
            return Err(InputRejection::new(
                strings.format(crate::UiMessage::AtLeastCharacters { count: min }),
            ));
        }
        if let Some(max) = self.max_length
            && count > max
        {
            return Err(InputRejection::new(
                strings.format(crate::UiMessage::AtMostCharacters { count: max }),
            ));
        }
        Ok(())
    }
    /// Shows or conceals the text again, keeping the caret and selection on
    /// the same graphemes.
    pub(super) fn set_revealed(
        &mut self,
        cx: &mut EventContext,
        revealed: bool,
    ) -> Result<(), RuntimeError> {
        if !self.concealed || self.revealed == revealed {
            return Ok(());
        }
        let selection = self.selection.get();
        let insertion = self.selection.insertion();
        let masked = self.masked();
        let real = |offset| {
            if masked {
                revealed_offset(&self.text, offset)
            } else {
                offset
            }
        };
        let (anchor, focus) = (real(selection.anchor_byte()), real(selection.focus_byte()));
        self.revealed = revealed;
        let layout = match self.layout_of(cx, &self.text) {
            Ok(layout) => layout,
            Err(error) => {
                // The selection still counts in the other form of the text.
                self.revealed = !revealed;
                return Err(error);
            }
        };
        self.selection.set(TextSelection::snapped(
            &layout,
            self.shown_offset(&self.text, anchor),
            self.shown_offset(&self.text, focus),
        ));
        self.selection.set_insertion(insertion);
        self.changed(cx);
        Ok(())
    }
    /// Conceals revealed text where no layout is available, such as when the
    /// editor is hidden; the caret returns to the start.
    pub(super) fn conceal_now(&mut self) {
        if self.revealed {
            self.revealed = false;
            self.selection.set(TextSelection::default());
            self.reveal.set(true);
        }
    }
    pub(super) fn validate(&self, text: &str) -> Result<(), RuntimeError> {
        check_text(text, self.multi).map_err(Into::into)
    }
    /// Whether edits are refused: a read-only field, or a refused binding.
    pub(super) fn locked(&self) -> bool {
        self.read_only || self.rejected.is_some()
    }
    /// Whether edits stay local until a save: a bound editor with a
    /// normalizer or a length limit.
    pub(super) fn drafting(&self) -> bool {
        (self.normalizer.is_some() || self.limited() || self.session.is_some())
            && self.value.is_some()
    }
    /// Whether a draft differs from the bound text.
    pub(super) fn dirty(&self) -> bool {
        self.drafting() && self.text != self.observed
    }
    /// Requests one delivery to the modified callback when the draft's
    /// modified state differs from the state last delivered. Callable in any
    /// phase; the callback runs in the event phase of the same flush.
    pub(super) fn note_modified(&self) {
        if let Some(notifier) = &self.notifier
            && self.modified.wants(self.dirty())
        {
            self.reports.borrow_mut().push_back(Report::Modified);
            notifier.request();
        }
    }
    /// Requests one delivery to the refusal callback when the refusal differs
    /// from the one last delivered.
    fn note_refusal(&self) {
        if self.refusal.is_some()
            && !self.refusal_pending.get()
            && self.rejected != self.refusal_reported
            && let Some(notifier) = &self.notifier
        {
            self.refusal_pending.set(true);
            self.reports.borrow_mut().push_back(Report::Refusal);
            notifier.request();
        }
    }
    /// Makes the report the oldest requested delivery is for.
    pub(super) fn deliver_report(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        let report = self.reports.borrow_mut().pop_front();
        match report {
            Some(Report::Modified) => self.deliver_modified(cx),
            Some(Report::Refusal) => self.deliver_refusal(cx),
            Some(Report::Start) => self.apply_start(cx),
            None => Ok(()),
        }
    }
    /// Delivers a changed refusal to the application's callback. Without a
    /// callback nothing counts as reported, so one installed later still
    /// learns of the current refusal.
    fn deliver_refusal(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        self.refusal_pending.set(false);
        let Some(report) = &mut self.refusal else {
            return Ok(());
        };
        if self.rejected == self.refusal_reported {
            return Ok(());
        }
        self.refusal_reported.clone_from(&self.rejected);
        report(cx, self.refusal_reported.as_ref())
    }
    /// Delivers a changed modified state to the application's callback.
    fn deliver_modified(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        let dirty = self.dirty();
        self.modified.deliver(cx, dirty)
    }
    /// Writes edited text to the binding, except in draft mode, where only a
    /// save writes.
    pub(super) fn publish_text(&mut self, text: &str) -> Result<(), RuntimeError> {
        if let Some(value) = &self.value
            && !self.drafting()
            && !self.deferred
        {
            value.set(text.to_owned())?;
            self.observed = text.to_owned();
        }
        Ok(())
    }
    /// Saves on an explicit request, Enter: as [`Self::save`], except that an
    /// unchanged draft is still checked against the length limits, so an
    /// empty required field with a minimum length is refused rather than
    /// submitted. Focus loss keeps [`Self::save`], so moving through an
    /// untouched field reports nothing.
    pub(super) fn submit_save(&mut self, cx: &mut EventContext) -> Result<bool, RuntimeError> {
        if let Some(value) = self.value.clone().filter(|_| self.drafting())
            && self.enabled
            && !self.locked()
            && self.text == self.observed
            // An application write not yet observed is left to `save`.
            && value.get()? == self.observed
            && let Err(error) = self.check_length(&cx.strings(), &self.text)
        {
            let error = EntryError::from(error);
            cx.invalidate(Invalidation::Paint);
            self.rejection = Some(error.clone());
            self.report_session(EditorOutcome::Refused);
            self.report.outcome(cx, Some(&error))?;
            return Ok(false);
        }
        self.save(cx)
    }
    /// Reports the outcome of the save in progress to the editor session,
    /// once, when a session trigger is waiting for it. Every completion goes
    /// through here: the modified report is requested first, from the draft's
    /// state after the completion, so a host that ends the edit and removes
    /// the editor in its own delivery does so after the editor's report.
    fn report_session(&mut self, outcome: EditorOutcome) {
        if let Some(trigger) = self.pending_trigger.take()
            && let Some(session) = &self.session
        {
            self.note_modified();
            session.report(trigger, outcome);
        }
    }
    /// Saves for a session completion and reports its outcome: an explicit
    /// confirmation (Enter, Tab) validates as Enter does, a departure as focus
    /// loss does. Returns whether the draft was saved or found unchanged.
    pub(super) fn complete(
        &mut self,
        cx: &mut EventContext,
        trigger: EditorTrigger,
    ) -> Result<bool, RuntimeError> {
        // A disabled field reports nothing: its draft stays unsaved and the
        // edit open, as when the revocation released its focus.
        self.pending_trigger = self.enabled.then_some(trigger);
        let result = if trigger == EditorTrigger::FocusLeft {
            self.save(cx)
        } else {
            self.submit_save(cx)
        };
        match &result {
            Ok(saved) => self.report_session(if *saved {
                EditorOutcome::Unchanged
            } else {
                EditorOutcome::Refused
            }),
            Err(_) => self.pending_trigger = None,
        }
        result
    }
    /// The keys an editor with a session keeps: Enter and Tab confirm, Escape
    /// cancels, each reported once. While a composition or selection drag is
    /// active Enter and Tab are kept without saving and Escape is left to
    /// ordinary handling, which ends the composition or drag only.
    pub(super) fn session_key(
        &mut self,
        cx: &mut EventContext,
        e: KeyEvent,
    ) -> Result<Option<InputOutcome>, RuntimeError> {
        if self.session.is_none() || self.multi {
            return Ok(None);
        }
        let busy = self.preedit.is_some() || self.dragging || self.bar_drag.is_some();
        let m = cx.modifiers();
        match e.code {
            KeyCode::Escape if !busy => {
                if e.transition == KeyTransition::Pressed {
                    self.discard();
                    self.changed(cx);
                    self.pending_trigger = Some(EditorTrigger::Escape);
                    self.report_session(EditorOutcome::Cancelled);
                    self.report.clear(cx)?;
                }
                Ok(Some(InputOutcome::Handled))
            }
            KeyCode::Enter if !(m.control || m.alt || m.super_key) => {
                if !busy
                    && e.transition == KeyTransition::Pressed
                    && self.complete(cx, EditorTrigger::Enter)?
                    && let Some(submit) = &mut self.submit
                {
                    (submit)(cx, &self.text)?;
                }
                Ok(Some(InputOutcome::Handled))
            }
            KeyCode::Tab if !(m.control || m.alt || m.super_key) => self
                .session_tab(
                    cx,
                    if m.shift {
                        crate::FocusDirection::Backward
                    } else {
                        crate::FocusDirection::Forward
                    },
                    e.transition,
                )
                .map(Some),
            _ => Ok(None),
        }
    }
    /// Tab with a session: confirms and reports, or acts on a composition or
    /// drag only; the key is kept either way. Without a session it is left
    /// to traversal.
    pub(super) fn session_tab(
        &mut self,
        cx: &mut EventContext,
        direction: crate::FocusDirection,
        transition: crate::KeyTransition,
    ) -> Result<InputOutcome, RuntimeError> {
        if self.session.is_none() || self.multi {
            return Ok(InputOutcome::Ignored);
        }
        if transition == crate::KeyTransition::Pressed
            && self.preedit.is_none()
            && !self.dragging
            && self.bar_drag.is_none()
        {
            self.complete(cx, EditorTrigger::Tab { direction })?;
        }
        Ok(InputOutcome::Handled)
    }
    /// Applies the session's pending start, from the editor's own delivery.
    fn apply_start(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        self.start_pending.set(false);
        let Some(start) = self.session.as_ref().and_then(EditorAttachment::take_start) else {
            return Ok(());
        };
        match start {
            EditorStart::SelectAll => self.command(cx, TextCommand::SelectAll).map(|_| ()),
            EditorStart::CaretAtEnd => {
                let layout = self.layout(cx)?;
                self.selection
                    .set(TextSelection::snapped(&layout, usize::MAX, usize::MAX));
                self.changed(cx);
                Ok(())
            }
            EditorStart::Typed(text) => {
                self.command(cx, TextCommand::SelectAll)?;
                self.type_start(cx, &text)
            }
            _ => Ok(()),
        }
    }
    /// Saves a changed draft: normalizes it, checks and prepares the result,
    /// then writes it and clears the local undo history. Returns `false` when
    /// the normalizer or the check refused the draft, which then stays for
    /// correction, and when an application write not yet observed discarded
    /// it, and while the field is read-only with an unsaved draft, which is
    /// kept but not saved. Outside draft mode, and for an unchanged draft,
    /// there is nothing to save and this returns `true`.
    pub(super) fn save(&mut self, cx: &mut EventContext) -> Result<bool, RuntimeError> {
        if !self.enabled {
            return Ok(false);
        }
        let Some(value) = self.value.clone().filter(|_| self.drafting()) else {
            return Ok(true);
        };
        // An application write since the last update wins over the draft, as
        // it would have at that update.
        let current = value.get()?;
        if current != self.observed {
            if !self.multi && self.check_bound(&current).is_ok() {
                self.observed.clone_from(&current);
                self.sync_text(current);
            } else {
                self.discard();
            }
            self.rejection = None;
            self.changed(cx);
            self.report_session(EditorOutcome::Unchanged);
            self.report.clear(cx)?;
            return Ok(false);
        }
        if self.locked() || self.text == self.observed {
            self.report_session(if self.text == self.observed {
                EditorOutcome::Unchanged
            } else {
                EditorOutcome::Refused
            });
            self.report.clear(cx)?;
            // A read-only field keeps an unsaved draft, which is not saved, so
            // the save does not report success for it. (Its key handling
            // already refuses Enter while locked.)
            return Ok(self.text == self.observed);
        }
        let normalized = match &self.normalizer {
            Some(normalizer) => normalize_text(normalizer, self.text.clone(), self.multi),
            None => Ok(self.text.clone()),
        }
        .and_then(|text| {
            self.check_length(&cx.strings(), &text)
                .map(|()| text)
                .map_err(EntryError::from)
        });
        let text = match normalized {
            Ok(text) => text,
            Err(error) => {
                // The field shows the refusal whether or not the report
                // reaches the application.
                cx.invalidate(Invalidation::Paint);
                self.rejection = Some(error.clone());
                self.report_session(EditorOutcome::Refused);
                self.report.outcome(cx, Some(&error))?;
                return Ok(false);
            }
        };
        let layout = self.layout_of(cx, &text)?;
        // A normalized text equal to the bound value writes nothing, so it
        // is no save to report.
        let wrote = value.set_changed(text.clone())?;
        self.observed.clone_from(&text);
        if text != self.text {
            self.cancel_composition();
            self.selection
                .set(TextSelection::snapped(&layout, usize::MAX, usize::MAX));
            self.text = text;
            self.payload = M::default();
        }
        self.undo.clear();
        self.redo.clear();
        self.rejection = None;
        self.changed(cx);
        // Reported before the application's callbacks run, so a failing
        // callback cannot lose the completion.
        self.report_session(if wrote {
            EditorOutcome::Saved
        } else {
            EditorOutcome::Unchanged
        });
        // Both notifications are attempted, so a failing rejection report
        // cannot swallow the save; the first error is returned.
        let reported = self.report.clear(cx);
        let saved = if wrote {
            let saved = self.observed.clone();
            self.saved.saved(cx, &saved)
        } else {
            Ok(())
        };
        reported.and(saved).map(|()| true)
    }
    /// Discards a draft, restoring the bound text.
    pub(super) fn discard(&mut self) {
        if self.dirty() {
            self.sync_text(self.observed.clone());
        }
        self.rejection = None;
    }
    /// Applies a new description of the same editor (`Component::reconcile`):
    /// its binding, typography, permissions, normalizer and callbacks.
    ///
    /// A different binding ends the edit in progress the way an application
    /// write does: an IME composition, a draft and a refused draft are dropped
    /// unsaved, local undo is cleared, and the next update shows the new
    /// binding's text. The same binding keeps the draft, selection and undo.
    /// Leaving draft mode (removing the normalizer) drops an unsaved draft;
    /// entering it starts from the bound text. Becoming read-only or disabled
    /// cancels a composition and a drag, as those states already refuse edits.
    pub(super) fn adopt(&mut self, next: Self) -> Option<Invalidation> {
        let rebound = match (&self.value, &next.value) {
            (Some(old), Some(new)) => !old.read_only().same_source(&new.read_only()),
            (None, None) => false,
            _ => true,
        };
        let next_drafting = next.normalizer.is_some() || next.limited() || next.session.is_some();
        let mut invalidation: Option<Invalidation> = None;
        let mut widen = |level: Invalidation| {
            invalidation = Some(invalidation.map_or(level, |current| current.max(level)));
        };
        if rebound {
            self.value = next.value;
            self.initialized = false;
            self.observed.clear();
            self.area_candidate = None;
            self.area_result.set(None);
            self.clear_area.set(false);
            self.rejected = None;
            self.rejection = None;
            self.cancel_composition();
            self.dragging = false;
            self.undo.clear();
            self.redo.clear();
            widen(Invalidation::Paint);
        }
        if self.drafting() && !next_drafting {
            // Leaving draft mode: the draft was never saved.
            self.discard();
            widen(Invalidation::Paint);
        }
        self.normalizer = next.normalizer;
        if next
            .session
            .as_ref()
            .is_some_and(EditorAttachment::has_start)
        {
            // Update schedules the new edit's start.
            widen(Invalidation::Paint);
        }
        self.session = next.session;
        if (self.min_length, self.max_length, self.required)
            != (next.min_length, next.max_length, next.required)
        {
            // A refusal under the old limits ends with them.
            self.rejection = None;
            self.min_length = next.min_length;
            self.max_length = next.max_length;
            self.required = next.required;
            widen(Invalidation::Paint);
        }
        if self.placeholder.reconcile(next.placeholder) {
            widen(Invalidation::Paint);
        }
        if (self.clearable, &self.leading, &self.suffix)
            != (next.clearable, &next.leading, &next.suffix)
        {
            self.clearable = next.clearable;
            self.leading = next.leading;
            self.suffix = next.suffix;
            self.clear_hover = false;
            widen(Invalidation::Layout);
        }
        if self.modified_indicator != next.modified_indicator {
            self.modified_indicator = next.modified_indicator;
            widen(Invalidation::Paint);
        }
        self.modified.adopt(next.modified);
        if self.refusal.is_none() && next.refusal.is_some() {
            // A newly installed callback learns of a refusal already in place,
            // which takes an update to notice.
            self.refusal_reported = None;
            widen(Invalidation::Paint);
        }
        self.refusal = next.refusal;
        if self.counter != next.counter || self.revealable != next.revealable {
            self.counter = next.counter;
            self.revealable = next.revealable;
            if !self.revealable {
                self.conceal_now();
            }
            widen(Invalidation::Layout);
        }
        if self.concealed != next.concealed {
            // The selection lives in the shown text, which changes form; no
            // layout is available here, so the caret returns to the start.
            self.cancel_composition();
            self.concealed = next.concealed;
            self.revealed = false;
            self.selection.set(TextSelection::default());
            self.reveal.set(true);
            widen(Invalidation::Layout);
        }
        if self.style != next.style {
            self.style = next.style;
            widen(Invalidation::Layout);
        }
        if self
            .adopt_permissions(next.enablement, next.editability)
            .changed
        {
            widen(Invalidation::Paint);
        }
        self.submit = next.submit;
        self.report.adopt(next.report);
        self.saved.adopt(next.saved);
        invalidation
    }
    /// Combines a description's availability restriction into its permission.
    pub(super) fn restrict_enablement(&mut self, permission: Permission) {
        self.enablement = std::mem::take(&mut self.enablement).and(permission);
        if let Some(enabled) = self.enablement.fixed() {
            self.enabled = enabled;
        }
    }
    /// Combines a description's editing restriction into its permission.
    pub(super) fn restrict_editing(&mut self, permission: Permission) {
        self.editability = std::mem::take(&mut self.editability).and(permission);
        if let Some(editable) = self.editability.fixed() {
            self.editable = editable;
            self.read_only = !editable || self.owner_lock;
        }
    }
    /// Sets the owner's own lock and the effective read-only state.
    pub(super) fn set_owner_lock(&mut self, locked: bool) {
        self.owner_lock = locked;
        let read_only = !self.editable || locked;
        if read_only && !self.read_only {
            self.lock_edits();
        }
        self.read_only = read_only;
    }
    /// Adopts a description's permissions. A fixed permission applies at
    /// once; a bound one keeps the current state until the next update reads
    /// it, so redescription never briefly grants what a binding denies.
    pub(super) fn adopt_permissions(
        &mut self,
        enablement: Permission,
        editability: Permission,
    ) -> Availability {
        let replaced =
            !self.enablement.same_as(&enablement) || !self.editability.same_as(&editability);
        let enabled = enablement.fixed().unwrap_or(self.enabled);
        let editable = editability.fixed().unwrap_or(self.editable);
        self.enablement = enablement;
        self.editability = editability;
        let mut availability = self.set_availability(enabled, editable);
        availability.changed |= replaced;
        availability
    }
    /// Reads both permissions in an update, subscribing to their bindings,
    /// and applies them. A revoked enablement is also recorded until the
    /// owner takes it with [`Self::take_revoked`].
    ///
    /// # Errors
    /// The runtime error of reading a bound permission, such as
    /// [`RuntimeError::ForeignRuntime`].
    pub(super) fn read_permissions(
        &mut self,
        cx: &mut UpdateContext,
    ) -> Result<Availability, RuntimeError> {
        let enabled = self.enablement.read_paint(cx)?;
        let editable = self.editability.read_paint(cx)?;
        let availability = self.set_availability(enabled, editable);
        if availability.disabled || availability.locked {
            // A held gesture, such as a selection drag, ends with the
            // permission that allowed it.
            cx.cancel_input();
        }
        self.revoked |= availability.disabled;
        Ok(availability)
    }
    /// The permissions' current values, read without subscribing, for work
    /// delivered before the update that would observe a change, such as a
    /// debounce deadline.
    ///
    /// # Errors
    /// The runtime error of reading a bound permission.
    pub(super) fn permits_now(&self) -> Result<(bool, bool), RuntimeError> {
        Ok((
            self.enabled && self.enablement.get()?,
            !self.owner_lock && self.editability.get()?,
        ))
    }
    /// Takes the record of a revoked enablement since it was last taken.
    pub(super) fn take_revoked(&mut self) -> bool {
        std::mem::take(&mut self.revoked)
    }
    pub(super) fn sync_text(&mut self, text: String) {
        if !self.initialized || text != self.text {
            self.text = text;
            self.payload = M::default();
            self.initialized = true;
            self.selection.set(TextSelection::default());
            self.cancel_composition();
            self.undo.clear();
            self.redo.clear();
            self.reveal.set(true);
            self.restart_blink = true;
        }
    }
    pub(super) fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.update_inner(cx)?;
        if (self.modified.installed() || self.refusal.is_some() || self.session.is_some())
            && self.notifier.is_none()
        {
            self.notifier = Some(cx.notifier());
        }
        if !self.start_pending.get()
            && self
                .session
                .as_ref()
                .is_some_and(EditorAttachment::has_start)
            && let Some(notifier) = &self.notifier
        {
            self.start_pending.set(true);
            self.reports.borrow_mut().push_back(Report::Start);
            notifier.request();
        }
        self.note_refusal();
        if self.drafting() {
            // Read through the table so another installed table relabels it.
            self.modified_text = cx
                .strings()?
                .text(crate::StringRole::TextModified)
                .to_owned();
        }
        self.note_modified();
        Ok(())
    }
    fn update_bound(&mut self, cx: &mut UpdateContext, text: String) {
        // Refused text is kept out of the editor rather than failing every
        // flush: the field keeps its previous text, marks the refusal and
        // accepts no edits, so it never overwrites the application's value.
        let mut check = self.check_bound(&text);
        if self.multi {
            let result = self.area_result.take();
            if self.clear_area.take() {
                self.observed.clear();
                self.sync_text(String::new());
                self.initialized = false;
                cx.request_layout();
            }
            if check.is_err() {
                self.area_candidate = None;
            } else if self.area_candidate.as_ref() == Some(&text) {
                match result {
                    Some(Ok(())) => {
                        self.area_candidate = None;
                        cx.request_layout();
                    }
                    Some(Err(limit)) => {
                        check = Err(TextEditError::PreparationLimit(limit));
                        cx.request_layout();
                    }
                    None => return,
                }
            } else if !self.initialized || text != self.observed {
                self.area_candidate = Some(text);
                cx.request_layout();
                return;
            } else {
                self.area_candidate = None;
            }
        }
        match check {
            Ok(()) => {
                self.rejected = None;
                // Only a changed binding is an external write; in draft
                // mode it wins over the draft.
                if !self.initialized || text != self.observed {
                    self.observed.clone_from(&text);
                    self.rejection = None;
                    self.sync_text(text);
                }
            }
            Err(error) => {
                if self.rejected.is_none() {
                    self.cancel_composition();
                    self.dragging = false;
                    // A refused value ends a draft unsaved.
                    self.discard();
                }
                self.rejected = Some(error);
            }
        }
    }
    fn update_inner(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.read_permissions(cx)?;
        // The hint is painted, never measured.
        self.placeholder.update_paint(cx)?;
        if let Some(menu) = &mut self.menu {
            // The menu's actions name this editor explicitly rather than acting on
            // whatever happens to be focused when one is chosen.
            let mut target = menu.target.borrow_mut();
            if target.is_none() {
                *target = Some(cx.id().downgrade());
            }
            drop(target);
            // Subscribing here is what makes the surface disappear again once an
            // action, Escape or an outside press closes it.
            menu.shown = cx.read(&menu.open)?;
        }
        if let Some(value) = &self.value {
            let text = cx.read_paint(value)?;
            self.update_bound(cx, text);
        }
        let focused = cx.focused() && self.enabled && self.active;
        if focused != self.focused {
            self.restart_blink = true;
        }
        self.focused = focused;
        if focused && !self.locked() {
            let now = cx.now();
            if self.restart_blink {
                self.blink = true;
                self.blink_at = now.checked_add(BLINK);
                self.restart_blink = false;
            } else if self.blink_at.is_some_and(|t| now >= t) {
                self.blink = !self.blink;
                self.blink_at = now.checked_add(BLINK);
            }
            let next = self.blink_at.ok_or(RuntimeError::Exhausted)?;
            cx.wake_after(next.saturating_sub(now).max(Duration::from_nanos(1)))?;
        } else {
            self.blink_at = None;
            // The caret starts blinking afresh once it shows again, such as
            // when a focused read-only field becomes editable.
            self.restart_blink = true;
        }
        Ok(())
    }
}

/// Checks text against a bound editor's rules: at most [`TextEditError::MAX_TEXT_BYTES`]
/// bytes, and no control characters or Unicode line separators, except LF and
/// tab in a multiline editor.
pub(super) fn check_text(text: &str, multi: bool) -> Result<(), TextEditError> {
    if text.len() > crate::TextEditError::MAX_TEXT_BYTES {
        return Err(TextEditError::TooLarge);
    }
    if text.chars().any(|c| {
        (c.is_control() && !(multi && matches!(c, '\n' | '\t')))
            || matches!(c, '\u{2028}' | '\u{2029}')
    }) {
        return Err(TextEditError::InvalidText);
    }
    Ok(())
}
