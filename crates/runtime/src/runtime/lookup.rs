//! Finding mounted components by key, address and exposed part.

use super::{Entry, Runtime, RuntimeError, WidgetId};
use crate::{Rect, layout::Addressing};

/// The match of a lookup that never chooses among several.
fn only<T>(
    mut matches: Vec<T>,
    ambiguous: impl FnOnce() -> RuntimeError,
) -> Result<Option<T>, RuntimeError> {
    if matches.len() > 1 {
        return Err(ambiguous());
    }
    Ok(matches.pop())
}

impl Runtime {
    /// Visits what `root` owns, each component before its children and siblings
    /// in order. `visit` gets a component with what the visit of its owner
    /// returned, `start` at first; `None` leaves out what the component owns.
    fn walk_below<T: Copy>(
        &self,
        root: u64,
        start: T,
        mut visit: impl FnMut(&Entry, T) -> Option<T>,
    ) {
        let mut pending = vec![(&self.entries[&root], start)];
        while let Some((entry, handed)) = pending.pop() {
            let below = if entry.node.serial == root {
                Some(handed)
            } else {
                visit(entry, handed)
            };
            if let Some(handed) = below {
                let children = entry.children.iter().rev();
                pending.extend(children.map(|child| (&self.entries[child], handed)));
            }
        }
    }

    /// Reads a mounted component's stable sibling key.
    /// The key is for logical structure discovery; retain `WidgetId` for event targets.
    ///
    /// Every component has a key, but not every key is an address segment:
    /// a structural wrapper's key is no segment at all, and a slot's or a
    /// part's segment is its slot or part name, not this key. The segment
    /// [`Self::find`] takes for each component one level below a parent is
    /// what
    /// [`Driver::address_children`](crate::testing::Driver::address_children)
    /// lists.
    ///
    /// # Errors
    /// Returns `ForeignRuntime` for an ID of another runtime and `Unmounted` for an
    /// unmounted one.
    pub fn key(&self, id: &WidgetId) -> Result<&str, RuntimeError> {
        self.check(id)?;
        Ok(&self.entries[&id.0.serial].key)
    }
    /// Returns ordered immediate children, including locally or ancestrally hidden ones.
    ///
    /// These are the logical children in description order, structure
    /// included: a structural wrapper, such as an `Each`'s
    /// default container or a `Table`'s body, is listed
    /// although addresses skip it. A virtualized collection, such as a
    /// `VirtualList`, lists the rows it has mounted, in
    /// index order, including the offscreen ones it retains; a row that is
    /// not mounted is not listed. This is the structure walk for hosts and
    /// custom components. For the components one address segment below a
    /// parent, as [`Self::find`] resolves them, a test uses
    /// [`Driver::address_children`](crate::testing::Driver::address_children).
    ///
    /// # Errors
    /// Returns [`RuntimeError::ForeignRuntime`] for a parent of another runtime
    /// and [`RuntimeError::Unmounted`] for an unmounted one.
    pub fn children(&self, parent: &WidgetId) -> Result<Vec<WidgetId>, RuntimeError> {
        self.check(parent)?;
        Ok(self.entries[&parent.0.serial]
            .children
            .iter()
            .map(|serial| WidgetId(self.entries[serial].node.clone()))
            .collect())
    }

    /// Finds the unique descendant of `ancestor` whose key is `key`, at any
    /// depth below it.
    ///
    /// Walking [`Self::children`] and [`Self::key`] level by level needs every
    /// key on the way down, including the keys that built-in composites give
    /// the parts they create, such as a dialog's anchor, a scroll area's
    /// viewport or a group's content. This lookup names
    /// only the key the application chose, so a host can find its own
    /// component without knowing how the built-ins in between are composed.
    /// Keys are unique only among siblings, so the lookup never picks one of
    /// several matches: if more than one descendant carries `key`, it fails
    /// with [`RuntimeError::AmbiguousKey`]. Narrow the search by first finding
    /// a uniquely keyed ancestor and searching below it, name the addressable
    /// path with [`Self::find`], or walk [`Self::children`] and [`Self::key`].
    /// A common cause is a container keyed like the control it holds, such as
    /// a `ToolGroup` named after its only control, or
    /// table content keyed like its column, below the cell the table keys by
    /// the column (`Table`); give the
    /// container a key of its own, or name the full address with
    /// [`Self::find`]. `ancestor` itself is not a candidate.
    ///
    /// It follows logical children, including hidden ones and those presented
    /// in a detached window, exactly as [`Self::children`] lists them. It
    /// always visits the whole subtree below `ancestor` to rule out a second
    /// match, so the cost grows with the subtree's size; retain the returned
    /// `WidgetId` rather than looking it up for every event.
    ///
    /// # Errors
    /// Rejects a foreign or unmounted `ancestor` and returns
    /// [`RuntimeError::AmbiguousKey`] when several descendants carry `key`. No
    /// matching descendant is `Ok(None)`, not an error.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{Component, Element, Runtime, RuntimeError, UpdateContext};
    /// struct Node;
    /// impl Component for Node {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    /// }
    ///
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let root = ui.mount_tree(Element::new("root", Node).children([
    ///     Element::new("left", Node).children([Element::new("apply", Node)]),
    ///     Element::new("right", Node).children([
    ///         Element::new("apply", Node),
    ///         Element::new("reset", Node),
    ///     ]),
    /// ]))?;
    /// let reset = ui.find_descendant(&root, "reset")?.ok_or("not mounted")?;
    /// assert_eq!(ui.key(&reset)?, "reset");
    /// assert!(ui.find_descendant(&root, "missing")?.is_none());
    /// // Two descendants are keyed "apply": the lookup refuses to choose.
    /// assert_eq!(
    ///     ui.find_descendant(&root, "apply"),
    ///     Err(RuntimeError::AmbiguousKey("apply".into()))
    /// );
    /// let right = ui.find_descendant(&root, "right")?.ok_or("not mounted")?;
    /// assert!(ui.find_descendant(&right, "apply")?.is_some());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn find_descendant(
        &self,
        ancestor: &WidgetId,
        key: &str,
    ) -> Result<Option<WidgetId>, RuntimeError> {
        self.check(ancestor)?;
        let mut matches = Vec::new();
        self.walk_below(ancestor.0.serial, (), |entry, ()| {
            if entry.key == key {
                matches.push(WidgetId(entry.node.clone()));
            }
            Some(())
        });
        only(matches, || RuntimeError::AmbiguousKey(key.to_owned()))
    }

    /// Finds the descendant of `root` at an addressable path below it, skipping
    /// the structure built-in composites create; an empty path returns `root`
    /// itself.
    ///
    /// This is the lookup for a component a description mounted, such as the
    /// target of [`Self::focus`], [`Self::request_detach`] or a view-scoped
    /// command, without walking [`Self::children`] and [`Self::key`] by hand,
    /// and the path it takes is the one inspection reports
    /// ([`ComponentInspection::path`](crate::ComponentInspection::path)) and
    /// [`Selector::path`](crate::Selector::path) matches. An inspection path
    /// starts with the root's own key, so pass the rest of it:
    /// `find(&root, &path[1..])`. Built-in containers add a segment only where
    /// they document one, such as `RegionLayout`'s
    /// region names `top`, `bottom`, `left`, `right` and `center`.
    ///
    /// The segments follow the rules of
    /// [workspace persistence](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/theme-and-workspace.md#workspace-persistence)
    /// and inspection's `Selector::path`: an element contributes its key, a
    /// slot contributes its slot name, a part contributes its part name for
    /// itself only, and structural elements contribute nothing. `segments` is
    /// the address relative to `root`: the segments contributed by the
    /// elements strictly below `root` on the way down to the target, so a
    /// titled group's content is `["form"]` below the group's key, not the
    /// frame and body levels a walk of [`Self::children`] would have to name.
    /// The match is
    /// the element that introduces the last segment; structural wrappers
    /// beneath it share its address but are not matches. A drag preview
    /// never matches.
    ///
    /// Unlike [`Self::find_descendant`], every segment on the way down is
    /// named, so two application keys that repeat in different containers
    /// are told apart by their containers' keys. Structural levels can still
    /// make one address reach several elements, such as two structural
    /// wrappers each holding a child keyed alike; the lookup then fails with
    /// [`RuntimeError::AmbiguousKey`] rather than picking one.
    ///
    /// It follows logical children, including hidden ones and those presented
    /// in a detached window, exactly as [`Self::children`] lists them. It
    /// visits every descendant reachable through structural levels and
    /// matching segments, so the cost grows with that part of the subtree;
    /// retain the returned `WidgetId` rather than looking it up for every
    /// event.
    ///
    /// # Errors
    /// Returns [`RuntimeError::ForeignRuntime`] for a `root` of another
    /// runtime, [`RuntimeError::Unmounted`] for an unmounted one and
    /// [`RuntimeError::AmbiguousKey`] when several descendants have the
    /// address. An address that does not resolve is `Ok(None)`, not an error.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{Component, Element, Runtime, RuntimeError, UpdateContext};
    /// struct Node;
    /// impl Component for Node {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    /// }
    ///
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let root = ui.mount_tree(Element::new("root", Node).children([
    ///     Element::new("left", Node).children([
    ///         // Structural wrappers contribute no segment to the address.
    ///         Element::new("frame", Node).structural().children([
    ///             Element::new("form", Node).children([Element::new("apply", Node)]),
    ///         ]),
    ///     ]),
    ///     Element::new("right", Node).children([Element::new("apply", Node)]),
    /// ]))?;
    /// let apply = ui.find(&root, &["left", "form", "apply"])?.ok_or("not mounted")?;
    /// assert_eq!(ui.key(&apply)?, "apply");
    /// // `find_descendant(&root, "apply")` would be ambiguous; an address is not.
    /// assert!(ui.find(&root, &["right", "apply"])?.is_some());
    /// assert!(ui.find(&root, &["left", "apply"])?.is_none());
    /// assert_eq!(ui.find(&root, &[])?, Some(root.clone()));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn find(
        &self,
        root: &WidgetId,
        segments: &[&str],
    ) -> Result<Option<WidgetId>, RuntimeError> {
        self.check(root)?;
        let Some(last) = segments.len().checked_sub(1) else {
            return Ok(Some(root.clone()));
        };
        let mut matches = Vec::new();
        // Handed down: how many segments the owners below `root` have matched,
        // which stays below `segments.len()`.
        self.walk_below(root.0.serial, 0, |entry, matched| {
            let hit = entry.addressing.segment(&entry.key) == Some(segments[matched]);
            if hit && matched == last {
                matches.push(WidgetId(entry.node.clone()));
            }
            match entry.addressing.inherited_segment(&entry.key) {
                // What a part or a wrapper owns addresses as if it were not there.
                None => Some(matched),
                Some(_) if hit && matched < last => Some(matched + 1),
                // Anything below has a longer address, contains a segment that
                // did not match, or shares this one without being a match.
                Some(_) => None,
            }
        });
        only(matches, || RuntimeError::AmbiguousKey(segments.join("/")))
    }

    /// Finds the current part named `name` in a composite's exposed-part scope.
    ///
    /// Names come from [`Element::expose_part`](crate::Element::expose_part), not element keys, semantic
    /// labels or workspace [`Element::part`](crate::Element::part) markers. Matching is exact and
    /// does not split `/`. The walk starts below `owner`, follows internal
    /// structural/part/slot wrappers, and stops at exposed parts and ordinary
    /// application children. Query a returned part to enter its own scope.
    /// Internal composition therefore forwards exposed names unless the nested
    /// composite is itself exposed under a name.
    ///
    /// This UI-thread query does not flush, reveal, focus or schedule work. It
    /// follows logical ownership, including hidden parts and parts presented in
    /// another window, and skips the drag preview. Its cost grows with the
    /// internal structure visited. Retain the returned `WidgetId` for events;
    /// a later lookup of a name may find a new incarnation.
    ///
    /// # Errors
    /// Returns [`RuntimeError::ForeignRuntime`] or [`RuntimeError::Unmounted`]
    /// for an invalid owner, then [`RuntimeError::EmptyExposedPartName`] for a
    /// name empty after trimming, or [`RuntimeError::AmbiguousExposedPart`] if
    /// several declarations have that name. A valid absent name is `Ok(None)`.
    /// See [`Element::expose_part`](crate::Element::expose_part) for a complete example.
    pub fn find_exposed_part(
        &self,
        owner: &WidgetId,
        name: &str,
    ) -> Result<Option<WidgetId>, RuntimeError> {
        self.check(owner)?;
        if name.trim().is_empty() {
            return Err(RuntimeError::EmptyExposedPartName);
        }
        let matches = self
            .exposed_parts_of(owner)?
            .into_iter()
            .filter_map(|(declared, id)| (declared == name).then_some(id))
            .collect();
        only(matches, || RuntimeError::AmbiguousExposedPart {
            owner: owner.incarnation(),
            name: name.to_owned(),
        })
    }

    /// The exposed parts in one scope, in logical description order. Keeping
    /// this walk shared makes driver enumeration and singular lookup agree.
    pub(crate) fn exposed_parts_of(
        &self,
        owner: &WidgetId,
    ) -> Result<Vec<(String, WidgetId)>, RuntimeError> {
        self.check(owner)?;
        let mut found = Vec::new();
        self.walk_below(owner.0.serial, (), |entry, ()| {
            if let Some(name) = &entry.metadata.exposed_part {
                found.push((name.clone(), WidgetId(entry.node.clone())));
                return None;
            }
            (entry.addressing != Addressing::Own).then_some(())
        });
        Ok(found)
    }

    /// The components one address segment below `parent`, in child order,
    /// each with the segment [`Self::find`] resolves it by: the walk `find`
    /// makes for a one-segment path, collecting every component that
    /// introduces a segment instead of matching one.
    ///
    /// Depth first in pre-order over logical children: an element or a slot
    /// is returned and not descended, a part is returned and descended, a
    /// structural element is descended only, as in `find`.
    pub(crate) fn address_children_of(
        &self,
        parent: &WidgetId,
    ) -> Result<Vec<(String, WidgetId)>, RuntimeError> {
        self.check(parent)?;
        let mut found = Vec::new();
        self.walk_below(parent.0.serial, (), |entry, ()| {
            if let Some(segment) = entry.addressing.segment(&entry.key) {
                found.push((segment.to_owned(), WidgetId(entry.node.clone())));
            }
            let inherited = entry.addressing.inherited_segment(&entry.key);
            inherited.is_none().then_some(())
        });
        Ok(found)
    }

    /// Returns the most recent allocated window-coordinate bounds, if laid out.
    ///
    /// Bounds may describe the last successful layout while a new layout is pending,
    /// and are absent before the first. Hidden components retain their last bounds.
    ///
    /// # Errors
    /// Returns `ForeignRuntime` for an ID of another runtime and `Unmounted` for an
    /// unmounted one.
    pub fn bounds(&self, id: &WidgetId) -> Result<Option<Rect>, RuntimeError> {
        self.check(id)?;
        Ok(id.0.bounds())
    }

    /// Returns the [`ComponentInspection::id`](crate::ComponentInspection::id)
    /// of a mounted component (the same number reported as
    /// [`PresentedComponent::id`](crate::PresentedComponent::id) and
    /// [`OriginRun::component_id`](crate::OriginRun::component_id)), so a host,
    /// test or tool finds that component's entry in a snapshot or
    /// [`PaintOrigins`](crate::PaintOrigins) without matching keys.
    ///
    /// The value names this incarnation only: it is unique within the runtime,
    /// is never reused for another component, and a component mounted again
    /// under the same key gets a new one. It means nothing in another runtime's
    /// snapshot. [`Self::find_inspected`] leads back from it.
    ///
    /// # Errors
    /// Returns `ForeignRuntime` for an ID of another runtime and `Unmounted` for an
    /// unmounted one.
    ///
    /// One component's entry is one [`Self::query`] with
    /// [`Selector::id`](crate::Selector::id), a single lookup, rather than a
    /// search of a whole [`Self::inspect`] snapshot:
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{
    ///     Component, ComponentDetails, Detail, Element, InspectionQuery, Runtime, RuntimeError,
    ///     Selector, SemanticRole, Semantics, UpdateContext,
    /// };
    /// struct Node;
    /// impl Component for Node {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    /// }
    /// struct Action(&'static str);
    /// impl Component for Action {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    ///     fn inspect(&self) -> ComponentDetails {
    ///         ComponentDetails {
    ///             semantics: Some(Semantics::new(SemanticRole::Button).name(self.0)),
    ///             ..ComponentDetails::default()
    ///         }
    ///     }
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let root = ui.mount_tree(Element::new("root", Node).children([
    ///     Element::new("save", Action("Save")),
    /// ]))?;
    /// let save = ui.find(&root, &["save"])?.ok_or("not mounted")?;
    /// let id = ui.inspection_id(&save)?;
    /// let result = ui.query(
    ///     &InspectionQuery::components(Selector::id(id)).detail(Detail::Semantics),
    /// );
    /// let entry = result.components.first().ok_or("no entry")?;
    /// assert_eq!(entry.key, "save");
    /// let semantics = entry.details.semantics.as_ref().ok_or("no semantics")?;
    /// assert_eq!(semantics.name.as_deref(), Some("Save"));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn inspection_id(&self, id: &WidgetId) -> Result<u64, RuntimeError> {
        self.check(id)?;
        Ok(id.incarnation())
    }

    /// The mounted component that inspection reports as `id`, the reverse of
    /// [`Self::inspection_id`].
    ///
    /// Use it when a choice made from an inspection comes back to the UI
    /// thread as a number, for example from a tool on another thread, and the
    /// component is to be revealed or focused. It finds a mounted component
    /// below any root, hidden ones, those presented in a detached window and
    /// parts of built-in controls included. It is a single lookup that
    /// flushes and changes nothing.
    ///
    /// Returns `None` when nothing mounted has the number, as after an unmount
    /// or shutdown, and for a drag preview, as [`Self::find`] does. A component
    /// mounted again under the same key has another number. The number means
    /// nothing in another runtime, which numbers its components the same way.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{Component, Element, Runtime, RuntimeError, UpdateContext};
    /// struct Node;
    /// impl Component for Node {
    ///     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    /// }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let root = ui.mount_tree(Element::new("root", Node).children([
    ///     Element::new("save", Node),
    /// ]))?;
    /// let snapshot = ui.inspect();
    /// let entry = snapshot.components.iter().find(|entry| entry.key == "save");
    /// let id = entry.ok_or("not mounted")?.id;
    ///
    /// let save = ui.find_inspected(id).ok_or("not mounted")?;
    /// assert_eq!(ui.key(&save)?, "save");
    /// ui.unmount(&root)?;
    /// assert_eq!(ui.find_inspected(id), None);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn find_inspected(&self, id: u64) -> Option<WidgetId> {
        let found = self.id_of(id)?;
        (!self.in_drag_preview(id)).then_some(found)
    }
}
