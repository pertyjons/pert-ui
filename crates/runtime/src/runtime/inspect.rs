//! Owned inspection snapshots, queries and selector resolution.
use super::*;
use std::collections::BTreeSet;
use wrappers::Wrappers;

mod selectors;
mod wrappers;

impl Runtime {
    /// Clears retained events and the eviction count; event serials never
    /// restart, and the history generation advances so a poller can tell.
    pub fn clear_event_history(&self) {
        let mut history = self.shared.history.borrow_mut();
        history.records.clear();
        history.dropped = 0;
        history.generation = history.generation.saturating_add(1);
    }

    /// Captures owned, versioned runtime/component/parameter state on demand.
    ///
    /// May allocate proportional to the inspected state; never runs automatically
    /// on a frame or timer. The result is Send/Sync and may be handed to the
    /// application's tooling thread, with no live UI references or mutation
    /// capability.
    /// Arbitrary host data requires explicit contribution via `inspect_with`.
    /// Dead parameter inspection references are pruned during capture; identity
    /// reservations remain intact for the runtime's lifetime.
    #[must_use]
    pub fn inspect(&self) -> crate::InspectionSnapshot {
        self.inspect_with(BTreeMap::new)
    }

    /// Captures runtime state plus an explicit application-state provider.
    ///
    /// Typed [`Semantics`](crate::Semantics) are resolved here: a component that
    /// names its children, such as a `Field`, gives its name to an immediate child
    /// that has none and records itself in `labelled_by`, and passes its
    /// description and invalid state to every immediate child that reports
    /// semantics.
    ///
    /// The provider runs synchronously on the UI thread with signal/parameter
    /// writes forbidden, and must not mutate other host state or perform I/O.
    /// Report only data intended for the connected inspection tool. This contract
    /// exposes owned observations, not arbitrary Rust heap serialization.
    pub fn inspect_with(
        &self,
        application: impl FnOnce() -> BTreeMap<String, crate::InspectValue>,
    ) -> crate::InspectionSnapshot {
        let _guard = self.shared.enter(Phase::Inspect);
        let application = application();
        let components = self.describe(self.entries.keys().copied(), crate::Detail::Full);
        let parameters = self.parameter_inspections();
        let history = self.shared.history.borrow();
        crate::InspectionSnapshot {
            schema_version: crate::InspectionSnapshot::SCHEMA_VERSION,
            windows: self.window_inspections(),
            sources: self.shared.source_inspections(),
            validation: self.validation_report(),
            mode: history.mode,
            overlay: self.shared.overlay.get(),
            drag: self.drag_inspection(),
            at: self.shared.now.get(),
            next_deadline: self.application_deadline(),
            components,
            parameters,
            pressed_keys: self.keyboard.pressed().collect(),
            application,
            events: history.records.iter().cloned().collect(),
            dropped_events: history.dropped,
            history_generation: history.generation,
        }
    }

    /// The name an element label gives a component that reports none: its own
    /// element's label, or, for internal structure a composite built
    /// (`Element::structural`), the nearest nonblank label along the structural chain
    /// when its owner reports no semantics of its own, so the label an
    /// application puts on a composite reaches the part that represents it.
    pub(super) fn element_label_name(&self, entry: &Entry) -> Option<String> {
        let named = |entry: &Entry| entry.metadata.label.text.name().cloned();
        if let Some(label) = named(entry) {
            return Some(label);
        }
        let mut current = entry;
        while current.addressing.is_structural() {
            current = self.entries.get(&current.node.logical_parent_serial()?)?;
            if current.component.inspect().semantics.is_some() {
                return None;
            }
            if let Some(label) = named(current) {
                return Some(label);
            }
        }
        None
    }

    /// Brings what a component reported into the form inspection promises.
    fn finish_semantics(&self, entry: &Entry, semantics: &mut crate::Semantics) {
        // Public fields can bypass the builders' invariants; a snapshot
        // never exposes a protected value or an unsorted or disabled action.
        semantics.normalize();
        // An element's label names a component that reports no name of its
        // own, so an application can name any control where it describes it.
        if semantics.name.is_none() {
            semantics.name = self.element_label_name(entry);
        }
    }

    /// Describes the mounted components among `serials`, with what those above
    /// them say about them: a query answers as a whole snapshot does.
    fn describe(
        &self,
        serials: impl IntoIterator<Item = u64>,
        detail: crate::Detail,
    ) -> Vec<crate::ComponentInspection> {
        let mut components: Vec<_> = serials
            .into_iter()
            .filter_map(|serial| self.entries.get(&serial))
            .map(|entry| self.describe_component(entry, detail))
            .collect();
        if detail >= crate::Detail::Semantics {
            let mut wrappers = Wrappers::new(self, &components);
            for component in &mut components {
                wrappers.explain(component);
            }
        }
        components
    }

    fn describe_component(
        &self,
        entry: &Entry,
        detail: crate::Detail,
    ) -> crate::ComponentInspection {
        let serial = entry.node.serial;
        let mut details = match detail {
            crate::Detail::Full => entry.component.inspect(),
            crate::Detail::Semantics => crate::ComponentDetails {
                semantics: entry.component.inspect().semantics,
                ..Default::default()
            },
            crate::Detail::Identity | crate::Detail::Geometry => Default::default(),
        };
        if let Some(semantics) = details.semantics.as_mut() {
            self.finish_semantics(entry, semantics);
        }
        if detail == crate::Detail::Full {
            let opacity = entry.component.opacity();
            details.box_model.opacity = (!opacity.is_opaque()).then_some(opacity.get());
            let surface = self.surface_kind(serial);
            if surface.is_some() || self.stacked_child(serial) {
                details.validation.overlap = crate::OverlapPolicy::Allow;
            }
            if let Some(kind) = surface {
                let kind = crate::InspectValue::Text(format!("{kind:?}"));
                details.properties.insert("presentation_layer".into(), kind);
                if let Some(owner) = entry.node.logical_parent_serial() {
                    let owner = crate::InspectValue::Number(owner as f64);
                    details.properties.insert("anchor_owner".into(), owner);
                }
            }
        }
        // Geometry is reported as the last successful layout committed it,
        // and only while that layout was of the window the component is in.
        let committed = entry.node.committed_geometry();
        if detail >= crate::Detail::Geometry {
            details.box_model.border_box = committed.map(|geometry| geometry.bounds.values());
            details.validation.clip = committed.map(|geometry| geometry.clip.values());
        }
        if let Some(semantics) = details.semantics.as_mut() {
            let geometry = committed
                .filter(|_| entry.node.is_presented() && !entry.node.arranged_uncommitted.get());
            for item in &mut semantics.items {
                let local = item.take_local();
                item.bounds = local
                    .zip(geometry)
                    .and_then(|(local, geometry)| geometry.shown(local));
            }
        }
        crate::ComponentInspection {
            labelled_by: None,
            help_owner: None,
            id: serial,
            key: entry.key.clone(),
            exposed_part: entry.metadata.exposed_part.clone(),
            path: self.workspace_segments(serial),
            parent: entry.node.logical_parent_serial(),
            visible: entry.node.visible.get(),
            focused: entry.node.window().focused_serial() == Some(serial),
            window: entry.node.window().serial,
            presentation_parent: entry.node.presentation_parent_serial(),
            view_scale: committed.map_or(entry.node.scale.get(), |geometry| geometry.scale),
            dirty: entry.node.dirty.get(),
            subscriptions: entry.subscriptions.len(),
            next_deadline: (entry.node.deadline.get().into_iter())
                .chain(entry.node.timer.get())
                .min(),
            details,
        }
    }

    /// Answers a [query](crate::InspectionQuery) on the UI thread, with no
    /// application properties.
    ///
    /// Three costs, each stated on its own. Selection: an id is one lookup;
    /// a key, focus or window selector compares retained state of every
    /// mounted component; a path selector builds the address of every
    /// mounted component, each a walk up its ancestors. A semantic selector
    /// runs `Component::inspect` on every candidate it searches (all mounted
    /// components unless `within` narrows it), whatever detail or limit the
    /// query has, since role and name are only known that way. Description:
    /// `Component::inspect` runs for the returned components, and for those
    /// around them that can name them or cover them with tooltip help, only at
    /// [`Detail::Semantics`](crate::Detail::Semantics) and above. Nothing is scheduled and no index is kept.
    #[must_use]
    pub fn query(&self, query: &crate::InspectionQuery) -> crate::QueryResult {
        self.query_with(query, BTreeMap::new)
    }

    /// Answers a query, with `application` providing the exposed application
    /// properties when the query asks for them; the provider runs under the
    /// same restrictions as in [`inspect_with`](Self::inspect_with).
    pub fn query_with(
        &self,
        query: &crate::InspectionQuery,
        application: impl FnOnce() -> BTreeMap<String, crate::InspectValue>,
    ) -> crate::QueryResult {
        let _guard = self.shared.enter(Phase::Inspect);
        let application = query.wants_application().then(application);
        let selected = query
            .selector()
            .map(|selector| self.resolve_selector(selector, None))
            .unwrap_or_default();
        // The selected components and those they own, `levels` in all.
        let around = |levels: usize| {
            let selected: BTreeSet<u64> = selected.iter().copied().collect();
            let within = |serial: &u64| {
                self.owned_by(*serial)
                    .take(levels)
                    .any(|owner| selected.contains(&owner.node.serial))
            };
            self.entries.keys().copied().filter(within).collect()
        };
        let mut returned: Vec<u64> = match query.depth_value() {
            crate::Depth::Matches => selected,
            crate::Depth::Children => around(2),
            crate::Depth::Subtree => around(usize::MAX),
        };
        let matched = returned.len();
        returned.truncate(query.limit_value().unwrap_or(matched));
        let truncated = returned.len() < matched;
        let components = self.describe(returned, query.detail_value());
        let history = self.shared.history.borrow();
        crate::QueryResult {
            schema_version: crate::InspectionSnapshot::SCHEMA_VERSION,
            at: self.shared.now.get(),
            components,
            matched,
            truncated,
            parameters: query
                .wants_parameters()
                .then(|| self.parameter_inspections()),
            events: query
                .events_after_value()
                .map(|cursor| crate::EventHistory {
                    events: history
                        .records
                        .iter()
                        .filter(|record| record.sequence > cursor)
                        .cloned()
                        .collect(),
                    dropped_events: history.dropped,
                    generation: history.generation,
                }),
            windows: query.wants_windows().then(|| self.window_inspections()),
            sources: query
                .wants_sources()
                .then(|| self.shared.source_inspections()),
            validation: query.wants_validation().then(|| self.validation_report()),
            application,
        }
    }

    fn parameter_inspections(&self) -> Vec<crate::ParameterInspection> {
        let parameters = self.parameters.live();
        parameters
            .iter()
            .map(|parameter| parameter.inspect())
            .collect()
    }
}
