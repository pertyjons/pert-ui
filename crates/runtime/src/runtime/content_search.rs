//! Content search over mounted semantics and collection rows, and jumping to
//! a hit.
use super::*;
use crate::{
    ContentField, ContentHit, ContentJump, ContentQuery, ContentSearch, ContentSearchError,
    ContentStep, ContentTarget, ListRevealStatus, SemanticRole, SemanticValue,
    content_search::{ItemScan, RowScan, VisitedRows},
};

/// What one step of a search may still do, and what it found.
struct Step {
    hits: Vec<ContentHit>,
    work: usize,
    limit: usize,
    budget: usize,
}
impl Step {
    /// Whether another unit of work fits.
    fn affords(&self) -> bool {
        self.work < self.budget
    }
    /// Whether another unit of work fits, and a hit it might give.
    fn open(&self) -> bool {
        self.affords() && self.hits.len() < self.limit
    }
}

/// `text`, unless it shows nothing.
fn not_blank(text: String) -> Option<String> {
    (!text.trim().is_empty()).then_some(text)
}
/// The name of a grouped choice, such as "LFO 1 › Out".
fn in_group(group: Option<String>, name: String) -> String {
    match group {
        Some(group) => format!("{group} \u{203a} {name}"),
        None => name,
    }
}

impl Runtime {
    /// Starts a resumable search of the application's content for `query`.
    ///
    /// The search looks at what components already report through their
    /// [`Semantics`](crate::Semantics): the resolved name (a component's own,
    /// its element's label, or the one a wrapping `Field` gives it) and the
    /// value text (text, a number, a choice's label), and the names of its
    /// [semantic items](crate::Semantics::items), such as a toast's message, a
    /// menu command or an unselected tab's title, each reported as a
    /// [`ContentField::Item`] hit on its component. Hidden components are
    /// included unless the query excludes them, so content in an unselected
    /// tab or a collapsed section is found; [`Self::jump_to_content`] then
    /// opens the way to it. A collection that offers
    /// [`ContentRows`](crate::ContentRows) through
    /// [`Component::try_content_rows`] is also searched for rows it has not
    /// mounted; `VirtualList`, and so `Table` and `Tree`, do when their source
    /// answers `text`.
    ///
    /// Never found: a subtree excluded with
    /// [`Element::with_searchable`](crate::Element::with_searchable), the value
    /// and items of a [protected](crate::Semantics::protected) component, the
    /// items of a component that names its children, components a modal
    /// surface blocks, drawing without semantics, and rows a source does not
    /// describe. Nothing runs until [`ContentSearch::step`] is called; each
    /// step visits components and rows within the query's work budget and
    /// result limit. Beyond that budget a step also reads the revision of each
    /// collection the search has already entered, once, to detect a replaced
    /// source, so its cost grows with the number of collections entered.
    ///
    /// A component reports the values it has read. One that was mounted
    /// hidden and has never updated, such as a field on a page that has not
    /// been shown, reports its initial state until it is shown once; a
    /// collection offers its current bound rows even then and after a hidden
    /// source replacement. Obsolete retained row children are skipped until
    /// presentation catches up; searching does not update or mount them.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{component::*, prelude::*};
    /// use pert_ui::{ContentJump, ContentQuery};
    ///
    /// struct Switcher { active: String }
    /// impl Component for Switcher {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    ///     fn child_visible(&self, key: &str) -> bool { self.active == key }
    ///     fn reveal_child(&mut self, cx: &mut EventContext, key: &str) -> Result<ChildReveal, RuntimeError> {
    ///         self.active = key.to_owned();
    ///         cx.invalidate(Invalidation::Layout);
    ///         Ok(ChildReveal::Changed)
    ///     }
    /// }
    /// struct Action(&'static str);
    /// impl Component for Action {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    ///     fn focusable(&self) -> bool { true }
    ///     fn inspect(&self) -> ComponentDetails {
    ///         ComponentDetails {
    ///             semantics: Some(Semantics::new(SemanticRole::Button).name(self.0)),
    ///             ..ComponentDetails::default()
    ///         }
    ///     }
    /// }
    ///
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.set_viewport(Viewport::new(400.0, 300.0, 1.0)?)?;
    /// ui.mount_tree(Element::new("pages", Switcher { active: "general".into() }).children([
    ///     Element::new("general", Action("Welcome")),
    ///     Element::new("details", Action("Open report")),
    /// ]))?;
    /// ui.flush(std::time::Duration::ZERO)?;
    ///
    /// // The button sits in the hidden page and is still found.
    /// let step = ui.content_search(ContentQuery::new("report")?).step(&ui)?;
    /// assert!(step.done);
    /// let hit = &step.hits[0];
    /// assert_eq!(hit.text, "Open report");
    /// assert!(!hit.visible);
    /// let ContentJump::Reveal(RevealOutcome::RevealedAndFocused { .. }) =
    ///     ui.jump_to_content(&hit.target)?
    /// else {
    ///     panic!("the jump did not reach the button");
    /// };
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn content_search(&self, query: ContentQuery) -> ContentSearch {
        ContentSearch::new(query, Rc::downgrade(&self.shared))
    }

    pub(crate) fn content_step(
        &self,
        search: &mut ContentSearch,
    ) -> Result<ContentStep, ContentSearchError> {
        if !std::ptr::eq(search.owner.as_ptr(), &raw const *self.shared) {
            return Err(ContentSearchError::ForeignRuntime);
        }
        let mut step = Step {
            hits: Vec::new(),
            work: 0,
            limit: search.query.result_limit(),
            budget: search.query.work_budget(),
        };
        if !search.done {
            let generation = self.structure_generation;
            if *search.generation.get_or_insert(generation) != generation {
                return Err(ContentSearchError::Stale);
            }
            let _guard = self.shared.enter(Phase::Inspect);
            self.check_visited_rows(search)?;
            self.advance_search(search, &mut step)?;
        }
        Ok(ContentStep {
            hits: step.hits,
            done: search.done,
            work: step.work,
        })
    }

    /// A collection the search has started on must still offer the rows it
    /// saw, or hits already returned could name rows of another source. This
    /// reads each such collection's revision once per step and is not charged
    /// to the budget, so every step still makes progress.
    fn check_visited_rows(&self, search: &ContentSearch) -> Result<(), ContentSearchError> {
        for visited in &search.visited {
            self.rows_of(visited.collection, visited.revision)?;
        }
        Ok(())
    }
    /// The rows that `collection` offers while they still are those of `revision`.
    fn rows_of(
        &self,
        collection: u64,
        revision: u64,
    ) -> Result<Rc<dyn crate::ContentRows>, ContentSearchError> {
        let entry = self.entries.get(&collection);
        let entry = entry.ok_or(ContentSearchError::Stale)?;
        let rows = entry.component.try_content_rows()?;
        rows.filter(|rows| rows.revision() == revision)
            .ok_or(ContentSearchError::Stale)
    }

    fn advance_search(
        &self,
        search: &mut ContentSearch,
        step: &mut Step,
    ) -> Result<(), ContentSearchError> {
        while step.open() {
            if let Some(next) = search.discover {
                search.discover = self.discover_roots(next, &mut search.roots, step);
                if search.discover.is_none() {
                    search.pending = std::mem::take(&mut search.roots);
                    search.pending.reverse();
                }
            } else if let Some(scan) = &mut search.items {
                // A visited component's items come before its rows and children.
                if self.scan_items(scan, &search.query, step) {
                    search.items = None;
                }
            } else if let Some(scan) = &mut search.rows {
                if self.scan_rows(scan, &search.query, step)? {
                    search.rows = None;
                }
            } else if let Some(serial) = search.pending.pop() {
                self.visit_content(serial, search, step)?;
            } else {
                break;
            }
        }
        search.done = search.discover.is_none()
            && search.pending.is_empty()
            && search.items.is_none()
            && search.rows.is_none();
        Ok(())
    }

    /// Finds window roots by walking the entry table in serial (mount) order from
    /// `next`, a unit per entry. Returns where to go on, until it reached the end.
    fn discover_roots(&self, next: u64, roots: &mut Vec<u64>, step: &mut Step) -> Option<u64> {
        for (serial, entry) in self.entries.range(next..) {
            if !step.affords() {
                return Some(*serial);
            }
            step.work += 1;
            if entry.home.is_none() {
                roots.push(*serial);
            }
        }
        None
    }

    /// Searches a visited component's items. Returns whether it is through them.
    fn scan_items(&self, scan: &mut ItemScan, query: &ContentQuery, step: &mut Step) -> bool {
        // A modal surface opened over the component since it was visited blocks
        // its remaining items, as it blocks rows.
        if !self.modal_allows_in_own_window(scan.component.0.serial) {
            return true;
        }
        while let Some((index, text)) = scan.texts.get(scan.next) {
            if !step.open() {
                return false;
            }
            scan.next += 1;
            step.work += 1;
            if query.matches(text) {
                step.hits.push(ContentHit {
                    target: ContentTarget::Widget(scan.component.clone()),
                    role: Some(scan.role),
                    text: text.clone(),
                    field: ContentField::Item { index: *index },
                    other: scan.name.clone(),
                    path: scan.path.clone(),
                    visible: scan.visible,
                });
            }
        }
        true
    }

    /// Searches the rows of a collection that no mounted child shows. Returns
    /// whether it is through them.
    fn scan_rows(
        &self,
        scan: &mut RowScan,
        query: &ContentQuery,
        step: &mut Step,
    ) -> Result<bool, ContentSearchError> {
        let entry = self.entries.get(&scan.collection);
        let entry = entry.ok_or(ContentSearchError::Stale)?;
        // A modal surface opened over the collection since the scan began blocks
        // its rows as it blocks its components.
        if !self.modal_allows_in_own_window(scan.collection) {
            return Ok(true);
        }
        while let Some(child) = entry.children.get(scan.children_next) {
            if !step.affords() {
                return Ok(false);
            }
            scan.children_next += 1;
            step.work += 1;
            if let Some(child) = self.entries.get(child) {
                scan.mounted.insert(child.key.clone());
            }
        }
        let rows = self.rows_of(scan.collection, scan.revision)?;
        let count = rows.len();
        while scan.next < count {
            if !step.open() {
                return Ok(false);
            }
            let index = scan.next;
            scan.next += 1;
            step.work += 1;
            let key = rows.key(index).filter(|key| !scan.mounted.contains(key));
            let Some(key) = key else { continue };
            if let Some(text) = rows.text(index).filter(|text| query.matches(text)) {
                step.hits.push(ContentHit {
                    target: ContentTarget::Row {
                        collection: WidgetId(entry.node.clone()),
                        key,
                    },
                    role: None,
                    text,
                    field: ContentField::Row,
                    other: None,
                    path: scan.path.clone(),
                    visible: false,
                });
            }
        }
        Ok(true)
    }

    /// Looks at one component, and queues its items, rows and children.
    fn visit_content(
        &self,
        serial: u64,
        search: &mut ContentSearch,
        step: &mut Step,
    ) -> Result<(), ContentSearchError> {
        let entry = self.entries.get(&serial);
        let entry = entry.ok_or(ContentSearchError::Stale)?;
        step.work += 1;
        let visible = entry.node.visible.get();
        if !entry.metadata.searchable || !(visible || search.query.includes_hidden()) {
            return Ok(());
        }
        let rows = if self.modal_allows_in_own_window(serial) {
            entry.component.try_content_rows()?
        } else {
            None
        };
        let mounted_current = rows
            .as_ref()
            .is_none_or(|rows| entry.node.children_current.get() && rows.mounted_rows_current());
        if mounted_current {
            search.pending.extend(entry.children.iter().rev().copied());
        }
        let (hit, items) = self.content_hit(entry, &search.query, visible);
        step.hits.extend(hit);
        // Recorded before a full result limit can end the step, so the
        // next step continues with the items without inspecting again.
        search.items = items;
        let Some(rows) = rows else {
            return Ok(());
        };
        let revision = rows.revision();
        search.visited.push(VisitedRows {
            collection: serial,
            revision,
            _rows: rows,
        });
        if search.query.includes_rows() {
            search.rows = Some(RowScan {
                collection: serial,
                revision,
                children_next: if mounted_current {
                    0
                } else {
                    entry.children.len()
                },
                next: 0,
                mounted: std::collections::BTreeSet::new(),
                path: self.content_path(serial),
            });
        }
        Ok(())
    }

    /// The hit `entry` makes for `query`, if its name or value matches, and
    /// the scan of its semantic items' names, copied from the same single
    /// inspection, when it has any the search may examine.
    fn content_hit(
        &self,
        entry: &Entry,
        query: &ContentQuery,
        visible: bool,
    ) -> (Option<ContentHit>, Option<ItemScan>) {
        let Some(mut semantics) = entry.component.inspect().semantics else {
            return (None, None);
        };
        // A component that names its child, such as a `Field`, is found
        // through that child, which carries its name.
        if semantics.names_children || !self.modal_allows_in_own_window(entry.node.serial) {
            return (None, None);
        }
        // The text of a tooltip around a control is found in what draws it. A
        // name that the application gave it is still its own.
        if semantics.role == SemanticRole::Tooltip && semantics.provides_help {
            semantics.name = None;
        }
        // As inspection does, so that a blank name of its own hides no other.
        semantics.normalize();
        let default = semantics.take_default_name();
        let name = semantics
            .name
            .clone()
            .or_else(|| self.element_label_name(entry))
            .or_else(|| self.naming_parent(entry))
            .or(default)
            .and_then(not_blank);
        // A protected component conceals its content, its items included.
        if semantics.protected {
            semantics.value = None;
            semantics.items.clear();
        }
        let value = semantics
            .value
            .and_then(|value| match value {
                SemanticValue::Text(text) => Some(text),
                SemanticValue::Number { value, .. } => Some(value.to_string()),
                // As a dropdown shows it.
                SemanticValue::Choice { label, group, .. } => {
                    label.map(|label| in_group(group, label))
                }
                SemanticValue::Bool(_) => None,
            })
            .and_then(not_blank);
        let path = self.content_path(entry.node.serial);
        let texts: Vec<(usize, String)> = semantics
            .items
            .into_iter()
            .enumerate()
            .filter_map(|(index, item)| {
                let name = item.name.and_then(not_blank)?;
                // As an open dropdown's heading and a closed one's value show
                // it, so two "Out" items in different groups differ.
                Some((index, in_group(item.group.and_then(not_blank), name)))
            })
            .collect();
        let items = (!texts.is_empty()).then(|| ItemScan {
            component: WidgetId(entry.node.clone()),
            role: semantics.role,
            name: name.clone(),
            path: path.clone(),
            visible,
            texts,
            next: 0,
        });
        let (text, field, other) = match (name, value) {
            (Some(name), value) if query.matches(&name) => (name, ContentField::Name, value),
            (name, Some(value)) if query.matches(&value) => (value, ContentField::Value, name),
            _ => return (None, items),
        };
        let hit = ContentHit {
            target: ContentTarget::Widget(WidgetId(entry.node.clone())),
            role: Some(semantics.role),
            text,
            field,
            other,
            path,
            visible,
        };
        (Some(hit), items)
    }

    /// The addressable path of `serial`, or of its nearest addressable
    /// ancestor for internal structure, such as a table's body list.
    fn content_path(&self, serial: u64) -> Option<Vec<String>> {
        self.owned_by(serial)
            .find_map(|entry| self.workspace_segments(entry.node.serial))
    }

    /// The name a `Field` above `entry` gives it, past internal structure: as
    /// inspection resolves it, and also for an ordinary component that structure
    /// holds, such as an item of a structural `Each`.
    fn naming_parent(&self, entry: &Entry) -> Option<String> {
        let mut child = entry;
        // Whether everything so far is a part of a composite, and whether it
        // stands in structure alone.
        let (mut parts, mut wrappers) = (true, true);
        loop {
            let parent = self.entries.get(&child.node.logical_parent_serial()?)?;
            if let Some(mut semantics) = parent.component.inspect().semantics {
                if !semantics.names_children {
                    return None;
                }
                semantics.normalize();
                let name = semantics.name.or_else(|| self.element_label_name(parent));
                if name.is_some() {
                    return name;
                }
            } else {
                let structural = |entry: &Entry| entry.addressing.is_structural();
                parts &= structural(child);
                wrappers &= structural(parent);
                if !parts && !wrappers {
                    return None;
                }
            }
            child = parent;
        }
    }

    /// Opens the way to a content hit and focuses it.
    ///
    /// A mounted component is revealed and focused with
    /// [`Self::reveal_and_focus`] (a component that cannot take focus is only
    /// revealed). A row that is not mounted is reached in three steps: the
    /// collection is revealed, the row is requested by key through the
    /// collection's [`ContentRows`](crate::ContentRows) and the runtime
    /// flushes until it is mounted, and then the row is revealed and focused.
    /// Like the reveal operations it flushes, so it may be called where those
    /// may: from application code, a command action or a deferred task
    /// (`EventContext::defer`), never from a component callback.
    ///
    /// The outcome is typed: a refused reveal is
    /// `ContentJump::Reveal(RevealOutcome::Refused(..))`, a row the
    /// collection could not mount is [`ContentJump::Row`] with its status, and
    /// a row the collection has not mounted after two flushes is
    /// [`ContentJump::Pending`], which [`Self::resume_content_jump`] finishes.
    ///
    /// # Errors
    /// The errors of [`Self::reveal_and_focus`] and [`Self::flush`] for a
    /// stale, foreign or unmounted target, and the collection's request
    /// failure for a row. A host-hidden target window returns
    /// [`RuntimeError::Hidden`]; retry once the host reports it visible.
    pub fn jump_to_content(&mut self, target: &ContentTarget) -> Result<ContentJump, RuntimeError> {
        match target {
            ContentTarget::Widget(id) => self.reveal_and_focus(id).map(ContentJump::Reveal),
            ContentTarget::Row { collection, key } => {
                self.check(collection)?;
                let outcome = self.reveal(collection)?;
                if !matches!(outcome, crate::RevealOutcome::Revealed { .. }) {
                    return Ok(ContentJump::Reveal(outcome));
                }
                let Some(rows) = self.entries[&collection.0.serial]
                    .component
                    .try_content_rows()?
                else {
                    return Ok(ContentJump::Row(ListRevealStatus::NotFound));
                };
                let receipt = rows.reveal(key)?;
                // Mounting usually completes within one flush; a second
                // settles a row whose mounting scheduled another update.
                for _ in 0..2 {
                    if receipt.status() != ListRevealStatus::Pending {
                        break;
                    }
                    self.flush_now()?;
                }
                self.resume_content_jump(&crate::PendingJump { receipt })
            }
        }
    }

    /// Finishes a [`ContentJump::Pending`] jump: once the collection has
    /// mounted the row it reveals and focuses it, as
    /// [`Self::jump_to_content`] would have; a row the collection could not
    /// mount ends as [`ContentJump::Row`] with its status; a row still being
    /// mounted returns the pending jump again. It flushes only to reveal, so
    /// it may be called where the reveal operations may.
    ///
    /// # Errors
    /// The errors of [`Self::reveal_and_focus`] for a stale or foreign row.
    /// A host-hidden row window returns [`RuntimeError::Hidden`]; retry once
    /// the host reports it visible.
    pub fn resume_content_jump(
        &mut self,
        pending: &crate::PendingJump,
    ) -> Result<ContentJump, RuntimeError> {
        match pending.receipt().status() {
            ListRevealStatus::Mounted(row) => self.reveal_and_focus(&row).map(ContentJump::Reveal),
            ListRevealStatus::Pending => Ok(ContentJump::Pending(pending.clone())),
            status => Ok(ContentJump::Row(status)),
        }
    }
}
