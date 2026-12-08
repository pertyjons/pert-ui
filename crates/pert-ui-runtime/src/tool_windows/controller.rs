//! The application's handle on a mounted tool window layout.
use super::model::{self, Link, Model};
use super::*;
use crate::*;
use std::{
    cell::RefCell,
    rc::{Rc, Weak},
};

/// Lets the application expand and collapse the tool windows of one mounted
/// [`ToolWindowLayout`], for example from commands bound to shortcuts such
/// as Alt+1, and set whether stripes show names.
///
/// Create it, pass it to [`ToolWindowLayout::controller`] and keep it. It
/// attaches when the layout first updates and detaches when the layout is
/// removed. Its changes take effect at once in the layout's state, so a
/// query right after a change returns the new state, and are presented at
/// the next flush, whatever else that flush lays out; they report
/// [`ChangeOrigin::Application`] to [`ToolWindowLayout::on_change`] after
/// that presentation. Permissions do not restrict them. Its geometry calls
/// ([`Self::set_extent`], [`Self::set_floating_frame`],
/// [`Self::set_group_split`] and their resets) end a resize or move the user
/// holds on what they write and win over it, as its mode changes do; a
/// workspace restore during such a gesture is refused as busy instead. Call
/// it from event handlers, command actions or outside a flush, never from a
/// component's update, layout or paint. UI-thread only.
///
/// To move focus into a tool window after expanding it, reveal and focus its
/// content with [`EventContext::request_reveal`] or
/// [`Runtime::reveal_and_focus`], which also expands it.
#[derive(Clone, Default)]
pub struct ToolWindowController {
    link: Rc<RefCell<Weak<Link>>>,
}
/// Shows only whether the controller is attached to a mounted layout.
impl std::fmt::Debug for ToolWindowController {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToolWindowController")
            .field("attached", &self.link.borrow().upgrade().is_some())
            .finish()
    }
}
impl ToolWindowController {
    /// Creates a detached controller.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
    pub(super) fn attach(&self, link: &Rc<Link>) {
        *self.link.borrow_mut() = Rc::downgrade(link);
    }
    /// Detaches from `link` when it is attached there, so a layout that no
    /// longer uses this controller cannot be driven through it.
    pub(super) fn detach(&self, link: &Rc<Link>) {
        let attached = self
            .link
            .borrow()
            .upgrade()
            .is_some_and(|current| Rc::ptr_eq(&current, link));
        if attached {
            *self.link.borrow_mut() = Weak::new();
        }
    }
    /// Whether both handles are the same controller.
    pub(super) fn same_as(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.link, &other.link)
    }
    fn model(&self) -> Result<Rc<RefCell<Model>>, RuntimeError> {
        self.link
            .borrow()
            .upgrade()
            .map(|link| link.model())
            .ok_or(RuntimeError::Unmounted)
    }
    fn set(&self, key: &str, expanded: Option<bool>) -> Result<bool, RuntimeError> {
        self.change(|model| {
            let current = model
                .window(key)
                .map(|window| window.expanded)
                .ok_or_else(|| LayoutError::UnknownKey(key.to_owned()))?;
            Ok(model.set_expanded(key, expanded.unwrap_or(!current), ChangeOrigin::Application))
        })
    }
    /// Applies `change` to the model and, when it changed something, marks
    /// the model changed so the layout and its parts update in the next
    /// flush, before that flush lays out. Without the mark a layout pass
    /// that runs before the queued delivery would arrange the new state
    /// against the parts the old state showed.
    fn change(
        &self,
        change: impl FnOnce(&mut Model) -> Result<bool, RuntimeError>,
    ) -> Result<bool, RuntimeError> {
        let model = self.model()?;
        model::check_writable(&model)?;
        let changed = change(&mut model.borrow_mut())?;
        if changed {
            model::touch(&model)?;
        }
        Ok(changed)
    }
    /// Expands a tool window, collapsing the one expanded in its edge group.
    /// Returns whether anything changed.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Unmounted`] when no mounted layout uses this
    /// controller; the errors of [`Signal::set`](crate::Signal::set) for the
    /// layout's state write: `Closed` after the runtime shut down,
    /// `WriteDuringUpdate`, `WriteDuringLayout`, `WriteDuringPaint`,
    /// `WriteDuringInspection` or `WriteDuringDelivery` from inside that phase,
    /// or `BorrowConflict`; and [`RuntimeError::Layout`] with
    /// [`LayoutError::UnknownKey`] for a key the layout does not have.
    pub fn expand(&self, key: &str) -> Result<bool, RuntimeError> {
        self.set(key, Some(true))
    }
    /// Collapses a tool window; focus inside it returns to the center.
    /// Returns whether anything changed.
    ///
    /// # Errors
    /// As [`Self::expand`].
    pub fn collapse(&self, key: &str) -> Result<bool, RuntimeError> {
        self.set(key, Some(false))
    }
    /// Expands a collapsed tool window or collapses an expanded one. Returns
    /// whether it is expanded now.
    ///
    /// # Errors
    /// As [`Self::expand`].
    pub fn toggle(&self, key: &str) -> Result<bool, RuntimeError> {
        self.set(key, None)?;
        self.is_expanded(key)
    }
    /// Whether a tool window is expanded.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Unmounted`] when no mounted layout uses this
    /// controller and [`RuntimeError::Layout`] with [`LayoutError::UnknownKey`]
    /// for a key the layout does not have.
    pub fn is_expanded(&self, key: &str) -> Result<bool, RuntimeError> {
        let model = self.model()?;
        let model = model.borrow();
        model
            .window(key)
            .map(|window| window.expanded)
            .ok_or_else(|| LayoutError::UnknownKey(key.to_owned()).into())
    }
    /// Moves a tool window to the end of `group` on `edge`. An expanded tool
    /// window stays expanded and collapses the one expanded in its new
    /// group. Returns whether anything changed.
    ///
    /// # Errors
    /// As [`Self::expand`], and [`RuntimeError::Layout`] with
    /// [`LayoutError::UnavailableEdge`] for an edge whose mode is
    /// [`EdgeMode::None`].
    pub fn move_to(
        &self,
        key: &str,
        edge: ToolEdge,
        group: StripeGroup,
    ) -> Result<bool, RuntimeError> {
        self.change(|model| {
            if model.window(key).is_none() {
                return Err(LayoutError::UnknownKey(key.to_owned()).into());
            }
            if *model.edges.get(edge) == EdgeMode::None {
                return Err(LayoutError::UnavailableEdge.into());
            }
            Ok(model.move_window(key, edge, group, None, ChangeOrigin::Application))
        })
    }
    /// Moves a tool window to `position` among the other tool windows of its
    /// stripe group (0 is first; past the end makes it last). Returns
    /// whether anything changed.
    ///
    /// # Errors
    /// As [`Self::expand`].
    pub fn reorder(&self, key: &str, position: usize) -> Result<bool, RuntimeError> {
        self.change(|model| {
            let (edge, group) = model
                .window(key)
                .map(|window| (window.edge, window.group))
                .ok_or_else(|| LayoutError::UnknownKey(key.to_owned()))?;
            Ok(model.move_window(key, edge, group, Some(position), ChangeOrigin::Application))
        })
    }
    /// Presents a tool window docked, floating or in its own native window.
    /// A tool window in window mode opens its window when it is expanded,
    /// at the next flush; leaving window mode returns it from there. Returns
    /// whether anything changed.
    ///
    /// # Errors
    /// As [`Self::expand`].
    pub fn set_mode(&self, key: &str, mode: ToolWindowMode) -> Result<bool, RuntimeError> {
        self.change(|model| {
            if model.window(key).is_none() {
                return Err(LayoutError::UnknownKey(key.to_owned()).into());
            }
            Ok(model.set_mode(key, mode, ChangeOrigin::Application))
        })
    }
    /// Where a tool window is presented when expanded.
    ///
    /// # Errors
    /// As [`Self::is_expanded`].
    pub fn mode(&self, key: &str) -> Result<ToolWindowMode, RuntimeError> {
        let model = self.model()?;
        let model = model.borrow();
        model
            .window(key)
            .map(|window| window.mode)
            .ok_or_else(|| LayoutError::UnknownKey(key.to_owned()).into())
    }
    /// Switches a tool window between docked (false) and overlay (true).
    /// Returns whether anything changed.
    ///
    /// # Errors
    /// As [`Self::expand`].
    pub fn set_overlay(&self, key: &str, overlay: bool) -> Result<bool, RuntimeError> {
        self.change(|model| {
            if model.window(key).is_none() {
                return Err(LayoutError::UnknownKey(key.to_owned()).into());
            }
            Ok(model.set_overlay(key, overlay, ChangeOrigin::Application))
        })
    }
    /// Where a tool window is: its edge, its stripe group and its position
    /// among that group's tool windows.
    ///
    /// # Errors
    /// As [`Self::is_expanded`].
    pub fn placement(&self, key: &str) -> Result<(ToolEdge, StripeGroup, usize), RuntimeError> {
        let model = self.model()?;
        let model = model.borrow();
        let window = model
            .window(key)
            .ok_or_else(|| LayoutError::UnknownKey(key.to_owned()))?;
        let position = model
            .group_keys(window.edge, window.group)
            .iter()
            .position(|other| other == key)
            .unwrap_or(0);
        Ok((window.edge, window.group, position))
    }
    /// Whether a tool window is in overlay mode.
    ///
    /// # Errors
    /// As [`Self::is_expanded`].
    pub fn is_overlay(&self, key: &str) -> Result<bool, RuntimeError> {
        let model = self.model()?;
        let model = model.borrow();
        model
            .window(key)
            .map(|window| window.overlay)
            .ok_or_else(|| LayoutError::UnknownKey(key.to_owned()).into())
    }
    /// Sets the extent of a tool window's docked or overlay panel across
    /// its edge, in logical pixels, as dragging its divider does; the layout
    /// keeps it within the room it has when it arranges. While the tool
    /// window is expanded and docked or overlaid, the other tool window
    /// expanded in the same way on its edge shares the extent and is written
    /// and reported too; a collapsed, floating or own-window tool window
    /// changes only itself. Zero is accepted, as [`ToolWindow::extent`]
    /// accepts it. Reported as [`ToolWindowChangeKind::Geometry`] with
    /// [`ChangeOrigin::Application`]. Returns whether anything changed.
    ///
    /// A resize of that panel the user holds ends with the call, which
    /// wins: the gesture's starting extent is not returned, and the user's
    /// later motion in that gesture is ignored.
    ///
    /// # Errors
    /// As [`Self::expand`].
    pub fn set_extent(&self, key: &str, extent: Length) -> Result<bool, RuntimeError> {
        self.write_extent(key, Some(extent.get()))
    }
    /// Returns a tool window's panel to its described or default extent, as
    /// [`Self::set_extent`] sets one, with the same sharing, reporting and
    /// cancellation. Returns whether anything changed.
    ///
    /// # Errors
    /// As [`Self::expand`].
    pub fn reset_extent(&self, key: &str) -> Result<bool, RuntimeError> {
        self.write_extent(key, None)
    }
    fn write_extent(&self, key: &str, extent: Option<f32>) -> Result<bool, RuntimeError> {
        self.change(|model| {
            if model.window(key).is_none() {
                return Err(LayoutError::UnknownKey(key.to_owned()).into());
            }
            let peers = model.extent_peers(key);
            let held = model.end_resize_of(key);
            Ok(model.write_extents(&peers, extent, held) || held)
        })
    }
    /// The extent the user, the application or a restore chose for a tool
    /// window's panel, in logical pixels; `None` while its described or
    /// default extent applies. During a resize the user holds it is the
    /// extent the gesture has reached.
    ///
    /// # Errors
    /// As [`Self::is_expanded`].
    pub fn extent(&self, key: &str) -> Result<Option<Length>, RuntimeError> {
        let model = self.model()?;
        let model = model.borrow();
        let window = model
            .window(key)
            .ok_or_else(|| LayoutError::UnknownKey(key.to_owned()))?;
        Ok(window.extent.map(Length::new).transpose()?)
    }
    /// Sets a tool window's floating frame, in the layout's logical
    /// coordinates, whatever its mode: the frame applies while it floats.
    /// The layout keeps the frame's minimum size and its corner reachable
    /// when it arranges, as for a frame the user placed. Reported as
    /// [`ToolWindowChangeKind::Geometry`] with
    /// [`ChangeOrigin::Application`]. Returns whether anything changed.
    ///
    /// A move or resize of that frame the user holds ends with the call,
    /// which wins, as for [`Self::set_extent`].
    ///
    /// # Errors
    /// As [`Self::expand`], and [`RuntimeError::Geometry`] with
    /// [`GeometryError::Empty`] for a frame whose width or height is zero,
    /// which changes nothing: a workspace restore rejects such a frame too.
    pub fn set_floating_frame(&self, key: &str, frame: Rect) -> Result<bool, RuntimeError> {
        if frame.width() == 0.0 || frame.height() == 0.0 {
            return Err(GeometryError::Empty.into());
        }
        self.write_floating(key, Some(frame))
    }
    /// Returns a tool window to the default floating frame, with the
    /// reporting and cancellation of [`Self::set_floating_frame`]. Returns
    /// whether anything changed.
    ///
    /// # Errors
    /// As [`Self::expand`].
    pub fn reset_floating_frame(&self, key: &str) -> Result<bool, RuntimeError> {
        self.write_floating(key, None)
    }
    fn write_floating(&self, key: &str, frame: Option<Rect>) -> Result<bool, RuntimeError> {
        self.change(|model| {
            if model.window(key).is_none() {
                return Err(LayoutError::UnknownKey(key.to_owned()).into());
            }
            Ok(model.write_floating(key, frame))
        })
    }
    /// The floating frame the user, the application or a restore chose for
    /// a tool window, as it was set; `None` while the default frame
    /// applies.
    ///
    /// # Errors
    /// As [`Self::is_expanded`].
    pub fn floating_frame(&self, key: &str) -> Result<Option<Rect>, RuntimeError> {
        let model = self.model()?;
        let model = model.borrow();
        model
            .window(key)
            .map(|window| window.floating)
            .ok_or_else(|| LayoutError::UnknownKey(key.to_owned()).into())
    }
    /// Sets the share of `edge` its start group's panel takes while both
    /// groups are expanded there, as moving the divider between them does;
    /// the layout keeps both panels' minimums when it arranges. The split is
    /// the edge's and is kept while a group is collapsed. Reported as
    /// [`ToolWindowChangeKind::Geometry`] with
    /// [`ChangeOrigin::Application`] on every tool window expanded and
    /// docked or overlaid at the edge; with none, nothing is reported.
    /// Returns whether anything changed.
    ///
    /// A move of that divider the user holds ends with the call, which
    /// wins, as for [`Self::set_extent`].
    ///
    /// # Errors
    /// As [`Self::expand`] without the key error, and
    /// [`RuntimeError::Layout`] with [`LayoutError::UnavailableEdge`] for an
    /// edge whose mode is [`EdgeMode::None`].
    pub fn set_group_split(
        &self,
        edge: ToolEdge,
        share: NormalizedValue,
    ) -> Result<bool, RuntimeError> {
        self.write_split(edge, Some(share))
    }
    /// Returns `edge` to the equal split, with the reporting and
    /// cancellation of [`Self::set_group_split`]. Returns whether anything
    /// changed.
    ///
    /// # Errors
    /// As [`Self::set_group_split`].
    pub fn reset_group_split(&self, edge: ToolEdge) -> Result<bool, RuntimeError> {
        self.write_split(edge, None)
    }
    fn write_split(
        &self,
        edge: ToolEdge,
        share: Option<NormalizedValue>,
    ) -> Result<bool, RuntimeError> {
        self.change(|model| {
            if *model.edges.get(edge) == EdgeMode::None {
                return Err(LayoutError::UnavailableEdge.into());
            }
            Ok(model.write_split(edge, share))
        })
    }
    /// The share of `edge` the user, the application or a restore chose for
    /// its start group's panel; `None` while the equal split applies.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Unmounted`] when no mounted layout uses this
    /// controller and [`RuntimeError::Layout`] with
    /// [`LayoutError::UnavailableEdge`] for an edge whose mode is
    /// [`EdgeMode::None`].
    pub fn group_split(&self, edge: ToolEdge) -> Result<Option<NormalizedValue>, RuntimeError> {
        let model = self.model()?;
        let model = model.borrow();
        if *model.edges.get(edge) == EdgeMode::None {
            return Err(LayoutError::UnavailableEdge.into());
        }
        Ok(model.split_share(edge))
    }
    /// Sets whether stripe buttons show names beside their icons. With
    /// [`ToolWindowLayout::bind_show_names`] it writes that binding. Returns whether
    /// anything changed.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Unmounted`] when no mounted layout uses this
    /// controller, and the errors of [`Signal::set`](crate::Signal::set), for
    /// the layout's state write and the bound names signal alike: `Closed`
    /// after the runtime shut down, `WriteDuringUpdate`, `WriteDuringLayout`,
    /// `WriteDuringPaint`, `WriteDuringInspection` or `WriteDuringDelivery`
    /// from inside that phase, or `BorrowConflict`, even when names have no
    /// binding.
    pub fn set_show_names(&self, names: bool) -> Result<bool, RuntimeError> {
        let model = self.model()?;
        model::check_writable(&model)?;
        let binding = model.borrow().names_binding.clone();
        if let Some(binding) = binding {
            return binding.set_changed(names);
        }
        {
            let mut model = model.borrow_mut();
            if model.names == names {
                return Ok(false);
            }
            model.names = names;
            model.request();
        }
        model::touch(&model)?;
        Ok(true)
    }
    /// Whether stripe buttons show names: the value of
    /// [`ToolWindowLayout::bind_show_names`]'s binding when the layout has
    /// one, so a call right after [`Self::set_show_names`] returns what was
    /// set.
    ///
    /// # Errors
    /// Returns `Unmounted` when no mounted layout uses this controller, and
    /// the errors of reading the bound names signal, such as `Closed` after
    /// the runtime shut down.
    pub fn shows_names(&self) -> Result<bool, RuntimeError> {
        let model = self.model()?;
        let binding = model.borrow().names_binding.clone();
        match binding {
            Some(binding) => binding.get(),
            None => Ok(model.borrow().names),
        }
    }
}
