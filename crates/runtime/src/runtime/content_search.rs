//! Content search over mounted semantics and collection rows, and jumping to
//! a hit.
use super::*;
use crate::{
    ContentField, ContentHit, ContentJump, ContentQuery, ContentSearch, ContentSearchError,
    ContentStep, ContentTarget, ListRevealStatus, SemanticValue, content_search::RowScan,
};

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
        ContentSearch::new(query, Rc::as_ptr(&self.shared).cast::<()>() as usize)
    }

    pub(crate) fn content_step(
        &self,
        search: &mut ContentSearch,
    ) -> Result<ContentStep, ContentSearchError> {
        if search.owner != Rc::as_ptr(&self.shared).cast::<()>() as usize {
            return Err(ContentSearchError::ForeignRuntime);
        }
        if search.done {
            return Ok(ContentStep {
                hits: Vec::new(),
                done: true,
                work: 0,
            });
        }
        if !search.started {
            search.discover = Some(0);
            search.generation = self.structure_generation;
            search.started = true;
        } else if search.generation != self.structure_generation {
            return Err(ContentSearchError::Stale);
        }
        let previous = self.shared.phase.replace(Phase::Inspect);
        let _guard = InspectionGuard {
            shared: self.shared.clone(),
            previous,
        };
        let limit = search.query.result_limit();
        let budget = search.query.work_budget();
        let mut hits = Vec::new();
        let mut work = 0;
        // A collection the search has started on must still offer the rows
        // it saw, or hits already returned could name rows of another source.
        // This check reads each such collection's revision once per step and
        // is not charged to the budget, so every step still makes progress.
        for visited in &search.visited {
            let Some(entry) = self.entries.get(&visited.collection) else {
                return Err(ContentSearchError::Stale);
            };
            let unchanged = entry
                .component
                .try_content_rows()?
                .is_some_and(|rows| rows.revision() == visited.revision);
            if !unchanged {
                return Err(ContentSearchError::Stale);
            }
        }
        while work < budget && hits.len() < limit {
            if let Some(next) = search.discover {
                // Window roots are found by walking the entry table in serial
                // (mount) order, a unit per entry, resumable across steps.
                let mut cursor = None;
                for (serial, entry) in self.entries.range(next..) {
                    if work >= budget {
                        cursor = Some(*serial);
                        break;
                    }
                    work += 1;
                    if entry.home.is_none() {
                        search.roots.push(*serial);
                    }
                }
                search.discover = cursor;
                if cursor.is_none() {
                    let mut roots = std::mem::take(&mut search.roots);
                    roots.reverse();
                    search.pending = roots;
                }
                continue;
            }
            // A visited component's items come before its rows and children.
            if let Some(scan) = search.items.as_mut() {
                // A modal surface opened over the component since it was
                // visited blocks its remaining items, as it blocks rows.
                if !self.modal_allows_in_own_window(scan.component.0.serial) {
                    search.items = None;
                    continue;
                }
                while scan.next < scan.texts.len() && work < budget && hits.len() < limit {
                    let (index, text) = &scan.texts[scan.next];
                    scan.next += 1;
                    work += 1;
                    if search.query.matches(text) {
                        hits.push(ContentHit {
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
                if scan.next >= scan.texts.len() {
                    search.items = None;
                }
                continue;
            }
            if let Some(scan) = search.rows.as_mut() {
                let Some(entry) = self.entries.get(&scan.collection) else {
                    return Err(ContentSearchError::Stale);
                };
                // A modal surface opened over the collection since the scan
                // began blocks its rows as it blocks its components.
                if !self.modal_allows_in_own_window(scan.collection) {
                    search.rows = None;
                    continue;
                }
                while scan.children_next < entry.children.len() && work < budget {
                    let child = entry.children[scan.children_next];
                    scan.children_next += 1;
                    work += 1;
                    if let Some(child) = self.entries.get(&child) {
                        scan.mounted.insert(child.key.clone());
                    }
                }
                if scan.children_next < entry.children.len() {
                    continue;
                }
                let Some(rows) = entry.component.try_content_rows()? else {
                    return Err(ContentSearchError::Stale);
                };
                if rows.revision() != scan.revision {
                    return Err(ContentSearchError::Stale);
                }
                let count = rows.len();
                while scan.next < count && work < budget && hits.len() < limit {
                    let index = scan.next;
                    scan.next += 1;
                    work += 1;
                    let Some(key) = rows.key(index) else { continue };
                    if scan.mounted.contains(&key) {
                        continue;
                    }
                    if let Some(text) = rows.text(index)
                        && search.query.matches(&text)
                    {
                        hits.push(ContentHit {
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
                if scan.next >= count {
                    search.rows = None;
                }
                continue;
            }
            let Some(serial) = search.pending.pop() else {
                search.done = true;
                break;
            };
            let Some(entry) = self.entries.get(&serial) else {
                return Err(ContentSearchError::Stale);
            };
            work += 1;
            if !entry.searchable {
                continue;
            }
            let visible = entry.node.visible.get();
            if !visible && !search.query.includes_hidden() {
                continue;
            }
            let rows = if self.modal_allows_in_own_window(serial) {
                entry.component.try_content_rows()?
            } else {
                None
            };
            let mounted_current = rows.as_ref().is_none_or(|rows| {
                entry.node.children_current.get() && rows.mounted_rows_current()
            });
            if mounted_current {
                search.pending.extend(entry.children.iter().rev().copied());
            }
            let (hit, items) = self.content_hit(entry, &search.query, visible);
            if let Some(hit) = hit {
                hits.push(hit);
            }
            // Recorded before a full result limit can end the step, so the
            // next step continues with the items without inspecting again.
            search.items = items;
            if let Some(rows) = rows {
                search.visited.push(crate::content_search::VisitedRows {
                    collection: serial,
                    revision: rows.revision(),
                    _rows: rows.clone(),
                });
                if !search.query.includes_rows() {
                    continue;
                }
                search.rows = Some(RowScan {
                    collection: serial,
                    revision: rows.revision(),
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
        }
        if search.discover.is_none()
            && search.pending.is_empty()
            && search.items.is_none()
            && search.rows.is_none()
        {
            search.done = true;
        }
        Ok(ContentStep {
            hits,
            done: search.done,
            work,
        })
    }

    /// The hit `entry` makes for `query`, if its name or value matches, and
    /// the scan of its semantic items' names, copied from the same single
    /// inspection, when it has any the search may examine.
    fn content_hit(
        &self,
        entry: &Entry,
        query: &ContentQuery,
        visible: bool,
    ) -> (Option<ContentHit>, Option<crate::content_search::ItemScan>) {
        let Some(semantics) = entry.component.inspect().semantics else {
            return (None, None);
        };
        // A component that names its child, such as a `Field`, is found
        // through that child, which carries its name.
        if semantics.names_children || !self.modal_allows_in_own_window(entry.node.serial) {
            return (None, None);
        }
        let name = semantics
            .name
            .clone()
            .or_else(|| self.element_label_name(entry))
            .or_else(|| self.naming_parent(entry))
            .filter(|name| !name.trim().is_empty());
        let value = if semantics.protected {
            None
        } else {
            semantics.value.as_ref().and_then(|value| match value {
                SemanticValue::Text(text) => Some(text.clone()),
                SemanticValue::Number { value, .. } => Some(value.to_string()),
                // As a dropdown shows it: "LFO 1 › Out" for a grouped choice.
                SemanticValue::Choice { label, group, .. } => match (group, label) {
                    (Some(group), Some(label)) => Some(format!("{group} \u{203a} {label}")),
                    _ => label.clone(),
                },
                SemanticValue::Bool(_) => None,
            })
        };
        let value = value.filter(|value| !value.trim().is_empty());
        let path = self.content_path(entry.node.serial);
        // A protected component conceals its content, its items included.
        let texts: Vec<(usize, String)> = if semantics.protected {
            Vec::new()
        } else {
            semantics
                .items
                .into_iter()
                .enumerate()
                .filter_map(|(index, item)| {
                    let name = item.name.filter(|name| !name.trim().is_empty())?;
                    // As an open dropdown's heading and a closed one's value
                    // show it, so two "Out" items in different groups differ.
                    Some(match item.group.filter(|group| !group.trim().is_empty()) {
                        Some(group) => (index, format!("{group} \u{203a} {name}")),
                        None => (index, name),
                    })
                })
                .collect()
        };
        let items = (!texts.is_empty()).then(|| crate::content_search::ItemScan {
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
        let mut current = serial;
        loop {
            if let Some(path) = self.workspace_segments(current) {
                return Some(path);
            }
            current = self.entries.get(&current)?.node.logical_parent_serial()?;
        }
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
            if let Some(semantics) = parent.component.inspect().semantics {
                if !semantics.names_children {
                    return None;
                }
                let name = semantics.name.or_else(|| self.element_label_name(parent));
                if name.is_some() {
                    return name;
                }
            } else {
                let structural =
                    |entry: &Entry| entry.addressing == crate::layout::Addressing::Structural;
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
                    self.flush(self.shared.now.get())?;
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
