//! Shared, immutable views over application records.
use crate::{
    Choice, Element, FilterMatcher, LayoutError, ListItems, ListSource, PickItem, Property,
    RowItem, SortDirection, TableItems, TableSource, TextSource, TreeItems, TreeSource,
};
use std::{cmp::Ordering, collections::HashMap, fmt, hash::Hash, rc::Rc};

struct Owner<D, T>(D, fn(&D) -> &[T]);
impl<D, T> AsRef<[T]> for Owner<D, T> {
    fn as_ref(&self) -> &[T] {
        (self.1)(&self.0)
    }
}

type Text<T> = Rc<dyn Fn(&T) -> String>;
type CellText<T> = Rc<dyn Fn(&T, &str) -> Option<String>>;

struct View<T> {
    records: Rc<dyn AsRef<[T]>>,
    order: Option<Rc<[usize]>>,
    text: Option<Text<T>>,
    cell_text: Option<CellText<T>>,
}
/// By hand, since a derived one would require `T: Clone`.
impl<T> Clone for View<T> {
    fn clone(&self) -> Self {
        Self {
            records: self.records.clone(),
            order: self.order.clone(),
            text: self.text.clone(),
            cell_text: self.cell_text.clone(),
        }
    }
}

/// A UI-local snapshot of records in display order. Clones share the records,
/// order and callbacks without requiring `T: Clone`. Equality compares snapshot
/// identity so a [`ReadSignal`](crate::ReadSignal) can publish replacement views.
///
/// Use [`Self::list_rows`] for lists and grids, [`Self::table_rows`] for tables
/// and [`Self::choices`] for choice controls. Rows and cells are built on demand.
/// Sorting, grouping and filtering allocate positions without copying records.
/// Replacing a snapshot releases its owner after the last view or source drops.
/// Keep records, identity and callbacks stable during a snapshot's lifetime.
/// For data loaded on demand, use [`ListItems`], [`TableItems`] or [`TreeItems`].
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::prelude::*;
/// let data = DataSource::new([(7, "Oak"), (2, "Ash")])
///     .search_text(|row| row.1.to_owned());
/// let ordered = data.sorted_by(SortDirection::Ascending, |a, b| a.1.cmp(b.1));
/// let list = ordered.list_rows(|row| row.0.to_string(), |row| Label::new(row.1));
/// let options = ordered.choices(|row| row.0, |row| row.1);
/// assert_eq!(list.key(0).as_deref(), Some("2"));
/// assert_eq!(*options[0].value(), 2);
/// assert_eq!(data.get(0), Some(&(7, "Oak")));
/// ```
#[must_use]
pub struct DataSource<T>(Rc<View<T>>);

impl<T> Clone for DataSource<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}
impl<T> PartialEq for DataSource<T> {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}
impl<T> Eq for DataSource<T> {}
impl<T> fmt::Debug for DataSource<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DataSource")
            .field("len", &self.len())
            .finish_non_exhaustive()
    }
}

impl<T> DataSource<T> {
    fn records(&self) -> &[T] {
        self.0.records.as_ref().as_ref()
    }
    fn positions(&self, len: usize) -> impl ExactSizeIterator<Item = usize> + '_ {
        let order = self.0.order.as_deref();
        (0..order.map_or(len, <[usize]>::len)).map(move |i| order.map_or(i, |indices| indices[i]))
    }
    fn reordered(&self, order: Vec<usize>) -> Self {
        Self(Rc::new(View {
            order: Some(order.into()),
            ..View::clone(&self.0)
        }))
    }
    /// Number of records visible in this view.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0
            .order
            .as_ref()
            .map_or_else(|| self.records().len(), |o| o.len())
    }
    /// Whether this view has no records.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// Borrows the record at a display position, or `None` past the end.
    #[must_use]
    pub fn get(&self, index: usize) -> Option<&T> {
        let index = match &self.0.order {
            Some(order) => *order.get(index)?,
            None => index,
        };
        self.records().get(index)
    }
    /// Borrows the records in display order, without building any controls.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &T> {
        let records = self.records();
        self.positions(records.len()).map(|i| &records[i])
    }
    /// Returns a view of matching records in their current order. Evaluates
    /// the predicate once per visible record and keeps the original owner.
    pub fn filtered(&self, mut keep: impl FnMut(&T) -> bool) -> Self {
        let records = self.records();
        self.reordered(
            self.positions(records.len())
                .filter(|&i| keep(&records[i]))
                .collect(),
        )
    }
    /// Applies a trimmed query using the [`Self::search_text`] provider.
    /// A blank query keeps this view. A nonblank query without a provider
    /// matches nothing. Cell text is specific to the table's column order.
    pub fn matching(&self, query: &str, matcher: &FilterMatcher) -> Self {
        let query = query.trim();
        if query.is_empty() {
            return self.clone();
        }
        let Some(text) = self.0.text.as_deref() else {
            return self.reordered(Vec::new());
        };
        self.filtered(|row| matcher.matches(query, &text(row)))
    }
    /// Stably sorts the view by an ascending comparison. Equal records keep
    /// their current order in both directions. Use [`Ordering::then`] for
    /// additional fields. For mixed directions, pass [`SortDirection::Ascending`]
    /// here and use [`SortDirection::apply`] per field inside the comparison.
    ///
    /// # Panics
    /// Sorting may panic if the comparison does not define a total order.
    pub fn sorted_by(
        &self,
        direction: SortDirection,
        mut compare: impl FnMut(&T, &T) -> Ordering,
    ) -> Self {
        let records = self.records();
        self.reordered(
            direction.sorted_by(self.positions(records.len()), |&a, &b| {
                compare(&records[a], &records[b])
            }),
        )
    }
    /// Groups visible records in order of first occurrence. Each group
    /// shares the owner and preserves its members' relative order. The
    /// grouping function runs once per record.
    #[must_use]
    pub fn grouped_by<K: Eq + Hash>(&self, mut group: impl FnMut(&T) -> K) -> Vec<(K, Self)> {
        let records = self.records();
        let mut groups = HashMap::new();
        for i in self.positions(records.len()) {
            let rank = groups.len();
            groups
                .entry(group(&records[i]))
                .or_insert_with(|| (rank, Vec::new()))
                .1
                .push(i);
        }
        let mut groups: Vec<_> = groups.into_iter().collect();
        groups.sort_unstable_by_key(|(_, (rank, _))| *rank);
        groups
            .into_iter()
            .map(|(key, (_, order))| (key, self.reordered(order)))
            .collect()
    }
    /// Builds a lookup from stable keys to positions in this view in one
    /// pass. Rebuild the index when the view changes. Use [`Self::get`]
    /// to borrow a record by the returned position.
    ///
    /// # Errors
    /// Returns [`LayoutError::BlankKey`] or [`LayoutError::DuplicateKey`]
    /// for an invalid identity.
    pub fn index_by(
        &self,
        key: impl Fn(&T) -> String,
    ) -> Result<HashMap<String, usize>, LayoutError> {
        Self::positions_by_key(self.iter().map(key))
    }

    fn positions_by_key(
        keys: impl ExactSizeIterator<Item = String>,
    ) -> Result<HashMap<String, usize>, LayoutError> {
        let mut index = HashMap::with_capacity(keys.len());
        for (i, key) in keys.enumerate() {
            if key.trim().is_empty() {
                return Err(LayoutError::BlankKey);
            }
            match index.entry(key) {
                std::collections::hash_map::Entry::Vacant(slot) => {
                    slot.insert(i);
                }
                std::collections::hash_map::Entry::Occupied(slot) => {
                    return Err(LayoutError::DuplicateKey(slot.key().clone()));
                }
            }
        }
        Ok(index)
    }

    /// Builds choices in display order. Supply stable, distinct values.
    /// The receiving control validates the values. Use [`Self::iter`] for
    /// custom icons, groups or disabled states.
    #[must_use]
    pub fn choices<V, S: Into<String>>(
        &self,
        value: impl Fn(&T) -> V,
        label: impl Fn(&T) -> S,
    ) -> Vec<Choice<V>> {
        self.iter()
            .map(|row| Choice::new(value(row), label(row)))
            .collect()
    }
    /// Builds enabled picker entries in display order. Supply unique,
    /// nonblank keys. The picker applies its own ranking when opened.
    #[must_use]
    pub fn pick_items<S: Into<String>>(
        &self,
        key: impl Fn(&T) -> String,
        label: impl Fn(&T) -> S,
    ) -> Vec<PickItem> {
        self.iter()
            .map(|row| PickItem::new(key(row), label(row)))
            .collect()
    }
    /// Builds property rows eagerly. Supply unique, nonblank keys and
    /// nonblank labels. [`PropertyGrid`](crate::PropertyGrid) validates them.
    #[must_use]
    pub fn properties<S: Into<TextSource>>(
        &self,
        key: impl Fn(&T) -> String,
        label: impl Fn(&T) -> S,
        editor: impl Fn(&T) -> Element,
    ) -> Vec<Property> {
        self.iter()
            .map(|row| Property::new(key(row), label(row), editor(row)))
            .collect()
    }
}

impl<T: 'static> DataSource<T> {
    /// Owns a vector, array or shared slice in input order. Search text is
    /// absent by default. A local borrow cannot outlive its owner.
    ///
    /// ```compile_fail,E0597
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::prelude::*;
    /// let local = vec![1u32];
    /// let rows = DataSource::new(&local);
    /// ```
    pub fn new(items: impl AsRef<[T]> + 'static) -> Self {
        Self(Rc::new(View {
            records: Rc::new(items),
            order: None,
            text: None,
            cell_text: None,
        }))
    }
    /// Shares a slice inside a larger owner such as an `Rc<Document>`.
    /// For an `Rc<Vec<T>>` use `|items| items.as_slice()`. The projection must
    /// cheaply return the same slice throughout the snapshot's lifetime.
    pub fn from_owner<D: 'static>(owner: D, slice: fn(&D) -> &[T]) -> Self {
        Self::new(Owner(owner, slice))
    }
    /// Replaces the text used by [`Self::matching`], lists, grids and trees.
    /// Answer deterministically without writes or I/O, as in [`ListItems::text`].
    pub fn search_text(self, text: impl Fn(&T) -> String + 'static) -> Self {
        Self(Rc::new(View {
            text: Some(Rc::new(text)),
            ..View::clone(&self.0)
        }))
    }
    /// Replaces the table's searchable cell text. Return `None` for columns
    /// without text. Tables join the results in column order. Answer without
    /// I/O or side effects as in [`TableItems::text`].
    pub fn cell_text(self, text: impl Fn(&T, &str) -> Option<String> + 'static) -> Self {
        Self(Rc::new(View {
            cell_text: Some(Rc::new(text)),
            ..View::clone(&self.0)
        }))
    }
    /// Describes a list or grid lazily. Supply unique stable keys and a
    /// builder following [`ListItems::build`]. Key lookup scans this view.
    #[must_use]
    pub fn list_rows<R: Into<RowItem>>(
        &self,
        key: impl Fn(&T) -> String + 'static,
        build: impl Fn(&T) -> R + 'static,
    ) -> ListSource {
        ListSource::new(Rows {
            data: self.clone(),
            key,
            build: move |item: &T| build(item).into(),
        })
    }
    /// Describes cells lazily. Supply unique stable row keys. Return a
    /// keyed element per column or `None` for an empty cell. Key lookup
    /// scans this view. Use [`Self::cell_text`] for filtering and search.
    #[must_use]
    pub fn table_rows(
        &self,
        key: impl Fn(&T) -> String + 'static,
        cell: impl Fn(&T, &str) -> Option<Element> + 'static,
    ) -> TableSource {
        TableSource::new(Rows {
            data: self.clone(),
            key,
            build: cell,
        })
    }
}

struct Rows<T, K, F> {
    data: DataSource<T>,
    key: K,
    build: F,
}
impl<T, K: Fn(&T) -> String, F> Rows<T, K, F> {
    fn position(&self, key: &str) -> Option<usize> {
        self.data.iter().position(|row| (self.key)(row) == key)
    }
}
impl<T, K: Fn(&T) -> String, F: Fn(&T) -> RowItem> ListItems for Rows<T, K, F> {
    fn len(&self) -> usize {
        self.data.len()
    }
    fn key(&self, i: usize) -> Option<String> {
        self.data.get(i).map(&self.key)
    }
    fn index_of(&self, key: &str) -> Option<usize> {
        self.position(key)
    }
    fn build(&self, i: usize) -> Option<RowItem> {
        self.data.get(i).map(&self.build)
    }
    fn text(&self, i: usize) -> Option<String> {
        let text = self.data.0.text.as_deref()?;
        self.data.get(i).map(text)
    }
}
impl<T, K: Fn(&T) -> String, F: Fn(&T, &str) -> Option<Element>> TableItems for Rows<T, K, F> {
    fn len(&self) -> usize {
        self.data.len()
    }
    fn key(&self, i: usize) -> Option<String> {
        self.data.get(i).map(&self.key)
    }
    fn index_of(&self, key: &str) -> Option<usize> {
        self.position(key)
    }
    fn cell(&self, i: usize, column: &str) -> Option<Element> {
        (self.build)(self.data.get(i)?, column)
    }
    fn text(&self, i: usize, column: &str) -> Option<String> {
        self.data.0.cell_text.as_ref()?(self.data.get(i)?, column)
    }
}

/// Why a snapshot could not be presented as a forest of keyed rows.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum DataTreeError {
    /// A blank or duplicate key, or a reference to a missing parent.
    #[error(transparent)]
    Key(#[from] LayoutError),
    /// The named node occurs on a cycle of parent references.
    #[error("cycle through tree node `{0}`")]
    Cycle(String),
}

struct Forest<T, F> {
    data: DataSource<T>,
    positions: HashMap<String, usize>,
    roots: Vec<String>,
    children: HashMap<String, Vec<String>>,
    build: F,
}
impl<T, F> Forest<T, F> {
    fn record(&self, key: &str) -> Option<&T> {
        self.data.get(*self.positions.get(key)?)
    }
}
impl<T, F: Fn(&T) -> RowItem> TreeItems for Forest<T, F> {
    fn roots(&self) -> Vec<String> {
        self.roots.clone()
    }
    fn children(&self, key: &str) -> Vec<String> {
        self.children.get(key).cloned().unwrap_or_default()
    }
    fn can_expand(&self, key: &str) -> bool {
        self.children.contains_key(key)
    }
    fn build(&self, key: &str) -> Option<RowItem> {
        self.record(key).map(&self.build)
    }
    fn text(&self, key: &str) -> Option<String> {
        let text = self.data.0.text.as_deref()?;
        self.record(key).map(text)
    }
}

impl<T: 'static> DataSource<T> {
    /// Builds a hierarchy from stable keys and optional parent keys. `None`
    /// marks a root. Parents may occur after their children. Roots and siblings
    /// follow this view's order. Indexing and validation visit the entire view
    /// up front. Row controls are built on demand. Only nodes with children
    /// expand. Use [`TreeItems`] for lazy branches or custom drop rules.
    ///
    /// # Errors
    /// Returns [`DataTreeError::Key`] for blank or duplicate keys or a missing
    /// parent, including one excluded by a filter. Returns [`DataTreeError::Cycle`]
    /// for a parent cycle. Use the tree controller's filter to keep ancestors.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::prelude::*;
    /// let files = DataSource::new([("a.rs", Some("src")), ("src", None)]);
    /// let source = files.tree_rows(
    ///     |row| row.0.to_owned(),
    ///     |row| row.1.map(str::to_owned),
    ///     |row| Label::new(row.0),
    /// )?;
    /// # let _ = source;
    /// # Ok::<(), DataTreeError>(())
    /// ```
    pub fn tree_rows<R: Into<RowItem>>(
        &self,
        key: impl Fn(&T) -> String,
        parent: impl Fn(&T) -> Option<String>,
        build: impl Fn(&T) -> R + 'static,
    ) -> Result<TreeSource, DataTreeError> {
        let records = self.records();
        let rows = || self.positions(records.len()).map(|i| &records[i]);
        let keys: Vec<_> = rows().map(key).collect();
        let positions = Self::positions_by_key(keys.iter().cloned())?;
        let mut children = HashMap::<String, Vec<String>>::new();
        let mut roots = Vec::new();
        let mut parents = Vec::with_capacity(keys.len());
        for (item, id) in rows().zip(keys.iter().cloned()) {
            if let Some(p) = parent(item) {
                let position = *positions
                    .get(&p)
                    .ok_or_else(|| LayoutError::UnknownKey(p.clone()))?;
                parents.push(Some(position));
                children.entry(p).or_default().push(id);
            } else {
                parents.push(None);
                roots.push(id);
            }
        }
        // Each walk either reaches a completed chain or finds its own mark.
        let mut visited = vec![None; parents.len()];
        for start in 0..parents.len() {
            let mut cursor = Some(start);
            while let Some(i) = cursor {
                match visited[i] {
                    Some(walk) if walk == start => {
                        return Err(DataTreeError::Cycle(keys[i].clone()));
                    }
                    Some(_) => break,
                    None => {
                        visited[i] = Some(start);
                        cursor = parents[i];
                    }
                }
            }
        }
        Ok(TreeSource::new(Forest {
            data: self.clone(),
            positions,
            children,
            roots,
            build: move |item: &T| build(item).into(),
        }))
    }
}

#[cfg(test)]
mod tests;
