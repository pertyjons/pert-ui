//! The items a collection builds its rows from.

use crate::{Element, RowItem};
use std::rc::Rc;

/// The rows a [`VirtualList`](crate::VirtualList) can show, addressed by position and by stable key.
///
/// For a small collection, [`DataSource::list_rows`](crate::DataSource::list_rows) builds a source directly.
/// The list reads a [`ListSource`] from a binding and asks it for the
/// count, the key at a position and the row at a position; it never iterates
/// every row, except to inspect a list that
/// [reports its rows as items](crate::VirtualList::report_items), which asks
/// [`Self::semantic_item`] and [`Self::key`] once for every row of the source
/// each time the list is inspected, content search included. Keys are the row
/// identity: a row that keeps its key across a
/// change of the binding keeps its retained component, state and focus, a row
/// whose key disappears is unmounted, and two rows must never share a key.
/// The list keys the row `build` returns with `key(index)`, through
/// [`RowItem::into_element`], so a row is built without a key.
///
/// Implementations are UI-local and read-only during an update; replacing the
/// bound `Rc` is how content changes, and it invalidates only the rows whose
/// keys or positions changed. A list scrolled away from the start keeps the
/// row at the top of its viewport in place by key across a replacement, when
/// the new source still has it. Implement `index_of` in better than linear time
/// when a host reveals rows by key in large collections.
///
/// An implementation is `'static`, as [`ListSource::new`] requires: it owns its
/// rows or shares them through an `Rc`, never borrowing from a local or a
/// component (see [`Component::content_rows`](crate::Component::content_rows)).
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot be used as list rows",
    label = "`{Self}` does not implement `ListItems`",
    note = "replace `ListSource::new(...)` with `DataSource::new(items).list_rows(key, build)` for a small collection or implement `ListItems` (`len`, `key`, `build`) for a custom source",
    note = "`ListSource::new` takes the implementation itself, not an `Rc` of it"
)]
pub trait ListItems {
    /// Number of rows.
    fn len(&self) -> usize;
    /// Whether there are no rows.
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// Stable key of the row at `index`, or `None` past the end.
    fn key(&self, index: usize) -> Option<String>;
    /// The row at `index`, or `None` past the end. The list keys it with
    /// `key(index)`; its own key is replaced.
    ///
    /// The list calls it for every mounted row, not only for a row that
    /// mounts, each time it describes its rows: when the source is replaced,
    /// and whenever the mounted rows or their positions change, as a scroll or
    /// a resize that mounts or unmounts another row does. A row that stays
    /// mounted receives the new description on its retained components.
    /// `build` gets no state owner, so a control in the row shows the
    /// record's value in one of four ways:
    ///
    /// - **Described.** A display control takes the record's value itself:
    ///   [`ProgressBar::new(record.status)`](crate::ProgressBar::new),
    ///   [`Spinner::new`](crate::Spinner::new),
    ///   [`ColorSwatch::new`](crate::ColorSwatch::new),
    ///   [`Image::new`](crate::Image::new), text through
    ///   [`Label::new`](crate::Label::new) or
    ///   [`InlineReadout::new`](crate::InlineReadout::new), and a status
    ///   through [`Field::status`](crate::Field::status). It binds and writes
    ///   nothing, so after the source is replaced the new description shows
    ///   the changed record after the next flush.
    /// - **Controlled.** [`Checkbox::controlled`](crate::Checkbox::controlled),
    ///   [`Toggle::controlled`](crate::Toggle::controlled),
    ///   [`InlineToggle::controlled`](crate::InlineToggle::controlled) and
    ///   [`InlineText::controlled`](crate::InlineText::controlled) take the
    ///   record's value itself and propose each user change to their
    ///   callback, which writes it to the application's records. They bind
    ///   nothing, so describing the row again with the same value keeps an
    ///   open draft and a pending press, and the changed record shows after
    ///   the next flush. Use this form for these controls.
    /// - **Per row.** For an editing control without a controlled form, create the
    ///   binding here with [`Signal::sibling`](crate::Signal::sibling) from a
    ///   signal the source holds, and write changes back to the application's
    ///   records from the control's callback. Creating a signal is not a write,
    ///   so it is allowed here. Every description gives every mounted row a
    ///   new binding, which suits a control without a draft. A text editor
    ///   ends its open draft when its binding changes, so with this form a
    ///   change to any record, or a scroll that mounts another row, discards
    ///   what the user is typing.
    /// - **Retained.** For an editing control without a controlled form,
    ///   return a row component that creates its binding once,
    ///   in its first update, and requests the control as its child with
    ///   [`UpdateContext::request_children`](crate::UpdateContext::request_children). It keeps the record's value from
    ///   each new description in [`Component::reconcile`](crate::Component::reconcile) and, after a
    ///   [`Notifier`](crate::Notifier) request, writes it to its binding in
    ///   [`Component::deliver_notifications`](crate::Component::deliver_notifications), since neither an update nor a
    ///   reconciliation may write. The binding changes only with the record,
    ///   so a draft survives scrolling and changes to other rows.
    fn build(&self, index: usize) -> Option<RowItem>;
    /// Position of the row with `key`, or `None` when no row has it. The default
    /// scans every position.
    fn index_of(&self, key: &str) -> Option<usize> {
        (0..self.len()).find(|&index| self.key(index).as_deref() == Some(key))
    }
    /// Searchable text of the row at `index`, or `None` when the row offers
    /// none. The default offers none, so content search finds such a row only
    /// while it is mounted, through its widgets' semantics, unless its list
    /// [reports its rows as items](crate::VirtualList::report_items): content search
    /// then also finds the row's [`Self::semantic_item`] name, mounted or not,
    /// as a [`ContentField::Item`](crate::ContentField::Item) hit on the list.
    ///
    /// [Content search](crate::Runtime::content_search) asks for it for rows
    /// that are not mounted, and filters can share it: it must be
    /// deterministic, free of side effects and I/O, and answered from data the
    /// source already holds. Its cost is the source's, once per row a search
    /// examines.
    ///
    /// A source that offers both this text and semantic items gives a row
    /// that is not mounted two hits when both texts match: the list's
    /// [`ContentField::Item`](crate::ContentField::Item) hit, which targets
    /// the list, and the [`ContentField::Row`](crate::ContentField::Row) hit,
    /// which targets the row by key. Search keeps both, since they are
    /// distinct reports with different targets.
    fn text(&self, index: usize) -> Option<String> {
        let _ = index;
        None
    }
    /// The [`SemanticItem`](crate::SemanticItem) describing the row at
    /// `index`, for a list that
    /// [reports its rows as items](crate::VirtualList::report_items); `None` by
    /// default.
    ///
    /// The list asks for it for every row of the source it adopted, in index
    /// order, each time it is inspected, and gives each item the rectangle of
    /// its row ([`SemanticItem::local_bounds`](crate::SemanticItem::local_bounds))
    /// where it has one: a rectangle the item carries is replaced. A list
    /// without the opt-in never calls it. `None` for a row below
    /// [`Self::len`] reports an unnamed item without state or actions, so an
    /// item's index always equals its row's position.
    ///
    /// It runs during inspection, so it may read only data the source holds
    /// as plain values, and plain cells its owner writes in its own update,
    /// which inspection never overlaps. It must not read signals or bindings,
    /// build rows, filter, rank, measure, reveal, write or publish signals,
    /// schedule work, poll or perform I/O. Membership, order, keys and what
    /// the source itself holds are as of the source the list adopted; state
    /// an owner retains for it, such as a highlight or a permission, is as of
    /// the owner's last successful update, so between a signal write and the
    /// next flush the items show the previous state, as the rows do.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::prelude::*;
    /// use pert_ui::testing::*;
    ///
    /// struct Fruit;
    /// impl ListItems for Fruit {
    ///     fn len(&self) -> usize { 3 }
    ///     fn key(&self, index: usize) -> Option<String> {
    ///         ["apple", "pear", "plum"].get(index).map(|key| (*key).to_owned())
    ///     }
    ///     fn build(&self, index: usize) -> Option<RowItem> {
    ///         Some(Label::new(self.key(index)?).into())
    ///     }
    ///     fn semantic_item(&self, index: usize) -> Option<SemanticItem> {
    ///         Some(SemanticItem::new(self.key(index)?).action(SemanticAction::Activate))
    ///     }
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
    /// ui.set_viewport(Viewport::new(200.0, 200.0, 1.0)?)?;
    /// let items = ui.signal(ListSource::new(Fruit));
    /// let list = ui.mount_tree(
    ///     VirtualList::new(&items, 24.0)?.report_items(SemanticRole::ListBox).key("fruit"),
    /// )?;
    /// let mut driver = Driver::new(&mut ui);
    /// driver.settle()?;
    /// let semantics = driver.semantics(&list)?;
    /// assert_eq!(semantics.role, SemanticRole::ListBox);
    /// assert_eq!(semantics.items[1].name.as_deref(), Some("pear"));
    /// let [_, y, _, height] = semantics.items[1].bounds.ok_or("laid out")?;
    /// assert_eq!((y, height), (24.0, 24.0));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    fn semantic_item(&self, index: usize) -> Option<crate::SemanticItem> {
        let _ = index;
        None
    }
}

/// A shared, replaceable set of rows for a [`VirtualList`](crate::VirtualList), bound through a signal.
///
/// Two sources are equal when they share the same allocation, so writing the
/// same source back to a signal changes nothing, and wrapping a new
/// implementation is what tells the list its content changed. The source is
/// UI-local and shared by reference; a host keeps its own data model and
/// uses [`DataSource::list_rows`](crate::DataSource::list_rows) or implements [`ListItems`] over it.
#[derive(Clone)]
pub struct ListSource(pub(crate) Rc<dyn ListItems>);

impl ListSource {
    /// Wraps a row set.
    pub fn new(items: impl ListItems + 'static) -> Self {
        Self(Rc::new(items))
    }
    // For an owner that also keeps the rows it published, such as a tree.
    pub(crate) fn from_shared(items: Rc<dyn ListItems>) -> Self {
        Self(items)
    }
}

impl PartialEq for ListSource {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl std::ops::Deref for ListSource {
    type Target = dyn ListItems;
    fn deref(&self) -> &Self::Target {
        self.0.as_ref()
    }
}

/// The row at `index` keyed with the source's key for it, as the list mounts
/// it, or `None` when the source has no such row.
pub(crate) fn keyed_row(items: &ListSource, index: usize) -> Option<Element> {
    let key = items.key(index)?;
    Some(items.build(index)?.into_element(key))
}
