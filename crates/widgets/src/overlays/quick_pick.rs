//! A searchable picker over application-supplied items, shared by the
//! command palette and other pickers such as history or search results.
use crate::shared::{
    adopt::adopt,
    chrome::control_shape,
    keys::wrapping_step,
    name::DefaultedName,
    owner::{Owner, OwnerToken},
    press::Press,
    support::{centered, invalidation, only_child_limits, rect},
    surface::{
        DIALOG_SHADOW, POPUP_SHADOW, measure_anchor, measure_in_window, owned_content,
        place_anchor, transient_panel_plain,
    },
};
use crate::*;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

/// One row a [`QuickPick`] can offer.
///
/// The fields are plain data readable by a [`PickMatcher`]; the builder
/// methods set them in a chain. `PickItem` is a UI-thread value (neither
/// `Send` nor `Sync`), because [`Self::icon`] can hold a runtime-registered
/// [`IconGlyph`](crate::IconGlyph); a worker thread returns its own plain data
/// and the UI thread builds `PickItem`s from it.
///
/// The `key` identifies the row within one opened session: the picker keys its
/// list rows by it, keeps the highlight on it and hands the chosen item back
/// to the application, so it must be unique and not blank, which
/// [`QuickPickController::open`] checks. Give `label` meaningful nonblank text
/// so inspection and assistive technology name the row even when an icon is
/// shown. A disabled item is still listed and can still be chosen, because
/// choosing it is where the application explains why it is unavailable; it is
/// drawn muted and reported disabled.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::{Icon, IconSource, PickItem};
/// let item = PickItem::new("page/colors", "Colors")
///     .icon(Icon::Settings)
///     .detail("Controls")
///     .kind("Page");
/// assert_eq!(item.key, "page/colors");
/// assert_eq!(item.label, "Colors");
/// assert_eq!(item.icon, Some(IconSource::Standard(Icon::Settings)));
/// assert_eq!(item.detail.as_deref(), Some("Controls"));
/// assert_eq!(item.kind.as_deref(), Some("Page"));
/// assert!(!item.disabled);
/// ```
#[derive(Clone, Debug, Eq, PartialEq)]
#[must_use]
pub struct PickItem {
    /// The row's identity within a session; unique and not blank.
    pub key: String,
    /// The row's text and, by default, what the matcher searches.
    pub label: String,
    /// Optional leading icon shown in a fixed-width column before the label.
    /// Presentation only: excluded from [`PickMatcher::fuzzy`], semantic names
    /// and copied text. When any item in an opened session carries an icon,
    /// every row reserves the same leading `IconSize` and `IconGap` so labels
    /// align across standard icons, custom glyphs and iconless items. A custom
    /// [`IconGlyph`](crate::IconGlyph) from another runtime fails when the row
    /// paints with [`FontError::ForeignFont`](crate::FontError::ForeignFont).
    pub icon: Option<IconSource>,
    /// Text shown at the end of the row, for example a location or a state.
    /// It yields to the label and is shortened with an ellipsis when the row
    /// is too narrow for both.
    pub detail: Option<String>,
    /// What kind of item this is ("Command", "Page", "Search result"), shown
    /// after the detail, so one picker can list items from several sources.
    pub kind: Option<String>,
    /// Keyboard shortcut text reported to inspection and assistive technology.
    pub shortcut: Option<String>,
    /// Whether the item is disabled; see the type documentation.
    pub disabled: bool,
}
impl PickItem {
    /// An enabled item with `key` and `label` and nothing else.
    pub fn new(key: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            icon: None,
            detail: None,
            kind: None,
            shortcut: None,
            disabled: false,
        }
    }
    /// Sets the `icon` field, replacing an earlier icon. Presentation only:
    /// excluded from matching, semantic names and copied text.
    pub fn icon(mut self, icon: impl Into<IconSource>) -> Self {
        self.icon = Some(icon.into());
        self
    }
    /// Sets the `detail` field.
    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }
    /// Sets the `kind` field.
    pub fn kind(mut self, kind: impl Into<String>) -> Self {
        self.kind = Some(kind.into());
        self
    }
    /// Sets the `shortcut` field.
    pub fn shortcut(mut self, shortcut: impl Into<String>) -> Self {
        self.shortcut = Some(shortcut.into());
        self
    }
    /// Sets the `disabled` field.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

/// Scores and orders [`PickItem`] rows for a query: a [`QuickPick`]'s
/// replaceable matching and ranking policy.
///
/// A matcher is a pure function of the query and one item that returns `None`
/// when the item does not match and otherwise a score, where higher ranks
/// earlier. It must be deterministic, bounded and free of side effects: it
/// runs on the UI thread for every item each time the query or the session
/// changes, and must not write bindings or perform I/O. [`Self::rank`] applies
/// it to a list, so ranking is testable without a window or a runtime.
///
/// The default, [`Self::fuzzy`], matches the query against the item's label
/// with [`Self::fuzzy_score`].
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::{PickItem, PickMatcher};
/// let items = [
///     PickItem::new("a", "Save"),
///     PickItem::new("b", "Save As…"),
///     PickItem::new("c", "Show Sidebar").detail("View"),
/// ];
/// let labels = |order: Vec<usize>| -> Vec<&str> {
///     order.into_iter().map(|index| items[index].label.as_str()).collect()
/// };
/// assert_eq!(labels(PickMatcher::fuzzy().rank("sav", &items)), ["Save", "Save As…"]);
/// // A replacement matcher, here one that also searches the detail, decides alone.
/// let detail = PickMatcher::new(|query, item| {
///     item.detail.as_deref().and_then(|d| PickMatcher::fuzzy_score(query, d))
/// });
/// assert_eq!(labels(detail.rank("view", &items)), ["Show Sidebar"]);
/// ```
#[derive(Clone)]
#[must_use]
pub struct PickMatcher(Rc<Score>);
/// A matcher's scoring function.
type Score = dyn Fn(&str, &PickItem) -> Option<u32>;
impl PickMatcher {
    /// Uses `score` as the matching and ranking policy; see the type
    /// documentation for its rules.
    ///
    /// Timing class: [evaluation](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#evaluation).
    pub fn new(score: impl Fn(&str, &PickItem) -> Option<u32> + 'static) -> Self {
        Self(Rc::new(score))
    }
    /// The default policy: [`Self::fuzzy_score`] of the query against the
    /// item's label.
    pub fn fuzzy() -> Self {
        Self::new(|query, item| Self::fuzzy_score(query, &item.label))
    }
    /// The score of one item, or `None` when it does not match.
    #[must_use]
    pub fn score(&self, query: &str, item: &PickItem) -> Option<u32> {
        (self.0)(query, item)
    }
    /// The positions in `items` of the matching items, highest score first and
    /// ties in the given order. Items that do not match are left out; disabled
    /// items are ranked like any other.
    #[must_use]
    pub fn rank(&self, query: &str, items: &[PickItem]) -> Vec<usize> {
        best_first(items.iter().map(|item| self.score(query, item)))
    }
    /// A case-insensitive subsequence match of `query` against `text`,
    /// ignoring whitespace in the query.
    ///
    /// Returns `Some(0)` for a query without other characters, so an empty
    /// query keeps every item in the given order, and `None` when the query's
    /// characters do not all appear in `text` in order. Otherwise the score is
    /// higher for matches at the start of `text` or of a word (after a
    /// non-alphanumeric character or at a lower-to-upper case change), for
    /// consecutive matched characters, and when the query appears as one
    /// contiguous run. Characters are compared after Unicode lowercase
    /// mapping. Matching is greedy and leftmost, so the score is a
    /// deterministic heuristic rather than the best possible alignment; the
    /// work is linear in the combined length of `query` and `text`, including
    /// the search for the contiguous run.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::PickMatcher;
    /// assert_eq!(PickMatcher::fuzzy_score("", "Anything"), Some(0));
    /// assert_eq!(PickMatcher::fuzzy_score("xyz", "Save"), None);
    /// let word = PickMatcher::fuzzy_score("ss", "Show Sidebar").unwrap();
    /// let inner = PickMatcher::fuzzy_score("ss", "Class list").unwrap();
    /// assert!(word > inner);
    /// ```
    #[must_use]
    pub fn fuzzy_score(query: &str, text: &str) -> Option<u32> {
        const MATCH: u32 = 1;
        const WORD_START: u32 = 8;
        const TEXT_START: u32 = 8;
        const CONSECUTIVE: u32 = 4;
        const CONTIGUOUS: u32 = 16;
        let needle: Vec<char> = query
            .chars()
            .filter(|c| !c.is_whitespace())
            .flat_map(char::to_lowercase)
            .collect();
        if needle.is_empty() {
            return Some(0);
        }
        let hay = lowercased_words(text);
        let mut score = 0u32;
        let mut next = 0;
        let mut last: Option<usize> = None;
        for (index, (c, start)) in hay.iter().enumerate() {
            if needle.get(next) != Some(c) {
                continue;
            }
            score = score.saturating_add(MATCH);
            if *start {
                score = score.saturating_add(WORD_START);
            }
            if index == 0 {
                score = score.saturating_add(TEXT_START);
            }
            if last.is_some_and(|last| last + 1 == index) {
                score = score.saturating_add(CONSECUTIVE);
            }
            last = Some(index);
            next += 1;
        }
        if next < needle.len() {
            return None;
        }
        if let Some(at) = contiguous_run(&needle, &hay) {
            score = score.saturating_add(CONTIGUOUS);
            if hay[at].1 {
                score = score.saturating_add(CONTIGUOUS);
            }
        }
        Some(score)
    }
}
/// `text` in lowercase, with a flag on the characters that start a word: the
/// first that each original character at a word's start produced.
fn lowercased_words(text: &str) -> Vec<(char, bool)> {
    let mut words = Vec::with_capacity(text.len());
    let mut previous: Option<char> = None;
    for c in text.chars() {
        let start =
            previous.is_none_or(|p| !p.is_alphanumeric() || (p.is_lowercase() && c.is_uppercase()));
        for (n, lower) in c.to_lowercase().enumerate() {
            words.push((lower, start && n == 0));
        }
        previous = Some(c);
    }
    words
}
/// The first position in `hay` where `needle` occurs as one contiguous run,
/// found with the Knuth–Morris–Pratt failure table so the work is linear in
/// the lengths of both, whatever their repetitions.
fn contiguous_run(needle: &[char], hay: &[(char, bool)]) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    // failure[i]: length of the longest proper prefix of needle[..=i] that is
    // also its suffix.
    let mut failure = vec![0usize; needle.len()];
    let mut matched = 0;
    for i in 1..needle.len() {
        while matched > 0 && needle[i] != needle[matched] {
            matched = failure[matched - 1];
        }
        if needle[i] == needle[matched] {
            matched += 1;
        }
        failure[i] = matched;
    }
    matched = 0;
    for (index, (c, _)) in hay.iter().enumerate() {
        while matched > 0 && *c != needle[matched] {
            matched = failure[matched - 1];
        }
        if *c == needle[matched] {
            matched += 1;
            if matched == needle.len() {
                return Some(index + 1 - needle.len());
            }
        }
    }
    None
}
/// The positions of the scored entries, best first; equal scores keep the given
/// order.
pub(crate) fn best_first(scores: impl Iterator<Item = Option<u32>>) -> Vec<usize> {
    let mut scored: Vec<(u32, usize)> = scores
        .enumerate()
        .filter_map(|(index, score)| Some((score?, index)))
        .collect();
    scored.sort_by_key(|scored| std::cmp::Reverse(scored.0));
    scored.into_iter().map(|(_, index)| index).collect()
}
impl Default for PickMatcher {
    /// [`Self::fuzzy`].
    fn default() -> Self {
        Self::fuzzy()
    }
}
/// Shows the policy without its function.
impl std::fmt::Debug for PickMatcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PickMatcher").finish_non_exhaustive()
    }
}

/// Where a [`QuickPickController`]'s session stands, as
/// [`QuickPickController::status`] reports it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum PickStatus {
    /// Nothing is presented.
    Closed,
    /// The picker is presented, possibly showing why the last choice did not
    /// succeed.
    Open,
    /// An item was chosen and the application reported its result as
    /// pending with [`PickChoice::Pending`]: the picker has closed, and ends
    /// `Closed` when the result succeeds and `Open`, showing the message, when
    /// it fails.
    Pending,
}

/// A result the application finishes later, such as a queued command or a
/// reveal: a binding read by the picker, which reacts when it reports a
/// terminal result.
///
/// The `resolve` function maps the binding's value to `None` while the result
/// is pending, `Some(Ok(()))` when it succeeded or was cancelled (the picker
/// stays closed), and `Some(Err(message))` when it failed (the picker reopens
/// showing `message`). It must be pure and bounded.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::{PickPending, Runtime};
/// let ui = Runtime::with_fonts(pert_ui::FontSource::none());
/// let done = ui.signal(None::<bool>);
/// let pending = PickPending::new(done.read_only(), |value| match value {
///     None => None,
///     Some(true) => Some(Ok(())),
///     Some(false) => Some(Err("It did not work.".to_owned())),
/// });
/// assert_eq!(pending.result()?, None);
/// done.set(Some(false))?;
/// assert_eq!(pending.result()?, Some(Err("It did not work.".to_owned())));
/// # Ok::<(), pert_ui::RuntimeError>(())
/// ```
#[derive(Clone)]
#[must_use]
pub struct PickPending(Rc<Poll>);
/// Reads a pending result, with dependencies when given an update context.
type Poll = dyn Fn(Option<&mut UpdateContext>) -> Result<Option<Result<(), String>>, RuntimeError>;
impl PickPending {
    /// A pending result read from `binding` through `resolve`; see the type
    /// documentation.
    ///
    /// Timing class: [evaluation](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#evaluation).
    pub fn new<S: Clone + 'static>(
        binding: impl Into<ReadSignal<S>>,
        resolve: impl Fn(&S) -> Option<Result<(), String>> + 'static,
    ) -> Self {
        let binding: ReadSignal<S> = binding.into();
        Self(Rc::new(move |cx| {
            let value = match cx {
                Some(cx) => cx.read(&binding)?,
                None => binding.get()?,
            };
            Ok(resolve(&value))
        }))
    }
    /// The current result: `None` while pending, otherwise the terminal
    /// result. Reading creates no subscription.
    ///
    /// # Errors
    /// Returns the binding's read errors, such as `Closed` after shutdown.
    pub fn result(&self) -> Result<Option<Result<(), String>>, RuntimeError> {
        (self.0)(None)
    }
    fn read(&self, cx: &mut UpdateContext) -> Result<Option<Result<(), String>>, RuntimeError> {
        (self.0)(Some(cx))
    }
}
/// Shows only the type.
impl std::fmt::Debug for PickPending {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PickPending").finish_non_exhaustive()
    }
}

/// What the application did with a chosen item, returned from the
/// [`QuickPick`]'s choose callback.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum PickChoice {
    /// The choice is complete: the picker closes and the session ends.
    Done,
    /// The choice finishes later; see [`PickPending`]. The picker closes now.
    Pending(PickPending),
    /// The choice was refused at once: the picker stays open and shows the
    /// message above the list.
    Refused(String),
}

/// One opened session: the items and their keys.
#[derive(Clone)]
struct Session {
    generation: u64,
    items: Rc<[PickItem]>,
    keys: Rc<HashMap<String, usize>>,
    has_icons: bool,
}
impl PartialEq for Session {
    fn eq(&self, other: &Self) -> bool {
        self.generation == other.generation
    }
}

#[derive(Clone)]
enum Phase {
    Closed,
    Open { message: Option<String> },
    Pending { choice: u64, pending: PickPending },
}
impl PartialEq for Phase {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Closed, Self::Closed) => true,
            (Self::Open { message: a }, Self::Open { message: b }) => a == b,
            (Self::Pending { choice: a, .. }, Self::Pending { choice: b, .. }) => a == b,
            _ => false,
        }
    }
}

/// The user's highlight, tied to the query it was chosen under so that a new
/// query starts again at the best match.
#[derive(Clone, PartialEq)]
struct Highlight {
    query: String,
    item: usize,
}

/// Opens, closes and observes one [`QuickPick`].
///
/// The controller owns the picker's session: the items it lists, the query,
/// the highlight and the state of the last choice. Clones address the same
/// session. One mounted picker presents a controller at a time; it claims the
/// controller when it mounts, and a second picker mounted with it stays closed
/// until the first unmounts. It then presents the controller's next session,
/// but not one the first picker was presenting when it unmounted.
///
/// Whether the user can open a picker at all is the application's decision:
/// nothing opens it except [`Self::open`], called from the application's own
/// commands, buttons or shortcuts. Reads and writes follow signal phase rules:
/// open and close from event callbacks, command actions and application code,
/// never from `update`.
#[derive(Clone)]
#[must_use]
pub struct QuickPickController {
    query: Signal<String>,
    session: Signal<Option<Session>>,
    phase: Signal<Phase>,
    highlight: Signal<Option<Highlight>>,
    list: ListController,
    owner: Rc<Owner>,
    generation: Rc<Cell<u64>>,
    choices: Rc<Cell<u64>>,
    /// The session whose picker unmounted while it was presented.
    orphaned: Rc<Cell<u64>>,
    /// Opened with a text that the search field is to select.
    select_text: Rc<Cell<bool>>,
}
/// Shows the status, or the error reading it after runtime shutdown.
impl std::fmt::Debug for QuickPickController {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("QuickPickController")
            .field("status", &self.status())
            .finish_non_exhaustive()
    }
}
impl QuickPickController {
    /// Creates a closed controller belonging to `ui`.
    ///
    /// `ui` is any [`StateOwner`](crate::StateOwner): the
    /// [`Runtime`](crate::Runtime) while the application builds its tree, or
    /// the [`UpdateContext`](crate::UpdateContext) or
    /// [`EventContext`](crate::EventContext) of a component that builds this
    /// while it describes its children.
    pub fn new(ui: &impl crate::StateOwner) -> Self {
        Self {
            query: ui.signal(String::new()),
            session: ui.signal(None),
            phase: ui.signal(Phase::Closed),
            highlight: ui.signal(None),
            list: ListController::new(ui),
            owner: Rc::default(),
            generation: Rc::new(Cell::new(0)),
            choices: Rc::new(Cell::new(0)),
            orphaned: Rc::new(Cell::new(0)),
            select_text: Rc::default(),
        }
    }
    fn same(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.owner, &other.owner)
    }
    /// Opens the picker over `items`, listed in the given order for an empty
    /// query and ranked by the picker's [`PickMatcher`] otherwise.
    ///
    /// Opening while a session is open replaces it: the query is cleared and
    /// the highlight returns to the first item. A choice still pending from
    /// an earlier session no longer reopens the picker.
    ///
    /// # Errors
    /// Returns [`LayoutError::InvalidChild`] for a blank or duplicate item key
    /// without opening, and the signal write errors, such as
    /// `WriteDuringUpdate` or `Closed` after shutdown.
    pub fn open(&self, items: Vec<PickItem>) -> Result<(), RuntimeError> {
        self.open_with(String::new(), items)
    }
    /// As [`Self::open`], starting from `query`.
    pub(crate) fn open_with(
        &self,
        query: String,
        items: Vec<PickItem>,
    ) -> Result<(), RuntimeError> {
        self.start_session(items)?;
        self.query.set(query)?;
        self.highlight.set(None)?;
        self.select_text.set(true);
        self.phase.set(Phase::Open { message: None })
    }
    /// Lists `items` in the open session, keeping the query and, while its item
    /// is still listed, the highlight.
    pub(crate) fn set_items(&self, items: Vec<PickItem>) -> Result<(), RuntimeError> {
        let highlighted = self.highlight.get()?.zip(self.session.get()?);
        let session = self.start_session(items)?;
        let moved = highlighted.and_then(|(highlight, old)| {
            let item = *session.keys.get(&old.items.get(highlight.item)?.key)?;
            Some(Highlight { item, ..highlight })
        });
        self.highlight.set(moved)
    }
    /// The text in the search field.
    pub(crate) fn query(&self) -> ReadSignal<String> {
        self.query.read_only()
    }
    /// Removes the message of a choice that was refused or failed.
    pub(crate) fn clear_message(&self) -> Result<(), RuntimeError> {
        if self.status()? == PickStatus::Open {
            self.phase.set(Phase::Open { message: None })?;
        }
        Ok(())
    }
    fn start_session(&self, items: Vec<PickItem>) -> Result<Session, RuntimeError> {
        let mut keys = HashMap::with_capacity(items.len());
        for (index, item) in items.iter().enumerate() {
            if item.key.trim().is_empty() || keys.insert(item.key.clone(), index).is_some() {
                return Err(LayoutError::InvalidChild.into());
            }
        }
        let has_icons = items.iter().any(|item| item.icon.is_some());
        let generation = self.generation.get().wrapping_add(1);
        self.generation.set(generation);
        let session = Session {
            generation,
            items: items.into(),
            keys: Rc::new(keys),
            has_icons,
        };
        self.session.set(Some(session.clone()))?;
        Ok(session)
    }
    /// Closes a presented picker, including one showing why a choice failed.
    /// Returns whether it was presented. While a choice is pending the picker
    /// is not presented, so this changes nothing then and the result can
    /// still reopen it.
    ///
    /// # Errors
    /// Returns the signal read and write errors, such as `WriteDuringUpdate`
    /// or `Closed` after shutdown.
    pub fn close(&self) -> Result<bool, RuntimeError> {
        let open = self.status()? == PickStatus::Open;
        if open {
            self.phase.set(Phase::Closed)?;
        }
        Ok(open)
    }
    /// The session's current status. Reading creates no subscription.
    ///
    /// # Errors
    /// Returns the signal read errors, such as `Closed` after shutdown.
    pub fn status(&self) -> Result<PickStatus, RuntimeError> {
        let phase = self.phase.get()?;
        let result = match &phase {
            Phase::Pending { pending, .. } => pending.result()?,
            _ => None,
        };
        let session = self.session.get()?;
        Ok(self.presented(&phase, result, session.as_ref()).0)
    }
    /// The status a phase presents, with the message for a failed choice.
    fn presented(
        &self,
        phase: &Phase,
        result: Option<Result<(), String>>,
        session: Option<&Session>,
    ) -> (PickStatus, Option<String>) {
        let orphaned = session.is_some_and(|s| s.generation == self.orphaned.get());
        match phase {
            Phase::Closed => (PickStatus::Closed, None),
            Phase::Pending { .. } if result.is_none() => (PickStatus::Pending, None),
            _ if orphaned => (PickStatus::Closed, None),
            Phase::Open { message } => (PickStatus::Open, message.clone()),
            Phase::Pending { .. } => match result.and_then(Result::err) {
                Some(message) => (PickStatus::Open, Some(message)),
                None => (PickStatus::Closed, None),
            },
        }
    }
    /// Reads the presentation with dependencies, for a component's update.
    fn read_presented(
        &self,
        cx: &mut UpdateContext,
    ) -> Result<(PickStatus, Option<String>), RuntimeError> {
        let phase = cx.read(&self.phase)?;
        let session = cx.read(&self.session)?;
        let result = match &phase {
            Phase::Pending { pending, .. } => pending.read(cx)?,
            _ => None,
        };
        Ok(self.presented(&phase, result, session.as_ref()))
    }
    /// Hands the item at `index` of the open session to `choose` and applies
    /// its answer.
    fn choose(
        &self,
        cx: &mut EventContext,
        index: usize,
        choose: &RefCell<ChooseFn>,
    ) -> Result<(), RuntimeError> {
        let Some(session) = self.session.get()? else {
            return Ok(());
        };
        let Some(item) = session.items.get(index) else {
            return Ok(());
        };
        let generation = session.generation;
        let choice = {
            let mut choose = choose
                .try_borrow_mut()
                .map_err(|_| RuntimeError::BorrowConflict)?;
            choose(cx, item)?
        };
        // The callback may have opened a newer session through its captured
        // controller; its answer belongs to the session it was chosen from.
        if self.session.get()?.map(|session| session.generation) != Some(generation) {
            return Ok(());
        }
        match choice {
            PickChoice::Done => self.phase.set(Phase::Closed),
            PickChoice::Pending(pending) => {
                let choice = self.choices.get().wrapping_add(1);
                self.choices.set(choice);
                self.phase.set(Phase::Pending { choice, pending })
            }
            PickChoice::Refused(message) => self.phase.set(Phase::Open {
                message: Some(message),
            }),
        }
    }
}

/// The application's handling of a chosen item.
type ChooseFn = Box<dyn FnMut(&mut EventContext, &PickItem) -> Result<PickChoice, RuntimeError>>;

/// The picker's configuration, applied from the next opening.
#[derive(Clone)]
struct Config {
    matcher: PickMatcher,
    /// Fixed texts, bindings or roles of the installed string table.
    placeholder: TextSource,
    empty_text: TextSource,
    name: TextSource,
    name_chosen: bool,
    list_name: TextSource,
    width: f32,
    modal: bool,
    /// The query is a text of its own, not a search.
    text_entry: bool,
}

/// The ranked view of the open session that the content, its rows and its key
/// handler share.
#[derive(Default)]
struct View {
    query: String,
    session: Option<Session>,
    ranked: Rc<[usize]>,
}
impl View {
    /// The highlighted item: the user's choice while it was made under the
    /// current query and still matches, otherwise the best match.
    fn effective(&self, highlight: Option<&Highlight>) -> Option<usize> {
        highlight
            .filter(|h| h.query == self.query && self.ranked.contains(&h.item))
            .map(|h| h.item)
            .or_else(|| self.ranked.first().copied())
    }
    fn key_of(&self, index: usize) -> Option<String> {
        self.session
            .as_ref()
            .and_then(|session| session.items.get(index))
            .map(|item| item.key.clone())
    }
}

struct Shared {
    controller: QuickPickController,
    config: RefCell<Config>,
    choose: RefCell<ChooseFn>,
    view: RefCell<View>,
    /// The highlighted item's position in the session, as the content's last
    /// successful update resolved it, for the result list's items, which
    /// inspection reads without reading signals.
    highlighted: Cell<Option<usize>>,
}
impl Shared {
    fn is_modal(&self) -> bool {
        self.config.borrow().modal
    }
    /// Moves the highlight `along` the results, given its place and how many
    /// there are, and scrolls the row into view.
    fn step(&self, along: impl FnOnce(usize, usize) -> usize) -> Result<(), RuntimeError> {
        let highlight = self.controller.highlight.get()?;
        let view = self.view.borrow();
        let len = view.ranked.len();
        if len == 0 {
            return Ok(());
        }
        let current = view
            .effective(highlight.as_ref())
            .and_then(|item| view.ranked.iter().position(|e| *e == item))
            .unwrap_or(0);
        let item = view.ranked[along(current, len)];
        let query = view.query.clone();
        let key = view.key_of(item);
        drop(view);
        self.controller
            .highlight
            .set(Some(Highlight { query, item }))?;
        if let Some(key) = key {
            // The receipt is not needed: a mounted row is enough.
            let _ = self.controller.list.reveal(key)?;
        }
        Ok(())
    }
    fn choose(&self, cx: &mut EventContext, index: usize) -> Result<(), RuntimeError> {
        self.controller.choose(cx, index, &self.choose)
    }
    fn on_key(&self, cx: &mut EventContext, key: SearchKey) -> Result<(), RuntimeError> {
        const PAGE: usize = QuickPick::VISIBLE_ROWS;
        match key {
            // Single steps wrap; pages stop at the ends.
            SearchKey::Up => self.step(|at, len| wrapping_step(at, len, false)),
            SearchKey::Down => self.step(|at, len| wrapping_step(at, len, true)),
            SearchKey::PageUp => self.step(|at, _| at.saturating_sub(PAGE)),
            SearchKey::PageDown => self.step(|at, len| (at + PAGE).min(len - 1)),
            SearchKey::Submit => {
                let highlight = self.controller.highlight.get()?;
                let item = self.view.borrow().effective(highlight.as_ref());
                match item {
                    Some(item) => self.choose(cx, item),
                    None => Ok(()),
                }
            }
        }
    }
}

/// A searchable overlay that lists application-supplied [`PickItem`]s and
/// hands the one the user chooses to the application.
///
/// The picker wraps the application's content (`anchor`), which it lays out
/// as its own allocation, and presents over it, when its
/// [`QuickPickController`] opens, a panel with a [`SearchField`] and a
/// virtualized list of the session's items. Each row shows the item's optional
/// leading icon (in a shared icon column whenever any item in the session has
/// one), its label at the start and its detail and kind at the end, muted when
/// the item is disabled. The label has priority: it takes the width it needs,
/// leaving the detail up to a third of the row or whatever the label leaves,
/// and either text that does not fit ends in an ellipsis on one line.
/// [`CommandPalette`] is a `QuickPick` over the registered commands;
/// history lists and search results use the same interaction.
///
/// - **Surface.** Window-modal by default: the panel sits near the top of the
///   window (one control height below its top edge) over a dimmed backdrop,
///   Tab stays inside it, and a press on the backdrop closes it.
///   [`Self::nonmodal`] presents it instead as a nonmodal surface at the top
///   of the anchor, which closes on an outside press and when focus leaves it.
///   Escape, hiding or removing the picker, and window focus loss close it
///   either way. Opening focuses the search field, and closing restores the
///   previously focused component.
/// - **Filtering and ranking** are the [`PickMatcher`]'s, which is pure;
///   [`Self::matcher`] replaces it. An empty query lists every item in the
///   given order.
/// - **Keyboard.** Typing edits the query; Up and Down move the highlight,
///   wrapping at the ends, and Page Up and Page Down move it by
///   [`Self::VISIBLE_ROWS`], all without leaving the field. A new query
///   highlights its best match. Enter chooses the highlighted item. Escape
///   first clears a non-empty query and then closes the picker, as
///   [`SearchField`] documents; a pointer press and release on a row chooses
///   it.
/// - **Choosing.** The choose callback runs in the event phase with the
///   chosen item, disabled ones included, and answers with a [`PickChoice`]:
///   [`PickChoice::Done`] closes the picker, [`PickChoice::Pending`] closes it
///   and reopens it with a message if the result later fails, and
///   [`PickChoice::Refused`] keeps it open with a message above the list, so
///   no choice is skipped silently. An error from the callback is returned
///   from the input call and leaves the picker as it was. Follow-up work
///   queued with [`EventContext::defer`] runs after `Done` or `Pending` has
///   closed the picker.
///
/// Configuration ([`Self::matcher`], [`Self::placeholder`],
/// [`Self::empty_text`], [`Self::name`], [`Self::list_name`], [`Self::width`],
/// [`Self::nonmodal`]) applies from the next opening when the picker is
/// described again, and a new description's choose callback replaces the old
/// one. The controller is fixed when the picker mounts; a description with a
/// different controller is ignored, so give a picker with another controller
/// a different key.
/// A failed Pending choice reopens the same session with its existing settings;
/// only a new controller opening adopts the latest description. Closed inspection
/// keeps the last session's configured name. String-table changes still resolve
/// the active configuration's text roles immediately. Equivalent descriptions
/// schedule no layout; choose callbacks are replaced immediately.
///
/// # Inspection and tests
///
/// Inspection reports a `Dialog` (modal) or `Popover` with the picker's name
/// and `open`, `status` and `modal` properties. The existing `surface`
/// address bounds its parts: find that address, then query its exposed
/// `search` part and, while there are results, its `options` part, the result
/// list. The search's `clipboard` menu belongs to that nested scope, rather
/// than to the picker.
///
/// - **Search.** The search field is a `SearchInput` with the picker's name.
/// - **Results.** The result list is a `ListBox` named by
///   [`Self::list_name`], whose value is its row count and which offers
///   `Scroll` while it overflows, with one item per result in ranked order:
///   the item's label, `selected` on the highlighted result, `disabled` for a
///   disabled item, its shortcut, and the `Activate` action for an enabled
///   one; a disabled item offers no action, although a click on it still
///   reaches the choose callback (see [`PickItem::disabled`]). The highlight is
///   as of the picker's last update, as the rows show it. Each result is also
///   a `Button` component.
/// - **Clicking.** While the picker is open, a result placed in view gives its
///   item its rectangle, so
///   [`Driver::click_item`](crate::testing::Driver::click_item) clicks it; a
///   result outside the view has none, a partly visible one reports its
///   visible part, and Up or Down in the search field, which reveal the
///   highlight, or the wheel bring a result into view. A click is pointer
///   input, so on a disabled item it runs the choose callback with that
///   item, as a press and release on its row does, although the item offers
///   no action.
/// - **Identity.** The list is recreated whenever the query or the session
///   changes, even when the results stay the same, so a [`WidgetId`] held
///   from before reports `Unmounted` once the next flush has reconciled the
///   new list; look the part up again after each change. A new list has no
///   rectangles before its first layout. A changed message or a translated
///   list name keeps the list and updates its name in place.
/// - **Empty and closed.** Without results the empty-state text replaces the
///   list, so there is no `ListBox` and no `options` part. While the picker is
///   closed its surface is hidden: the items have no bounds and `click_item`
///   refuses them through its reveal.
///
/// [Content search](crate::Runtime::content_search) finds the picker's own
/// content like any other unless [`Self::searchable`] turns that off, as a
/// picker that presents content search results does so that it never finds
/// its own previous results. The anchor is searched either way.
///
/// A test clicks a result through the `options` part:
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::prelude::*;
/// use pert_ui::testing::*;
/// use std::{cell::RefCell, rc::Rc};
///
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
/// ui.set_viewport(Viewport::new(800.0, 600.0, 1.0)?)?;
/// let picker = QuickPickController::new(&ui);
/// let chosen = Rc::new(RefCell::new(None));
/// let record = chosen.clone();
/// let app = ui.mount_tree(
///     QuickPick::new(picker.clone(), Label::new("Document").key("doc"), move |_, item| {
///         *record.borrow_mut() = Some(item.key.clone());
///         Ok(PickChoice::Done)
///     })
///     .key("app"),
/// )?;
/// picker.open(vec![PickItem::new("colors", "Colors"), PickItem::new("knobs", "Knobs")])?;
/// let mut driver = Driver::new(&mut ui);
/// driver.settle()?;
/// let surface = driver.find(&app, &["surface"])?;
/// let options = driver.exposed_part(&surface, "options")?;
/// assert_eq!(driver.semantics(&options)?.items[1].name.as_deref(), Some("Knobs"));
/// driver.click_item(&options, 1)?;
/// assert_eq!(chosen.borrow().as_deref(), Some("knobs"));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::{
///     Element, KeyAction, KeyCode, Label, PickChoice, PickItem, PickStatus, QuickPick,
///     QuickPickController, Runtime,
/// };
/// use std::{cell::RefCell, rc::Rc, time::Duration};
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
/// ui.set_viewport(pert_ui::Viewport::new(800.0, 600.0, 1.0)?)?;
/// let picker = QuickPickController::new(&ui);
/// let chosen = Rc::new(RefCell::new(None));
/// let record = chosen.clone();
/// ui.mount_tree(Element::new(
///     "app",
///     QuickPick::new(
///         picker.clone(),
///         Element::new("doc", Label::new("Document")),
///         move |_, item| {
///             *record.borrow_mut() = Some(item.key.clone());
///             Ok(PickChoice::Done)
///         },
///     )
///     .name("Go to page"),
/// ))?;
/// picker.open(vec![
///     PickItem::new("colors", "Colors").kind("Page"),
///     PickItem::new("knobs", "Knobs").kind("Page"),
/// ])?;
/// ui.flush(Duration::ZERO)?;
/// // Focus is in the search field: type, then choose the best match.
/// ui.text_input("kn")?;
/// ui.key_input(KeyCode::Enter, KeyAction::Press)?;
/// ui.flush(Duration::ZERO)?;
/// assert_eq!(chosen.borrow().as_deref(), Some("knobs"));
/// assert_eq!(picker.status()?, PickStatus::Closed);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// Mark the picker's own element with [`Element::with_pass_through`] to let
/// the pointer through where its anchor does. Its open surface still claims
/// the pointer.
#[must_use]
pub struct QuickPick {
    shared: Rc<Shared>,
    /// Identifies this mount as the controller's owner.
    token: OwnerToken,
    anchor: Option<Element>,
    /// The panel's name; its search field carries it too.
    name: DefaultedName,
    /// A new description's configuration, adopted when the next session opens.
    described: Option<Config>,
    session_generation: Option<u64>,
    shown: bool,
    /// The failed choice the presented session reopened with, if any.
    shown_choice: Option<u64>,
    status: PickStatus,
    searchable: bool,
}
description_debug!(QuickPick);
impl QuickPick {
    /// The preferred width of the panel, 520 logical pixels, narrowed to the
    /// window; [`Self::width`] changes it.
    pub const DEFAULT_WIDTH: Length = Length::from_u16(520);
    /// The number of rows the list shows before it scrolls, and the distance
    /// Page Up and Page Down move the highlight.
    pub const VISIBLE_ROWS: usize = 10;

    /// Wraps `anchor` and presents the picker `controller` opens over it,
    /// calling `choose` with each item the user chooses; see the type
    /// documentation. The controller is claimed when the picker mounts, not
    /// here.
    ///
    /// Timing class: [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input).
    pub fn new(
        controller: QuickPickController,
        anchor: Element,
        choose: impl FnMut(&mut EventContext, &PickItem) -> Result<PickChoice, RuntimeError> + 'static,
    ) -> Self {
        let picker = Self {
            name: DefaultedName::library(TextSource::default()),
            shared: Rc::new(Shared {
                controller,
                config: RefCell::new(Config {
                    matcher: PickMatcher::fuzzy(),
                    placeholder: crate::StringRole::SearchPlaceholder.into(),
                    empty_text: crate::StringRole::NoMatches.into(),
                    name: TextSource::default(),
                    name_chosen: false,
                    list_name: crate::StringRole::PickerResults.into(),
                    width: Self::DEFAULT_WIDTH.get(),
                    modal: true,
                    text_entry: false,
                }),
                choose: RefCell::new(Box::new(choose)),
                view: RefCell::new(View::default()),
                highlighted: Cell::new(None),
            }),
            token: OwnerToken::default(),
            anchor: Some(anchor),
            described: None,
            session_generation: None,
            shown: false,
            shown_choice: None,
            status: PickStatus::Closed,
            searchable: true,
        };
        picker.default_name(crate::StringRole::PickerName)
    }
    /// Presents the picker as a nonmodal surface at the top of the anchor
    /// instead of a window-modal one; see the type documentation.
    pub fn nonmodal(self) -> Self {
        self.shared.config.borrow_mut().modal = false;
        self
    }
    /// Takes the query as a text of its own, such as a path: the owner lists
    /// what goes with it, every item in its order, and Escape closes the
    /// picker without clearing it first.
    pub(crate) fn text_entry(self) -> Self {
        self.shared.config.borrow_mut().text_entry = true;
        self.matcher(PickMatcher::new(|_, _| Some(0)))
    }
    /// Replaces the matching and ranking policy, [`PickMatcher::fuzzy`] by
    /// default.
    pub fn matcher(self, matcher: PickMatcher) -> Self {
        self.shared.config.borrow_mut().matcher = matcher;
        self
    }
    /// Sets the search field's hint text as a [`TextSource`]: fixed text, a
    /// binding the hint follows, or a [`StringRole`](crate::StringRole) of the
    /// installed string table. By default the installed
    /// [`UiStrings`](crate::UiStrings) supply
    /// [`StringRole::SearchPlaceholder`](crate::StringRole::SearchPlaceholder),
    /// "Search" in English. The styling and icons of a
    /// [`RichText`](crate::RichText) are shown. Like the other settings, it
    /// applies from the next opening; a binding or role is read while the
    /// picker is open, so a change relabels it.
    pub fn placeholder(self, text: impl Into<TextSource>) -> Self {
        self.shared.config.borrow_mut().placeholder = text.into();
        self
    }
    /// Sets the text shown when no item matches the query, a [`TextSource`]
    /// like [`Self::placeholder`]. Without it the string table supplies
    /// [`StringRole::NoMatches`](crate::StringRole::NoMatches), "No matches"
    /// in English. Its styling and icons are shown.
    pub fn empty_text(self, text: impl Into<TextSource>) -> Self {
        self.shared.config.borrow_mut().empty_text = text.into();
        self
    }
    /// Sets the name inspection and assistive technology report for the
    /// panel and its search field. Without it the string table supplies
    /// [`StringRole::PickerName`](crate::StringRole::PickerName), "Quick pick"
    /// in English, and the element's label
    /// ([`Element::with_label`](crate::Element::with_label)) names the panel. A
    /// [`TextSource`] like [`Self::placeholder`]; only its plain text is used.
    pub fn name(self, name: impl Into<TextSource>) -> Self {
        self.with_name(name.into(), true)
    }
    /// Replaces the library's name, which an element's label still replaces.
    pub(crate) fn default_name(self, name: crate::StringRole) -> Self {
        self.with_name(name.into(), false)
    }
    fn with_name(mut self, name: TextSource, chosen: bool) -> Self {
        // A role reads in the installed table from the start, for inspection
        // before the first flush.
        let settings = self.shared.controller.query.ui_settings();
        let name = match name.role() {
            Some(role) => settings.library_text(None, role),
            None => name,
        };
        self.name = DefaultedName::new(name.clone(), chosen);
        let mut config = self.shared.config.borrow_mut();
        config.name = name;
        config.name_chosen = chosen;
        drop(config);
        self
    }
    /// Sets the name reported for the result list. Without it the string
    /// table supplies [`StringRole::PickerResults`](crate::StringRole::PickerResults),
    /// "Results" in English. A [`TextSource`] like [`Self::placeholder`]; only
    /// its plain text is used.
    pub fn list_name(self, name: impl Into<TextSource>) -> Self {
        self.shared.config.borrow_mut().list_name = name.into();
        self
    }
    /// Whether [content search](crate::Runtime::content_search) finds the
    /// picker's own content: its search field, its results and its
    /// messages. True by default, so a picker that lists application values
    /// can be searched like any other content. A picker that presents
    /// content search results, such as a "search everything" command, turns
    /// it off, so a later search never lists the picker's previous results
    /// as content. The anchor is searched either way.
    ///
    /// The choice is part of the picker's structure, fixed when it mounts;
    /// describe it again under a new key to change it.
    pub fn searchable(mut self, searchable: bool) -> Self {
        self.searchable = searchable;
        self
    }
    /// Sets the panel's preferred width, [`Self::DEFAULT_WIDTH`] by default;
    /// it is narrowed to the window. Any width greater than zero is valid;
    /// [`Length`] already excludes non-finite and negative values.
    ///
    /// # Errors
    /// Returns [`GeometryError::Empty`] for zero.
    pub fn width(self, width: Length) -> Result<Self, GeometryError> {
        if width.get() == 0.0 {
            return Err(GeometryError::Empty);
        }
        self.shared.config.borrow_mut().width = width.get();
        Ok(self)
    }
    /// Checks description ownership independently of presentation invalidation.
    pub(crate) fn same_controller(&self, next: &Self) -> bool {
        self.shared.controller.same(&next.shared.controller)
    }
    fn kind(&self) -> SurfaceKind {
        if self.shared.is_modal() {
            SurfaceKind::Dialog
        } else {
            SurfaceKind::ContextMenu
        }
    }
    /// The status this picker presents, from its last update.
    pub(crate) fn presented_status(&self) -> PickStatus {
        self.status
    }
}
impl Component for QuickPick {
    /// Its own place in the layout is its content's.
    fn presence(&self, children: &[Presence]) -> Presence {
        Presence::combined(children)
    }
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        if !self.same_controller(&next) {
            return None;
        }
        self.described = Some(next.shared.config.borrow().clone());
        // The new description's callback replaces the old one. A callback
        // running now (re-entrantly) keeps the old one.
        if let (Ok(mut current), Ok(mut new)) = (
            self.shared.choose.try_borrow_mut(),
            next.shared.choose.try_borrow_mut(),
        ) {
            std::mem::swap(&mut *current, &mut *new);
        }
        // Described settings do not affect the active session. Its next
        // generation wakes this owner and adopts the latest snapshot.
        None
    }
    fn mounted(&mut self) {
        self.shared.controller.owner.claim(&self.token);
    }
    fn unmounted(&mut self) {
        let controller = &self.shared.controller;
        if !controller.owner.is(&self.token) {
            return;
        }
        // A picker removed while presented, or while its session waits for a
        // pending result with the surface hidden, must not reappear in
        // another picker for the same session.
        let pending = matches!(controller.phase.get(), Ok(Phase::Pending { .. }));
        if (self.shown || pending)
            && let Ok(Some(session)) = controller.session.get()
        {
            controller.orphaned.set(session.generation);
        }
        controller.owner.clear();
    }
    fn take_children(&mut self) -> Vec<Element> {
        let Some(anchor) = self.anchor.take() else {
            return Vec::new();
        };
        let content = PickContent {
            shared: self.shared.clone(),
            message: None,
            list_serial: 0,
        };
        let frame = transient_panel_plain(Element::new("content", content).structural());
        let panel = PickPanel {
            shared: self.shared.clone(),
            frame: Cell::new(None),
            children: vec![Element::new("frame", frame).structural()],
        };
        vec![
            owned_content("anchor", anchor),
            // `Self::searchable` decides whether content search reaches the
            // picker's own content; the anchor above is searched either way.
            Element::new("surface", panel).with_searchable(self.searchable),
        ]
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        if !self.shared.controller.owner.claim(&self.token) {
            self.name.update(cx)?;
            // Another picker presents the controller. Stay subscribed to its
            // session so that this one claims it when the next session opens
            // after the other picker unmounted.
            cx.read(&self.shared.controller.phase)?;
            cx.read(&self.shared.controller.session)?;
            self.shown = false;
            self.status = PickStatus::Closed;
            return Ok(());
        }
        let (status, _) = self.shared.controller.read_presented(cx)?;
        let generation = cx
            .read_paint(&self.shared.controller.session)?
            .map(|session| session.generation);
        if status == PickStatus::Open && generation != self.session_generation {
            if let Some(config) = self.described.take() {
                self.name
                    .reconcile(DefaultedName::new(config.name.clone(), config.name_chosen));
                self.shared.config.replace(config);
            }
            self.session_generation = generation;
            // A new opening may replace an already visible session, so no
            // visibility transition is guaranteed to remeasure the panel.
            cx.request_layout();
        }
        self.name.update(cx)?;
        self.status = status;
        self.shown = status == PickStatus::Open;
        self.shown_choice = match self.shared.controller.phase.get()? {
            Phase::Pending { choice, .. } => Some(choice),
            _ => None,
        };
        Ok(())
    }
    fn child_visible(&self, key: &str) -> bool {
        if key != "surface" {
            return true;
        }
        if !self.shown || !self.shared.is_modal() {
            return self.shown;
        }
        // As a dialog: a closed modal picker stops blocking other windows
        // before its own window observes it, and so does one with a new
        // choice. Whether that failed is not asked here, since it runs
        // application code; a failure opens the picker again in its update.
        match self.shared.controller.phase.get() {
            Ok(Phase::Closed) => false,
            Ok(Phase::Pending { choice, .. }) => self.shown_choice == Some(choice),
            _ => true,
        }
    }
    fn child_surface(&self, key: &str) -> Option<SurfaceKind> {
        (key == "surface").then(|| self.kind())
    }
    fn dismiss_surface(
        &mut self,
        _: &mut EventContext,
        _: SurfaceDismissal,
    ) -> Result<(), RuntimeError> {
        self.shared.controller.close()?;
        self.shown = false;
        Ok(())
    }
    fn measure(&self, cx: &MeasureContext<'_>, a: Constraints) -> Result<Size, RuntimeError> {
        measure_anchor(cx, a)
    }
    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
        only_child_limits(cx)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        if place_anchor(cx, size)? {
            let area = if self.shared.is_modal() {
                // The runtime places a modal surface over the whole window.
                Rect::from_size(size)
            } else {
                // Centered on the anchor; the runtime keeps it inside the window.
                let panel = measure_in_window(cx.measurement(), 1)?;
                let x = (size.width() - panel.width()) / 2.0;
                let top = cx.measurement().metric(MetricRole::ControlHeight);
                rect(x, top, panel.width(), panel.height())?
            };
            cx.place(1, area)?;
        }
        Ok(())
    }
    fn inspect(&self) -> ComponentDetails {
        let mut d = ComponentDetails::default();
        d.properties
            .insert("open".into(), InspectValue::Bool(self.shown));
        d.properties.insert(
            "status".into(),
            InspectValue::Text(format!("{:?}", self.status)),
        );
        d.properties
            .insert("modal".into(), InspectValue::Bool(self.shared.is_modal()));
        let semantics = Semantics::new(if self.shared.is_modal() {
            SemanticRole::Dialog
        } else {
            SemanticRole::Popover
        });
        d.semantics = Some(
            self.name
                .report(semantics)
                .expanded(self.shown)
                .enabled_actions(self.shown.then_some(SemanticAction::Dismiss)),
        );
        d
    }
}

/// The surface root: for a modal picker the whole window with a dimmed
/// backdrop and the frame near its top, otherwise just the frame.
struct PickPanel {
    shared: Rc<Shared>,
    frame: Cell<Option<Rect>>,
    children: Vec<Element>,
}
impl PickPanel {
    fn outside_frame(&self, point: Point) -> bool {
        self.frame.get().is_some_and(|frame| !frame.contains(point))
    }
    fn frame_constraints(
        &self,
        cx: &MeasureContext<'_>,
        size: Size,
    ) -> Result<Constraints, RuntimeError> {
        let margin = cx.metric(MetricRole::GroupPadding);
        let width = self
            .shared
            .config
            .borrow()
            .width
            .min((size.width() - 2.0 * margin).max(0.0));
        let top = cx.metric(MetricRole::ControlHeight);
        let height = (size.height() - top - margin).max(0.0);
        Ok(Constraints::new(Some(width), Some(height))?)
    }
}
impl Component for PickPanel {
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.children)
    }
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(&self, cx: &MeasureContext<'_>, a: Constraints) -> Result<Size, RuntimeError> {
        let viewport = cx.viewport();
        let window = Size::new(viewport.width(), viewport.height())?;
        let frame = cx.measure(0, self.frame_constraints(cx, window)?)?;
        if self.shared.is_modal() {
            Ok(window)
        } else {
            fit(a, frame)
        }
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        let placed = if self.shared.is_modal() {
            let available = self.frame_constraints(cx.measurement(), size)?;
            let frame = fit(available, cx.measure(0, available)?)?;
            let top = cx.measurement().metric(MetricRole::ControlHeight);
            let x = centered(size.width(), frame.width());
            rect(x, top, frame.width(), frame.height())?
        } else {
            Rect::from_size(size)
        };
        self.frame.set(Some(placed));
        cx.place(0, placed)
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let size = p.size();
        let modal = self.shared.is_modal();
        if modal {
            p.fill_rect(Rect::from_size(size), p.color(ColorRole::Scrim));
        }
        if let Some(frame) = self.frame.get() {
            let shape = control_shape(p)?;
            let shadow = if modal { DIALOG_SHADOW } else { POPUP_SHADOW };
            p.with_part(PaintPart::Frame, |p| {
                p.shadow_shape(frame, shape, shadow, p.color(ColorRole::Shadow));
            });
        }
        Ok(())
    }
    fn modal_backdrop(&self, point: Point) -> Option<ModalBackdrop> {
        (self.shared.is_modal() && self.outside_frame(point)).then_some(ModalBackdrop::Dismisses)
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        if !self.shared.is_modal() {
            return Ok(InputOutcome::Ignored);
        }
        // The backdrop belongs to the picker: a press on it closes the
        // picker, and nothing passes through to the content below.
        if let PointerKind::Press(_) = event.kind()
            && let Some(point) = cx.to_local(event.position())
            && self.outside_frame(point)
        {
            self.shared.controller.close()?;
        }
        Ok(InputOutcome::Handled)
    }
    fn focus_within_changed(
        &mut self,
        _: &mut EventContext,
        within: bool,
    ) -> Result<(), RuntimeError> {
        if !within {
            self.shared.controller.close()?;
        }
        Ok(())
    }
}

/// The search field, the outcome message and the results, described from
/// the session in `update`.
struct PickContent {
    shared: Rc<Shared>,
    /// The outcome message last described; `None` before the first
    /// description. The session and query described are the shared view's.
    message: Option<Option<String>>,
    /// Increases when the results change, so the list starts at its top.
    list_serial: u64,
}
impl PickContent {
    fn describe(&self, message: Option<&str>) -> Result<Vec<Element>, RuntimeError> {
        let config = self.shared.config.borrow();
        let shared = self.shared.clone();
        let mut field = SearchField::new(self.shared.controller.query.clone())
            .placeholder(config.placeholder.clone())
            .on_key(move |cx, key| shared.on_key(cx, key));
        if config.text_entry {
            field = field.text_entry(self.shared.controller.select_text.clone());
        }
        let mut children = vec![
            Element::new("search", field)
                .structural()
                .with_label(config.name.clone())
                .expose_part("search"),
        ];
        if let Some(message) = message {
            children.push(
                Element::new("message", Label::new(message).color_role(ColorRole::Error))
                    .structural(),
            );
        }
        let view = self.shared.view.borrow();
        if view.ranked.is_empty() {
            children.push(
                Element::new(
                    "empty",
                    Label::new(config.empty_text.clone()).color_role(ColorRole::Muted),
                )
                .structural(),
            );
        } else if let Some(session) = &view.session {
            let source = ListSource::new(PickItems {
                shared: self.shared.clone(),
                session: session.clone(),
                ranked: view.ranked.clone(),
            });
            // A fixed source for this list: the list is replaced with a new
            // key whenever the results change.
            let items = self.shared.controller.query.map(move |_| source.clone())?;
            children.push(
                Element::new(
                    format!("results-{}", self.list_serial),
                    VirtualList::estimated(items, MetricRole::ControlHeight)?
                        .controller(self.shared.controller.list.clone())
                        .report_items(SemanticRole::ListBox),
                )
                .structural()
                .with_label(config.list_name.clone())
                .expose_part("options"),
            );
        }
        Ok(children)
    }
    /// The place of the result list among `children` parts: the last one,
    /// unless nothing matches.
    fn list_index(&self, children: usize) -> Option<usize> {
        if self.shared.view.borrow().ranked.is_empty() {
            None
        } else {
            children.checked_sub(1)
        }
    }
    fn list_height(&self, cx: &MeasureContext<'_>) -> Result<f32, RuntimeError> {
        let view = self.shared.view.borrow();
        let rows = view.ranked.len().min(QuickPick::VISIBLE_ROWS);
        let has_icons = view.session.as_ref().is_some_and(|s| s.has_icons);
        drop(view);
        let icon = if has_icons {
            cx.metric(MetricRole::IconSize)
        } else {
            0.0
        };
        let line = cx
            .text("Mg", None, TextStyle::Body)?
            .size()
            .height()
            .max(icon);
        let row = crate::ControlBox::new(cx, crate::ControlBoxKind::Framed).height(line);
        Ok(row * rows as f32)
    }
}
/// `size` within `available`, which may leave either axis unbounded.
fn fit(available: Constraints, size: Size) -> Result<Size, RuntimeError> {
    Ok(Size::new(
        available
            .width()
            .map_or(size.width(), |w| size.width().min(w)),
        available
            .height()
            .map_or(size.height(), |h| size.height().min(h)),
    )?)
}
impl Component for PickContent {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let session = cx.read(&self.shared.controller.session)?;
        let query = cx.read(&self.shared.controller.query)?;
        let (_, message) = self.shared.controller.read_presented(cx)?;
        // The rows read the highlight too; the result list's items read it
        // from here.
        let highlight = cx.read_paint(&self.shared.controller.highlight)?;
        let mut view = self.shared.view.borrow_mut();
        let results_changed =
            self.message.is_none() || view.session != session || view.query != query;
        if results_changed {
            let matcher = self.shared.config.borrow().matcher.clone();
            view.ranked = match &session {
                Some(session) => matcher.rank(&query, &session.items).into(),
                None => Rc::from([]),
            };
            view.query = query;
            view.session = session;
            self.list_serial = self.list_serial.wrapping_add(1);
        }
        let highlighted = view.effective(highlight.as_ref());
        drop(view);
        self.shared.highlighted.set(highlighted);
        if results_changed || self.message.as_ref() != Some(&message) {
            cx.request_children(self.describe(message.as_deref())?);
            self.message = Some(message);
        }
        Ok(())
    }
    fn measure(&self, cx: &MeasureContext<'_>, a: Constraints) -> Result<Size, RuntimeError> {
        let pad = cx.metric(MetricRole::ControlPaddingX);
        let gap = cx.metric(MetricRole::ItemGap);
        let width = a.width().unwrap_or(QuickPick::DEFAULT_WIDTH.get());
        let inner = (width - 2.0 * pad).max(0.0);
        let free = Constraints::new(Some(inner), None)?;
        let mut height = 2.0 * pad + gap * cx.len().saturating_sub(1) as f32;
        let list = self.list_index(cx.len());
        for index in 0..cx.len() {
            height += if Some(index) == list {
                self.list_height(cx)?
            } else {
                cx.measure(index, free)?.height()
            };
        }
        fit(a, Size::new(width, height)?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        let pad = cx.measurement().metric(MetricRole::ControlPaddingX);
        let gap = cx.measurement().metric(MetricRole::ItemGap);
        let inner = (size.width() - 2.0 * pad).max(0.0);
        let free = Constraints::new(Some(inner), None)?;
        let mut y = pad;
        let list = self.list_index(cx.len());
        for index in 0..cx.len() {
            let height = if Some(index) == list {
                (size.height() - y - pad).max(0.0)
            } else {
                cx.measure(index, free)?.height()
            };
            cx.place(index, rect(pad, y, inner, height)?)?;
            y += height + gap;
        }
        Ok(())
    }
    fn inspect(&self) -> ComponentDetails {
        // The results are the result list's items; see `PickItems`.
        let mut d = ComponentDetails::default();
        let view = self.shared.view.borrow();
        d.properties
            .insert("query".into(), InspectValue::Text(view.query.clone()));
        d.properties.insert(
            "results".into(),
            InspectValue::Number(view.ranked.len() as f64),
        );
        d.properties.insert(
            "message".into(),
            InspectValue::Bool(matches!(self.message, Some(Some(_)))),
        );
        d
    }
}

struct PickItems {
    shared: Rc<Shared>,
    session: Session,
    ranked: Rc<[usize]>,
}
impl ListItems for PickItems {
    fn len(&self) -> usize {
        self.ranked.len()
    }
    fn key(&self, index: usize) -> Option<String> {
        let item = *self.ranked.get(index)?;
        self.session.items.get(item).map(|item| item.key.clone())
    }
    fn build(&self, index: usize) -> Option<RowItem> {
        let position = *self.ranked.get(index)?;
        let item = self.session.items.get(position)?;
        // The end of the row: the detail, then the kind.
        let detail = [item.detail.as_deref(), item.kind.as_deref()]
            .into_iter()
            .flatten()
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        let description = [item.shortcut.as_deref(), item.kind.as_deref()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ");
        Some(
            PickRow {
                shared: self.shared.clone(),
                item: position,
                label: item.label.clone(),
                icon: item.icon.clone(),
                has_icon_column: self.session.has_icons,
                icon_area: Cell::new(None),
                description: (!description.is_empty()).then_some(description),
                enabled: !item.disabled,
                highlighted: false,
                press: Press::default(),
                labels_dirty: false,
                detail,
            }
            .into(),
        )
    }
    fn index_of(&self, key: &str) -> Option<usize> {
        let item = *self.session.keys.get(key)?;
        self.ranked.iter().position(|e| *e == item)
    }
    fn semantic_item(&self, index: usize) -> Option<SemanticItem> {
        let position = *self.ranked.get(index)?;
        let entry = self.session.items.get(position)?;
        let mut item = SemanticItem::new(entry.label.clone())
            .selected(self.shared.highlighted.get() == Some(position))
            .disabled(entry.disabled);
        if let Some(shortcut) = &entry.shortcut {
            item = item.shortcut(shortcut.clone());
        }
        Some(item.action(SemanticAction::Activate))
    }
}

/// One result: an optional leading icon column, the item's label at the start
/// and its detail and kind at the end; a pointer press and release on it
/// chooses the item.
struct PickRow {
    shared: Rc<Shared>,
    item: usize,
    label: String,
    icon: Option<IconSource>,
    has_icon_column: bool,
    icon_area: Cell<Option<Rect>>,
    description: Option<String>,
    enabled: bool,
    highlighted: bool,
    press: Press,
    detail: String,
    labels_dirty: bool,
}
impl PickRow {
    fn name_role(&self) -> ColorRole {
        if !self.enabled {
            ColorRole::Muted
        } else if self.highlighted {
            ColorRole::OnSelection
        } else {
            ColorRole::OnSurface
        }
    }
    fn labels(&self) -> Vec<Element> {
        let name_role = self.name_role();
        let detail_role = if self.enabled && self.highlighted {
            ColorRole::OnSelection
        } else {
            ColorRole::Muted
        };
        vec![
            Element::new(
                "name",
                Label::new(self.label.clone())
                    .overflow(TextOverflow::Ellipsis)
                    .color_role(name_role),
            )
            .structural(),
            Element::new(
                "detail",
                Label::new(self.detail.clone())
                    .overflow(TextOverflow::Ellipsis)
                    .style(TextStyle::Caption)
                    .color_role(detail_role),
            )
            .structural(),
        ]
    }
    fn icon_column(&self, metrics: &impl crate::MetricSource) -> (f32, f32) {
        if self.has_icon_column {
            let size = metrics.metric(MetricRole::IconSize);
            (size, size + metrics.metric(MetricRole::IconGap))
        } else {
            (0.0, 0.0)
        }
    }
}
impl Component for PickRow {
    fn retain_initial_children(&self) -> bool {
        true
    }
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        let labels = adopt(&mut self.label, next.label)
            | adopt(&mut self.detail, next.detail)
            | adopt(&mut self.enabled, next.enabled);
        let layout = adopt(&mut self.has_icon_column, next.has_icon_column)
            | adopt(&mut self.icon, next.icon);
        let paint = labels
            | adopt(&mut self.item, next.item)
            | adopt(&mut self.description, next.description);
        self.shared = next.shared;
        self.labels_dirty |= labels;
        invalidation(layout, paint)
    }
    fn take_children(&mut self) -> Vec<Element> {
        self.labels()
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        // The read invalidates this row whenever the highlight moves.
        let highlight = cx.read_paint(&self.shared.controller.highlight)?;
        let highlighted =
            self.shared.view.borrow().effective(highlight.as_ref()) == Some(self.item);
        if highlighted != self.highlighted || self.labels_dirty {
            self.highlighted = highlighted;
            self.labels_dirty = false;
            cx.request_children(self.labels());
        }
        Ok(())
    }
    fn measure(&self, cx: &MeasureContext<'_>, a: Constraints) -> Result<Size, RuntimeError> {
        let free = Constraints::new(None, None)?;
        let name = cx.measure(0, free)?;
        let detail = cx.measure(1, free)?;
        let (icon_size, icon_slot) = self.icon_column(cx);
        let height = crate::ControlBox::new(cx, crate::ControlBoxKind::Framed)
            .height(name.height().max(detail.height()).max(icon_size));
        let width = a
            .width()
            .unwrap_or(icon_slot + name.width() + detail.width());
        fit(a, Size::new(width, height)?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        let pad = cx.measurement().metric(MetricRole::ControlPaddingX);
        let gap = cx.measurement().metric(MetricRole::ItemGap);
        let free = Constraints::new(None, None)?;
        let available = (size.width() - 2.0 * pad).max(0.0);
        let (icon_size, raw_slot) = self.icon_column(cx.measurement());
        let icon_slot = raw_slot.min(available);
        let center = |height: f32| centered(size.height(), height);
        self.icon_area.set(
            if self.icon.is_some() && icon_size > 0.0 && available > 0.0 {
                let side = icon_size.min(size.height()).min(available);
                Some(rect(pad, center(side), side, side)?)
            } else {
                None
            },
        );
        let text_available = (available - icon_slot).max(0.0);
        let natural_name = cx.measure(0, free)?.width();
        let natural_detail = cx.measure(1, free)?.width();
        // The label comes first: it takes its width, keeping up to a third
        // of the row for the detail, which gets what the label leaves. Each
        // ends in an ellipsis when it does not fit, so a long detail such as
        // a location never hides the label.
        let spacing = if natural_detail > 0.0 { gap } else { 0.0 };
        let reserved = natural_detail.min(text_available / 3.0);
        let name_width = natural_name.min((text_available - reserved - spacing).max(0.0));
        let detail_width = natural_detail.min((text_available - name_width - spacing).max(0.0));
        let name = cx.measure(0, Constraints::new(Some(name_width), None)?)?;
        let detail = cx.measure(1, Constraints::new(Some(detail_width), None)?)?;
        cx.place(
            0,
            rect(
                pad + icon_slot,
                center(name.height()),
                name_width,
                name.height().min(size.height()),
            )?,
        )?;
        cx.place(
            1,
            rect(
                (size.width() - pad - detail_width).max(0.0),
                center(detail.height()),
                detail_width,
                detail.height().min(size.height()),
            )?,
        )
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let row = Rect::from_size(p.size());
        if self.highlighted {
            p.fill_rect(row, p.color(ColorRole::SelectionFocused));
        } else if self.press.hovered() {
            p.fill_rect(row, p.color(ColorRole::SurfaceHover));
        }
        if let (Some(icon), Some(area)) = (&self.icon, self.icon_area.get()) {
            p.icon(icon.clone(), area, p.color(self.name_role()))?;
        }
        Ok(())
    }
    fn hover_changed(&mut self, cx: &mut EventContext, hovered: bool) {
        self.press.hover_changed(cx, hovered);
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        // A disabled row is chosen too, for the application to say why it is.
        let (activated, outcome) = self.press.pointer(cx, event, true)?;
        if activated {
            self.shared.choose(cx, self.item)?;
        }
        Ok(outcome)
    }
    fn input_reset(&mut self) {
        self.press.reset();
    }
    fn inspect(&self) -> ComponentDetails {
        let mut d = ComponentDetails::default();
        d.properties
            .insert("highlighted".into(), InspectValue::Bool(self.highlighted));
        let mut semantics = Semantics::new(SemanticRole::Button)
            .name(self.label.clone())
            .disabled(!self.enabled)
            .enabled_actions([SemanticAction::Activate]);
        if let Some(description) = &self.description {
            semantics = semantics.description(description.clone());
        }
        d.semantics = Some(semantics);
        d
    }
}

#[cfg(test)]
mod tests;
