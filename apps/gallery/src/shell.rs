//! The gallery's frame: the list of pages at the left, the page at the right
//! and the stack that shows one page at a time.
use crate::GalleryError;
use crate::catalogue::{CATEGORIES, Category, Entry, Page};
use crate::gallery::label;
use crate::history::GalleryHistory;
use pert_ui::commands::*;
use pert_ui::component::*;
use pert_ui::host::NativeWindowId;
use pert_ui::prelude::*;
use pert_ui::{FilterMatcher, RestoreRejection, ViewState, WorkspaceError, WorkspaceValue};
use std::collections::VecDeque;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

type Select = Box<dyn FnMut(&mut EventContext, &SelectionChange) -> Result<(), RuntimeError>>;

/// Keyed views of which one is shown, chosen by a reveal. Unlike `Tabs` it has
/// no titles of its own: the page list is its navigation. It keeps the saved
/// state of the strips it replaced, so their workspaces restore.
pub(crate) struct PageStack {
    children: Vec<Element>,
    selected: Option<String>,
    detached: Vec<(String, NativeWindowId)>,
    children_ids: Vec<(String, WidgetId)>,
    on_select: Select,
    pending: VecDeque<SelectionChange>,
    notifier: Option<Notifier>,
    started: bool,
}
impl PageStack {
    pub(crate) fn new(
        pages: impl IntoIterator<Item = Tab>,
        on_select: impl FnMut(&mut EventContext, &SelectionChange) -> Result<(), RuntimeError> + 'static,
    ) -> Self {
        Self {
            children: pages.into_iter().map(Tab::into_element).collect(),
            selected: None,
            detached: Vec::new(),
            children_ids: Vec::new(),
            on_select: Box::new(on_select),
            pending: VecDeque::new(),
            notifier: None,
            started: false,
        }
    }
    /// The page to show among `children`: the one shown while it is mounted
    /// and docked, and otherwise the first one that is.
    fn resolved(&self, children: &[ChildInfo]) -> Option<String> {
        let docked = || {
            children
                .iter()
                .filter(|child| child.detached_window().is_none())
                .map(|child| child.key())
        };
        let kept = docked().find(|key| self.selected.as_deref() == Some(*key));
        kept.or_else(|| docked().next()).map(str::to_owned)
    }
    /// Takes a notifier when there is none yet, and asks for the delivery of
    /// what a restore changed before there was one.
    fn told_by(&mut self, notifier: impl FnOnce() -> Notifier) {
        if self.notifier.is_none() {
            let notifier = self.notifier.insert(notifier());
            for _ in &self.pending {
                notifier.request();
            }
        }
    }
    fn change(&mut self, selected: Option<String>, origin: ChangeOrigin) {
        let previous = std::mem::replace(&mut self.selected, selected);
        // Only the page a new stack starts with is no change: one that was
        // asked for is, also of a stack that was never shown.
        let starts = !self.started && origin == ChangeOrigin::Presentation;
        self.started = true;
        if starts || previous == self.selected {
            return;
        }
        self.pending.push_back(SelectionChange::new(
            previous,
            self.selected.clone(),
            origin,
        ));
        if let Some(notifier) = &self.notifier {
            notifier.request();
        }
    }
}
impl Component for PageStack {
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.children)
    }
    fn child_visible(&self, key: &str) -> bool {
        self.selected.as_deref() == Some(key)
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.told_by(|| cx.notifier());
        let children = cx.children();
        self.children_ids = children
            .iter()
            .map(|child| (child.key().to_owned(), child.id().clone()))
            .collect();
        self.detached = children
            .iter()
            .filter_map(|child| Some((child.key().to_owned(), child.detached_window()?)))
            .collect();
        let next = self.resolved(children);
        if next != self.selected {
            self.change(next, ChangeOrigin::Presentation);
        }
        Ok(())
    }
    fn reveal_child(
        &mut self,
        cx: &mut EventContext,
        key: &str,
    ) -> Result<ChildReveal, RuntimeError> {
        if let Some((_, window)) = self.detached.iter().find(|(detached, _)| detached == key) {
            let _receipt = cx.activate_window(window)?;
            return Ok(ChildReveal::AlreadyVisible);
        }
        if self.selected.as_deref() == Some(key) {
            return Ok(ChildReveal::AlreadyVisible);
        }
        self.told_by(|| cx.notifier());
        self.change(Some(key.to_owned()), ChangeOrigin::Reveal);
        cx.invalidate(Invalidation::Layout);
        Ok(ChildReveal::Changed)
    }
    fn child_redocked(&mut self, cx: &mut EventContext, child: &WidgetId) {
        let key = self.children_ids.iter().find(|(_, id)| id == child);
        if let Some((key, _)) = key.cloned() {
            self.detached.retain(|(detached, _)| *detached != key);
            self.told_by(|| cx.notifier());
            self.change(Some(key), ChangeOrigin::Presentation);
            cx.invalidate(Invalidation::Layout);
        }
    }
    fn deliver_notifications(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        // Each change asked for one delivery, so each takes the oldest: that
        // keeps the order with other components' changes made in between.
        match self.pending.pop_front() {
            Some(change) => (self.on_select)(cx, &change),
            None => Ok(()),
        }
    }
    fn workspace_state(&self) -> Result<Option<ViewState>, WorkspaceError> {
        self.workspace_state_with_children(&[])
    }
    fn workspace_state_with_children(
        &self,
        children: &[ChildInfo],
    ) -> Result<Option<ViewState>, WorkspaceError> {
        let state = ViewState::new("tabs")?;
        Ok(Some(match self.resolved(children) {
            Some(key) => state.with("selected", WorkspaceValue::text(key)?)?,
            // Every page has a window of its own.
            None => state,
        }))
    }
    fn restore_workspace_state_with_children(
        &mut self,
        state: &ViewState,
        children: &[ChildInfo],
    ) -> Result<Invalidation, RestoreRejection> {
        state.expect_only(&["selected"])?;
        let mut docked = children
            .iter()
            .filter(|child| child.detached_window().is_none());
        if state.get("selected").is_none() && docked.clone().next().is_none() {
            self.change(None, ChangeOrigin::Restore);
            return Ok(Invalidation::Layout);
        }
        let key = state.text("selected")?;
        if !docked.any(|child| child.key() == key) {
            return Err(RestoreRejection::Unresolved("selected".to_owned()));
        }
        self.change(Some(key.to_owned()), ChangeOrigin::Restore);
        Ok(Invalidation::Layout)
    }
    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
        if cx.is_empty() {
            Ok(SizeLimits::default())
        } else {
            cx.limits(0)
        }
    }
    fn inspect(&self) -> ComponentDetails {
        let mut details = ComponentDetails::default();
        if let Some(key) = &self.selected {
            details
                .properties
                .insert("selected".into(), InspectValue::Text(key.clone()));
        }
        details.properties.insert(
            "detached_pages".into(),
            InspectValue::Number(self.detached.len() as f64),
        );
        details
    }
}

/// Whether the page list is shown. A wide window shows it until it is closed;
/// a narrow one shows it over the page when asked, and one choice closes it.
#[derive(Clone)]
pub(crate) struct Sidebar {
    wide: Signal<bool>,
    narrow: Signal<bool>,
    is_narrow: Rc<Cell<bool>>,
}
impl Sidebar {
    const WIDTH: f32 = 248.0;
    /// The narrowest window that has room for the list beside a page.
    const BREAK: f32 = 720.0;
    pub(crate) fn new(ui: &Runtime) -> Self {
        Self {
            wide: ui.signal(true),
            narrow: ui.signal(false),
            is_narrow: Rc::default(),
        }
    }
    fn current(&self) -> &Signal<bool> {
        if self.is_narrow.get() {
            &self.narrow
        } else {
            &self.wide
        }
    }
    pub(crate) fn toggle(&self) -> Result<(), RuntimeError> {
        let current = self.current();
        current.set(!current.get()?)
    }
    pub(crate) fn open(&self) -> Result<(), RuntimeError> {
        self.current().set_changed(true).map(|_| ())
    }
    /// A page was chosen: a narrow window goes back to showing it.
    pub(crate) fn chosen(&self) -> Result<(), RuntimeError> {
        self.narrow.set_changed(false).map(|_| ())
    }
}

/// The page list beside the page, or instead of it in a narrow window.
pub(crate) struct Frame {
    sidebar: Sidebar,
    children: Vec<Element>,
    wide: bool,
    narrow: bool,
    /// Whether the window was narrow at the last update.
    arranged_narrow: bool,
}
impl Frame {
    pub(crate) fn new(sidebar: &Sidebar, list: Element, page: Element) -> Self {
        Self {
            sidebar: sidebar.clone(),
            children: vec![list, page],
            wide: true,
            narrow: false,
            arranged_narrow: false,
        }
    }
    fn list_shown(&self) -> bool {
        if self.sidebar.is_narrow.get() {
            self.narrow
        } else {
            self.wide
        }
    }
}
impl Component for Frame {
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.children)
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.wide = cx.read(&self.sidebar.wide.read_only())?;
        self.narrow = cx.read(&self.sidebar.narrow.read_only())?;
        let narrow = self.sidebar.is_narrow.get();
        if std::mem::replace(&mut self.arranged_narrow, narrow) != narrow {
            cx.request_layout();
        }
        Ok(())
    }
    fn child_visible(&self, key: &str) -> bool {
        match key {
            "page-list" => self.list_shown(),
            _ => !(self.sidebar.is_narrow.get() && self.narrow),
        }
    }
    fn reveal_child(
        &mut self,
        cx: &mut EventContext,
        key: &str,
    ) -> Result<ChildReveal, RuntimeError> {
        let shown = key == "page-list";
        if self.child_visible(key) {
            return Ok(ChildReveal::AlreadyVisible);
        }
        if self.sidebar.is_narrow.get() {
            self.narrow = shown;
            self.sidebar.narrow.set(shown)?;
        } else {
            self.wide = shown;
            self.sidebar.wide.set(shown)?;
        }
        cx.invalidate(Invalidation::Layout);
        Ok(ChildReveal::Changed)
    }
    fn measure(&self, _: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(
            space.width().unwrap_or(Sidebar::BREAK),
            space.height().unwrap_or(480.0),
        )?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        let narrow = size.width() < Sidebar::BREAK;
        if self.sidebar.is_narrow.replace(narrow) != narrow {
            // What is visible follows the width, which is only known here.
            cx.request_update();
        }
        let mut x = 0.0;
        for index in 0..cx.len() {
            let list = cx.measurement().key(index)? == "page-list";
            let width = if list && cx.len() > 1 {
                Sidebar::WIDTH.min(size.width())
            } else {
                (size.width() - x).max(0.0)
            };
            cx.place(index, Rect::new(x, 0.0, width, size.height())?)?;
            x += width;
        }
        Ok(())
    }
}

/// The mounted row of a page or category in the page list below `list`.
#[cfg(any(test, feature = "native"))]
pub(crate) fn list_row(
    ui: &Runtime,
    list: &WidgetId,
    key: &str,
) -> Result<Option<WidgetId>, RuntimeError> {
    let row = row_key(key);
    let mut pending = VecDeque::from([list.clone()]);
    while let Some(id) = pending.pop_front() {
        if ui.key(&id)? == row {
            return Ok(Some(id));
        }
        pending.extend(ui.children(&id)?);
    }
    Ok(None)
}

/// The catalogue as a hierarchy: categories with their pages. Its rows have
/// keys of their own, apart from those of the pages they name.
struct Pages(Choice);

/// What choosing a row that is chosen already does.
#[derive(Clone)]
struct Choice {
    /// The row of the page last shown, so following it is not mistaken for a
    /// choice.
    shown: Rc<RefCell<String>>,
    sidebar: Sidebar,
}
impl Choice {
    /// Choosing the page shown opens nothing, but it is chosen: a narrow
    /// window goes back to it.
    fn again(&self, cx: &mut EventContext, row: &str) -> Result<(), RuntimeError> {
        if *self.shown.borrow() != row {
            return Ok(());
        }
        let sidebar = self.sidebar.clone();
        cx.defer(move |_| sidebar.chosen()).map(|_| ())
    }
}

/// A row's title. It leaves every event to the list.
struct PageRow {
    children: Vec<Element>,
    row: String,
    list: Choice,
}
impl Component for PageRow {
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.children)
    }
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        if event.kind() == PointerKind::Press(PointerButton::Primary) {
            self.list.again(cx, &self.row)?;
        }
        Ok(InputOutcome::Ignored)
    }
}

fn row_key(key: &str) -> String {
    format!("list-{key}")
}
fn category(row: &str) -> Option<&'static Category> {
    let key = row.strip_prefix("list-")?;
    CATEGORIES.iter().find(|category| category.key == key)
}
fn entry(row: &str) -> Option<(&'static Category, &'static Entry)> {
    let key = row.strip_prefix("list-")?;
    CATEGORIES.iter().find_map(|category| {
        let entry = category.pages.iter().find(|entry| entry.key == key)?;
        Some((category, entry))
    })
}
impl TreeItems for Pages {
    fn roots(&self) -> Vec<String> {
        CATEGORIES
            .iter()
            .map(|category| row_key(category.key))
            .collect()
    }
    fn children(&self, key: &str) -> Vec<String> {
        category(key)
            .map(|category| category.pages)
            .unwrap_or_default()
            .iter()
            .map(|entry| row_key(entry.key))
            .collect()
    }
    fn build(&self, key: &str) -> Option<RowItem> {
        let title = match entry(key) {
            Some((_, entry)) => entry.title,
            None => category(key)?.title,
        };
        let title = Label::new(title).overflow(TextOverflow::Ellipsis);
        Some(
            PageRow {
                children: vec![title.key("title")],
                row: key.to_owned(),
                list: self.0.clone(),
            }
            .into(),
        )
    }
    // A page is found by its title and by the components it shows.
    fn text(&self, key: &str) -> Option<String> {
        entry(key).map(|(_, entry)| format!("{} {}", entry.title, entry.components))
    }
}

/// The page list's state, which follows the page shown however it was opened.
#[derive(Clone)]
pub(crate) struct PageList {
    tree: TreeController,
    selection: ListSelection,
    choice: Choice,
}
impl PageList {
    pub(crate) fn new(ui: &Runtime, sidebar: &Sidebar) -> Result<Self, RuntimeError> {
        let selection = ListSelection::new(ui, SelectionMode::Single);
        let choice = Choice {
            shown: Rc::default(),
            sidebar: sidebar.clone(),
        };
        let pages = TreeSource::new(Pages(choice.clone()));
        Ok(Self {
            tree: TreeController::new(ui, selection.clone(), pages)?,
            selection,
            choice,
        })
    }
    /// Marks `page`, opening its category.
    pub(crate) fn follow(&self, category: &str, page: &str) -> Result<(), RuntimeError> {
        let row = row_key(page);
        self.choice.shown.borrow_mut().clone_from(&row);
        self.tree.set_expanded(&row_key(category), true)?;
        self.selection.set_active(Some(row.clone()))?;
        self.tree.reveal(row).map(|_| ())
    }
    /// The list and the field that filters it.
    pub(crate) fn element(
        &self,
        ui: &Runtime,
        places: &GalleryHistory,
        status: &Signal<String>,
    ) -> Result<Element, GalleryError> {
        let query = ui.signal(String::new());
        let (list, go, said) = (self.clone(), places.clone(), status.clone());
        let tree = Tree::new(&self.tree, 28.0)?.on_selection_change(move |cx, change| {
            let Some(key) = change.active.clone() else {
                return Ok(());
            };
            if change.origin != ChangeOrigin::User || *list.choice.shown.borrow() == key {
                return Ok(());
            }
            let Some((category, entry)) = entry(&key) else {
                // A category has no page of its own; choosing it opens it.
                list.tree.set_expanded(&key, true)?;
                return Ok(());
            };
            let (go, said) = (go.clone(), said.clone());
            cx.defer(move |ui| {
                go.go_to(ui, category.key, entry.key)?;
                said.set(format!("Opened {}.", entry.title))
            })
            .map(|_| ())
        });
        let choice = self.choice.clone();
        let tree = tree.on_activate(move |cx, row| choice.again(cx, row));
        let tree = tree.key("page-tree").with_label("Pages");
        let filter = CollectionFilter::with_query(&query, self.tree.clone(), tree)
            .matcher(FilterMatcher::new(|query, text| {
                let text = text.to_lowercase();
                query
                    .to_lowercase()
                    .split_whitespace()
                    .all(|word| text.contains(word))
            }))
            .name("Find a component")
            .placeholder("Find a component…");
        let list = Container::new(filter.key("page-filter"))
            .padding(MetricRole::ItemGap)
            .background_role(ColorRole::SurfaceContainer)
            .key("page-list")
            // The list names pages, which the search already offers.
            .with_searchable(false);
        Ok(list)
    }
}

/// The top of every page: what it is for, what to try first and
/// where to go next.
pub(crate) fn header(entry: &'static Entry, places: &GalleryHistory) -> Element {
    let mut rows = Vec::new();
    let mut title_items = vec![
        Label::new(entry.title)
            .style(TextStyle::Heading)
            .key("page-title"),
    ];
    if crate::SUPPORTS_DETACH {
        let places_of = places.clone();
        let detach = Tooltip::new(
            Button::icon(
                Icon::OpenInNew,
                format!("Open {} in its own window, or bring it back", entry.title),
                move |cx| {
                    let places = places_of.clone();
                    cx.defer(move |ui| places.detach_or_return(ui, entry))
                        .map(|_| ())
                },
            )
            .frameless()
            .key("detach-page"),
            "Open in its own window, or bring it back",
        );
        title_items.push(detach.key("detach-page-tip"));
    }
    let components = Label::new(entry.components.replace(' ', "  ·  "))
        .style(TextStyle::MonospaceCaption)
        .color_role(ColorRole::Muted);
    rows.push(
        Wrap::new([
            Row::new(title_items).key("page-title-row"),
            Container::new(components.key("page-components"))
                .padding(MetricRole::ControlPaddingY)
                .key("page-components-row"),
        ])
        .key("page-titles"),
    );
    // What the page is for, with the related pages on the same line when
    // there is room, so that the first example starts high on the page.
    let links = crate::catalogue::related(entry.page);
    let related = (!links.is_empty()).then(|| {
        let see_also = Label::new("See also:")
            .color_role(ColorRole::Muted)
            .key("see-also");
        let links = links.iter().map(|&(title, target, part)| {
            let places = places.clone();
            Element::new(
                title,
                Link::new(title, move |cx| {
                    let places = places.clone();
                    cx.defer(move |ui| places.follow(ui, target, part))
                        .map(|_| ())
                }),
            )
        });
        Element::new(
            "related-examples",
            Wrap::new(std::iter::once(see_also).chain(links)),
        )
    });
    let purpose = label("page-purpose", entry.purpose);
    rows.push(
        Wrap::new(std::iter::once(purpose).chain(related))
            .gap(MetricRole::SectionGap)
            .key("page-lead"),
    );
    // A page that fills its window keeps the room for its content and says
    // what to try in its own header.
    if entry.page != Page::Live {
        rows.push(
            Container::new(
                Label::new(
                    RichText::new()
                        .icon(Icon::Tune)
                        .gap()
                        .text(format!("Try it: {}", entry.help)),
                )
                .color_role(ColorRole::OnInfoContainer)
                .key("page-introduction"),
            )
            .padding(MetricRole::ItemGap)
            .background_role(ColorRole::InfoContainer)
            .key("page-try"),
        );
    }
    Container::new(Column::new(rows).key("page-header-rows"))
        .padding(MetricRole::ContentMargin)
        .key("page-header")
}

/// A page's header above its content, which gets the height that is left.
pub(crate) struct ExamplePage {
    children: Vec<Element>,
}
impl ExamplePage {
    pub(crate) fn new(children: [Element; 2]) -> Self {
        Self {
            children: children.into(),
        }
    }
    fn heights(
        &self,
        cx: &MeasureContext<'_>,
        space: Constraints,
    ) -> Result<[Size; 2], RuntimeError> {
        let width = space.width();
        let header = cx.measure(0, Constraints::new(width, None)?)?;
        let least = cx.limits(1)?.minimum().height();
        let rest = space
            .height()
            .map(|height| (height - header.height()).max(least));
        let content = cx.measure(1, Constraints::new(width, rest)?)?;
        Ok([header, content])
    }
}
impl Component for ExamplePage {
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.children)
    }
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn clips_children(&self) -> bool {
        false
    }
    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
        let (header, content) = (cx.limits(0)?.minimum(), cx.limits(1)?.minimum());
        Ok(SizeLimits::at_least(Size::new(
            header.width().max(content.width()),
            header.height() + content.height(),
        )?))
    }
    fn measure(&self, cx: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        let [header, content] = self.heights(cx, space)?;
        Ok(Size::new(
            header.width().max(content.width()),
            header.height() + content.height(),
        )?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        let [header, _] = self.heights(cx.measurement(), Constraints::bounded(size))?;
        let top = header.height().min(size.height());
        cx.place(0, Rect::new(0.0, 0.0, size.width(), top)?)?;
        cx.place(1, Rect::new(0.0, top, size.width(), size.height() - top)?)
    }
}

/// The button that shows and hides the page list, and the commands beside it.
pub(crate) fn sidebar_button(
    sidebar: &Sidebar,
    ui: &mut Runtime,
    root: &Rc<RefCell<Option<WidgetId>>>,
) -> Result<Element, GalleryError> {
    let root = root.clone();
    let (toggled, opened) = (sidebar.clone(), sidebar.clone());
    let command = ui.register_command(
        "Show or hide the page list",
        CommandScope::Application,
        vec![KeyChord::primary('b')],
        move |_, _| toggled.toggle(),
    )?;
    let _find = ui.register_command(
        "Find a component",
        CommandScope::Application,
        vec![KeyChord::primary('k')],
        move |ui, _| {
            opened.open()?;
            ui.flush(ui.now())?;
            let root = root.borrow().clone().ok_or(RuntimeError::Unmounted)?;
            let list = ui
                .find_descendant(&root, "page-filter")?
                .ok_or(RuntimeError::Unmounted)?;
            let field = ui
                .find_descendant(&list, "filter")?
                .ok_or(RuntimeError::Unmounted)?;
            ui.focus(&field)
        },
    )?;
    let button = Button::command_icon(ui, &command, Icon::MoreVertical, |_, _| Ok(()))?.frameless();
    Ok(Tooltip::command(ui, button.key("toggle-pages"), &command)?.key("toggle-pages-tip"))
}
