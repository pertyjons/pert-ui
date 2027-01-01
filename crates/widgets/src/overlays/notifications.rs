//! In-layout feedback and bounded, scheduled nonmodal notifications.
use crate::*;
use crate::{
    ReceiptStatus,
    shared::{
        adopt::{adopt, adopt_source},
        axis::Axis,
        caption::adorned_content,
        chrome::{LineAlign, control_frame, control_shape, focus_ring, paint_line},
        hover::{rested, resting_point, set_hovered},
        keys::{activation_key, wrapping_step},
        owner::{Owner, OwnerToken},
        press::Press,
        support::{invalidation, only_child_limits, rect},
        surface::{POPUP_SHADOW, measure_anchor, measure_in_window, owned_content, place_anchor},
    },
};
use std::{
    cell::{Cell, RefCell, RefMut},
    collections::VecDeque,
    rc::Rc,
    time::Duration,
};

/// Persistent feedback in ordinary layout and focus order, with standard spacing.
///
/// The message and optional action elements are application content. No automatic
/// expiry, focus transfer or timer occurs. A visibility signal can dismiss and
/// later restore the same retained content; omission keeps it visible.
///
/// Describing the banner again applies a changed message, which is also its
/// accessible name, and a changed or removed visibility signal; actions
/// reconcile by key. The message is a [`TextSource`]: a binding updates the
/// shown message and the name without describing the banner again.
#[must_use]
pub struct Banner {
    /// The message, which names the banner; its label child draws it.
    message: Caption,
    content: Option<Element>,
    visible: Option<ReadSignal<bool>>,
    shown: bool,
}
description_debug!(Banner);
impl Banner {
    /// Creates informational feedback with a message and optional ordinary actions.
    /// Use an empty iterator for a message without actions.
    pub fn new(message: impl Into<TextSource>, actions: impl IntoIterator<Item = Element>) -> Self {
        let message = message.into();
        let mut children = vec![Element::new("message", Label::new(message.clone())).structural()];
        children.extend(actions);
        Self {
            message: Caption::new(message),
            content: Some(Element::new("content", Wrap::new(children)).structural()),
            visible: None,
            shown: true,
        }
    }
    /// Follows local visibility. False removes the banner's layout extent and
    /// hides/cancels descendant actions while preserving their retained state.
    pub fn visible_signal(mut self, visible: impl Into<ReadSignal<bool>>) -> Self {
        let visible: ReadSignal<bool> = visible.into();
        self.visible = Some(visible);
        self
    }
}
impl Component for Banner {
    fn presence(&self, children: &[Presence]) -> Presence {
        Presence::combined(children)
    }
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        // The message label and the actions are reconciled children.
        let layout = adopt_source(&mut self.visible, next.visible);
        invalidation(layout, self.message.reconcile(next.message))
    }
    fn inspect(&self) -> ComponentDetails {
        let semantics = Semantics::new(SemanticRole::Alert)
            .name(self.message.text())
            .expanded(self.shown);
        ComponentDetails {
            semantics: Some(semantics),
            ..Default::default()
        }
    }
    fn take_children(&mut self) -> Vec<Element> {
        let Some(content) = self.content.take() else {
            return Vec::new();
        };
        let panel = Container::new(content)
            .background_role(ColorRole::Surface)
            .padding(MetricRole::GroupPadding);
        vec![Element::new("panel", panel).structural()]
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.message.update_paint(cx)?;
        self.shown = match &self.visible {
            Some(visible) => cx.read(visible)?,
            None => true,
        };
        Ok(())
    }
    fn child_visible(&self, _: &str) -> bool {
        self.shown
    }
    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
        only_child_limits(cx)
    }
}

type ToastAction = Box<dyn FnMut(&mut EventContext) -> Result<(), RuntimeError>>;
/// One transient notification, optionally with a leading icon and a user action.
///
/// Posted through [`ToastController::push`]. Each toast expires after five
/// seconds of unpaused elapsed runtime time after first presentation. It can
/// always be dismissed. Callbacks run only on explicit activation, after removal;
/// failure propagates without replay.
///
/// The message and action label are [`TextSource`]s. The message draws rich
/// text (including styled spans and icons) and any [`Self::leading_icon`] slot,
/// while the toast's accessible item name and action label use plain text.
/// Give the message meaningful nonblank text so inspection and assistive
/// technology can name the toast; an icon-only [`RichText`] leaves the item
/// unnamed. The host reads a bound message or label while the toast is visible,
/// so a progress message can change without posting another toast; a changed
/// text relayouts the stack and keeps an armed press, focus selection and the
/// remaining lifetime. Toasts are identified by their admission, never by
/// their text, so equal messages are separate toasts.
///
/// The composed message (including any [`Self::leading_icon`] and gap) must
/// stay within [`RichText::MAX_SEGMENTS`] and
/// [`TextEditError::MAX_TEXT_BYTES`](crate::TextEditError::MAX_TEXT_BYTES).
/// Fixed messages are checked at [`ToastController::push`]; a bound message
/// exceeding either limit fails the host's update with
/// [`RuntimeError::Text`] or [`RuntimeError::TextEdit`] and keeps the last
/// shown message. A custom [`IconGlyph`](crate::IconGlyph) from another
/// runtime fails layout with [`FontError::ForeignFont`](crate::FontError::ForeignFont).
///
/// A toast always expires. For a notification that stays until the
/// application or the user removes it, use a [`Banner`] in the layout.
#[must_use]
pub struct Toast {
    message: TextSource,
    leading: Option<IconSource>,
    action: Option<(TextSource, ToastAction)>,
}
description_debug!(Toast);
impl Toast {
    /// Creates a message with the default five-second presentation lifetime.
    pub fn new(message: impl Into<TextSource>) -> Self {
        Self {
            message: message.into(),
            leading: None,
            action: None,
        }
    }
    /// Sets a leading icon shown before the message with a themed gap,
    /// replacing an earlier icon. Preserved while a bound message updates, and
    /// excluded from the toast's accessible item name. The icon and gap count
    /// toward the toast's segment and byte limits.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::prelude::*;
    /// let ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let toasts = ToastController::new(&ui);
    /// let receipt = toasts.push(Toast::new("Saved").leading_icon(Icon::Check))?;
    /// assert_eq!(receipt.status(), ToastStatus::Pending);
    /// # Ok::<(), RuntimeError>(())
    /// ```
    pub fn leading_icon(mut self, icon: impl Into<IconSource>) -> Self {
        self.leading = Some(icon.into());
        self
    }
    /// Sets the toast's one explicit action, replacing an earlier one. Use
    /// dialogs for authoritative task responses; a toast can expire or
    /// disappear with its owner without invoking the action.
    ///
    /// Timing class: [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input).
    pub fn action(
        mut self,
        label: impl Into<TextSource>,
        action: impl FnMut(&mut EventContext) -> Result<(), RuntimeError> + 'static,
    ) -> Self {
        self.action = Some((label.into(), Box::new(action)));
        self
    }
}
/// Observable state of one admitted toast; terminal states never change.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ToastStatus {
    /// Waiting for a visible slot; lifetime has not started.
    Pending,
    /// Visible, possibly paused by hover or keyboard focus.
    Visible,
    /// Its presentation lifetime elapsed.
    Expired,
    /// Explicitly dismissed without invoking its action.
    Dismissed,
    /// Its action completed successfully.
    ActionSucceeded,
    /// Its action returned an error, which also propagated through input routing.
    ActionFailed,
    /// Its owning host was removed or its runtime shut down.
    OwnerRemoved,
}
/// UI-local receipt for one toast incarnation.
///
/// [`Self::status`] reads the owned status, which stays readable after host or
/// runtime destruction, where [`ToastStatus::OwnerRemoved`] reports a toast
/// that ended with its owner. [`Self::status_binding`] mirrors it as a binding
/// while the runtime lives. Retaining a receipt does not keep the toast or host
/// alive.
///
/// Receipts compare equal when they report the same toast.
#[derive(Clone)]
pub struct ToastReceipt(ReceiptStatus<ToastStatus>);
impl PartialEq for ToastReceipt {
    fn eq(&self, other: &Self) -> bool {
        self.0.same(&other.0)
    }
}
impl Eq for ToastReceipt {}
/// Shows the latest status, as [`ToastReceipt::status`] reads it.
impl std::fmt::Debug for ToastReceipt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToastReceipt")
            .field("status", &self.status())
            .finish()
    }
}
impl ToastReceipt {
    /// Reads the latest state without polling, scheduling or holding live UI
    /// handles, including after runtime shutdown.
    #[must_use]
    pub fn status(&self) -> ToastStatus {
        let status = self.0.get();
        if matches!(status, ToastStatus::Pending | ToastStatus::Visible)
            && matches!(self.0.binding().get(), Err(RuntimeError::Closed))
        {
            ToastStatus::OwnerRemoved
        } else {
            status
        }
    }
    /// The same status as a binding, so a component that reads it during
    /// update is invalidated when the toast becomes visible or ends. Like every
    /// binding it reads `Err(RuntimeError::Closed)` after runtime shutdown; use
    /// [`Self::status`] then.
    pub fn status_binding(&self) -> ReadSignal<ToastStatus> {
        self.0.binding()
    }
}
struct Entry {
    id: u64,
    toast: Toast,
    receipt: ToastReceipt,
    remaining: Duration,
}
struct Queue {
    entries: VecDeque<Entry>,
    next: u64,
    /// The mounted host's token; empty while no host is mounted.
    owner: Owner,
    closed: bool,
}
impl Drop for Queue {
    fn drop(&mut self) {
        for entry in &self.entries {
            entry.receipt.0.set(ToastStatus::OwnerRemoved);
        }
    }
}
/// Cloneable UI-local notification sender with bounded FIFO retention.
///
/// Up to three visible and sixteen pending toasts are retained. Overflow returns
/// `ToastFull`, without dropping an admitted toast. Pending items do not age.
/// One [`ToastHost`] owns presentation. No worker thread, callback-safe endpoint
/// or background executor is created; posting invalidates only that host. Removal
/// closes the queue and publishes `OwnerRemoved` to surviving receipts, without
/// callbacks.
#[derive(Clone)]
#[must_use]
pub struct ToastController {
    queue: Rc<RefCell<Queue>>,
    revision: Signal<u64>,
}
/// Shows how many toasts the queue retains, whether a host owns it and whether
/// the host's removal closed it. A queue borrowed by its host reports only that.
impl std::fmt::Debug for ToastController {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut out = f.debug_struct("ToastController");
        match self.queue.try_borrow() {
            Ok(queue) => out
                .field("retained", &queue.entries.len())
                .field("owned", &queue.owner.exists())
                .field("closed", &queue.closed),
            Err(_) => out.field("borrowed", &true),
        };
        out.finish()
    }
}
impl ToastController {
    /// Maximum simultaneous visible notifications.
    pub const MAX_VISIBLE: usize = 3;
    /// Maximum additional notifications waiting for presentation.
    pub const MAX_PENDING: usize = 16;
    /// Creates an empty queue; it may receive items before its host is mounted.
    ///
    /// `ui` is any [`StateOwner`](crate::StateOwner): the
    /// [`Runtime`](crate::Runtime) while the application builds its tree, or
    /// the [`UpdateContext`](crate::UpdateContext) or
    /// [`EventContext`](crate::EventContext) of a component that builds this
    /// while it describes its children.
    pub fn new(ui: &impl crate::StateOwner) -> Self {
        Self {
            queue: Rc::new(RefCell::new(Queue {
                entries: VecDeque::new(),
                next: 0,
                owner: Owner::default(),
                closed: false,
            })),
            revision: ui.signal(0),
        }
    }
    /// Admits one toast and returns its receipt.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after shutdown, and `WriteDuringUpdate`,
    /// `WriteDuringLayout`, `WriteDuringPaint`, `WriteDuringInspection` or
    /// `WriteDuringDelivery` when called from inside that phase; [`RuntimeError::TextEdit`]
    /// with [`TextEditError::TooLarge`](crate::TextEditError::TooLarge) or
    /// [`RuntimeError::Text`] with [`TextError::TooLarge`](crate::TextError::TooLarge)
    /// holding [`TextLimit::Segments`](crate::TextLimit::Segments) for a fixed
    /// message (with its [`Toast::leading_icon`]) or action label above the
    /// text byte or segment limits (a bound one is checked when the host reads
    /// it); `BorrowConflict` when called from inside the queue's own
    /// processing; `Unmounted` after the host was removed; `ToastFull` at the
    /// visible plus pending capacity; and `Exhausted` when toast identities run
    /// out. A rejected toast is dropped; existing items and receipts are
    /// intact.
    ///
    /// The toast expires five seconds of unpaused time after it is first
    /// shown; a notification that must stay belongs in a [`Banner`].
    pub fn push(&self, toast: Toast) -> Result<ToastReceipt, RuntimeError> {
        self.revision.check_writable()?;
        if let Some(fixed) = toast.message.fixed() {
            adorned_content(fixed, toast.leading.as_ref(), None).check_limits()?;
        }
        if let Some((label, _)) = &toast.action
            && let Some(fixed) = label.fixed()
            && fixed.plain_text().len() > TextEditError::MAX_TEXT_BYTES
        {
            return Err(TextEditError::TooLarge.into());
        }
        let mut q = self.queue_mut()?;
        if q.closed {
            return Err(RuntimeError::Unmounted);
        }
        if q.entries.len() >= Self::MAX_VISIBLE + Self::MAX_PENDING {
            return Err(RuntimeError::ToastFull);
        }
        let id = q.next.checked_add(1).ok_or(RuntimeError::Exhausted)?;
        self.revision.set(id)?;
        q.next = id;
        let receipt = ToastReceipt(ReceiptStatus::new_for(&self.revision, ToastStatus::Pending));
        q.entries.push_back(Entry {
            id,
            toast,
            receipt: receipt.clone(),
            remaining: Duration::from_secs(5),
        });
        Ok(receipt)
    }
    fn queue_mut(&self) -> Result<RefMut<'_, Queue>, RuntimeError> {
        self.queue
            .try_borrow_mut()
            .map_err(|_| RuntimeError::BorrowConflict)
    }
}
/// Wraps application content with a bottom-right notification stack.
///
/// The stack is five themed [`MetricRole::ControlWidth`] units wide (320 logical
/// pixels at standard density), capped at the viewport width. Messages wrap
/// within that width and each toast's height follows its content.
///
/// A toast's action and Dismiss sit at its trailing edge, each as wide as its
/// own label plus the themed padding on both sides and normally at least one
/// `ControlWidth`, separated by an `ItemGap`. When the viewport is too narrow
/// for both controls, they stack below the message and wrap their labels within
/// the viewport's available width.
///
/// Admission never steals focus. Tab reaches the visible stack; unmodified
/// Up/Down selects a toast and keeps stepping while held, unmodified Enter/Space
/// activates its action (or dismisses a message-only toast), and unmodified
/// Delete dismisses it. Modified keys are left to command bindings. Selection
/// follows the toast's identity when earlier entries disappear. Removing the
/// selected entry selects its first surviving following toast, then nearest
/// surviving preceding toast, then first newly visible toast. This also applies
/// when several toasts expire at once.
/// Pointer controls offer the action and Dismiss.
/// Each button uses ButtonHover only while its own target is hovered.
/// Hover over a toast or keyboard focus in the stack pauses all visible lifetimes.
/// Transparent gaps between toasts pass pointer input to content behind them.
/// Wheel input scrolls overflowing content; fitting content and unchanged offsets
/// yield to scrolling ancestors.
/// Hidden/occluded hosts schedule no presentation work. Already-started lifetimes
/// continue in elapsed runtime time while hidden and expired items retire on resume;
/// pending items do not age. Hover/focus pauses are accounted at their input event
/// time. Deadlines use the shared deterministic clock.
///
/// The host claims its queue when it mounts, not when it is constructed, so a
/// tree containing it can be described again with the same queue: the new
/// description is applied to the mounted host, and a changed
/// [`Self::dismiss_label`] takes effect. A description with a different queue
/// closes the old one as a removal would and presents the new one. A second host
/// mounted with the same queue shows nothing and fails its updates: with
/// [`RuntimeError::DuplicateKey`] holding `"toasts"`, the key of the part that
/// shows a host's toasts, while the first host is mounted, and with
/// [`RuntimeError::Unmounted`] once the first host's removal has closed the
/// queue, as for any host mounted with a closed queue.
///
/// Every toast expires; a notification that stays until the application or
/// the user removes it is a [`Banner`] in the layout.
///
/// # Inspection and tests
///
/// The stack, the part keyed `"toasts"`, reports semantics with the role
/// [`SemanticRole::Notifications`], the number of visible toasts as its value
/// and [`SemanticAction::Dismiss`] while one is visible. Each visible toast is
/// one of its [items](Semantics::items), in display order, since the stack
/// draws the toasts itself:
///
/// - **name:** the message's plain text, as currently shown, so a bound
///   message's change is in the next inspection after the stack's update;
/// - **actions:** [`SemanticAction::Activate`] for a toast with an action, and
///   [`SemanticAction::Dismiss`];
/// - **selected:** the toast the stack's keys act on, which its focus ring
///   marks while the stack has keyboard focus;
/// - **bounds:** the visible part of the whole toast in window coordinates, as
///   [`SemanticItem::bounds`] describes.
///
/// The stack's `action_labels` property lists the action labels in the items'
/// order, with empty text for a toast without an action. A pending toast is
/// not an item until it is shown, and an expired, dismissed or activated one
/// leaves the items.
///
/// Two limitations:
///
/// - **Content search does not find toast messages:**
///   [`Runtime::content_search`](crate::Runtime::content_search) reads a
///   component's semantic name and value, not its items, so a test reads the
///   messages from the stack's items.
/// - **An item's rectangle is the toast, not its controls:** the stack hit
///   tests the action and Dismiss controls separately, so a press at an item's
///   center, which [`Driver::click_item`](crate::testing::Driver::click_item)
///   makes, lands on one of its controls or beside them depending on the
///   toast's layout, and is not a way to activate or dismiss it. A test does
///   that through the stack's keyboard focus, with the keys above: Tab or
///   [`Runtime::focus`](crate::Runtime::focus) reaches the stack, Up and Down
///   select a toast, Enter activates its action (or dismisses a message-only
///   toast) and Delete dismisses it.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::prelude::*;
/// use pert_ui::testing::*;
/// use std::{cell::Cell, rc::Rc};
///
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
/// ui.set_viewport(Viewport::new(640.0, 480.0, 1.0)?)?;
/// let queue = ToastController::new(&ui);
/// let root = ui.mount_tree(Element::new("host", ToastHost::new(
///     queue.clone(),
///     Element::new("body", Label::new("Content")),
/// )))?;
/// let retries = Rc::new(Cell::new(0));
/// let retry = retries.clone();
/// queue.push(Toast::new("Saved"))?;
/// let failed = queue.push(Toast::new("Upload failed").action("Retry", move |_| {
///     retry.set(retry.get() + 1);
///     Ok(())
/// }))?;
/// let mut driver = Driver::new(&mut ui);
/// driver.settle()?;
/// let stack = driver.find(&root, &["toasts"])?;
/// let items = driver.semantics(&stack)?.items;
/// let names: Vec<_> = items.iter().map(|item| item.name.as_deref()).collect();
/// assert_eq!(names, [Some("Saved"), Some("Upload failed")]);
/// assert_eq!(items[0].actions, [SemanticAction::Dismiss]);
/// assert_eq!(items[1].actions, [SemanticAction::Activate, SemanticAction::Dismiss]);
/// assert!(items[0].selected && items.iter().all(|item| item.bounds.is_some()));
///
/// // Tab reaches the stack, Down selects the second toast, Enter runs its action.
/// driver.key(KeyCode::Tab)?;
/// driver.key(KeyCode::ArrowDown)?;
/// assert!(driver.semantics(&stack)?.items[1].selected);
/// driver.key(KeyCode::Enter)?;
/// assert_eq!((retries.get(), failed.status()), (1, ToastStatus::ActionSucceeded));
/// assert_eq!(driver.semantics(&stack)?.items.len(), 1);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// The stack is always named by
/// [`StringRole::Notifications`](crate::StringRole::Notifications). The host is
/// a wrapper around the content and reports nothing itself, so a label on its
/// element ([`Element::with_label`]) names neither.
///
/// Mark the host's own element with [`Element::with_pass_through`] to let the
/// pointer through where its content does. Toasts still claim the pointer.
#[must_use]
pub struct ToastHost {
    queue: ToastController,
    content: Option<Element>,
    /// The application's dismiss label, or `None` for the string table's.
    dismiss: Option<TextSource>,
}
description_debug!(ToastHost);
impl ToastHost {
    /// Describes the single presentation owner of `controller`'s queue around
    /// `content`. The queue is claimed when the host mounts.
    pub fn new(controller: ToastController, content: Element) -> Self {
        Self {
            queue: controller,
            content: Some(content),
            dismiss: None,
        }
    }
    /// Replaces the label of every toast's dismiss control with a
    /// [`TextSource`]: fixed text, a binding the label follows, or a
    /// [`StringRole`](crate::StringRole) of the installed string table; only
    /// its plain text is used. By default the installed
    /// [`UiStrings`](crate::UiStrings) supply
    /// [`StringRole::ToastDismiss`](crate::StringRole::ToastDismiss), `"Dismiss"`
    /// in English, and a replaced table relabels it. The control keeps its
    /// behavior and sizing rules; re-describing the host applies a changed
    /// label, while the same binding or role keeps the text already read. A
    /// bound or role label is read in the stack's update. Inspection reports
    /// it as the stack's `dismiss_label` property.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{Element, Label, Runtime, Toast, ToastHost, ToastController};
    /// use std::time::Duration;
    /// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
    /// let queue = ToastController::new(&ui);
    /// let host = ToastHost::new(queue.clone(), Element::new("body", Label::new("Innehåll")))
    ///     .dismiss_label("Stäng");
    /// ui.mount_tree(Element::new("host", host))?;
    /// queue.push(Toast::new("Sparat"))?;
    /// ui.flush(Duration::ZERO)?;
    /// let label = ui.inspect().components.into_iter().find(|c| c.key == "toasts")
    ///     .and_then(|c| c.details.properties.get("dismiss_label").cloned());
    /// assert_eq!(label, Some(pert_ui::InspectValue::Text("Stäng".into())));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn dismiss_label(mut self, label: impl Into<TextSource>) -> Self {
        self.dismiss = Some(label.into());
        self
    }
}
/// The key of the part that shows a host's toasts.
const TOAST_STACK_KEY: &str = "toasts";

impl Component for ToastHost {
    /// Its own place in the layout is its content's.
    fn presence(&self, children: &[Presence]) -> Presence {
        Presence::combined(children)
    }
    fn take_children(&mut self) -> Vec<Element> {
        let Some(content) = self.content.take() else {
            return Vec::new();
        };
        let label = self.dismiss.take();
        let label = label.unwrap_or_else(|| crate::StringRole::ToastDismiss.into());
        let stack = ToastStack::new(self.queue.clone(), label);
        vec![
            owned_content("content", content),
            Element::new(TOAST_STACK_KEY, stack),
        ]
    }
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn child_surface(&self, key: &str) -> Option<SurfaceKind> {
        (key == TOAST_STACK_KEY).then_some(SurfaceKind::Notification)
    }
    fn measure(&self, cx: &MeasureContext<'_>, a: Constraints) -> Result<Size, RuntimeError> {
        measure_anchor(cx, a)
    }
    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
        only_child_limits(cx)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, s: Size) -> Result<(), RuntimeError> {
        if place_anchor(cx, s)? {
            let stack = measure_in_window(cx.measurement(), 1)?;
            cx.place(1, Rect::from_size(stack))?;
        }
        Ok(())
    }
}
/// The plain text and composed rich text that `toast` shows as its message, or
/// what it showed in `previous` (nothing for a new toast) when the composed text
/// exceeds segment or byte limits, recording the first limit error in
/// `limit_error`.
fn shown_message(
    cx: &mut UpdateContext,
    toast: &Toast,
    previous: Option<&VisibleToast>,
    limit_error: &mut Option<RuntimeError>,
) -> Result<(String, RichText), RuntimeError> {
    let content = toast.message.read(cx)?;
    let adorned = adorned_content(&content, toast.leading.as_ref(), None).into_owned();
    if let Err(error) = adorned.check_limits() {
        limit_error.get_or_insert(error);
        return Ok(previous
            .map(|item| (item.message.clone(), item.content.clone()))
            .unwrap_or_default());
    }
    Ok((content.plain_text(), adorned))
}
/// The plain text that `toast` shows as its action, if it has one, or what it
/// showed in `previous` (empty for a new toast) when the text exceeds the
/// admission limit, recording the first limit error in `limit_error`.
fn shown_action(
    cx: &mut UpdateContext,
    toast: &Toast,
    previous: Option<&VisibleToast>,
    limit_error: &mut Option<RuntimeError>,
) -> Result<Option<String>, RuntimeError> {
    let Some((label, _)) = &toast.action else {
        return Ok(None);
    };
    let text = label.read(cx)?.plain_text();
    if text.len() > TextEditError::MAX_TEXT_BYTES {
        limit_error.get_or_insert_with(|| TextEditError::TooLarge.into());
        let shown = previous.and_then(|item| item.action.clone());
        return Ok(Some(shown.unwrap_or_default()));
    }
    Ok(Some(text))
}
#[derive(PartialEq)]
struct VisibleToast {
    id: u64,
    message: String,
    content: RichText,
    action: Option<String>,
}
struct PreparedToast {
    text: TextLayout,
    rect: Rect,
    buttons: Vec<(ToastButton, TextLayout, Rect)>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum ToastButton {
    Action,
    Dismiss,
}
struct ToastStack {
    /// The accessibility name, from the string table.
    name: String,
    queue: ToastController,
    /// Identifies this mount as the queue's owner.
    token: OwnerToken,
    /// The application's dismiss label, or the string table's role.
    label: TextSource,
    /// The dismiss label shown, resolved in the update.
    dismiss: String,
    items: Vec<VisibleToast>,
    prepared: RefCell<Vec<PreparedToast>>,
    last: Option<Duration>,
    /// Whether the time of the toasts stands still: the pointer is over the
    /// stack, or it has focus.
    paused: bool,
    selected: Option<u64>,
    offset: Cell<f32>,
    height: Cell<f32>,
    /// A press on a toast's button, or by key on the selected toast.
    press: Press<(u64, ToastButton)>,
    hovered: Option<(u64, ToastButton)>,
}
impl Drop for ToastStack {
    fn drop(&mut self) {
        // Normally already released by `unmounted`; a description that never
        // mounted owns nothing.
        self.release();
    }
}
impl ToastStack {
    /// Presents `queue`, with `label` on every dismiss control.
    fn new(queue: ToastController, label: TextSource) -> Self {
        Self {
            name: crate::UiStrings::english()
                .text(crate::StringRole::Notifications)
                .into(),
            queue,
            token: OwnerToken::default(),
            label,
            dismiss: String::new(),
            items: Vec::new(),
            prepared: RefCell::new(Vec::new()),
            last: None,
            paused: false,
            selected: None,
            offset: Cell::new(0.0),
            height: Cell::new(0.0),
            press: Press::default(),
            hovered: None,
        }
    }
    /// Takes the queue over unless another live mount owns it or an earlier
    /// host's removal closed it.
    fn claim(&self) -> Result<(), RuntimeError> {
        let q = self
            .queue
            .queue
            .try_borrow()
            .map_err(|_| RuntimeError::BorrowConflict)?;
        if q.closed {
            Err(RuntimeError::Unmounted)
        } else if q.owner.claim(&self.token) {
            Ok(())
        } else {
            // The second host's stack is keyed like the first's.
            Err(RuntimeError::DuplicateKey(TOAST_STACK_KEY.to_owned()))
        }
    }
    /// Gives the queue up, which closes it, if this mount owns it.
    fn release(&self) {
        let entries = {
            let Ok(mut q) = self.queue.queue.try_borrow_mut() else {
                return;
            };
            if !q.owner.is(&self.token) {
                return;
            }
            q.owner.clear();
            q.closed = true;
            std::mem::take(&mut q.entries)
        };
        for entry in entries {
            entry.receipt.0.set(ToastStatus::OwnerRemoved);
        }
    }
    /// Counts the time of the visible toasts until `now`, from which it stands
    /// still when `paused`.
    fn pause(&mut self, now: Duration, paused: bool) {
        if !self.paused
            && let Some(last) = self.last
        {
            let elapsed = now.saturating_sub(last);
            let mut q = self.queue.queue.borrow_mut();
            for entry in q.entries.iter_mut().take(ToastController::MAX_VISIBLE) {
                if entry.receipt.status() == ToastStatus::Visible {
                    entry.remaining = entry.remaining.saturating_sub(elapsed);
                }
            }
        }
        self.last = Some(now);
        self.paused = paused;
    }
    /// Shows `items` in place of the toasts shown before, and moves the
    /// selection from a toast that is gone to its nearest neighbor.
    fn show(&mut self, cx: &mut UpdateContext, items: Vec<VisibleToast>) {
        let same_toasts =
            self.items.len() == items.len()
                && self.items.iter().zip(&items).all(|(old, new)| {
                    old.id == new.id && old.action.is_some() == new.action.is_some()
                });
        if same_toasts {
            // Only texts may have changed: relayout, keeping input and selection.
            if adopt(&mut self.items, items) {
                cx.request_layout();
            }
            return;
        }
        let neighbor = self.selected_index().and_then(|index| {
            let (before, from) = self.items.split_at(index);
            from.iter()
                .chain(before.iter().rev())
                .map(|old| old.id)
                .find(|id| items.iter().any(|item| item.id == *id))
        });
        self.selected = neighbor.or_else(|| items.first().map(|item| item.id));
        self.items = items;
        self.press.end();
        cx.request_layout();
    }
    /// Whether the pointer rests over a toast, not in the space between them.
    fn is_under_pointer(&self, cx: &EventContext) -> bool {
        resting_point(cx).is_some_and(|point| self.hit_test(point))
    }
    fn activate(
        &mut self,
        (id, button): (u64, ToastButton),
        cx: &mut EventContext,
    ) -> Result<(), RuntimeError> {
        let mut q = self.queue.queue_mut()?;
        let index = q.entries.iter().position(|entry| entry.id == id);
        let Some(mut entry) = index.and_then(|index| q.entries.remove(index)) else {
            return Ok(());
        };
        // The action may post another toast.
        drop(q);
        cx.invalidate(Invalidation::Layout);
        if button == ToastButton::Action
            && let Some((_, callback)) = &mut entry.toast.action
        {
            let result = callback(cx);
            entry.receipt.0.set(if result.is_ok() {
                ToastStatus::ActionSucceeded
            } else {
                ToastStatus::ActionFailed
            });
            result
        } else {
            entry.receipt.0.set(ToastStatus::Dismissed);
            Ok(())
        }
    }
    fn hit(&self, point: Point) -> Option<(u64, ToastButton)> {
        let prepared = self.prepared.borrow();
        self.items.iter().zip(&*prepared).find_map(|(item, toast)| {
            let (button, ..) = toast
                .buttons
                .iter()
                .find(|(_, _, area)| area.contains(point))?;
            Some((item.id, *button))
        })
    }
    fn selected_index(&self) -> Option<usize> {
        let selected = self.selected?;
        self.items.iter().position(|item| item.id == selected)
    }
    /// How far the toasts reach, scrolled to `self.offset`.
    fn extent(&self, prepared: &[PreparedToast]) -> f32 {
        let last = prepared.last().map(|toast| toast.rect);
        last.map_or(0.0, |area| area.y() + area.height() + self.offset.get())
    }
    /// Scrolls to `offset`, or as near as the toasts reach, and returns
    /// whether that is elsewhere.
    fn scroll_to(&self, cx: &mut EventContext, offset: f32) -> bool {
        let extent = self.extent(&self.prepared.borrow());
        let offset = offset.clamp(0.0, (extent - self.height.get()).max(0.0));
        let moved = self.offset.replace(offset) != offset;
        if moved {
            cx.invalidate(Invalidation::Layout);
        }
        moved
    }
    /// Lays the toasts out below each other at `width`.
    fn prepare(
        &self,
        cx: &MeasureContext<'_>,
        width: f32,
    ) -> Result<Vec<PreparedToast>, RuntimeError> {
        // Read without any toast too, so the stack always depends on them.
        let pad = cx.metric(MetricRole::ControlPaddingX).min(width / 2.0);
        let gap = cx.metric(MetricRole::GroupPadding);
        let button_gap = cx.metric(MetricRole::ItemGap);
        let mut top = -self.offset.get();
        let mut prepared = Vec::with_capacity(self.items.len());
        for item in &self.items {
            let toast = self.prepare_toast(cx, item, top, width, (pad, button_gap))?;
            top += toast.rect.height() + gap;
            prepared.push(toast);
        }
        Ok(prepared)
    }
    /// Lays one toast out from `top`: its message, and its buttons below it,
    /// with `pad` around them and `gap` between the buttons.
    fn prepare_toast(
        &self,
        cx: &MeasureContext<'_>,
        item: &VisibleToast,
        top: f32,
        width: f32,
        (pad, gap): (f32, f32),
    ) -> Result<PreparedToast, RuntimeError> {
        let inner = (width - 2.0 * pad).max(0.0);
        let text = cx.rich_text(&item.content, Some(inner.max(1.0)), TextStyle::Body)?;
        let action = item.action.as_ref();
        let labels = action
            .map(|action| (ToastButton::Action, action))
            .into_iter()
            .chain([(ToastButton::Dismiss, &self.dismiss)]);
        // Each button is as wide as its own label plus the themed padding on
        // both sides and normally at least one ControlWidth.
        let mut buttons = Vec::with_capacity(2);
        let mut button_height = cx.metric(MetricRole::ControlHeight);
        for (button, label) in labels {
            let label = cx.text(label, Some((inner - 2.0 * pad).max(1.0)), TextStyle::Body)?;
            let natural = label.size().width() + 2.0 * pad;
            button_height = button_height.max(label.size().height() + pad);
            buttons.push((
                button,
                label,
                natural.max(cx.metric(MetricRole::ControlWidth)),
            ));
        }
        let gaps = gap * (buttons.len() - 1) as f32;
        let row = buttons.iter().map(|(_, _, natural)| natural).sum::<f32>() + gaps;
        // They share the trailing edge when space permits; narrower toasts
        // stack them.
        let stacked = buttons.len() > 1 && row > inner;
        let (mut x, controls) = if stacked {
            (pad, button_height * buttons.len() as f32 + gaps)
        } else {
            ((width - pad - row).max(pad), button_height)
        };
        let mut y = top + pad + text.size().height();
        let height = 2.0 * pad + text.size().height() + controls;
        let mut placed = Vec::with_capacity(buttons.len());
        for (button, label, natural) in buttons {
            let wide = if stacked { inner } else { natural.min(inner) };
            placed.push((button, label, rect(x, y, wide, button_height)?));
            if stacked {
                y += button_height + gap;
            } else {
                x += wide + gap;
            }
        }
        Ok(PreparedToast {
            text,
            rect: rect(0.0, top, width, height)?,
            buttons: placed,
        })
    }
    /// Paints a button, whose frame is the one a Button has, so a themed button
    /// surface reaches it too.
    fn paint_button(
        &self,
        p: &mut Painter,
        part: (u64, ToastButton),
        text: &TextLayout,
        area: Rect,
    ) -> Result<(), DrawError> {
        let (frame, label) = if self.press.part() == Some(&part) {
            (PaintRole::ButtonFramePressed, ColorRole::OnButtonPressed)
        } else if self.hovered == Some(part) {
            (PaintRole::ButtonFrameHover, ColorRole::OnButton)
        } else {
            (PaintRole::ButtonFrame, ColorRole::OnButton)
        };
        control_frame(p, area, frame, false)?;
        paint_line(p, text, area, LineAlign::Center, p.color(label))
    }
}
impl Component for ToastStack {
    fn reconcile(&mut self, mut next: Self) -> Option<Invalidation> {
        let replaced = !Rc::ptr_eq(&self.queue.queue, &next.queue.queue);
        if replaced {
            self.release();
            // `next` keeps the old queue, which its token never owned, so
            // dropping it releases nothing.
            std::mem::swap(&mut self.queue, &mut next.queue);
            // A refused claim is reported by the next update.
            let _ = self.claim();
            // Toast IDs restart in every queue, so nothing kept may name an
            // old one. The layout this requests refreshes hover from the
            // pointer's current position.
            self.press.end();
            self.items.clear();
            self.selected = None;
            self.hovered = None;
        }
        // The update resolves the shown label again.
        let label = adopt_source(&mut self.label, std::mem::take(&mut next.label));
        (replaced || label).then_some(Invalidation::Layout)
    }
    fn mounted(&mut self) {
        // A refused claim is reported by the first update.
        let _ = self.claim();
    }
    fn unmounted(&mut self) {
        self.release();
    }
    fn inspect(&self) -> ComponentDetails {
        let mut d = ComponentDetails::default();
        d.validation.interactive = !self.items.is_empty();
        d.properties.insert(
            "visible_count".into(),
            InspectValue::Number(self.items.len() as f64),
        );
        d.properties.insert(
            "scroll_offset".into(),
            InspectValue::from(self.offset.get()),
        );
        d.properties
            .insert("paused".into(), InspectValue::Bool(self.paused));
        d.properties.insert(
            "dismiss_label".into(),
            InspectValue::Text(self.dismiss.clone()),
        );
        // One label per item, in the items' order; a toast without an action
        // has empty text there and no `Activate`.
        d.properties.insert(
            "action_labels".into(),
            InspectValue::List(
                self.items
                    .iter()
                    .map(|item| InspectValue::Text(item.action.clone().unwrap_or_default()))
                    .collect(),
            ),
        );
        // The visible toasts are drawn by the stack, so they are its items, in
        // display order. Each rectangle is the whole toast as the last
        // arrangement placed it, paired with the toast by position as painting
        // and hit testing pair them.
        let prepared = self.prepared.borrow();
        let items = self.items.iter().enumerate().map(|(index, item)| {
            let row =
                SemanticItem::new(item.message.as_str()).selected(self.selected == Some(item.id));
            let row = if item.action.is_some() {
                row.action(SemanticAction::Activate)
            } else {
                row
            };
            let row = row.action(SemanticAction::Dismiss);
            match prepared.get(index) {
                Some(toast) => row.local_bounds(toast.rect),
                None => row,
            }
        });
        d.semantics = Some(
            Semantics::new(SemanticRole::Notifications)
                .name(self.name.as_str())
                .value(SemanticValue::Number {
                    value: self.items.len() as f64,
                    minimum: Some(0.0),
                    maximum: None,
                })
                .items(items)
                .enabled_actions((!self.items.is_empty()).then_some(SemanticAction::Dismiss)),
        );
        d
    }
    fn focusable(&self) -> bool {
        !self.items.is_empty()
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.press.release_ended(cx);
        cx.strings()?
            .text(crate::StringRole::Notifications)
            .clone_into(&mut self.name);
        let dismiss = self.label.read(cx)?.plain_text();
        if adopt(&mut self.dismiss, dismiss) {
            cx.request_layout();
        }
        // Checked on every update: a host that found the queue taken shows
        // nothing and keeps reporting why.
        if let Err(error) = self.claim() {
            if !self.items.is_empty() {
                self.items.clear();
                cx.request_layout();
            }
            return Err(error);
        }
        cx.read(&self.queue.revision)?;
        let paused = cx.hovered() || cx.focused();
        self.pause(cx.now(), paused);
        let mut q = self.queue.queue_mut()?;
        let (expired, kept) = std::mem::take(&mut q.entries)
            .into_iter()
            .partition::<VecDeque<_>, _>(|entry| entry.remaining.is_zero());
        q.entries = kept;
        for entry in &expired {
            entry.receipt.0.set(ToastStatus::Expired);
        }
        let mut items = Vec::new();
        let mut limit_error = None;
        for e in q.entries.iter_mut().take(ToastController::MAX_VISIBLE) {
            e.receipt.0.set(ToastStatus::Visible);
            if !paused {
                cx.wake_after(e.remaining)?;
            }
            // Bound texts are read while visible; an oversized one keeps the
            // text shown before.
            let previous = self.items.iter().find(|item| item.id == e.id);
            let (message, content) = shown_message(cx, &e.toast, previous, &mut limit_error)?;
            let action = shown_action(cx, &e.toast, previous, &mut limit_error)?;
            items.push(VisibleToast {
                id: e.id,
                message,
                content,
                action,
            });
        }
        drop(q);
        drop(expired);
        self.show(cx, items);
        self.press.settle(cx, true);
        limit_error.map_or(Ok(()), Err)
    }

    fn measure(&self, cx: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        if self.items.is_empty() {
            return Ok(Size::ZERO);
        }
        let width = (cx.metric(MetricRole::ControlWidth) * 5.0).min(cx.viewport().width());
        let height = self.extent(&self.prepare(cx, width)?);
        Ok(Size::new(width, height.min(cx.viewport().height()))?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, s: Size) -> Result<(), RuntimeError> {
        self.height.set(s.height());
        let mut prepared = self.prepare(cx.measurement(), s.width())?;
        let end = (self.extent(&prepared) - s.height()).max(0.0);
        if self.offset.get() > end {
            self.offset.set(end);
            prepared = self.prepare(cx.measurement(), s.width())?;
        }
        self.prepared.replace(prepared);
        Ok(())
    }
    fn hit_test(&self, point: Point) -> bool {
        self.prepared
            .borrow()
            .iter()
            .any(|toast| toast.rect.contains(point))
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        e: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        if let Some(rested) = rested(cx, e) {
            let hovered = rested.and_then(|point| self.hit(point));
            set_hovered(cx, &mut self.hovered, hovered);
        }
        let under = resting_point(cx).and_then(|point| self.hit(point));
        let (activated, outcome) = self.press.pointer_on(cx, e, true, under)?;
        self.pause(cx.now(), self.is_under_pointer(cx) || cx.focused());
        if let PointerKind::Scroll(delta) = e.kind() {
            let scrolled = self.scroll_to(cx, self.offset.get() + delta.y());
            return Ok(if scrolled {
                InputOutcome::Handled
            } else {
                InputOutcome::Ignored
            });
        }
        if let Some(button) = activated {
            self.activate(button, cx)?;
        }
        Ok(outcome)
    }
    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        e: KeyEvent,
        keys: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        if self.items.is_empty() {
            return Ok(InputOutcome::Ignored);
        }
        let control = keys.control_key(e);
        if activation_key(control) {
            let selected = self.selected.map(|id| (id, ToastButton::Action));
            let (activated, outcome) = self.press.keyboard_on(cx, e, keys, true, selected);
            if let Some(button) = activated {
                self.activate(button, cx)?;
            }
            return Ok(outcome);
        }
        let step = Axis::Vertical.arrow(control);
        // Modified keys are left to command bindings.
        if step.is_none() && control != KeyCode::Delete
            || keys.chord_modifiers(e) != Modifiers::default()
        {
            return Ok(InputOutcome::Ignored);
        }
        // Holding an arrow keeps stepping; Delete dismisses once per press.
        let acts = match step {
            Some(_) => e.transition.is_down(),
            None => e.transition == KeyTransition::Pressed,
        };
        if acts {
            self.press.cancel(cx);
            let current = self.selected_index().unwrap_or(0);
            let index = match step {
                Some(down) => wrapping_step(current, self.items.len(), down),
                None => current,
            };
            let selected = self.items[index].id;
            self.selected = Some(selected);
            if step.is_none() {
                self.activate((selected, ToastButton::Dismiss), cx)?;
            }
            let area = self.prepared.borrow().get(index).map(|toast| toast.rect);
            if let Some(area) = area {
                // A toast taller than the stack shows its end, where its buttons
                // are, and then its start.
                let above = area.y().min(0.0);
                let below = (area.y() + area.height() - self.height.get()).max(0.0);
                let delta = if below > 0.0 { below } else { above };
                self.scroll_to(cx, self.offset.get() + delta);
            }
            cx.invalidate(Invalidation::Paint);
        }
        Ok(InputOutcome::Handled)
    }
    fn hover_changed(&mut self, cx: &mut EventContext, hovered: bool) {
        self.press.hover_changed(cx, hovered);
        if !hovered {
            set_hovered(cx, &mut self.hovered, None);
        }
        self.pause(cx.now(), hovered || cx.focused());
    }
    fn focus_gained(&mut self, cx: &mut EventContext) {
        self.pause(cx.now(), true);
    }
    fn focus_lost(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        // The pointer may still rest over the stack, and then pauses it.
        self.press.cancel(cx);
        self.pause(cx.now(), self.is_under_pointer(cx));
        cx.invalidate(Invalidation::Paint);
        Ok(())
    }
    fn cancel_input(&mut self, cx: &mut EventContext) {
        self.input_reset();
        self.pause(cx.now(), false);
        cx.invalidate(Invalidation::Paint);
    }
    fn input_reset(&mut self) {
        self.press.reset();
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let prepared = self.prepared.borrow();
        let shape = control_shape(p)?;
        let shadow_color = p.color(ColorRole::Shadow);
        p.with_part(PaintPart::Frame, |p| {
            for t in prepared.iter().take(self.items.len()) {
                p.shadow_shape(t.rect, shape, POPUP_SHADOW, shadow_color);
            }
        });
        for (item, t) in self.items.iter().zip(prepared.iter()) {
            p.with_part(PaintPart::Frame, |p| {
                p.draw_shape(
                    t.rect,
                    shape,
                    ShapeStyle::fill(p.color(ColorRole::Surface)).with_border(
                        Length::new(p.metric(MetricRole::BorderWidth))?,
                        p.color(ColorRole::PanelBorder),
                    ),
                )
            })?;
            let pad = p
                .metric(MetricRole::ControlPaddingX)
                .min(t.rect.width() / 2.0);
            t.text.paint(
                p,
                Point::new(pad, t.rect.y() + pad)?,
                p.color(ColorRole::OnSurface),
            )?;
            for (button, text, area) in &t.buttons {
                if !area.is_empty() {
                    self.paint_button(p, (item.id, *button), text, *area)?;
                }
            }
            if self.press.focused() && self.selected == Some(item.id) {
                focus_ring(p, t.rect)?;
            }
        }
        Ok(())
    }
}
