//! Back, forward and history-list controls over a [`NavigationHistory`].

use std::{cell::RefCell, rc::Rc};

use super::history::Step;
use crate::shared::{
    access::Access, ended::Ended, handler_slot::HandlerSlot, name::DefaultedName, support::centered,
};
use crate::{
    Button, Component, ComponentDetails, Constraints, Element, EventContext, HistoryEntry,
    HistoryEntryId, Icon, InputOutcome, InspectValue, MeasureContext, MetricRole,
    NavigationHistory, PickChoice, PickItem, PointerButton, PointerEvent, PointerKind, Presence,
    QuickPick, QuickPickController, ReadSignal, Rect, RuntimeError, SemanticRole, Semantics, Size,
    StringRole, Tooltip, UiMessage, UiStrings, UpdateContext,
};

/// The application's restoration of a history entry.
type RestoreFn<T> = dyn FnMut(&mut EventContext, &HistoryEntry<T>) -> Result<(), RuntimeError>;

/// What the parts' callbacks act on.
///
/// Generated parts always capture the mounted copy. A re-description moves
/// its new restore callback here; the history and picker stay mounted.
struct Shared<T> {
    history: NavigationHistory<T>,
    picker: QuickPickController,
    restore: HandlerSlot<RestoreFn<T>>,
    /// Entry identities of the opened list, by row position.
    opened: RefCell<Vec<HistoryEntryId>>,
}
impl<T: Clone + Eq + 'static> Shared<T> {
    fn restore(&self, cx: &mut EventContext, entry: &HistoryEntry<T>) -> Result<(), RuntimeError> {
        self.restore.call(|restore| restore(cx, entry))
    }
    /// The entry the row with `key` stood for when the list opened.
    fn listed(&self, key: &str) -> Option<HistoryEntryId> {
        let index: usize = key.strip_prefix(ROW_KEY)?.parse().ok()?;
        self.opened.borrow().get(index).copied()
    }
}

/// Starts the key of a history list row, before its position.
const ROW_KEY: &str = "entry-";

/// Back and forward buttons and a searchable history list, bound to a
/// [`NavigationHistory`], as at the end of a browser's toolbar.
///
/// The control moves through the history and reports the entry it moved to;
/// it never restores anything itself. The `restore` callback receives the
/// entry, in an event phase, and the application shows that place, for
/// example with [`Runtime::reveal_child`](crate::Runtime::reveal_child) on
/// its tab strips. That call flushes, so queue it from the callback with
/// [`EventContext::defer`], which runs it after the list has closed. Because
/// the history is already at that entry, the
/// application must not record the restoration as a new visit; recording only
/// [`ChangeOrigin::User`](crate::ChangeOrigin::User) selections from
/// [`Tabs::on_select`](crate::Tabs::on_select) does that, as
/// [`NavigationHistory`] describes.
///
/// Parts, in order:
///
/// - **Back** and **Forward** icon buttons, disabled while there is nowhere to
///   go, with a tooltip naming the entry they go to ("Back to Colors").
/// - **History**, an icon button that opens a nonmodal [`QuickPick`] over the
///   entries, newest first, each labelled with the kind "History" and the
///   current one with the detail "Current". Choosing an entry moves the
///   history there ([`NavigationHistory::go_to`]) and restores it; an entry
///   the history dropped while the list was open is refused with a message.
///
/// Each part is a Tab stop. Whether the buttons and the list are offered at
/// all is the application's choice: both are offered by default, and
/// [`Self::buttons`] and [`Self::list`] accept any `impl Into<Permission>`,
/// fixed or bound to a signal the application can change at run time. A part that is not offered is not presented and takes no space; a
/// list hidden while it is open is no longer presented.
///
/// Keyboard shortcuts and the mouse's side buttons are the application's:
/// register commands with [`KeyChord::navigate_back`](crate::KeyChord::navigate_back)
/// and [`KeyChord::navigate_forward`](crate::KeyChord::navigate_forward) that
/// call [`NavigationHistory::back`] and [`NavigationHistory::forward`], and
/// wrap the content in [`HistoryButtons`] for the side buttons.
///
/// The history and the list's picker are fixed when the control mounts: a
/// description with another history keeps acting on the mounted one, so give
/// a control with another history a different key. Every part's enablement,
/// tooltip and action follows that mounted history. The parts keep their
/// identities when descriptions or installed strings change. A new description replaces the restore callback, the offered parts
/// and the name. Inspection reports a `Toolbar` with the control's name and
/// `buttons` and `list` properties.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::{Element, HistoryNavigator, NavigationHistory, Runtime, Viewport, testing::Driver};
/// use std::{cell::RefCell, rc::Rc, time::Duration};
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
/// ui.set_viewport(Viewport::new(400.0, 200.0, 1.0)?)?;
/// let history = NavigationHistory::new(&ui)?;
/// history.visit("colors", "Colors")?;
/// history.visit("knobs", "Knobs")?;
/// let shown = Rc::new(RefCell::new(None));
/// let record = shown.clone();
/// let root = ui.mount_tree(Element::new(
///     "history",
///     HistoryNavigator::new(&ui, history.clone(), move |_, entry| {
///         *record.borrow_mut() = Some(*entry.value());
///         Ok(())
///     })?,
/// ))?;
/// ui.flush(Duration::ZERO)?;
/// // Click Back: the history moves and the application shows the place.
/// let back = ui.find_descendant(&root, "back")?.ok_or("no back button")?;
/// Driver::new(&mut ui).click(&back)?;
/// assert_eq!(*shown.borrow(), Some("colors"));
/// assert_eq!(history.current().get()?.map(|e| *e.value()), Some("colors"));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[must_use]
pub struct HistoryNavigator<T> {
    /// The parts, until they mount.
    children: Vec<Element>,
    shared: Rc<Shared<T>>,
    buttons: Access,
    list: Access,
    /// The application's name, by default the string table's
    /// [`StringRole::HistoryName`](crate::StringRole::HistoryName).
    name: DefaultedName,
}
description_debug!(HistoryNavigator<T>);

impl<T: Clone + Eq + 'static> HistoryNavigator<T> {
    /// Creates the control over `history`; `restore` shows the entry the user
    /// moved to. `ui` owns the history list's picker state: a
    /// [`Runtime`](crate::Runtime), or
    /// an update or event context when a component builds the control from
    /// its own update ([`StateOwner`](crate::StateOwner)).
    ///
    /// Timing class: [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input).
    ///
    /// # Errors
    /// Returns the runtime's errors creating the bindings the parts derive
    /// from the history, such as [`RuntimeError::Closed`] after shutdown.
    pub fn new(
        ui: &impl crate::StateOwner,
        history: NavigationHistory<T>,
        restore: impl FnMut(&mut EventContext, &HistoryEntry<T>) -> Result<(), RuntimeError> + 'static,
    ) -> Result<Self, RuntimeError> {
        let shared = Rc::new(Shared {
            history,
            picker: QuickPickController::new(ui),
            restore: HandlerSlot::new(Box::new(restore)),
            opened: RefCell::new(Vec::new()),
        });
        let strings = ui.ui_settings().strings_binding()?;
        let children = vec![
            step_button(&shared, Step::Back, &strings)?,
            step_button(&shared, Step::Forward, &strings)?,
            history_list(&shared)?,
        ];
        Ok(Self {
            children,
            shared,
            buttons: Access::default(),
            list: Access::default(),
            name: DefaultedName::library(StringRole::HistoryName),
        })
    }
    /// Restricts whether the back and forward buttons are offered; offered
    /// by default. A constant or a bound signal is a
    /// [`Permission`](crate::Permission), and calls combine as permissions do
    /// ([`Permission::and`](crate::Permission::and)): the buttons are offered
    /// only while every constant and binding given allows them, so a fixed
    /// `false` is never undone by a later binding.
    pub fn buttons(mut self, offered: impl Into<crate::Permission>) -> Self {
        self.buttons.enable(offered);
        self
    }
    /// Restricts whether the history list is offered; offered by default.
    /// Combines as [`Self::buttons`] does.
    pub fn list(mut self, offered: impl Into<crate::Permission>) -> Self {
        self.list.enable(offered);
        self
    }
    /// Sets the name inspection and assistive technology report for the
    /// control. By default the installed [`UiStrings`](crate::UiStrings)
    /// supply [`StringRole::HistoryName`](crate::StringRole::HistoryName),
    /// "Navigation history" in English, which the element's label
    /// ([`Element::with_label`](crate::Element::with_label)) replaces; the parts' names, tooltips and the
    /// list's texts are the `History…` roles and [`StringRole::BackTo`](crate::StringRole::BackTo)
    /// and [`StringRole::ForwardTo`](crate::StringRole::ForwardTo).
    ///
    /// The name is a [`TextSource`](crate::TextSource): fixed text, a binding
    /// the name follows, or another role of the installed table. Only its
    /// plain text is used. Redescription with the same binding or role keeps
    /// the name already read.
    pub fn name(mut self, name: impl Into<crate::TextSource>) -> Self {
        self.name.choose(name.into());
        self
    }
}

/// The back or forward button with a tooltip naming its target.
fn step_button<T: Clone + Eq + 'static>(
    shared: &Rc<Shared<T>>,
    step: Step,
    strings: &ReadSignal<UiStrings>,
) -> Result<Element, RuntimeError> {
    let history = &shared.history;
    let (key, icon, name, offered) = match step {
        Step::Back => (
            "back",
            Icon::Back,
            StringRole::HistoryBack,
            history.can_go_back(),
        ),
        Step::Forward => (
            "forward",
            Icon::Forward,
            StringRole::HistoryForward,
            history.can_go_forward(),
        ),
    };
    let acting = shared.clone();
    let button = Button::icon(icon, name, move |cx| match acting.history.step(step)? {
        Some(entry) => acting.restore(cx, &entry),
        None => Ok(()),
    })
    .frameless()
    .enabled(offered);
    let tip = ReadSignal::combine((&history.state(), strings), move |(state, strings)| {
        let message = match step {
            Step::Back => state.previous().map(|entry| UiMessage::BackTo {
                place: entry.label(),
            }),
            Step::Forward => state.next().map(|entry| UiMessage::ForwardTo {
                place: entry.label(),
            }),
        };
        message.map_or_else(
            || strings.text(name).to_owned(),
            |message| strings.format(message),
        )
    })?;
    Ok(Element::new(
        format!("{key}-tip"),
        Tooltip::new(Element::new(key, button), tip),
    ))
}

/// The button that opens the list of every entry, newest first.
fn history_button<T: Clone + Eq + 'static>(shared: &Rc<Shared<T>>) -> Result<Button, RuntimeError> {
    let visited = shared
        .history
        .state()
        .map(|state| !state.entries().is_empty())?;
    let opening = shared.clone();
    let button = Button::icon(Icon::History, StringRole::HistoryList, move |cx| {
        let strings = cx.strings();
        let state = opening.history.state().get()?;
        let current = state.current().map(HistoryEntry::id);
        // Rows are keyed by their position in the opened list, and `opened`
        // maps them back to entry identities, which never retarget another
        // entry if the history drops one while the list is open.
        let newest_first = state.entries().iter().rev().enumerate();
        let (ids, items) = newest_first
            .map(|(index, entry)| {
                let mut item = PickItem::new(format!("{ROW_KEY}{index}"), entry.label())
                    .kind(strings.text(StringRole::HistoryKind));
                if let Some(icon) = entry.icon() {
                    item = item.icon(icon.clone());
                }
                if Some(entry.id()) == current {
                    item = item.detail(strings.text(StringRole::HistoryCurrent));
                }
                (entry.id(), item)
            })
            .unzip();
        opening.opened.replace(ids);
        opening.picker.open(items)
    });
    Ok(button.frameless().enabled(visited))
}

/// The history button and the picker it opens.
fn history_list<T: Clone + Eq + 'static>(shared: &Rc<Shared<T>>) -> Result<Element, RuntimeError> {
    let button = history_button(shared)?;
    let choosing = shared.clone();
    let pick = QuickPick::new(
        shared.picker.clone(),
        Element::new(
            "history-tip",
            Tooltip::new(Element::new("history", button), StringRole::HistoryList),
        ),
        move |cx, item| {
            let entry = match choosing.listed(&item.key) {
                Some(id) => choosing.history.go_to(id)?,
                None => None,
            };
            let Some(entry) = entry else {
                let gone = cx.strings().text(StringRole::HistoryEntryGone).to_owned();
                return Ok(PickChoice::Refused(gone));
            };
            choosing.restore(cx, &entry)?;
            Ok(PickChoice::Done)
        },
    )
    .nonmodal()
    .name(StringRole::HistoryList)
    .list_name(StringRole::HistoryListName)
    .placeholder(StringRole::HistorySearch);
    Ok(Element::new("list", pick))
}

impl<T: Clone + Eq + 'static> Component for HistoryNavigator<T> {
    fn retain_initial_children(&self) -> bool {
        true
    }
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.children)
    }
    fn reconcile(&mut self, next: Self) -> Option<crate::Invalidation> {
        // The mounted parts share this callback slot and keep the history and
        // the picker they act on.
        self.shared.restore.adopt(&next.shared.restore);
        let changed = self.buttons.reconcile(next.buttons)
            | self.list.reconcile(next.list)
            | self.name.reconcile(next.name);
        changed.then_some(crate::Invalidation::Layout)
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        // The name is not drawn; a change only repaints.
        self.name.update(cx)?;
        let before = (self.buttons.mode(), self.list.mode());
        if (self.buttons.read(cx)?, self.list.read(cx)?) != before {
            cx.request_layout();
        }
        Ok(())
    }
    fn clips_children(&self) -> bool {
        // The history list's popup extends beyond the control.
        false
    }
    fn child_visible(&self, key: &str) -> bool {
        match key {
            "back-tip" | "forward-tip" => self.buttons.mode().is_available(),
            "list" => self.list.mode().is_available(),
            _ => true,
        }
    }
    fn measure(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        let gap = cx.metric(MetricRole::IconGap);
        let child = Constraints::new(None, available.height())?;
        let (mut width, mut height) = (0.0f32, 0.0f32);
        for index in 0..cx.len() {
            let size = cx.measure(index, child)?;
            width += size.width();
            height = height.max(size.height());
        }
        width += gap * cx.len().saturating_sub(1) as f32;
        Ok(Size::new(width, height)?)
    }
    fn arrange(&self, cx: &mut crate::ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        let gap = cx.measurement().metric(MetricRole::IconGap);
        let child = Constraints::new(None, Some(size.height()))?;
        let mut x = 0.0;
        for index in 0..cx.len() {
            let measured = cx.measure(index, child)?;
            let y = centered(size.height(), measured.height());
            cx.place(index, Rect::new(x, y, measured.width(), measured.height())?)?;
            x += measured.width() + gap;
        }
        Ok(())
    }
    fn inspect(&self) -> ComponentDetails {
        let mut details = ComponentDetails::default();
        for (part, offered) in [("buttons", &self.buttons), ("list", &self.list)] {
            details.properties.insert(
                part.into(),
                InspectValue::Bool(offered.mode().is_available()),
            );
        }
        details.semantics = Some(self.name.report(Semantics::new(SemanticRole::Toolbar)));
        details
    }
}

/// Goes back and forward in a [`NavigationHistory`] with the mouse's side
/// buttons ([`PointerButton::Back`] and [`PointerButton::Forward`]) pressed
/// anywhere over its content, as browsers do.
///
/// Wrap the content area the side buttons should work over, usually the
/// whole window body. A side-button press that no descendant handled moves
/// the history and calls `restore` with the entry, exactly as
/// [`HistoryNavigator`]'s buttons do; the control captures the pointer for
/// that press where the capture is free, and consumes the matching release
/// wherever the pointer ends. A release whose press it did not handle passes
/// through. A second side-button press while the first is held does not move
/// history or replace the first press; its release passes through. Permission
/// revocation, focus loss, hiding and removal forget a pending press. Other
/// pointer input passes through. The reaction is a permission: on by default,
/// [`Self::enabled`] adds a constant or a binding, and it is on only while all
/// of them allow it. The control adds no Tab stop and no presentation of its
/// own. A new description replaces the callback, the permission and the
/// history.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::{
///     Element, HistoryButtons, Label, NavigationHistory, Point, PointerButton, PointerKind,
///     Runtime, Viewport, testing::Driver,
/// };
/// use std::time::Duration;
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
/// ui.set_viewport(Viewport::new(200.0, 100.0, 1.0)?)?;
/// let history = NavigationHistory::new(&ui)?;
/// history.visit(1, "One")?;
/// history.visit(2, "Two")?;
/// ui.mount_tree(Element::new(
///     "body",
///     HistoryButtons::new(history.clone(), Element::new("text", Label::new("Content")), |_, _| Ok(())),
/// ))?;
/// ui.flush(Duration::ZERO)?;
/// let point = Point::new(10.0, 10.0)?;
/// let mut driver = Driver::new(&mut ui);
/// driver.pointer(point, PointerKind::Press(PointerButton::Back))?;
/// driver.pointer(point, PointerKind::Release(PointerButton::Back))?;
/// assert_eq!(history.current().get()?.map(|entry| *entry.value()), Some(1));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// Re-describing the buttons under the same key applies the restore callback,
/// the enabled permission and the history: the side buttons move the history
/// given last. A press held while another history arrives is forgotten, so its
/// release passes through, and the next press moves the new history. Unlike
/// [`HistoryNavigator`], this control generates no parts from its history, so
/// nothing retains the first one.
#[must_use]
pub struct HistoryButtons<T> {
    children: Vec<Element>,
    history: NavigationHistory<T>,
    restore: Box<RestoreFn<T>>,
    access: Access,
    /// The side button whose press this control handled, until its release
    /// or a loss of input context.
    armed: Option<Step>,
    ended: Ended,
}
description_debug!(HistoryButtons<T>);

impl<T: Clone + Eq + 'static> HistoryButtons<T> {
    /// Wraps `content`; side-button presses over it move `history` and call
    /// `restore` with the entry.
    ///
    /// Timing class: [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input).
    pub fn new(
        history: NavigationHistory<T>,
        content: Element,
        restore: impl FnMut(&mut EventContext, &HistoryEntry<T>) -> Result<(), RuntimeError> + 'static,
    ) -> Self {
        Self {
            children: vec![content],
            history,
            restore: Box::new(restore),
            access: Access::default(),
            armed: None,
            ended: Ended::default(),
        }
    }
    /// Restricts the reaction to the side buttons; on by default. A constant
    /// or a bound signal is a [`Permission`](crate::Permission), and calls
    /// combine restrictively ([`Permission::and`](crate::Permission::and)).
    pub fn enabled(mut self, enabled: impl Into<crate::Permission>) -> Self {
        self.access.enable(enabled);
        self
    }
    /// Leaves the side buttons to the content and its ancestors: `enabled(false)`.
    /// A later permission cannot lift it.
    pub fn disabled(self) -> Self {
        self.enabled(false)
    }
    /// Forgets a held press, whose release then passes through.
    fn end(&mut self) {
        self.ended.note(self.armed.take().is_some());
    }
    /// Releases the pointer of an ended press, and of one that began since.
    fn release_ended(&mut self, cx: &mut UpdateContext) {
        if self.ended.release(cx) {
            self.armed = None;
        }
    }
}

/// The step a side button asks for.
fn side_step(button: PointerButton) -> Option<Step> {
    match button {
        PointerButton::Back => Some(Step::Back),
        PointerButton::Forward => Some(Step::Forward),
        _ => None,
    }
}

impl<T: Clone + Eq + 'static> Component for HistoryButtons<T> {
    fn presence(&self, children: &[Presence]) -> Presence {
        Presence::combined(children)
    }
    fn reconcile(&mut self, next: Self) -> Option<crate::Invalidation> {
        self.restore = next.restore;
        self.access.reconcile(next.access);
        // A held press moved the old history; its release must not be
        // consumed on behalf of a new one.
        if !self.history.same_as(&next.history) || !self.access.mode().is_available() {
            self.end();
        }
        self.history = next.history;
        // The update reads the permission and releases an ended press.
        Some(crate::Invalidation::Paint)
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.release_ended(cx);
        if !self.access.read(cx)?.is_available() {
            self.end();
            self.release_ended(cx);
        }
        Ok(())
    }
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.children)
    }
    fn clips_children(&self) -> bool {
        false
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        if !self.access.mode().is_available() {
            return Ok(InputOutcome::Ignored);
        }
        match event.kind() {
            PointerKind::Press(button) => {
                let Some(step) = side_step(button) else {
                    return Ok(InputOutcome::Ignored);
                };
                if self.armed.is_some() {
                    return Ok(InputOutcome::Handled);
                }
                // The press is this control's: its release is consumed wherever
                // the pointer ends up, through the capture where it is free.
                self.armed = Some(step);
                let _ = cx.capture_pointer();
                if let Some(entry) = self.history.step(step)? {
                    (self.restore)(cx, &entry)?;
                }
                Ok(InputOutcome::Handled)
            }
            PointerKind::Release(button)
                if self.armed.is_some() && self.armed == side_step(button) =>
            {
                self.armed = None;
                cx.release_pointer();
                Ok(InputOutcome::Handled)
            }
            _ => Ok(InputOutcome::Ignored),
        }
    }
    fn input_reset(&mut self) {
        self.armed = None;
        self.ended.reset();
    }
    fn inspect(&self) -> ComponentDetails {
        let mut details = ComponentDetails::default();
        details.properties.insert(
            "enabled".into(),
            InspectValue::Bool(self.access.mode().is_available()),
        );
        details
    }
}
