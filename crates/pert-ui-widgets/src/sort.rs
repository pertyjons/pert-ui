//! Ordering records before presenting them in a collection or choice control.

use std::cmp::Ordering;

/// Which way to order an ascending comparison.
///
/// Applications choose the fields, group boundaries and tie policy. Sorting
/// records leaves their identities intact. A [`TableSort`](crate::TableSort)
/// pairs this direction with a column key.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SortDirection {
    /// Smallest first. A table header shows an upward arrow.
    Ascending,
    /// Largest first. A table header shows a downward arrow.
    Descending,
}

impl SortDirection {
    /// Returns the opposite direction. This changes no records or selection.
    #[must_use]
    pub const fn reversed(self) -> Self {
        match self {
            Self::Ascending => Self::Descending,
            Self::Descending => Self::Ascending,
        }
    }

    /// Applies this direction to one ascending comparison, preserving ties.
    /// Use inside a slice's `sort_by` to sort in place. Chain a comparison
    /// afterwards to keep a secondary field ascending in both directions.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::SortDirection;
    /// let direction = SortDirection::Ascending.reversed();
    /// let mut rows = [(1, "C"), (2, "B"), (2, "A")];
    /// rows.sort_by(|a, b| direction.apply(a.0.cmp(&b.0)).then(a.1.cmp(b.1)));
    /// assert_eq!(rows, [(2, "A"), (2, "B"), (1, "C")]);
    /// ```
    #[must_use]
    pub const fn apply(self, ascending: Ordering) -> Ordering {
        match self {
            Self::Ascending => ascending,
            Self::Descending => ascending.reverse(),
        }
    }

    /// Collects a finite input into a vector and stably sorts it using an
    /// ascending comparison. Equal items keep their input order either way.
    ///
    /// Consumes the iterator. Pass owned records or use `iter().cloned()` to
    /// keep the original collection. This materializes every item and may
    /// allocate scratch space. For large or lazy sources, sort an index or
    /// ask the data source for the required order. Sort groups separately
    /// when their boundaries matter.
    ///
    /// # Panics
    /// The comparison must define a total order, as required by [`slice::sort_by`].
    /// Sorting may panic if it does not.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::prelude::*;
    /// let names = SortDirection::Descending.sorted_by(
    ///     [Choice::new(1, "Ash"), Choice::new(2, "Oak")],
    ///     |a, b| a.label().cmp(b.label()),
    /// );
    /// assert_eq!(*names[0].value(), 2);
    /// ```
    #[must_use]
    pub fn sorted_by<T>(
        self,
        items: impl IntoIterator<Item = T>,
        mut compare: impl FnMut(&T, &T) -> Ordering,
    ) -> Vec<T> {
        let mut items: Vec<_> = items.into_iter().collect();
        items.sort_by(|a, b| self.apply(compare(a, b)));
        items
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direction_preserves_ties_and_reverses_twice() {
        let rows = [(1, 'b'), (2, 'c'), (1, 'a')];
        let up = SortDirection::Ascending;
        let down = up.reversed();
        assert_eq!(down.reversed(), up);
        let compare = |a: &(i32, char), b: &(i32, char)| a.0.cmp(&b.0);
        assert_eq!(up.sorted_by(rows, compare), [rows[0], rows[2], rows[1]]);
        assert_eq!(down.sorted_by(rows, compare), [rows[1], rows[0], rows[2]]);
        assert!(down.sorted_by([], compare).is_empty());
    }
}
