//! A horizontal path of keyed segments whose middle collapses into a menu.
use crate::*;
use crate::{
    controls::link::{LinkPaint, link_semantics, paint_link},
    shared::{
        adopt::adopt,
        caption::{Caption, adorned_content, offered_width},
        handler_slot::HandlerSlot,
        press::Press,
        shares::{Share, distribute},
        support::{centered, leaf},
    },
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

type ActivateFn = dyn FnMut(&mut EventContext, &str) -> Result<(), RuntimeError>;
/// The owner's activation callback, shared by the segments and the menu rows
/// so a new description replaces it without describing the children again.
type SharedActivate = Rc<HandlerSlot<ActivateFn>>;

/// The key of the overflow menu among a breadcrumb's children.
const OVERFLOW: &str = "overflow";

/// One keyed segment of a [`Breadcrumb`].
///
/// The key identifies the segment, for example a path, and is what activation
/// reports; the label is presentation and may change without changing which
/// segment it is.
///
/// Two segments are equal when they have the same key and leading icon and
/// their labels show the same text without reading anything: equal fixed
/// content or the same binding (see [`TextSource::same_as`]).
#[derive(Clone, Debug)]
#[must_use]
pub struct BreadcrumbSegment {
    key: String,
    label: TextSource,
    /// The replaceable leading icon slot, composed before the label.
    leading: Option<IconSource>,
}
impl PartialEq for BreadcrumbSegment {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key && self.leading == other.leading && self.label.same_as(&other.label)
    }
}
impl BreadcrumbSegment {
    /// Creates a segment with an application key independent of its label.
    ///
    /// The label is a [`TextSource`]: fixed plain or rich text, or a binding
    /// the segment follows, such as a translated folder name. The mounted
    /// breadcrumb reads a binding in its update and lays the row out again,
    /// collapsing or expanding segments as the new width requires; the
    /// overflow menu's row follows it too. [`Breadcrumb::new`] rejects a blank
    /// fixed label, including one with an icon, so every segment has
    /// meaningful presentation and semantics; a bound label that reads blank
    /// keeps the segment's last text and fails the breadcrumb's update with
    /// [`LayoutError::BlankLabel`].
    pub fn new(key: impl Into<String>, label: impl Into<TextSource>) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            leading: None,
        }
    }
    /// Replaces the leading icon slot: one icon shown before the label with
    /// the themed icon/text gap, independent of the label. A second call
    /// replaces the icon rather than adding one, as for `Tab` and `Choice`.
    ///
    /// ```
    /// # use pert_ui_widgets as pert_ui;
    /// use pert_ui::{BreadcrumbSegment, Icon, RichText};
    /// let segment = BreadcrumbSegment::new("/home", "Home")
    ///     .leading_icon(Icon::Settings)
    ///     .leading_icon(Icon::Folder);
    /// assert_eq!(segment.content(), RichText::from("Home").leading_icon(Icon::Folder));
    /// ```
    pub fn leading_icon(mut self, icon: impl Into<IconSource>) -> Self {
        self.leading = Some(icon.into());
        self
    }
    /// The presented label of a fixed label: its text with the leading icon
    /// slot composed before it. A bound label is read by the mounted
    /// breadcrumb, so for it this holds only the icon slot.
    pub fn content(&self) -> RichText {
        let text = self.label.fixed().cloned().unwrap_or_default();
        adorned_content(&text, self.leading.as_ref(), None).into_owned()
    }
    fn caption(&self) -> Caption {
        let mut caption = Caption::new(self.label.clone());
        caption.leading.clone_from(&self.leading);
        caption
    }
    /// The segment's key.
    #[must_use]
    pub fn key(&self) -> &str {
        &self.key
    }
}

/// A segment as the mounted breadcrumb keeps it.
struct Segment {
    key: String,
    caption: Caption,
}

/// A horizontal path of keyed segments, such as a folder path or a location in
/// a document outline. Activating a segment reports its key to the owner.
///
/// Each segment reserves at least the space of a focused link, including
/// the current segment so that moving along the path preserves its size.
///
/// Segments are in path order, outermost first. The last segment is the
/// current location: it is shown in the surface text color and is neither a
/// Tab stop nor activatable. Every other segment is a link with its own Tab
/// stop that activates on a matched primary press and release or on unmodified Enter or
/// Space, the same rule as [`Button`], and is drawn like a [`Link`] whose
/// underline shows on hover. A themed chevron separates the segments.
///
/// When the segments do not fit the allocated width, the middle segments
/// collapse into a menu behind a "…" button placed after the first segment,
/// starting with the one after the first, so the root and the current location
/// stay visible as long as possible. The menu is an ordinary [`Menu`]; choosing
/// a row reports that segment's key like activating it. The decision depends
/// only on the width and the labels and is applied within the same flush, so a
/// frame never shows the overflowing row. If even the first segment, the
/// button and the last segment do not fit, the longest names are shortened with
/// an ellipsis; inspection keeps the whole names.
///
/// Identity is by key: an owner that describes the breadcrumb again with a new
/// path keeps the state and focus of every segment whose key survives, and a
/// focused segment that collapses into the menu loses focus under the ordinary
/// hiding rules. The overflow menu's child key is `overflow`, which segments
/// may not use.
///
/// Inspection reports the breadcrumb as a [`SemanticRole::Group`] named
/// "Breadcrumb", or by its element's label when it has one, with the number of
/// collapsed segments as `collapsed`;
/// activatable segments report [`SemanticRole::Link`] with
/// [`SemanticAction::Activate`] and the current one [`SemanticRole::Label`].
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::{Breadcrumb, BreadcrumbSegment, Element, Runtime};
///
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
/// let location = ui.signal("/home/projects".to_owned());
/// let target = location.clone();
/// let path = Breadcrumb::new(
///     [
///         BreadcrumbSegment::new("/", "Root"),
///         BreadcrumbSegment::new("/home", "home"),
///         BreadcrumbSegment::new("/home/projects", "projects"),
///     ],
///     move |_, key| target.set(key.to_owned()),
/// )?;
/// ui.mount_tree(Element::new("path", path))?;
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[must_use]
pub struct Breadcrumb {
    segments: Vec<Segment>,
    activate: SharedActivate,
    name: Caption,
    /// Whether the children must be described again on the next update.
    stale: bool,
    /// The overflow menu's open state, none when the next description starts
    /// with a new, closed menu. A changed label alone keeps the menu.
    open: Option<Signal<bool>>,
    /// Collapsed middle segments the children currently show.
    applied: usize,
    /// Collapsed middle segments the last layout asked for.
    desired: Cell<usize>,
    separators: RefCell<Vec<f32>>,
    chevron: RefCell<Option<TextLayout>>,
}
description_debug!(Breadcrumb);
impl Breadcrumb {
    /// Creates a breadcrumb over `segments`, outermost first, that reports the
    /// key of an activated segment or chosen overflow row to `on_activate`.
    ///
    /// Timing class: [in the input](https://github.com/pertyjons/pert-ui/blob/main/docs/contracts/callback-timing.md#in-the-input).
    ///
    /// The breadcrumb needs no `Runtime`, so an owner can describe it again
    /// from its own update, for example after navigating. The callback runs on
    /// the UI thread in the event phase and may write bindings; an error
    /// propagates to the caller of the input method. An empty list shows
    /// nothing.
    ///
    /// # Errors
    /// Returns [`LayoutError::BlankKey`] for a blank segment key,
    /// [`LayoutError::BlankLabel`] for a blank fixed label (a bound label is
    /// checked when it is read), [`LayoutError::ReservedKey`]
    /// for the key `overflow`, which the menu uses, and
    /// [`LayoutError::DuplicateKey`] for two segments with the same key.
    pub fn new(
        segments: impl IntoIterator<Item = BreadcrumbSegment>,
        on_activate: impl FnMut(&mut EventContext, &str) -> Result<(), RuntimeError> + 'static,
    ) -> Result<Self, LayoutError> {
        let segments: Vec<BreadcrumbSegment> = segments.into_iter().collect();
        for (index, segment) in segments.iter().enumerate() {
            if segment.key.trim().is_empty() {
                return Err(LayoutError::BlankKey);
            }
            if segment
                .label
                .fixed()
                .is_some_and(|text| text.plain_text().trim().is_empty())
            {
                return Err(LayoutError::BlankLabel);
            }
            if segment.key == OVERFLOW {
                return Err(LayoutError::ReservedKey(segment.key.clone()));
            }
            if segments[..index].iter().any(|old| old.key == segment.key) {
                return Err(LayoutError::DuplicateKey(segment.key.clone()));
            }
        }
        Ok(Self {
            segments: segments
                .into_iter()
                .map(|segment| Segment {
                    caption: segment.caption(),
                    key: segment.key,
                })
                .collect(),
            activate: Rc::new(HandlerSlot::new(Box::new(on_activate))),
            name: Caption::new(StringRole::BreadcrumbName),
            stale: true,
            open: None,
            applied: 0,
            desired: Cell::new(0),
            separators: RefCell::new(Vec::new()),
            chevron: RefCell::new(None),
        })
    }
    /// Has the next update describe the children with a closed overflow menu,
    /// so its rows are never shown for a path that has since changed.
    fn renew(&mut self) {
        self.stale = true;
        self.open = None;
    }
    /// The most segments that can collapse: all but the first and the last.
    fn collapsible(&self) -> usize {
        self.segments.len().saturating_sub(2)
    }
    fn collapsed(&self, index: usize) -> bool {
        (1..=self.applied).contains(&index) && index + 1 < self.segments.len()
    }
    fn describe(&self, open: Signal<bool>) -> Result<Vec<Element>, RuntimeError> {
        let last = self.segments.len().saturating_sub(1);
        let mut children = Vec::with_capacity(self.segments.len() + 1);
        for (index, segment) in self.segments.iter().enumerate() {
            children.push(Element::new(
                segment.key.clone(),
                Crumb {
                    key: segment.key.clone(),
                    caption: segment.caption.as_read(),
                    link: index != last,
                    activate: self.activate.clone(),
                    press: Press::default(),
                    prepared: RefCell::new(None),
                },
            ));
            if index == 0 {
                children.push(Element::new(OVERFLOW, self.overflow_menu(open.clone())?));
            }
        }
        Ok(children)
    }
    fn overflow_menu(&self, open: Signal<bool>) -> Result<Menu, RuntimeError> {
        let rows = self
            .segments
            .iter()
            .enumerate()
            .filter(|(index, _)| self.collapsed(*index))
            .map(|(_, segment)| {
                let (activate, key) = (self.activate.clone(), segment.key.clone());
                // The row follows a bound label itself, so a new label never
                // needs a new menu.
                let label = segment.caption.source().clone();
                let row = MenuItem::new(segment.key.clone(), label, move |cx| {
                    activate.call(|activate| activate(cx, &key))
                });
                match &segment.caption.leading {
                    Some(icon) => row.leading_icon(icon.clone()),
                    None => row,
                }
            })
            .collect();
        Menu::icon_with_state(
            open,
            Icon::MoreHorizontal,
            StringRole::BreadcrumbOverflow,
            rows,
        )
        .map_err(|_| LayoutError::InvalidChild.into())
    }
    /// The row's parts, measured from the labels alone, so hidden segments
    /// count as well.
    fn parts(
        &self,
        cx: &MeasureContext<'_>,
        offered: Option<f32>,
    ) -> Result<RowParts, RuntimeError> {
        let height = cx.metric(MetricRole::ControlHeight);
        let mut parts = RowParts {
            widths: Vec::with_capacity(self.segments.len()),
            // An empty row shows nothing, not even its height.
            height: if self.segments.is_empty() {
                0.0
            } else {
                height
            },
            more: 0.0,
            chevron: icon(cx, Icon::ChevronRight)?,
        };
        for segment in &self.segments {
            let size = crumb_size(cx, &segment.caption, offered)?;
            parts.widths.push(size.width());
            parts.height = parts.height.max(size.height());
        }
        let more = icon(cx, Icon::MoreHorizontal)?.size().width();
        parts.more = (more + 2.0 * cx.metric(MetricRole::ControlPaddingX)).max(height);
        Ok(parts)
    }
}

/// What a breadcrumb's row consists of.
struct RowParts {
    /// The segments' widths in path order.
    widths: Vec<f32>,
    /// As tall as the tallest segment, never less than the control height.
    height: f32,
    /// The overflow button's width.
    more: f32,
    chevron: TextLayout,
}
impl RowParts {
    /// The width of the row with `collapsed` middle segments behind the button.
    fn width(&self, collapsed: usize) -> f32 {
        let button = usize::from(collapsed > 0);
        let items = self.widths.len() - collapsed + button;
        let shown = self.widths.iter().take(1);
        let shown = shown.chain(self.widths.iter().skip(1 + collapsed));
        shown.sum::<f32>()
            + button as f32 * self.more
            + items.saturating_sub(1) as f32 * self.chevron.size().width()
    }
}

fn icon(cx: &MeasureContext<'_>, icon: Icon) -> Result<TextLayout, RuntimeError> {
    cx.rich_text(&RichText::new().icon(icon), None, TextStyle::Body)
}

impl Component for Breadcrumb {
    fn presence(&self, _: &[Presence]) -> Presence {
        if self.segments.is_empty() {
            Presence::Empty
        } else {
            Presence::Shown
        }
    }
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        self.activate.adopt(&next.activate);
        // The path is the same while its keys, icons and label sources are; a
        // segment described with the same source keeps the text it read.
        let mut old = std::mem::take(&mut self.segments);
        let keys = old.iter().map(|segment| &segment.key);
        let mut changed = !keys.eq(next.segments.iter().map(|segment| &segment.key));
        self.segments = next.segments;
        for segment in &mut self.segments {
            if let Some(place) = old.iter().position(|old| old.key == segment.key) {
                let next = std::mem::replace(&mut segment.caption, old.swap_remove(place).caption);
                changed |= segment.caption.reconcile(next);
            }
        }
        if changed {
            self.applied = self.applied.min(self.collapsible());
            self.renew();
        }
        changed.then_some(Invalidation::Layout)
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.name.update_paint(cx)?;
        // Bound labels first, so the description below uses their text. A
        // blank read keeps the segment's last text and fails this update
        // once everything else is current.
        let mut read = Ok(());
        for segment in &mut self.segments {
            match segment
                .caption
                .update_nonblank(cx, || LayoutError::BlankLabel.into())
            {
                Ok(changed) => self.stale |= changed,
                Err(error @ RuntimeError::Layout(LayoutError::BlankLabel)) => read = Err(error),
                Err(error) => return Err(error),
            }
        }
        let desired = self.desired.get().min(self.collapsible());
        if adopt(&mut self.applied, desired) {
            self.renew();
        }
        if std::mem::take(&mut self.stale) {
            let open = self.open.get_or_insert_with(|| cx.signal(false)).clone();
            cx.request_children(self.describe(open)?);
            cx.request_layout();
        }
        read
    }
    fn child_visible(&self, key: &str) -> bool {
        if key == OVERFLOW {
            return self.applied > 0;
        }
        self.segments
            .iter()
            .position(|segment| segment.key == key)
            .is_none_or(|index| !self.collapsed(index))
    }
    fn clips_children(&self) -> bool {
        true
    }
    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
        // Segments keep a readable part of their names; `arrange` shortens
        // longer ones.
        let least = cx.metric(MetricRole::ControlWidth);
        let mut parts = self.parts(cx, Some(least))?;
        let whole = parts.width(0);
        for width in &mut parts.widths {
            *width = width.min(least);
        }
        let narrowest = parts.width(self.collapsible());
        Ok(SizeLimits::at_least(Size::new(
            narrowest.min(whole),
            parts.height,
        )?))
    }
    fn measure(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        let parts = self.parts(cx, available.width())?;
        Ok(Size::new(
            offered_width(parts.width(0), available),
            parts.height,
        )?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        let parts = self.parts(cx.measurement(), Some(size.width()))?;
        let separator = parts.chevron.size().width();
        let desired = (0..self.collapsible())
            .find(|collapsed| parts.width(*collapsed) <= size.width() + SLACK)
            .unwrap_or(self.collapsible());
        self.desired.set(desired);
        if desired != self.applied {
            cx.request_update();
        }
        self.chevron.replace(Some(parts.chevron));
        let mut children = Vec::with_capacity(cx.len());
        // No segment gets more than the row, so none needs to be measured wider.
        let row = Constraints::new(Some(size.width()), Some(size.height()))?;
        for index in 0..cx.len() {
            children.push(cx.measure(index, row)?);
        }
        // The widest segments give way first, so a long folder name is
        // shortened before the short names around it.
        let room = size.width() - separator * children.len().saturating_sub(1) as f32;
        let widths = shared_widths(&children, room);
        let mut separators = Vec::new();
        let mut x = 0.0;
        for (index, (child, width)) in children.into_iter().zip(widths).enumerate() {
            if index > 0 {
                separators.push(x);
                x += separator;
            }
            let height = child.height().min(size.height());
            cx.place(
                index,
                Rect::new(x, centered(size.height(), height), width, height)?,
            )?;
            x += width;
        }
        self.separators.replace(separators);
        Ok(())
    }
    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        let size = painter.size();
        if let Some(chevron) = self.chevron.borrow().as_ref() {
            let color = painter.color(ColorRole::Muted);
            for x in self.separators.borrow().iter() {
                chevron.paint(
                    painter,
                    crate::Point::new(*x, centered(size.height(), chevron.size().height()))?,
                    color,
                )?;
            }
        }
        Ok(())
    }
    fn inspect(&self) -> ComponentDetails {
        let mut details = ComponentDetails::default();
        details.properties.insert(
            "collapsed".into(),
            InspectValue::Number(self.applied as f64),
        );
        details.semantics =
            Some(Semantics::new(SemanticRole::Group).default_name(self.name.text()));
        details
    }
}

/// Rounding a row's parts can leave it this much wider than its allocation
/// without anything giving way.
const SLACK: f32 = 0.5;

/// The widths of `items` when together they get at most `room`: their own
/// while they fit, and otherwise the widest are limited to the same width.
fn shared_widths(items: &[Size], room: f32) -> Vec<f32> {
    let whole: f32 = items.iter().map(|item| item.width()).sum();
    let room = if whole <= room + SLACK { whole } else { room };
    let shares = items.iter().enumerate().map(|(index, item)| Share {
        index,
        weight: 1.0,
        room: f64::from(item.width()),
    });
    let (widths, _) = distribute(f64::from(room), items.len(), shares.collect());
    widths.into_iter().map(|width| width as f32).collect()
}

/// The size of one segment with `content`, shared by the segment's own
/// measurement and the breadcrumb's collapse decision.
fn crumb_size(
    cx: &MeasureContext<'_>,
    caption: &Caption,
    offered: Option<f32>,
) -> Result<Size, RuntimeError> {
    let text = caption.measure(cx, offered, TextStyle::Body)?;
    let inline = crate::ControlBox::new(cx, crate::ControlBoxKind::Inline).size(text)?;
    let link = crate::controls::link::link_size(cx, text)?;
    Ok(Size::new(
        inline.width().max(link.width()),
        inline.height().max(link.height()),
    )?)
}

/// One segment of a breadcrumb: a link-like activatable label, or the current
/// location as plain text.
struct Crumb {
    key: String,
    caption: Caption,
    /// Whether it leads somewhere; the current location does not.
    link: bool,
    activate: SharedActivate,
    press: Press,
    prepared: RefCell<Option<TextLayout>>,
}
impl Component for Crumb {
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        // The current location has no focus outline to keep clear of, so its
        // name gets more of the same width.
        let layout = self.caption.reconcile(next.caption) | adopt(&mut self.link, next.link);
        self.key = next.key;
        self.activate = next.activate;
        if !self.link {
            self.press.end();
        }
        layout.then_some(Invalidation::Layout)
    }
    fn focusable(&self) -> bool {
        self.link
    }
    fn cursor(&self, _: Point) -> Option<CursorIcon> {
        self.link.then_some(CursorIcon::Pointer)
    }
    fn hover_changed(&mut self, cx: &mut EventContext, hovered: bool) {
        self.press.hover_changed(cx, hovered);
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.press.settle(cx, self.link);
        Ok(())
    }
    fn measure(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        crumb_size(cx, &self.caption, available.width())
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        leaf(cx)?;
        let m = cx.measurement();
        let width = if self.link {
            crate::controls::link::link_text_width(m, size)
        } else {
            size.width()
        };
        self.prepared
            .replace(Some(self.caption.fit(m, width, TextStyle::Body)?));
        Ok(())
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        let (activated, outcome) = self.press.pointer(cx, event, self.link)?;
        if activated {
            self.activate.call(|activate| activate(cx, &self.key))?;
        }
        Ok(outcome)
    }
    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        event: KeyEvent,
        keys: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        let (activated, outcome) = self.press.keyboard(cx, event, keys, self.link);
        if activated {
            self.activate.call(|activate| activate(cx, &self.key))?;
        }
        Ok(outcome)
    }
    fn input_reset(&mut self) {
        self.press.reset();
    }
    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        let size = painter.size();
        let Some(text) = self.prepared.borrow().clone() else {
            return Ok(());
        };
        let state = if self.link {
            LinkPaint::Enabled {
                pressed: self.press.pressed(),
                focused: self.press.focused(),
                underline: self.press.hovered(),
            }
        } else {
            LinkPaint::Plain
        };
        paint_link(painter, size, &text, state)
    }
    fn inspect(&self) -> ComponentDetails {
        let mut details = ComponentDetails::default();
        details.properties.insert(
            "text".into(),
            InspectValue::Text(self.caption.text().to_owned()),
        );
        self.caption.report_fit(&mut details);
        details
            .properties
            .insert("current".into(), InspectValue::Bool(!self.link));
        details.validation.interactive = self.link;
        details.semantics = Some(if self.link {
            link_semantics(self.caption.text(), true)
        } else {
            Semantics::new(SemanticRole::Label).name(self.caption.text())
        });
        details
    }
}
