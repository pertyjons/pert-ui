//! Finding a row by typing the start of its text.

use super::VirtualList;
use crate::{EventContext, RuntimeError, collections::list_selection::Gesture};
use std::time::Duration;

/// How long after a character the next one still belongs to the same search.
const PAUSE: Duration = Duration::from_secs(1);

/// What has been typed to find a row.
#[derive(Debug, Default)]
pub(super) struct Find {
    pub(super) offered: bool,
    /// In lower case; empty while no search runs.
    typed: String,
    /// When the last character came.
    at: Duration,
}
impl Find {
    /// Whether a character typed at `now` belongs to what was typed before it.
    pub(super) fn is_running(&self, now: Duration) -> bool {
        self.offered && !self.typed.is_empty() && now.saturating_sub(self.at) <= PAUSE
    }
    pub(super) fn end(&mut self) {
        self.typed.clear();
    }
    /// Adds `text`, and returns what a row has to start with and whether the
    /// active row may be the one. `None` when nothing is searched for.
    fn extend(&mut self, text: &str, now: Duration) -> Option<(&str, bool)> {
        if !self.offered || text.is_empty() || text.chars().any(char::is_control) {
            return None;
        }
        if !self.is_running(now) {
            self.end();
        }
        let starts = self.typed.is_empty();
        if starts && text.trim().is_empty() {
            return None;
        }
        self.typed.push_str(&text.to_lowercase());
        self.at = now;
        let first = self.typed.chars().next()?;
        // One character again and again steps through the rows it starts.
        if self.typed.chars().all(|typed| typed == first) {
            return Some((&self.typed[..first.len_utf8()], false));
        }
        Some((&self.typed, !starts))
    }
}

impl VirtualList {
    /// Ends the search of an owner that moved the active row itself.
    pub(crate) fn end_find(&mut self) {
        self.find.end();
    }
    /// Makes the next row whose text starts with what was typed the active one,
    /// as an arrow key would.
    pub(super) fn find_typed(
        &mut self,
        cx: &mut EventContext,
        text: &str,
    ) -> Result<(), RuntimeError> {
        let (Some(_), Some(items)) = (&self.selection, &self.snapshot) else {
            return Ok(());
        };
        let Some((wanted, stays)) = self.find.extend(text, cx.now()) else {
            return Ok(());
        };
        let count = items.len();
        let first = match self.active_index {
            Some(active) if stays => active,
            Some(active) => active + 1,
            None => 0,
        };
        let starts = |index: &usize| {
            let text = items.text(*index);
            text.is_some_and(|text| text.to_lowercase().starts_with(wanted))
        };
        let found = (first..count).chain(0..first.min(count)).find(starts);
        match found {
            Some(index) => self.choose(
                cx,
                index,
                Gesture::Move {
                    extend: false,
                    keep: false,
                },
            ),
            None => Ok(()),
        }
    }
}
