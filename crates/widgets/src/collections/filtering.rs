//! Matching, counting and restoring what a filter hides.

use crate::{ListItems, ListSelection, ListSource, RuntimeError, Signal};
use std::rc::Rc;

/// Decides whether a row's text matches a filter query.
///
/// The default, [`Self::substring`], keeps rows whose text contains the query,
/// ignoring case, the same rule content search uses. [`Self::fuzzy`] keeps
/// rows whose text contains the query's characters in order, as the command
/// palette does. [`Self::new`] takes any rule. A query that is empty or only
/// whitespace never reaches the matcher: it shows every row. A filter trims
/// any other query of leading and trailing whitespace before the matcher sees
/// it, while [`Self::matches`] takes the query exactly as given. To know which
/// rows a list filter shows, read [`ListFilter::items`](crate::ListFilter::items) instead of repeating
/// the match; code that does repeat it passes the trimmed query.
///
/// A matcher runs once per row on every query, on the UI thread, so it must be
/// deterministic, free of side effects and I/O, and cheap; its cost multiplied
/// by the rows filtered is the cost of a query.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::FilterMatcher;
/// assert!(FilterMatcher::substring().matches("ver", "Reverb"));
/// assert!(!FilterMatcher::substring().matches("rvb", "Reverb"));
/// assert!(FilterMatcher::fuzzy().matches("rvb", "Reverb"));
/// let prefix = FilterMatcher::new(|query, text| text.starts_with(query));
/// assert!(prefix.matches("Rev", "Reverb") && !prefix.matches("verb", "Reverb"));
/// ```
#[derive(Clone)]
#[must_use]
pub struct FilterMatcher(Rc<MatchFn>);
/// A matcher's rule: whether the text (second) matches the query (first).
type MatchFn = dyn Fn(&str, &str) -> bool;
impl FilterMatcher {
    /// Uses `matches(query, text)` as the rule.
    ///
    /// Timing class: [evaluation](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#evaluation).
    pub fn new(matches: impl Fn(&str, &str) -> bool + 'static) -> Self {
        Self(Rc::new(matches))
    }
    /// Keeps text containing the query, compared after Unicode lowercase
    /// mapping. The default. Every call on a thread returns the same rule, so
    /// describing a filter again with it does not reapply the query.
    pub fn substring() -> Self {
        thread_local! {
            static SUBSTRING: FilterMatcher = FilterMatcher::new(|query, text| {
                text.to_lowercase().contains(&query.to_lowercase())
            });
        }
        SUBSTRING.with(Clone::clone)
    }
    /// Keeps text containing the query's characters in order, as
    /// [`PickMatcher::fuzzy_score`](crate::PickMatcher::fuzzy_score) matches.
    /// Every call on a thread returns the same rule.
    pub fn fuzzy() -> Self {
        thread_local! {
            static FUZZY: FilterMatcher = FilterMatcher::new(|query, text| {
                crate::PickMatcher::fuzzy_score(query, text).is_some()
            });
        }
        FUZZY.with(Clone::clone)
    }
    /// Whether two matchers are the same rule instance, the test for
    /// reapplying a filter when it is described again.
    pub(crate) fn same(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
    /// Whether `text` matches `query` under this rule. The query is used as
    /// given; a filter passes it trimmed (see the [type](Self)).
    #[must_use]
    pub fn matches(&self, query: &str, text: &str) -> bool {
        (self.0)(query, text)
    }
}
impl Default for FilterMatcher {
    fn default() -> Self {
        Self::substring()
    }
}
impl std::fmt::Debug for FilterMatcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FilterMatcher").finish_non_exhaustive()
    }
}

/// How many rows a filter shows of how many it examined.
///
/// For a list or a table, `total` is the source's row count and `shown` the
/// rows that match. For a tree, `total` counts the nodes the source already
/// knows (see [`TreeItems::known_children`](crate::TreeItems::known_children))
/// and `shown` the nodes that match, without the ancestors shown around them.
/// Without a query both are the full count after filtering has been evaluated.
/// A tree reports zero until its first filter, avoiding an eager hierarchy walk.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct FilterCounts {
    /// Rows that match.
    pub shown: usize,
    /// Rows examined.
    pub total: usize,
}
impl FilterCounts {
    /// The counts without a filter.
    pub(crate) fn all(total: usize) -> Self {
        Self {
            shown: total,
            total,
        }
    }
}

/// What applying a filter changed, returned by every filter's `filter` method.
///
/// Besides the counts it names where keyboard navigation should go when the
/// active item disappeared: the nearest row still shown, by the order before
/// the filter changed. Applying a filter never moves the active item itself;
/// [`CollectionFilter`](crate::CollectionFilter) moves it while the collection has focus, and without
/// focus only as its [`HiddenActive`] policy says.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub struct FilterOutcome {
    /// The rows shown and examined.
    pub counts: FilterCounts,
    /// The nearest row still shown when the active item was shown before and
    /// is hidden now: the first remaining row after it, else the last one
    /// before it. `None` when the active item is still shown, was not shown,
    /// or no row remains.
    pub nearest_active: Option<String>,
}
impl FilterOutcome {
    pub(crate) fn new(counts: FilterCounts, hidden: Option<Hidden>) -> Self {
        Self {
            counts,
            nearest_active: hidden.map(|hidden| hidden.nearest),
        }
    }
}

/// What a [`CollectionFilter`](crate::CollectionFilter) does with an active item that a filter change
/// leaves hidden while focus is outside the collection, chosen with
/// [`CollectionFilter::hidden_active`](crate::CollectionFilter::hidden_active).
///
/// With focus in the collection the active item always moves to the nearest
/// row still shown, whatever the policy; see the "Selection and focus"
/// paragraph of [`CollectionFilter`](crate::CollectionFilter). The policy acts once per delivered
/// filter change (an applied query, a table's or tree's source replacement,
/// or both), after the change, on the item the selection holds as active
/// then. It moves only the active item: in
/// [`SelectionMode::Single`](crate::SelectionMode::Single) the selection
/// follows it, and in [`SelectionMode::Multiple`](crate::SelectionMode::Multiple)
/// hidden selected keys stay selected, since the selection is never pruned.
/// Its writes go through [`ListSelection::set_active`](crate::ListSelection::set_active) and are reported as
/// application writes.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum HiddenActive {
    /// It stays active and hidden, and is shown again when the filter
    /// clears. The default, and the behavior before this option.
    #[default]
    Keep,
    /// It moves to the nearest row still shown, as it does while the
    /// collection has focus: the transition [`FilterOutcome::nearest_active`]
    /// describes. Only a change that hid the current active item, with a row
    /// remaining, moves it. An item that was already hidden, one that no row
    /// remains for, and one the application made active after the change
    /// hid another stay where they are. A table or tree reports only its
    /// latest source replacement, so when two replacements arrive before one
    /// delivery and the first hid the item, the second finds it already
    /// hidden and it stays.
    Nearest,
    /// No item stays active: an active item that is hidden after the change
    /// is cleared, whether this change hid it or an earlier one did, and
    /// whether or not a row remains. When a delivered filter change is
    /// evaluated with focus outside the collection, the active item is
    /// therefore shown, or there is none, afterwards. That says nothing about
    /// later application writes, nor about a change evaluated while the
    /// collection has focus, which keeps a hidden active item when no row
    /// remains.
    Clear,
}
impl HiddenActive {
    /// The name inspection reports.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Keep => "keep",
            Self::Nearest => "nearest",
            Self::Clear => "clear",
        }
    }
}

/// The active item a change hid, and the nearest one still shown.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Hidden {
    pub(crate) key: String,
    pub(crate) nearest: String,
}
impl Hidden {
    /// What going from the rows `before` to `after` hid of `selection`:
    /// nothing when its active item was not shown before or no row is left.
    pub(crate) fn by(
        before: &dyn ListItems,
        after: &dyn ListItems,
        selection: &ListSelection,
    ) -> Result<Option<Self>, RuntimeError> {
        let active = selection.active().get()?;
        Ok(
            active
                .and_then(|key| nearest(before, after, &key).map(|nearest| Self { key, nearest })),
        )
    }
}

/// The rows of a source that a filter shows.
struct FilteredRows {
    inner: ListSource,
    shown: Vec<usize>,
}
impl ListItems for FilteredRows {
    fn len(&self) -> usize {
        self.shown.len()
    }
    fn key(&self, index: usize) -> Option<String> {
        self.inner.key(*self.shown.get(index)?)
    }
    fn build(&self, index: usize) -> Option<crate::RowItem> {
        self.inner.build(*self.shown.get(index)?)
    }
    fn index_of(&self, key: &str) -> Option<usize> {
        let inner = self.inner.index_of(key)?;
        self.shown.binary_search(&inner).ok()
    }
    fn text(&self, index: usize) -> Option<String> {
        self.inner.text(*self.shown.get(index)?)
    }
}

/// The trimmed query, or `None` when it shows every row.
pub(crate) fn effective(query: &str) -> Option<&str> {
    let query = query.trim();
    (!query.is_empty()).then_some(query)
}

/// Restricts `source` to the rows whose text matches `query`. Rows offering no
/// text never match a query.
pub(crate) fn restrict(
    source: &ListSource,
    query: Option<&str>,
    matcher: &FilterMatcher,
) -> (ListSource, FilterCounts) {
    let total = source.len();
    let Some(query) = query else {
        return (source.clone(), FilterCounts::all(total));
    };
    let shown: Vec<usize> = (0..total)
        .filter(|&index| {
            source
                .text(index)
                .is_some_and(|text| matcher.matches(query, &text))
        })
        .collect();
    let counts = FilterCounts {
        shown: shown.len(),
        total,
    };
    let rows = FilteredRows {
        inner: source.clone(),
        shown,
    };
    (ListSource::new(rows), counts)
}

/// The nearest row of `after` to `key`'s place in `before`, when `key` was a
/// row of `before` and is not one of `after`.
///
/// Linear in the rows: membership in `after` is collected once, so a source
/// whose `index_of` is a linear search is not searched again per row.
fn nearest(before: &dyn ListItems, after: &dyn ListItems, key: &str) -> Option<String> {
    if after.is_empty() || after.index_of(key).is_some() {
        return None;
    }
    let at = before.index_of(key)?;
    let kept: std::collections::HashSet<String> = (0..after.len())
        .filter_map(|index| after.key(index))
        .collect();
    let remaining = |index: usize| before.key(index).filter(|k| kept.contains(k));
    (at + 1..before.len())
        .find_map(remaining)
        .or_else(|| (0..at).rev().find_map(remaining))
}

/// The latest replacement of a table's or tree's source.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct Replacement {
    /// Counts the replacements.
    pub(crate) revision: u64,
    pub(crate) hidden: Option<Hidden>,
}
impl Replacement {
    pub(crate) fn publish(
        replaced: &Signal<Self>,
        hidden: Option<Hidden>,
    ) -> Result<(), RuntimeError> {
        let revision = replaced.get()?.revision.wrapping_add(1);
        replaced.set(Self { revision, hidden })
    }
}
