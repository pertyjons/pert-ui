//! The rules for looking for fallback fonts: which characters need ink, and how
//! much each preparation and each turn may search.

use super::registry::NegativeKey;
use std::collections::HashMap;

/// Aggregate candidate-face budget shared across one text-preparation or fit
/// operation (including fit retries).
pub(super) const MAX_OPERATION_CANDIDATES: usize = 32;

/// How many times the search for one character can run out of its budget of
/// [`MAX_OPERATION_CANDIDATES`] faces before the character counts as absent,
/// which bounds a provider that never gets further.
pub(super) const MAX_SEARCH_TURNS: u16 = 256;

/// How many turns in a row a waiting search can miss before it is forgotten.
const MAX_MISSED_TURNS: u64 = 64;

/// The searches that go on from turn to turn, until none is left.
///
/// Every turn gives each search one budget, however often its text is prepared
/// meanwhile. A run ends for any provider and any text: a search has a limited
/// number of turns, and a run that searched for more characters than the
/// negative cache remembers starts no new ones, since it would forget the first
/// before it found the last.
#[derive(Debug, Default)]
pub(super) struct SearchRun {
    /// Text was prepared this turn before one of its searches ended.
    pub(super) unfinished: bool,
    turn: u64,
    waiting: HashMap<NegativeKey, WaitingSearch>,
    absent: usize,
    absent_bytes: usize,
}

/// A search that waits for its next turn.
#[derive(Clone, Copy, Debug)]
struct WaitingSearch {
    /// How many times it ran out of its budget.
    turns: u16,
    /// The last turn that prepared its text.
    turn: u64,
}

impl SearchRun {
    /// Whether the search for `key` already had its budget this turn.
    pub(super) fn waits(&self, key: &NegativeKey) -> bool {
        self.waiting
            .get(key)
            .is_some_and(|search| search.turn == self.turn)
    }

    /// Whether the run searches for as many characters as it can.
    pub(super) fn refuses(&self, key: &NegativeKey) -> bool {
        !self.waiting.contains_key(key)
            && (self.waiting.len() >= MAX_NEGATIVE_CACHE_ENTRIES
                || self.absent >= MAX_NEGATIVE_CACHE_ENTRIES
                || self.absent_bytes >= MAX_NEGATIVE_CACHE_BYTES)
    }

    /// Lets the search for `key` wait for the next turn, or returns `false`
    /// when it has had all of them. `searched` tells whether it used the budget
    /// itself, and not another search in its text.
    pub(super) fn wait(&mut self, key: &NegativeKey, searched: bool) -> bool {
        let turns = self.waiting.get(key).map_or(0, |search| search.turns) + u16::from(searched);
        if turns >= MAX_SEARCH_TURNS {
            return false;
        }
        let turn = self.turn;
        self.waiting
            .insert(key.clone(), WaitingSearch { turns, turn });
        true
    }

    /// Ends the search for `key`, which found no font.
    pub(super) fn end_absent(&mut self, key: &NegativeKey) {
        self.waiting.remove(key);
        self.absent += 1;
        self.absent_bytes += key.bytes();
    }

    /// Starts the next turn, without the searches whose texts are gone. A window
    /// that is painted seldom can miss some turns.
    pub(super) fn next_turn(&mut self) {
        let ended = self.turn;
        self.waiting
            .retain(|_, search| ended - search.turn < MAX_MISSED_TURNS);
        self.unfinished = false;
        self.turn += 1;
    }

    /// Whether anything is left to forget by [`Self::end`].
    pub(super) fn active(&self) -> bool {
        self.unfinished || self.absent > 0 || !self.waiting.is_empty()
    }

    /// Ends the run.
    pub(super) fn end(&mut self) {
        *self = Self {
            turn: self.turn,
            ..Self::default()
        };
    }
}

/// The bit in a component's font dependency mask for text prepared before the
/// search for one of its characters ended. The bits below are font roles and
/// icons.
pub(crate) const UNFINISHED_SEARCH: u64 = 1 << 63;

/// Maximum number of entries in the session-wide definitive-absence negative
/// cache.
pub(super) const MAX_NEGATIVE_CACHE_ENTRIES: usize = 4096;

/// Approximate byte cap for the session-wide negative cache (1 MiB).
pub(super) const MAX_NEGATIVE_CACHE_BYTES: usize = 1024 * 1024;

/// Inclusive scalar ranges that legitimately require no visible glyph ink on
/// their own (joiners, variation selectors, bidi controls, soft hyphen, tag
/// characters, BOM and inline object replacement).
const IGNORABLE_INK_RANGES: &[(char, char)] = &[
    ('\u{00AD}', '\u{00AD}'),   // Soft hyphen
    ('\u{034F}', '\u{034F}'),   // Combining grapheme joiner
    ('\u{061C}', '\u{061C}'),   // Arabic letter mark
    ('\u{180B}', '\u{180F}'),   // Mongolian free variation selectors + MVS
    ('\u{200B}', '\u{200F}'),   // ZWSP, ZWNJ, ZWJ, LRM, RLM
    ('\u{202A}', '\u{202E}'),   // Bidi embeddings/overrides/pop
    ('\u{2060}', '\u{206F}'),   // Word joiner, invisible math ops, bidi isolates
    ('\u{FE00}', '\u{FE0F}'),   // Variation selectors 1..16
    ('\u{FEFF}', '\u{FEFF}'),   // BOM / ZWNBSP
    ('\u{FFFC}', '\u{FFFC}'),   // Object replacement (inline gap)
    ('\u{E0000}', '\u{E007F}'), // Tag characters
    ('\u{E0100}', '\u{E01EF}'), // Variation selectors supplement
];

/// Returns `true` when `ch` legitimately produces no visible glyph ink on its
/// own and must not trigger missing-glyph or blank-outline fallback.
pub(super) fn is_ignorable_for_ink(ch: char) -> bool {
    ch.is_whitespace()
        || ch.is_control()
        || IGNORABLE_INK_RANGES
            .iter()
            .any(|&(lo, hi)| ch >= lo && ch <= hi)
}

/// Returns `true` when `cluster_text` contains at least one scalar that expects
/// visible ink.
pub(super) fn cluster_needs_ink(cluster_text: &str) -> bool {
    cluster_text.chars().any(|ch| !is_ignorable_for_ink(ch))
}

/// Aggregate work budget for one shaping or truncation operation.
#[derive(Clone, Copy, Debug)]
pub(super) struct FallbackBudget {
    pub(super) remaining_candidates: usize,
    /// The result may improve on another attempt, so it is not cached.
    pub(super) hit_limit: bool,
    /// A search stopped at the candidate budget and can go on later.
    pub(super) unfinished: bool,
}

impl FallbackBudget {
    pub(super) const fn new() -> Self {
        Self {
            remaining_candidates: MAX_OPERATION_CANDIDATES,
            hit_limit: false,
            unfinished: false,
        }
    }
}

#[cfg(test)]
mod tests;
