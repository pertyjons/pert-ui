//! The mounted file dialog: its owner and the content it shows.
use super::{
    FileDialogController, FileDialogError, FileDialogMode, FileDialogOutcome, FileDialogStatus,
    FilePlace, Step,
};
use crate::files::browser::{action_key, display_name};
use crate::shared::{
    adopt::adopt,
    owner::OwnerToken,
    support::{child_index, invalidation, only_child_limits, rect},
};
use crate::{
    ArrangeContext, Button, Column, Component, Constraints, Dialog, Dynamic, Element, EventContext,
    FileBrowser, InputOutcome, KeyEvent, KeyboardState, Label, MeasureContext, MetricRole,
    Notifier, RuntimeError, ScrollArea, ScrollAxes, Select, Size, SizeLimits, StringRole,
    TextField, UpdateContext,
};
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::rc::Rc;

/// What the content saw change since its last update.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Change {
    /// The selected file type changed.
    pub(super) filter: bool,
    /// The entry list's active row changed.
    pub(super) active: bool,
    /// The name field's text changed.
    pub(super) name: bool,
    /// The folder shown changed.
    pub(super) current: bool,
    /// Creating folders was forbidden while the user was creating one.
    pub(super) revoked: bool,
    /// Another observed picker field changed (selection, entry filter, hidden
    /// entries or new-folder name), which still clears any stale refusal message.
    pub(super) other: bool,
}

/// The modal scope of a mounted file dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scope {
    Window,
    View,
}

/// A file dialog presented inside its owner's window.
///
/// `anchor` is ordinary content, typically the view the dialog belongs to,
/// and keeps its place in layout and its key path, as for a [`Dialog`]. The
/// dialog's content is closed until [`FileDialogController::open`] starts a
/// session, and appears centered over the window ([`Self::in_window`]) or
/// over the anchor's region ([`Self::in_view`]). It shows the controller's
/// [`FileBrowser`], to its left the application's places and the memory's
/// recent folders when there are any, in a save dialog a name field, a
/// file-type selector when
/// the request offers types and does not ask for a folder, a line for refusals, and cancel and confirm
/// buttons. Escape cancels; Enter and double click on an entry, and Enter in
/// the name field, confirm; Backspace inside the browser opens the parent
/// folder. Hidden files are left out until the user shows them, with the switch
/// beside the path or Ctrl+H (Cmd+Shift+. on macOS). The buttons around it, or
/// their keys, open a field to type a path in (Ctrl+L, Cmd+L on macOS), which
/// Escape closes without closing the dialog, and list the folder again (F5,
/// Cmd+R on macOS). The keys work anywhere in the dialog. Before an existing file is replaced, the content shows the
/// question in place of the browser, with Back and Replace; a request that
/// [replaces no file](crate::FileDialogRequest::replace_existing) refuses the name.
///
/// # Size
///
/// The content has one fixed size ([`Self::size`], by default
/// [`Self::DEFAULT_SIZE`]); the browser gets what the footer rows leave. When
/// the window or region is smaller than the content and the dialog's padding
/// and margin, the dialog scrolls it rather than squeezing it. The user
/// cannot resize it.
///
/// # Redescription
///
/// Describing a mounted dialog again reconciles the anchor and applies a new
/// modal scope from the next session. A description with another controller
/// dismisses the mounted controller's open session with
/// [`SurfaceDismissal::OwnerRemoved`](crate::SurfaceDismissal::OwnerRemoved)
/// and mounts the new controller's content in its place. The row height is
/// fixed when the content mounts, as a [`FileBrowser`]'s is; a new size
/// applies at the next layout.
///
/// # Inspection and tests
///
/// The dialog is a [`Dialog`]: it reports
/// [`SemanticRole::Dialog`](crate::SemanticRole::Dialog), named by the
/// session's title, with the `open` property. Its content is the element
/// keyed `picker` under the owner's `dialog` segment, holding the browser
/// under `browser` and the type selector under `type`; its other parts are
/// internal structure without address segments of their own. The parts a
/// test operates are [exposed parts](Element::expose_part) of the content:
/// `accept` and `cancel` for the buttons, `name` for the name field, `filter`
/// for the type selector, `refusal` for the line that says why confirm was
/// refused and `question` for the replace question, and, when the host can
/// create folders, `new-folder` for the button and `folder-name` for the
/// field that takes the new folder's name. The places and recent
/// folders are buttons under the content's `shortcuts` segment, keyed
/// `place-N` and `recent-N`. The number stays with a folder while it is
/// listed and says nothing of its position: a list that starts empty
/// numbers its items from zero in the order shown, and a later item takes a
/// number that became free. Workspace capture includes the browser's split
/// position whether or not a session is open; nothing of a session and
/// nothing of that list is captured, and what the dialog remembers between
/// sessions belongs to the [`FileDialogMemory`](super::FileDialogMemory).
///
/// See [`FileDialogController`] for a complete example.
///
/// Mark the dialog's own element with [`Element::with_pass_through`] to let
/// the pointer through where its anchor does. An open dialog blocks its window
/// or view as usual.
#[must_use]
pub struct FileDialog {
    controller: FileDialogController,
    scope: Scope,
    size: Size,
    row_height: crate::RowHeight,
    anchor: Option<Element>,
    /// Built with the constructor's state owner, which owns its open state.
    selector: Option<Select<String>>,
    outcome: Option<OutcomeFn>,
    notifier: Option<Notifier>,
    /// Identifies this mount's owner to the session controller.
    token: OwnerToken,
}
type OutcomeFn = Box<dyn FnMut(&mut EventContext, FileDialogOutcome) -> Result<(), RuntimeError>>;
description_debug!(FileDialog);
impl FileDialog {
    /// The content's width and height in logical pixels unless
    /// [`Self::size`] replaces them.
    pub const DEFAULT_SIZE: [u16; 2] = [720, 480];
    /// The smallest content width and height [`Self::size`] accepts, in
    /// logical pixels.
    pub const MINIMUM_SIZE: [u16; 2] = [480, 320];

    /// Describes a dialog that is modal to its owner's window.
    ///
    /// `ui` is any [`StateOwner`](crate::StateOwner) of the runtime the
    /// dialog mounts in; it owns the type selector's open state.
    pub fn in_window(
        ui: &impl crate::StateOwner,
        controller: &FileDialogController,
        anchor: Element,
    ) -> Self {
        Self::with_scope(ui, controller, anchor, Scope::Window)
    }
    /// Describes a dialog confined to its anchor's region: it is presented
    /// over that region and blocks only that view.
    pub fn in_view(
        ui: &impl crate::StateOwner,
        controller: &FileDialogController,
        anchor: Element,
    ) -> Self {
        Self::with_scope(ui, controller, anchor, Scope::View)
    }
    fn with_scope(
        ui: &impl crate::StateOwner,
        controller: &FileDialogController,
        anchor: Element,
        scope: Scope,
    ) -> Self {
        let inner = &controller.0;
        Self {
            controller: controller.clone(),
            scope,
            size: Size::from(Self::DEFAULT_SIZE),
            row_height: crate::RowHeight::Metric(MetricRole::ControlHeight),
            anchor: Some(anchor),
            selector: Some(Select::bound(
                ui,
                inner.filter.clone(),
                inner.texts.choices.clone(),
            )),
            outcome: None,
            notifier: None,
            token: OwnerToken::default(),
        }
    }
    /// Calls `outcome` with each ended session's outcome, so the application
    /// can act on it without watching [`FileDialogController::status`].
    ///
    /// The mounted dialog takes the outcome from its controller and hands it
    /// over [after settling](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#after-settling):
    /// in an event phase, once the flush that follows the ending has settled.
    /// The callback may write signals and may open the next session. Dialogs
    /// are called in the order their sessions ended, and a hidden dialog is
    /// called too.
    ///
    /// The retained outcome has one taker. The callback runs at most once per
    /// ended session, for a session that ended while this dialog was the
    /// controller's mounted owner; its error is returned from the flush and
    /// does not bring the outcome back. It does not run, and the outcome
    /// stays with the controller for [`FileDialogController::take_outcome`],
    /// when the application takes the outcome first, when the dialog is
    /// removed before the call (which also ends an open session as
    /// dismissed), and when the session ended with no dialog mounted or with
    /// another dialog as owner. Without this callback the outcome always
    /// stays with the controller.
    ///
    /// It replaces an earlier callback, and a description without one removes
    /// it from the mounted dialog.
    pub fn on_outcome(
        mut self,
        outcome: impl FnMut(&mut EventContext, FileDialogOutcome) -> Result<(), RuntimeError> + 'static,
    ) -> Self {
        self.outcome = Some(Box::new(outcome));
        self
    }
    /// Sets the content's size in logical pixels, replacing an earlier one.
    ///
    /// # Errors
    /// [`FileDialogError::TooSmall`] for a size narrower or lower than
    /// [`Self::MINIMUM_SIZE`].
    pub fn size(mut self, size: Size) -> Result<Self, FileDialogError> {
        let minimum = Size::from(Self::MINIMUM_SIZE);
        if size.width() < minimum.width() || size.height() < minimum.height() {
            return Err(FileDialogError::TooSmall);
        }
        self.size = size;
        Ok(self)
    }
    /// Sets the height of the browser's tree and list rows, replacing an
    /// earlier one: a fixed number of logical pixels, or a theme measurement
    /// the rows follow (see [`RowHeight`](crate::RowHeight)). By default the
    /// rows are [`MetricRole::ControlHeight`](crate::MetricRole::ControlHeight)
    /// tall and follow the density.
    ///
    /// # Errors
    /// [`FileDialogError::Geometry`] for a height that is not finite,
    /// negative or zero.
    pub fn row_height(
        mut self,
        height: impl Into<crate::RowHeight>,
    ) -> Result<Self, FileDialogError> {
        let height = height.into();
        // The browser's own validation, before any part is built.
        let _ = FileBrowser::new(&self.controller.0.browser, height)?;
        self.row_height = height;
        Ok(self)
    }
    /// The content element: keyed by the controller's identity inside a
    /// structural wrapper, so another controller mounts its own content
    /// while the content's key path stays `picker`.
    fn content(&mut self) -> Element {
        let controller = &self.controller;
        let inner = &controller.0;
        let texts = &inner.texts;
        // A part of the picker named by its key, and an action on the
        // controller for it.
        fn part(key: &str, component: impl Component) -> Element {
            Element::new(key, component).structural().expose_part(key)
        }
        let does = |action: fn(&FileDialogController) -> Result<(), RuntimeError>| {
            let controller = controller.clone();
            move || action(&controller)
        };
        let accept = does(|controller| controller.accept().map(|_| ()));
        let (submit, create) = (accept.clone(), accept.clone());
        let begin = does(FileDialogController::begin_folder);
        let cancel = does(FileDialogController::back_or_cancel);
        let text = |role| inner.browser.text(role);
        let mut parts = Vec::new();
        // The row height was validated when it was set; a failure here would
        // be the default's, and leaves the dialog without a browser.
        if let Ok(browser) = FileBrowser::new(&inner.browser, self.row_height) {
            parts.push(Element::new("browser", browser.actions(true)));
        }
        parts.extend([
            Element::new("shortcuts", shortcuts(controller)),
            part(
                "name",
                TextField::new(inner.name.clone()).on_submit(move |_, _| submit()),
            )
            .with_label(text(StringRole::FileDialogName)),
            part(
                "folder-name",
                TextField::new(inner.folder_name.clone()).on_submit(move |_, _| create()),
            )
            .with_label(text(StringRole::FileDialogFolderName)),
            part(
                "new-folder",
                Button::new(text(StringRole::FileDialogNewFolder), move |_| begin()),
            ),
        ]);
        if let Some(selector) = self.selector.take() {
            parts.push(
                Element::new("type", selector)
                    .with_label(text(StringRole::FileDialogType))
                    .expose_part("filter"),
            );
        }
        parts.extend([
            part("question", Label::new(texts.question.clone())),
            part("refusal", Label::new(texts.message.clone())),
            part(
                "cancel",
                Button::new(texts.cancel.clone(), move |_| cancel()),
            ),
            part(
                "accept",
                Button::new(texts.accept.clone(), move |_| accept())
                    .enabled(inner.can_confirm.clone()),
            ),
        ]);
        let picker = Element::new(
            "picker",
            Picker {
                controller: controller.clone(),
                size: self.size,
                parts,
                seen: None,
                pending: Change::default(),
                notifier: None,
                shows: Shows::default(),
                focus: None,
            },
        );
        Element::new(format!("controller-{}", inner.id), Pass(vec![picker])).structural()
    }
}
impl Component for FileDialog {
    /// Its own place in the layout is its content's.
    fn presence(&self, children: &[crate::Presence]) -> crate::Presence {
        crate::Presence::combined(children)
    }
    fn reconcile(&mut self, next: Self) -> Option<crate::Invalidation> {
        // The owner and the content are reconciled children; they carry the
        // new controller, scope and size themselves.
        self.controller = next.controller;
        self.scope = next.scope;
        self.size = next.size;
        self.row_height = next.row_height;
        self.outcome = next.outcome;
        // The status is read again for the adopted controller and callback.
        Some(crate::Invalidation::Paint)
    }
    fn take_children(&mut self) -> Vec<Element> {
        let Some(anchor) = self.anchor.take() else {
            return Vec::new();
        };
        let content = self.content();
        let dialog = Dialog::new(self.controller.0.dialog.clone(), anchor, content)
            .with_token(self.token.clone());
        let dialog = match self.scope {
            Scope::Window => dialog,
            Scope::View => dialog.view_modal(),
        };
        vec![
            Element::new("owner", dialog)
                .with_label(self.controller.0.texts.title.clone())
                .structural()
                // The dialog element itself decides whether the area is claimed.
                .with_pass_through(true),
        ]
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let status = cx.read(&self.controller.status())?;
        let dialog = &self.controller.0.dialog;
        let notifier = self.notifier.get_or_insert_with(|| cx.notifier());
        // The controller requests delivery at each ending from here on, in
        // the order sessions end and also while this owner is hidden.
        dialog.watch(&self.token, notifier);
        // An ending from before that registration is requested here.
        if status == FileDialogStatus::Finished
            && self.outcome.is_some()
            && dialog.ended_with(&self.token)
        {
            notifier.request();
        }
        Ok(())
    }
    fn deliver_notifications(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        let Some(callback) = &mut self.outcome else {
            return Ok(());
        };
        // Only the session this mount owned is its to report: another
        // dialog's, or one that ended by this owner's removal, stays with
        // the controller.
        if !self.controller.0.dialog.ended_with(&self.token) {
            return Ok(());
        }
        // Taken here, so a repeated request finds nothing to report.
        match self.controller.take_outcome()? {
            Some(outcome) => callback(cx, outcome),
            None => Ok(()),
        }
    }
    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
        only_child_limits(cx)
    }
}

/// The column of places and recent folders, whose buttons open them.
fn shortcuts(controller: &FileDialogController) -> Dynamic<Rc<super::Shortcuts>> {
    let shown = controller.0.texts.shortcuts.clone();
    let go = controller.clone();
    let numbers: RefCell<(Slots<FilePlace>, Slots<PathBuf>)> = RefCell::default();
    Dynamic::new(shown, move |_, shortcuts| {
        let (places, recent) = &mut *numbers.borrow_mut();
        let mut items = Vec::new();
        let mut section = |name: &str, heading: &str, folders: Vec<(usize, String, PathBuf)>| {
            if !folders.is_empty() {
                let heading = Label::new(heading);
                items.push(Element::new(format!("{name}-heading"), heading).structural());
            }
            items.extend(folders.into_iter().map(|(number, label, folder)| {
                let go = go.clone();
                let button = Button::new(label, move |_| go.go_to(&folder));
                Element::new(format!("{name}-{number}"), button)
            }));
        };
        let places = places
            .assign(&shortcuts.places)
            .into_iter()
            .map(|(number, place)| (number, place.label, place.folder))
            .collect();
        section("place", &shortcuts.places_heading, places);
        // A recent folder is shown by its name, or by its whole path when
        // another shares the name.
        let label = |folder: &PathBuf| {
            let name = display_name(folder);
            let shares = |other: &PathBuf| other != folder && display_name(other) == name;
            if shortcuts.recent.iter().any(shares) {
                folder.to_string_lossy().into_owned()
            } else {
                name
            }
        };
        let recent = recent
            .assign(&shortcuts.recent)
            .into_iter()
            .map(|(number, folder)| (number, label(&folder), folder))
            .collect();
        section("recent", &shortcuts.recent_heading, recent);
        let items = Element::new("items", Column::new(items)).structural();
        Element::new("scroll", ScrollArea::new(items).axes(ScrollAxes::Vertical)).structural()
    })
}

/// Numbers for listed items that stay with an item while it is listed, so a
/// reordered list never puts another item under a key that holds a press. A
/// number is free for a new item only from the build after its item left.
struct Slots<T>(Vec<Option<T>>);
impl<T> Default for Slots<T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}
impl<T: Clone + PartialEq> Slots<T> {
    /// The distinct `items` in their order, each with its number.
    fn assign(&mut self, items: &[T]) -> Vec<(usize, T)> {
        let left: Vec<usize> = (0..self.0.len())
            .filter(|&slot| {
                self.0[slot]
                    .as_ref()
                    .is_some_and(|held| !items.contains(held))
            })
            .collect();
        let mut assigned: Vec<(usize, T)> = Vec::new();
        for item in items {
            if assigned.iter().any(|(_, seen)| seen == item) {
                continue;
            }
            let held = self.0.iter().position(|slot| slot.as_ref() == Some(item));
            let number = held.unwrap_or_else(|| {
                let free = self.0.iter().position(Option::is_none);
                let free = free.unwrap_or_else(|| {
                    self.0.push(None);
                    self.0.len() - 1
                });
                self.0[free] = Some(item.clone());
                free
            });
            assigned.push((number, item.clone()));
        }
        for slot in left {
            self.0[slot] = None;
        }
        while self.0.last().is_some_and(Option::is_none) {
            self.0.pop();
        }
        assigned
    }
}

/// Lays its only child out as itself; a key without a presentation.
struct Pass(Vec<Element>);
impl Component for Pass {
    /// Its own place in the layout is its content's.
    fn presence(&self, children: &[crate::Presence]) -> crate::Presence {
        crate::Presence::combined(children)
    }
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.0)
    }
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
        only_child_limits(cx)
    }
}

/// Which of the content's optional parts the session shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Shows {
    shortcuts: bool,
    /// The New folder button.
    new_folder: bool,
    /// The field for a new folder's name.
    folder_name: bool,
    name: bool,
    filter: bool,
    question: bool,
}

/// What confirm is judged from, as the content last saw it.
#[derive(Clone, PartialEq)]
struct Seen {
    session: super::Config,
    current: PathBuf,
    active: Option<String>,
    selected: Rc<BTreeSet<String>>,
    text_filter: String,
    hidden: bool,
    filter: String,
    name: String,
    folder_name: String,
}

/// The dialog's content: the browser over a footer of fixed-height rows.
struct Picker {
    controller: FileDialogController,
    size: Size,
    parts: Vec<Element>,
    seen: Option<Seen>,
    /// Changes observed and not yet handed to the controller.
    pending: Change,
    notifier: Option<Notifier>,
    shows: Shows,
    /// A part to move focus to after settling, and whether to the first
    /// focusable component inside it rather than to the part itself.
    focus: Option<(crate::WidgetId, bool)>,
}
impl Picker {
    /// The widest the column of places and recent folders gets, in logical
    /// pixels.
    const SHORTCUTS_WIDTH: f32 = 168.0;

    /// Lays out the row at `top`, `row` tall, with the New folder button, the
    /// status line and the cancel and confirm buttons.
    fn arrange_actions(
        cx: &mut ArrangeContext<'_>,
        width: f32,
        top: f32,
        row: f32,
    ) -> Result<(), RuntimeError> {
        let gap = cx.measurement().metric(MetricRole::ItemGap);
        let new_folder = child_index(cx.measurement(), "new-folder")?;
        let mut right = width;
        // With New folder in the row the buttons share it more tightly, so
        // the refusal line always keeps a part of it.
        let most = if new_folder.is_some() { 0.28 } else { 0.35 };
        for key in ["accept", "cancel"] {
            if let Some(button) = child_index(cx.measurement(), key)? {
                // Neither button may take the row from the other and the
                // refusal line.
                let wide = natural_width(cx, button, (width * most).min(right))?;
                right -= wide;
                cx.place(button, rect(right, top, wide, row)?)?;
                right = (right - gap).max(0.0);
            }
        }
        // The New folder button leads the row; the status line has the rest.
        let mut left = 0.0;
        if let Some(button) = new_folder {
            let wide = natural_width(cx, button, (width * 0.22).min(right))?;
            cx.place(button, rect(0.0, top, wide, row)?)?;
            left = (wide + gap).min(right);
        }
        if let Some(status) = child_index(cx.measurement(), "refusal")? {
            cx.place(status, rect(left, top, right - left, row)?)?;
        }
        Ok(())
    }
    /// Lays out the rows above `bottom` that take a name: the new folder's
    /// while one is created, otherwise the name field and the type selector.
    /// Returns where the space above them ends.
    fn arrange_fields(
        cx: &mut ArrangeContext<'_>,
        width: f32,
        mut bottom: f32,
        row: f32,
    ) -> Result<f32, RuntimeError> {
        let gap = cx.measurement().metric(MetricRole::ItemGap);
        if let Some(folder) = child_index(cx.measurement(), "folder-name")? {
            let top = (bottom - row).max(0.0);
            cx.place(folder, rect(0.0, top, width, row)?)?;
            bottom = (top - gap).max(0.0);
        }
        let name = child_index(cx.measurement(), "name")?;
        let filter = child_index(cx.measurement(), "type")?;
        if name.is_none() && filter.is_none() {
            return Ok(bottom);
        }
        let top = (bottom - row).max(0.0);
        let mut right = width;
        if let Some(filter) = filter {
            let most = if name.is_some() { width * 0.4 } else { width };
            let wide = natural_width(cx, filter, most)?;
            right -= wide;
            cx.place(filter, rect(right, top, wide, row)?)?;
            right = (right - gap).max(0.0);
        }
        if let Some(name) = name {
            cx.place(name, rect(0.0, top, right, row)?)?;
        }
        Ok((top - gap).max(0.0))
    }
}

/// The width the child at `index` asks for, `most` at most.
fn natural_width(cx: &ArrangeContext<'_>, index: usize, most: f32) -> Result<f32, RuntimeError> {
    let size = cx.measure(index, Constraints::new(None, None)?)?;
    Ok(size.width().min(most))
}
impl Component for Picker {
    fn reconcile(&mut self, next: Self) -> Option<crate::Invalidation> {
        invalidation(adopt(&mut self.size, next.size), false)
    }
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.parts)
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let inner = &self.controller.0;
        let selection = inner.browser.selection();
        let session = cx.read(&inner.config.read_only())?;
        let step = cx.read(&inner.step.read_only())?;
        let seen = Seen {
            current: cx.read(&inner.browser.current())?,
            active: cx.read(&selection.active())?,
            selected: cx.read(&selection.selected())?,
            text_filter: cx.read(&inner.browser.filter().read_only())?,
            hidden: cx.read(&inner.browser.show_hidden())?,
            filter: cx.read(&inner.filter.read_only())?,
            name: cx.read(&inner.name.read_only())?,
            folder_name: cx.read(&inner.folder_name.read_only())?,
            session: session.clone(),
        };
        // The revision is read for its subscription: the capability and the
        // permission themselves are replaced through the controller.
        let _ = cx.read(&inner.capability.read_only())?;
        let may_create =
            inner.operations.is_installed() && inner.new_folder.borrow().read_paint(cx)?;
        let listed = matches!(
            cx.read(&inner.browser.listing())?,
            crate::CurrentListing::Loaded(_)
        );
        let (choosing, naming) = (step == Step::Choosing, step.is_folder());
        let question = matches!(step, Step::Asked(_));
        let mut notify = naming && !may_create && !self.pending.revoked;
        self.pending.revoked |= notify;
        let request = &session.0;
        let shows = Shows {
            shortcuts: !question && !cx.read(&inner.texts.shortcuts)?.is_empty(),
            new_folder: choosing && may_create && listed,
            folder_name: naming,
            name: choosing && request.mode == FileDialogMode::SaveFile,
            filter: choosing
                && !request.filters.is_empty()
                && request.mode != FileDialogMode::ChooseFolder,
            question,
        };
        if shows != self.shows {
            // Focus follows the naming: into the field when it appears, and
            // when it goes away to the button that opened it or, where that
            // is not offered, into the browser.
            let was_naming = std::mem::replace(&mut self.shows, shows).folder_name;
            let target = match (was_naming, naming) {
                (false, true) => Some(("folder-name", false)),
                (true, false) if shows.new_folder => Some(("new-folder", false)),
                (true, false) if !question => Some(("browser", true)),
                _ => None,
            };
            if let Some((key, within)) = target
                && let Some(part) = cx.children().iter().find(|child| child.key() == key)
            {
                self.focus = Some((part.id().clone(), within));
                notify = true;
            }
            cx.request_layout();
        }
        if let Some(previous) = &self.seen
            && *previous != seen
            // A new session starts from its own state; nothing was changed
            // by the user yet.
            && previous.session == seen.session
        {
            self.pending.filter |= previous.filter != seen.filter;
            self.pending.active |= previous.active != seen.active;
            self.pending.name |= previous.name != seen.name;
            self.pending.current |= previous.current != seen.current;
            self.pending.other |= previous.selected != seen.selected
                || previous.text_filter != seen.text_filter
                || previous.hidden != seen.hidden
                || previous.folder_name != seen.folder_name;
            notify = true;
        }
        self.seen = Some(seen);
        if notify {
            self.notifier.get_or_insert_with(|| cx.notifier()).request();
        }
        Ok(())
    }
    fn deliver_notifications(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        if let Some((target, within)) = self.focus.take() {
            if within {
                cx.request_focus_within(&target)?;
            } else {
                cx.request_focus_for(&target)?;
            }
        }
        let change = std::mem::take(&mut self.pending);
        if change == Change::default() {
            return Ok(());
        }
        self.controller.observed(change)
    }
    fn keyboard_event(
        &mut self,
        _: &mut EventContext,
        event: KeyEvent,
        keyboard: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        // The browser handles its keys while focus is inside it. Here they
        // work from the other parts too, as long as the browser shows.
        if self.shows.question {
            return Ok(InputOutcome::Ignored);
        }
        action_key(&self.controller.0.browser, event, keyboard)
    }
    fn child_visible(&self, key: &str) -> bool {
        match key {
            "browser" => !self.shows.question,
            "shortcuts" => self.shows.shortcuts,
            "name" => self.shows.name,
            "folder-name" => self.shows.folder_name,
            "new-folder" => self.shows.new_folder,
            "type" => self.shows.filter,
            "question" => self.shows.question,
            _ => true,
        }
    }
    fn size_limits(&self) -> SizeLimits {
        // Hard limits: the dialog scrolls a content it cannot fit, and never
        // arranges it narrower than this.
        SizeLimits::exact(self.size)
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(self.size)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        let gap = cx.measurement().metric(MetricRole::ItemGap);
        let row = cx.measurement().metric(MetricRole::ControlHeight);
        let (width, height) = (size.width(), size.height());
        let actions = (height - row).max(0.0);
        Self::arrange_actions(cx, width, actions, row)?;
        let bottom = (actions - gap).max(0.0);
        if let Some(question) = child_index(cx.measurement(), "question")? {
            cx.place(question, rect(0.0, 0.0, width, bottom)?)?;
        }
        let bottom = Self::arrange_fields(cx, width, bottom, row)?;
        // Places and recent folders take a column at the left when there
        // are any.
        let mut left = 0.0;
        if let Some(shortcuts) = child_index(cx.measurement(), "shortcuts")? {
            let wide = Self::SHORTCUTS_WIDTH.min(width * 0.3);
            cx.place(shortcuts, rect(0.0, 0.0, wide, bottom)?)?;
            left = (wide + gap).min(width);
        }
        if let Some(browser) = child_index(cx.measurement(), "browser")? {
            cx.place(browser, rect(left, 0.0, width - left, bottom)?)?;
        }
        Ok(())
    }
}
