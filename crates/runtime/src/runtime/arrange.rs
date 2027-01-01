//! Measuring and arranging a window's components, and taking over the result
//! once the whole pass succeeded.

use super::{
    Entry, Invalidation, LayoutReads, Node, Phase, Runtime, RuntimeError, geometry::Geometry,
};
use crate::{
    ArrangeContext, Constraints, LayoutError, MeasureContext, Rect, Size,
    layout::{Placement, rect},
};

mod anchored;

/// One arranged component, applied to its node only when the whole pass succeeded.
struct Staged {
    serial: u64,
    geometry: Geometry,
    /// The visible children the component's `arrange` placed in this pass, with
    /// their placements; `None` when it was not called.
    arranged: Option<(Vec<u64>, Vec<Placement>)>,
}

impl Runtime {
    /// The children that take part in the layout of `serial`.
    fn visible_children(&self, serial: u64) -> Vec<u64> {
        self.entries[&serial]
            .children
            .iter()
            .copied()
            .filter(|id| {
                let node = &self.entries[id].node;
                node.visible.get() && !node.detached.get()
            })
            .collect()
    }
    fn measure_context<'a>(
        &'a self,
        entry: &'a Entry,
        reads: &'a LayoutReads,
        children: &'a [u64],
    ) -> MeasureContext<'a> {
        MeasureContext {
            node: &entry.node,
            reads,
            runtime: self,
            children,
        }
    }

    pub(crate) fn child_fills_row_height(&self, serial: u64) -> bool {
        self.entries[&serial].component.fills_row_height()
    }
    /// What the component and its descendants have to show.
    pub(crate) fn child_presence(&self, serial: u64) -> crate::Presence {
        // Most components take their place whatever they carry, and then no
        // descendant is visited.
        let entry = &self.entries[&serial];
        if let Some(presence) = entry.node.presence.get() {
            return presence;
        }
        let component = &entry.component;
        let presence = if component.presence(&[crate::Presence::Hidden]) == crate::Presence::Shown {
            crate::Presence::Shown
        } else {
            // A popup is laid out in the window, not in this place.
            let children: Vec<_> = entry
                .children
                .iter()
                .map(|child| (*child, &self.entries[child]))
                .filter(|(_, child)| {
                    !child.node.detached.get() && component.child_surface(&child.key).is_none()
                })
                .map(|(serial, child)| {
                    if child.node.visible.get() {
                        self.child_presence(serial)
                    } else {
                        crate::Presence::Hidden
                    }
                })
                .collect();
            component.presence(&children)
        };
        entry.node.presence.set(Some(presence));
        presence
    }
    pub(crate) fn child_grow(&self, serial: u64) -> u16 {
        self.entries[&serial].metadata.grow
    }
    pub(crate) fn child_column_span(&self, serial: u64) -> std::num::NonZeroU16 {
        self.entries[&serial].metadata.column_span
    }
    pub(crate) fn child_position(&self, serial: u64) -> crate::Point {
        self.entries[&serial].component.layout_position()
    }
    pub(crate) fn child_key(&self, serial: u64) -> &str {
        &self.entries[&serial].key
    }
    pub(crate) fn child_limits(&self, serial: u64) -> Result<crate::SizeLimits, RuntimeError> {
        // Hidden content takes no space, whatever minimum it insists on.
        if self.child_presence(serial) == crate::Presence::Hidden {
            return Ok(crate::SizeLimits::default());
        }
        let entry = &self.entries[&serial];
        if let Some(limits) = entry.node.limits.get() {
            return Ok(limits);
        }
        let _timing =
            self.shared
                .profiler
                .span(crate::ProfileOperation::Measure, Some(serial), &entry.key);
        let children = self.visible_children(serial);
        entry.node.reads.limits.clear();
        let limits = entry
            .component
            .measure_limits(&self.measure_context(entry, &entry.node.reads.limits, &children))
            .inspect_err(|_| self.note_failure(serial, crate::FailurePhase::Measure))?;
        entry.node.limits.set(Some(limits));
        Ok(limits)
    }
    /// The constraints `node`'s `measure` was last called with: the ones it
    /// was last measured under, within its resolved size limits, as
    /// [`Self::measure_node`] passes them to the component.
    #[cfg(debug_assertions)]
    pub(crate) fn forwarded_constraints(
        &self,
        node: &Node,
    ) -> Result<Option<Constraints>, RuntimeError> {
        let Some(constraints) = node.measured_constraints() else {
            return Ok(None);
        };
        Ok(Some(self.child_limits(node.serial)?.available(constraints)))
    }
    pub(crate) fn measure_node(
        &self,
        serial: u64,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        if self.child_presence(serial) == crate::Presence::Hidden {
            return Ok(Size::ZERO);
        }
        let entry = &self.entries[&serial];
        let mut measured = entry.node.measured.get();
        #[cfg(debug_assertions)]
        let latest = measured.latest();
        if let Some(size) = measured.get(available) {
            entry.node.measured.set(measured);
            #[cfg(debug_assertions)]
            self.note_measure_change(&entry.node, latest, size);
            return Ok(size);
        }
        let _timing =
            self.shared
                .profiler
                .span(crate::ProfileOperation::Measure, Some(serial), &entry.key);
        let children = self.visible_children(serial);
        let limits = self.child_limits(serial)?;
        // The measurement masks are not reset here: they accumulate the reads
        // of every retained measurement, evicted ones included, until the
        // component's layout is invalidated.
        let size = entry
            .component
            .measure(
                &self.measure_context(entry, &entry.node.reads.measure, &children),
                limits.available(available),
            )
            .inspect_err(|_| self.note_failure(serial, crate::FailurePhase::Measure))?;
        let size = limits.constrain(size);
        let mut measured = entry.node.measured.get();
        #[cfg(debug_assertions)]
        let latest = measured.latest();
        measured.insert(available, size);
        entry.node.measured.set(measured);
        #[cfg(debug_assertions)]
        self.note_measure_change(&entry.node, latest, size);
        Ok(size)
    }

    /// Queues `node` for development validation's record of its measurement
    /// when the size it was last measured at changed, a hit on another
    /// retained measurement included: a parent can measure a clean child
    /// under new constraints and place it where it was, so neither the
    /// commit nor an update would record the change. Drained after the next
    /// successful layout of the node's window.
    #[cfg(debug_assertions)]
    fn note_measure_change(&self, node: &Node, latest: Option<Size>, size: Size) {
        if latest != Some(size) {
            node.window()
                .measure_changes
                .borrow_mut()
                .insert(node.serial);
        }
    }

    /// Arranges `serial` at a window origin with a size in its own local pixels,
    /// both carried by `placement`. The two spaces differ only under a view
    /// transform, where the window rectangle is the local size times the
    /// component's accumulated scale.
    fn arrange_node(
        &self,
        serial: u64,
        placement: Rect,
        clip: Rect,
        staged: &mut Vec<Staged>,
    ) -> Result<(), RuntimeError> {
        self.arrange_with_shadow_clip(serial, placement, clip, clip, staged)
    }

    /// The surface root's shadow may have more room than its contents.
    /// Keep that exception local even when a custom root lets children overflow.
    fn arrange_with_shadow_clip(
        &self,
        serial: u64,
        placement: Rect,
        content_clip: Rect,
        inherited_clip: Rect,
        staged: &mut Vec<Staged>,
    ) -> Result<(), RuntimeError> {
        let entry = &self.entries[&serial];
        let node = &entry.node;
        // Hidden content shows nothing wherever it is placed, also as a surface
        // or a window's root.
        let (placement, content_clip, inherited_clip) =
            if self.child_presence(serial) == crate::Presence::Hidden {
                let nothing = rect(placement.x(), placement.y(), 0.0, 0.0)?;
                (nothing, nothing, nothing)
            } else {
                (placement, content_clip, inherited_clip)
            };
        let [x, y, w, h] = placement.values();
        let size = self.child_limits(serial)?.constrain(Size::new(w, h)?);
        let scale = node.scale.get();
        let bounds = rect(x, y, size.width() * scale, size.height() * scale)?;
        let clip = content_clip.intersection(bounds);
        let last = node.geometry.get();
        let mut geometry = Geometry {
            bounds,
            size,
            clip,
            inherited_clip,
            children_clip: if entry.component.clips_children() {
                clip
            } else {
                content_clip
            },
            scale,
            view_offset: last.map_or(crate::Point::ZERO, |last| last.view_offset),
            window: self.window.shared.serial,
        };
        // An arrangement is in the component's own space. While it holds, moving,
        // clipping or scaling the component only derives window geometry again.
        let holds = !node.layout_dirty.get() && last.is_some_and(|last| last.size == size);
        if holds && last == Some(geometry) {
            return Ok(());
        }
        // A leaf keeps its prepared text and the metric and font reads that made
        // its arrangement valid.
        if holds && entry.children.is_empty() {
            staged.push(Staged {
                serial,
                geometry,
                arranged: None,
            });
            return Ok(());
        }
        let children = self.visible_children(serial);
        let retained = if holds {
            self.retained_placements(node, &children)
        } else {
            None
        };
        let fresh = retained.is_none();
        // Timed only when the component arranges, over the children it places too,
        // so inclusive and self times keep their meaning.
        let _timing = fresh.then(|| {
            self.shared
                .profiler
                .span(crate::ProfileOperation::Arrange, Some(serial), &entry.key)
        });
        let placements = match retained {
            Some(placements) => placements,
            None => self
                .place_children(entry, &children, size)
                .inspect_err(|_| self.note_failure(serial, crate::FailurePhase::Arrange))?,
        };
        // Content space reaches the window through this component's origin,
        // its view offset (in its own local pixels) and the accumulated scale
        // its children inherit. All three are the identity outside a view.
        geometry.view_offset = entry.component.child_transform().offset();
        let content_scale = node.content_scale.get();
        let content_origin = (
            f64::from(bounds.x()) + f64::from(scale) * f64::from(geometry.view_offset.x()),
            f64::from(bounds.y()) + f64::from(scale) * f64::from(geometry.view_offset.y()),
        );
        let to_window = |rect| {
            pert_ui_scene::map_rect(rect, content_origin, content_scale)
                .ok_or(crate::GeometryError::NonFinite)
        };
        for (child, placed) in children.iter().zip(&placements) {
            let shown = to_window(placed.rect)?;
            // Window origin with the child's local size, as `arrange_node` takes it.
            let absolute = rect(
                shown.x(),
                shown.y(),
                placed.rect.width(),
                placed.rect.height(),
            )?;
            let clip = match placed.clip {
                Some(clip) => to_window(clip)?.intersection(geometry.children_clip),
                None => geometry.children_clip,
            };
            if let Some(kind) = self.surface_kind(*child) {
                self.arrange_surface(serial, *child, kind, absolute, &geometry, staged)?;
                continue;
            }
            self.arrange_node(*child, absolute, clip, staged)?;
        }
        staged.push(Staged {
            serial,
            geometry,
            arranged: fresh.then_some((children, placements)),
        });
        Ok(())
    }

    /// The placements `node`'s last `arrange` gave, while it placed `children`.
    fn retained_placements(&self, node: &Node, children: &[u64]) -> Option<Vec<Placement>> {
        if *node.arranged_children.borrow() != children {
            return None;
        }
        children
            .iter()
            .map(|child| self.entries[child].node.placement.get())
            .collect()
    }

    /// Lets a component of `size` place its `children`.
    fn place_children(
        &self,
        entry: &Entry,
        children: &[u64],
        size: Size,
    ) -> Result<Vec<Placement>, RuntimeError> {
        let node = &entry.node;
        node.reads.arrange.clear();
        let mut context = ArrangeContext {
            measure: self.measure_context(entry, &node.reads.arrange, children),
            placements: vec![None; children.len()],
        };
        // The component's own retained geometry follows this call
        // whether or not the pass commits.
        node.arranged_uncommitted.set(true);
        // Each arrangement declares its help anchor anew.
        node.help_anchor.set(None);
        entry.component.arrange(&mut context, size)?;
        // A child the container left unplaced is its failure.
        let placements = context.placements.into_iter().collect::<Option<_>>();
        Ok(placements.ok_or(LayoutError::InvalidChild)?)
    }

    pub(super) fn layout(&mut self) -> Result<(), RuntimeError> {
        if !self.window.shared.layout_pending.get() {
            return Ok(());
        }
        let _timing = self
            .shared
            .profiler
            .span(crate::ProfileOperation::Layout, None, "");
        let _guard = self.shared.enter(Phase::Layout);
        let viewport = self.window.shared.viewport.get();
        let size = Size::new(viewport.width(), viewport.height())?;
        let mut staged = Vec::new();
        self.window.help_sides.start_layout();
        if let Err(error) = self.arrange_roots(size, &mut staged) {
            // The components the failed pass arranged already hold its
            // retained geometry, while their committed bounds stay older.
            // Arranging them again next time keeps the two from being paired
            // by inspection, painting or hit testing.
            for entry in self.entries.values() {
                if entry.node.arranged_uncommitted.get() {
                    entry.node.invalidate_layout();
                }
            }
            return Err(error);
        }
        self.commit(staged);
        self.recheck_help_sides();
        #[cfg(debug_assertions)]
        self.drain_measure_changes();
        Ok(())
    }

    /// Measures and arranges every visible root of the selected window,
    /// staging each arrangement.
    fn arrange_roots(&self, size: Size, staged: &mut Vec<Staged>) -> Result<(), RuntimeError> {
        let root = Rect::from_size(size);
        let preview = self.drag_preview_root();
        for serial in self.root_order() {
            let entry = &self.entries[&serial];
            if !entry.node.visible.get() {
                continue;
            }
            if Some(serial) == preview {
                // The preview keeps its preferred size and follows the pointer,
                // clipped by the window rather than kept inside it.
                let preferred = self.measure_node(serial, Constraints::default())?;
                let origin = self.drag_preview_origin().unwrap_or_default();
                let placement = rect(
                    origin.x(),
                    origin.y(),
                    preferred.width(),
                    preferred.height(),
                )?;
                self.arrange_node(serial, placement, root, staged)?;
                continue;
            }
            self.measure_node(
                serial,
                Constraints::bounded(size).with_stretched_width(true),
            )?;
            self.arrange_node(serial, root, root, staged)?;
        }
        Ok(())
    }

    /// Applies a successful pass's arrangements to their nodes.
    fn commit(&mut self, staged: Vec<Staged>) {
        let mut moved = false;
        for Staged {
            serial,
            geometry,
            arranged,
        } in staged
        {
            let entry = &self.entries[&serial];
            let node = &entry.node;
            if let Some((children, placements)) = arranged {
                for (child, placement) in children.iter().zip(placements) {
                    if let Some(child_entry) = self.entries.get(child) {
                        child_entry.node.placement.set(Some(placement));
                        // The child's own geometry committed before its
                        // parent's, so its scale is current here. A fresh
                        // ordinary placement clears a declared slot; a
                        // retained arrangement skips this and keeps it.
                        #[cfg(debug_assertions)]
                        self.validator.slot(*child, child_entry.node.slot_extent());
                    }
                }
                *node.arranged_children.borrow_mut() = children;
            }
            let last = node.geometry.replace(Some(geometry));
            let resized = last.map(|last| last.size) != Some(geometry.size);
            let shifted =
                last.map(|last| (last.bounds, last.clip)) != Some((geometry.bounds, geometry.clip));
            moved |= shifted && self.drag_active() && !self.in_drag_preview(serial);
            // Local drawing depends on the local allocation size, not its window
            // origin or the inherited clip (which is applied during composition).
            // A pure translation therefore reuses recorded content geometry and
            // text. A changed view scale arrives as a layout invalidation.
            if resized || node.layout_dirty.get() {
                entry.paint_dirty.set(true);
                entry.role.set(None);
            }
            if last.is_some_and(|last| last.clip.is_empty()) != geometry.clip.is_empty() {
                self.shared.source_visibility_dirty.set(true);
            }
            node.arranged_uncommitted.set(false);
            node.layout_dirty.set(false);
            if !node.is_presented() {
                if node.deadline.get().is_some() {
                    node.presentation_suspended.set(true);
                    node.stop_deadline();
                }
            } else if node.presentation_suspended.replace(false) {
                node.invalidate(Invalidation::Paint);
            }
            #[cfg(debug_assertions)]
            {
                self.validator.geometry(
                    serial,
                    geometry.bounds.values(),
                    geometry.clip.values(),
                    node.measured_extent(),
                    entry.component.collection_extent(),
                );
                // A retained arrangement keeps the parent's slot but not
                // this node's scale, which a zoom changes: refresh the slot's
                // window extent with the scale just committed.
                self.validator.slot(serial, node.slot_extent());
            }
        }
        self.window.shared.layout_pending.set(false);
        if moved {
            self.note_drag_layout_change();
        }
    }

    /// Records for development validation the measurements that changed in
    /// the selected window since its last successful layout, of the nodes
    /// still mounted and still in it, and empties its queue.
    #[cfg(debug_assertions)]
    fn drain_measure_changes(&mut self) {
        let window = self.window.shared.clone();
        let changed = std::mem::take(&mut *window.measure_changes.borrow_mut());
        for serial in changed {
            let entry = self.entries.get(&serial);
            if let Some(entry) = entry.filter(|entry| entry.node.in_window(&window)) {
                self.validator
                    .measured(serial, entry.node.measured_extent());
            }
        }
    }
}

#[cfg(all(test, debug_assertions))]
mod tests;
