//! The names, descriptions and tooltip help that components give to the
//! controls they wrap.

use crate::{
    ComponentInspection, SemanticRole, Semantics,
    runtime::{Runtime, node::Entry},
};
use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

/// What a naming parent, such as a `Field`, says about its control.
struct Naming {
    name: Option<String>,
    description: Option<String>,
    invalid: bool,
    warning: bool,
}
impl Naming {
    /// An invalid naming parent describes its error, and a warning one its
    /// warning; either outranks a child's own description of its state.
    fn severity(&self) -> u8 {
        match self {
            Self {
                description: None, ..
            } => 0,
            Self { invalid: true, .. } => 3,
            Self { warning: true, .. } => 2,
            _ => 1,
        }
    }
}

/// What a component reports that concerns those inside it.
#[derive(Clone)]
struct Report {
    has_semantics: bool,
    naming: Option<Rc<Naming>>,
    tooltip: bool,
}
impl Report {
    fn new(semantics: Option<&Semantics>) -> Self {
        let naming = semantics.filter(|semantics| semantics.names_children);
        Self {
            has_semantics: semantics.is_some(),
            naming: naming.map(|semantics| {
                Rc::new(Naming {
                    name: semantics.name.clone(),
                    description: semantics.description.clone(),
                    invalid: semantics.invalid,
                    warning: semantics.warning,
                })
            }),
            tooltip: semantics.is_some_and(|semantics| {
                semantics.provides_help && semantics.role == SemanticRole::Tooltip
            }),
        }
    }
}

/// The components around some described ones. Each is asked for its report at
/// most once, and only when a described component needs it.
pub(super) struct Wrappers<'a> {
    ui: &'a Runtime,
    reports: RefCell<BTreeMap<u64, Report>>,
    /// Which components asked about so far are promoted surfaces.
    surfaces: RefCell<BTreeMap<u64, bool>>,
}
impl<'a> Wrappers<'a> {
    pub(super) fn new(ui: &'a Runtime, described: &[ComponentInspection]) -> Self {
        let reports = described
            .iter()
            .map(|component| {
                let semantics = component.details.semantics.as_ref();
                (component.id, Report::new(semantics))
            })
            .collect();
        Self {
            ui,
            reports: RefCell::new(reports),
            surfaces: RefCell::default(),
        }
    }
    fn report(&self, entry: &Entry) -> Report {
        let serial = entry.node.serial;
        if let Some(report) = self.reports.borrow().get(&serial) {
            return report.clone();
        }
        let mut semantics = entry.component.inspect().semantics;
        if let Some(semantics) = semantics.as_mut() {
            self.ui.finish_semantics(entry, semantics);
        }
        let report = Report::new(semantics.as_ref());
        self.reports.borrow_mut().insert(serial, report.clone());
        report
    }
    fn is_surface(&self, serial: u64) -> bool {
        let known = self.surfaces.borrow().get(&serial).copied();
        known.unwrap_or_else(|| {
            let surface = self.ui.surface_kind(serial).is_some();
            self.surfaces.borrow_mut().insert(serial, surface);
            surface
        })
    }

    /// Completes what `component` says of itself with what those around it say.
    pub(super) fn explain(&self, component: &mut ComponentInspection) {
        let Some(semantics) = component.details.semantics.as_mut() else {
            return;
        };
        component.help_owner = match semantics.role {
            SemanticRole::Tooltip => None,
            _ if semantics.provides_help => Some(component.id),
            _ => self.tooltip_above(component.id),
        };
        // A naming parent can have a naming parent itself, such as an inline
        // field in text mode inside a `Field`. The nearest name counts, and the
        // most severe description, the nearest of equals.
        let mut severity = 0;
        let mut above = self.naming_above(component.id);
        while let Some((serial, naming)) = above {
            if semantics.name.is_none() && naming.name.is_some() {
                semantics.name.clone_from(&naming.name);
                component.labelled_by = Some(serial);
            }
            // The warning mark travels with the description.
            let next = naming.severity();
            if next > severity && (next > 1 || semantics.description.is_none()) {
                semantics.description.clone_from(&naming.description);
                semantics.warning = naming.warning;
                severity = next;
            }
            semantics.invalid |= naming.invalid;
            above = self.naming_above(serial);
        }
    }

    /// The nearest naming parent of `serial`: a control inside a `Field` has no
    /// label of its own, so its name comes from the field that wraps it. The
    /// association passes through a component that reports no semantics to the
    /// internal structure it built, so a field names the part of a composite,
    /// such as a `Select`'s anchor, that represents it.
    fn naming_above(&self, serial: u64) -> Option<(u64, Rc<Naming>)> {
        let mut path = self.ui.owned_by(serial);
        let mut child = path.next()?;
        for parent in path {
            let report = self.report(parent);
            if let Some(naming) = report.naming {
                return Some((parent.node.serial, naming));
            }
            if report.has_semantics || !child.addressing.is_structural() {
                return None;
            }
            child = parent;
        }
        None
    }

    /// The `Tooltip` whose delayed help covers `serial`. It covers its wrapped
    /// anchor, and what that anchor is made of, through structural wrappers and
    /// a composite's own structural parts. It ends at a promoted surface, so
    /// that a tooltip's popup, a menu or a dialog inherits no enclosing help, at
    /// the root of a native window, such as a detached view, and at a layout
    /// container, such as a `Column`.
    fn tooltip_above(&self, serial: u64) -> Option<u64> {
        let mut path = self.ui.presented_in(serial);
        let mut child = path.next()?;
        for parent in path {
            if self.is_surface(child.node.serial) {
                return None;
            }
            let report = self.report(parent);
            if report.tooltip {
                return Some(parent.node.serial);
            }
            let wrapper = parent.addressing.is_structural() && !report.has_semantics;
            if !child.addressing.is_structural() && !wrapper {
                return None;
            }
            child = parent;
        }
        None
    }
}
