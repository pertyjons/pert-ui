//! Finding components and reading what they report.

use super::{Detail, Driver, InspectionQuery, Selector, Semantics, TestError};
use crate::{RuntimeError, WidgetId};

impl Driver<'_> {
    /// The component at the key path `path` below `from`, as
    /// [`Runtime::find`](crate::Runtime::find) resolves it.
    ///
    /// When nothing is mounted there, the error names the path and the
    /// longest leading part of it that does resolve below `from`, so a test
    /// sees which segment failed. A prefix resolves when `find` returns a
    /// component for it or refuses it as ambiguous, since `find` refuses
    /// only several matches of the last segment. Only the failure path looks
    /// for it, with at most one further lookup per shorter prefix.
    ///
    /// # Errors
    /// [`TestError::NotFound`] with the path and its resolved prefix when
    /// nothing is mounted there, and the errors of [`Runtime::find`](crate::Runtime::find) as
    /// [`TestError::Runtime`], such as `AmbiguousKey`.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::prelude::*;
    /// use pert_ui::testing::*;
    /// # use pert_ui::component::{Component, UpdateContext};
    /// # struct Node;
    /// # impl Component for Node {
    /// #     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    /// # }
    ///
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let root = ui.mount_tree(
    ///     Element::new("form", Node)
    ///         .children([Element::new("r1", Node).children([Element::new("name", Node)])]),
    /// )?;
    /// let driver = Driver::new(&mut ui);
    /// let error = driver.find(&root, &["r1", "missing"]).unwrap_err();
    /// assert!(matches!(&error, TestError::NotFound { resolved, .. } if resolved == &["r1"]));
    /// assert_eq!(
    ///     error.to_string(),
    ///     "no component is mounted at r1/missing; the path resolves as far as r1",
    /// );
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn find(&self, from: &WidgetId, path: &[&str]) -> Result<WidgetId, TestError> {
        if let Some(found) = self.runtime.find(from, path)? {
            return Ok(found);
        }
        let mut resolved = &path[..0];
        for length in (1..path.len()).rev() {
            match self.runtime.find(from, &path[..length]) {
                Ok(Some(_)) | Err(RuntimeError::AmbiguousKey(_)) => {
                    resolved = &path[..length];
                    break;
                }
                Ok(None) => {}
                Err(error) => return Err(error.into()),
            }
        }
        let owned = |segments: &[&str]| -> Vec<String> {
            segments
                .iter()
                .map(|segment| (*segment).to_owned())
                .collect()
        };
        Err(TestError::NotFound {
            path: owned(path),
            resolved: owned(resolved),
        })
    }

    /// Finds a part declared with [`Element::expose_part`](crate::Element::expose_part).
    ///
    /// This is not a workspace [`Element::part`](crate::Element::part): those
    /// addresses use [`Self::find`]. Names are exact scoped selectors, including
    /// any literal `/`. This query does not settle, reveal or select a window;
    /// hidden parts and parts in another window can be found. Select that
    /// window before sending input to a returned part. See
    /// [`Runtime::find_exposed_part`](crate::Runtime::find_exposed_part) for the scope and cost, and
    /// [`Self::exposed_parts`] to discover available names.
    ///
    /// # Errors
    /// Returns the errors of [`Runtime::find_exposed_part`](crate::Runtime::find_exposed_part) as
    /// [`TestError::Runtime`], or [`TestError::ExposedPartNotFound`] with the
    /// owner's incarnation, logical key and available names if none matches.
    pub fn exposed_part(&self, owner: &WidgetId, name: &str) -> Result<WidgetId, TestError> {
        if let Some(id) = self.runtime.find_exposed_part(owner, name)? {
            return Ok(id);
        }
        Err(TestError::ExposedPartNotFound {
            owner: self.runtime.inspection_id(owner)?,
            key: self.runtime.key(owner)?.to_owned(),
            name: name.to_owned(),
            available: self
                .runtime
                .exposed_parts_of(owner)?
                .into_iter()
                .map(|(name, _)| name)
                .collect(),
        })
    }

    /// Lists the owner's immediate exposed-part scopes in logical description order.
    ///
    /// Parts come from [`Element::expose_part`](crate::Element::expose_part),
    /// independently of application keys and workspace addresses. Internal
    /// composition forwards declarations until an exposed part or an ordinary
    /// application child bounds the scope; query a returned part to enter its
    /// nested scope. Duplicate names are listed too, but [`Self::exposed_part`]
    /// refuses an ambiguous singular lookup.
    ///
    /// This UI-thread query reads retained metadata without settling, revealing,
    /// selecting a window or scheduling work. Hidden parts are included and
    /// returned IDs may belong to another window. Cost grows with the internal
    /// structure visited. Retain IDs for events rather than re-resolving names
    /// from an older description. A part's name in an owned inspection record
    /// is descriptive metadata, not a remote lookup protocol.
    ///
    /// # Errors
    /// Returns `ForeignRuntime` or `Unmounted` as [`TestError::Runtime`] for an
    /// invalid owner, with nothing changed.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::prelude::*;
    /// use pert_ui::testing::*;
    /// # use pert_ui::component::{Component, UpdateContext};
    /// # struct Node;
    /// # impl Component for Node {
    /// #     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    /// # }
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let root = ui.mount_tree(
    ///     Element::new("panel", Node).children([Element::new("button", Node).expose_part("action")]),
    /// )?;
    /// let driver = Driver::new(&mut ui);
    /// let parts = driver.exposed_parts(&root)?;
    /// assert_eq!(parts[0].name, "action");
    /// assert_eq!(driver.exposed_part(&root, "action")?, parts[0].id);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn exposed_parts(&self, owner: &WidgetId) -> Result<Vec<ExposedPart>, TestError> {
        Ok(self
            .runtime
            .exposed_parts_of(owner)?
            .into_iter()
            .map(|(name, id)| ExposedPart { name, id })
            .collect())
    }

    /// The components one address segment below `parent`, in child order,
    /// each with the segment [`Runtime::find`](crate::Runtime::find) resolves it by.
    ///
    /// A component is listed with segment `s` exactly when
    /// `Runtime::find(parent, &[s])` matches it: `find` returns it, or
    /// refuses with [`RuntimeError::AmbiguousKey`] because a second listed
    /// component has the same segment. Both are then listed, in child
    /// order, and `find` refuses that address. The walk goes through
    /// structural levels in child order: an element contributes its key and
    /// a slot its slot name, and nothing below either is listed; a part
    /// contributes its part name and its descendants are listed too, since
    /// they address without it.
    ///
    /// The result is relative to `parent`, as `find` resolves from it, so a
    /// structural parent, a slot or a part is a valid parent. It includes
    /// hidden components, components presented in a detached window and
    /// every row a virtualized collection has mounted, offscreen retained
    /// ones included. A row that is not mounted is not listed: the
    /// collection's controller mounts it, such as
    /// `ListController::reveal` or
    /// `TableController::reveal`, and the
    /// next settle lists it.
    ///
    /// | Parent | Result |
    /// |---|---|
    /// | An `Each` with its default container | its rows in list order, each under its item key: the container is structural |
    /// | An `Each` with `within` | the one container, under its key; `address_children(&driver.find(&each, &["tags"])?)` lists the rows |
    /// | A `VirtualList` | every mounted row in index order: the visible lines, the overscan, a row pinned by focus or a pointer gesture and the `keep_mounted` row |
    /// | A `Table` | its mounted rows in source order, with the same retention; its body and edit-end reporter are structural |
    /// | A row the application marks [`Element::structural`](crate::Element::structural) | the row is looked through: its addressable children appear in its place |
    ///
    /// Child order is description order. For every built-in collection that
    /// is display order, reading order for a lane grid, and for an external
    /// container it is whatever order the container describes. An `Each`
    /// item keeps the addressing its element had; `Each` replaces only its
    /// key.
    ///
    /// [`Selector::children`] of `parent`'s path matches the same set only
    /// when `parent` is an element or a slot whose path no other element or
    /// slot has, and its results are in incarnation order. Below a part,
    /// whose name its descendants do not carry, it finds none of what this
    /// lists, and when two components share a path it also returns the
    /// other one's children. [`Runtime::children`](crate::Runtime::children) stays the structure walk for hosts and
    /// custom components: it lists structural wrappers too.
    ///
    /// The call only reads: it flushes nothing and moves no clock. It visits
    /// each component reachable from `parent` through structural and part
    /// levels once.
    ///
    /// # Errors
    /// `ForeignRuntime` or `Unmounted` as [`TestError::Runtime`] for a
    /// `parent` that is not a mounted component of this runtime, as
    /// [`Runtime::children`](crate::Runtime::children). A leaf lists nothing.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::prelude::*;
    /// use pert_ui::testing::*;
    /// # use pert_ui::component::{Component, UpdateContext};
    /// # struct Item;
    /// # impl Component for Item {
    /// #     fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    /// # }
    /// # struct TaskList(ReadSignal<Vec<String>>);
    /// # impl Component for TaskList {
    /// #     fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
    /// #         let items = cx.read(&self.0)?;
    /// #         cx.request_children(vec![Element::new("inner", Item).structural().children(
    /// #             items.into_iter().map(|key| Element::new(key, Item)),
    /// #         )]);
    /// #         Ok(())
    /// #     }
    /// # }
    ///
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// ui.set_viewport(Viewport::new(300.0, 200.0, 1.0)?)?;
    /// let tasks = ui.signal(vec!["write".to_owned(), "ship".to_owned()]);
    /// let list = ui.mount_tree(Element::new("tasks", TaskList(tasks.read_only())))?;
    /// let mut driver = Driver::new(&mut ui);
    /// driver.settle()?;
    /// tasks.set(vec!["ship".to_owned(), "write".to_owned()])?;
    /// driver.settle()?;
    /// let rows = driver.address_children(&list)?;
    /// let segments: Vec<&str> = rows.iter().map(|row| row.segment.as_str()).collect();
    /// assert_eq!(segments, ["ship", "write"]);
    /// assert_eq!(rows[0].id, driver.find(&list, &["ship"])?);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn address_children(&self, parent: &WidgetId) -> Result<Vec<AddressChild>, TestError> {
        Ok(self
            .runtime
            .address_children_of(parent)?
            .into_iter()
            .map(|(segment, id)| AddressChild { segment, id })
            .collect())
    }

    /// The semantics `id` reports now, through one [`Runtime::query`](crate::Runtime::query) with
    /// [`Selector::id`] at [`Detail::Semantics`].
    ///
    /// Static text, such as a label's or a button's, is the name; an editable
    /// or stateful control's content is the value. Empty text is no name: an
    /// empty label's `name` is `None`.
    ///
    /// # Errors
    /// [`TestError::NoSemantics`] for a component that reports none, and
    /// `ForeignRuntime` or `Unmounted` as [`TestError::Runtime`] for a handle
    /// that is not a mounted component of this runtime.
    pub fn semantics(&self, id: &WidgetId) -> Result<Semantics, TestError> {
        let incarnation = self.runtime.inspection_id(id)?;
        let result = self.runtime.query(
            &InspectionQuery::components(Selector::id(incarnation)).detail(Detail::Semantics),
        );
        match result
            .components
            .into_iter()
            .next()
            .and_then(|component| component.details.semantics)
        {
            Some(semantics) => Ok(semantics),
            None => Err(TestError::NoSemantics {
                key: self.key_of(id)?,
            }),
        }
    }
}

/// One component one address segment below a parent, as
/// [`Driver::address_children`] lists it.
///
/// `segment` is what [`Runtime::find`](crate::Runtime::find) and [`Driver::find`] take for this
/// component below the parent: an element's key, but a slot's or a part's
/// name, which is not what [`Runtime::key`](crate::Runtime::key) reads for it. Only the driver
/// constructs one; a test reads its fields.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct AddressChild {
    /// The address segment this component introduces below the parent: an
    /// element's key, or a slot's or a part's name.
    pub segment: String,
    /// The component.
    pub id: WidgetId,
}

/// One named part returned by [`Driver::exposed_parts`].
///
/// The name is a scoped selector declared with [`Element::expose_part`](crate::Element::expose_part),
/// independent of the logical key and workspace address. `id` names the actual
/// mounted incarnation. Both are UI-local; this handle is not a cross-thread
/// inspection DTO and does not keep an unmounted component alive.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct ExposedPart {
    /// The exact declared part name, with at least one non-whitespace character.
    pub name: String,
    /// The part's current mounted identity; retain this for an event target.
    pub id: WidgetId,
}
