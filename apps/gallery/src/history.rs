//! The gallery's navigation history. A place is a category and page pair;
//! choosing a page is a visit, and back, forward and the history list reveal a
//! place again without recording it.
use crate::catalogue::Entry;
use crate::shell::{PageList, PageStack, Sidebar};
use pert_ui::ChildReveal;
use pert_ui::prelude::*;
use pert_ui::windowing::NativeWindowOptions;
use std::{cell::RefCell, collections::HashMap, rc::Rc};

/// A place in the gallery: a category key and a page key.
pub(crate) type Place = (String, String);

/// The gallery's history and where its pages are. Clones share it.
#[derive(Clone)]
pub(crate) struct GalleryHistory(Rc<Inner>);

struct Inner {
    /// The page list, which marks the page shown.
    list: PageList,
    /// Goes out of the way of a page that is shown in a narrow window.
    sidebar: Sidebar,
    history: NavigationHistory<Place>,
    /// Titles of categories and pages by key; page keys are unique across
    /// the gallery and category keys end in `-category`.
    titles: RefCell<HashMap<String, String>>,
    /// Page keys registered since the last category, in order.
    pending: RefCell<Vec<String>>,
    /// Each category's first page, in category order.
    first: RefCell<Vec<(String, String)>>,
    /// The category shown.
    category: RefCell<String>,
    /// The page each category shows.
    shown: RefCell<HashMap<String, String>>,
    /// The stacks, resolved after mount.
    strips: RefCell<Option<Strips>>,
    /// What a page does each time it is shown, by page key.
    on_shown: RefCell<HashMap<String, ShownHook>>,
    /// Whether a hook is queued to run once the selection has settled.
    hook_queued: std::cell::Cell<bool>,
}

/// Work a page does when it is shown, such as reading the runtime's state.
type ShownHook = Rc<dyn Fn(&Runtime) -> Result<(), RuntimeError>>;

struct Strips {
    top: WidgetId,
    pages: HashMap<String, WidgetId>,
}

impl GalleryHistory {
    pub(crate) fn new(
        ui: &Runtime,
        list: PageList,
        sidebar: &Sidebar,
    ) -> Result<Self, RuntimeError> {
        Ok(Self(Rc::new(Inner {
            list,
            sidebar: sidebar.clone(),
            history: NavigationHistory::new(ui)?,
            titles: RefCell::default(),
            pending: RefCell::default(),
            first: RefCell::default(),
            category: RefCell::default(),
            shown: RefCell::default(),
            strips: RefCell::default(),
            on_shown: RefCell::default(),
            hook_queued: std::cell::Cell::new(false),
        })))
    }

    pub(crate) fn history(&self) -> NavigationHistory<Place> {
        self.0.history.clone()
    }

    /// Runs `hook` each time the page keyed `page` is shown, after the event
    /// that showed it. Opening a page in another category selects that
    /// category before the page, so the hook waits until both have settled
    /// and runs for the page shown then, once.
    pub(crate) fn on_shown(
        &self,
        page: &str,
        hook: impl Fn(&Runtime) -> Result<(), RuntimeError> + 'static,
    ) {
        self.0
            .on_shown
            .borrow_mut()
            .insert(page.to_owned(), Rc::new(hook));
    }

    /// Queues the hook of the page shown once the current event is over.
    fn shown_hook(&self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        if self.0.hook_queued.replace(true) {
            return Ok(());
        }
        let history = self.clone();
        cx.defer(move |ui| {
            history.0.hook_queued.set(false);
            let page = {
                let category = history.0.category.borrow();
                history.0.shown.borrow().get(&*category).cloned()
            };
            let hook = page.and_then(|page| history.0.on_shown.borrow().get(&page).cloned());
            hook.map_or(Ok(()), |hook| hook(ui))
        })
        .map(|_| ())
    }

    /// A page whose title the history labels its visits with.
    pub(crate) fn page(&self, key: &str, title: &str, content: Element) -> Tab {
        self.0
            .titles
            .borrow_mut()
            .insert(key.to_owned(), title.to_owned());
        self.0.pending.borrow_mut().push(key.to_owned());
        Tab::new(key, title, content)
    }

    /// A category: a view holding the stack of the pages registered through
    /// [`Self::page`] since the last category.
    pub(crate) fn category(
        &self,
        key: &str,
        title: &str,
        pages: impl IntoIterator<Item = Tab>,
    ) -> Tab {
        let registered = std::mem::take(&mut *self.0.pending.borrow_mut());
        if let Some(first) = registered.first() {
            self.0
                .first
                .borrow_mut()
                .push((key.to_owned(), first.clone()));
            self.0
                .shown
                .borrow_mut()
                .insert(key.to_owned(), first.clone());
        }
        self.0
            .titles
            .borrow_mut()
            .insert(key.to_owned(), title.to_owned());
        let history = self.clone();
        let category = key.to_owned();
        let stack = PageStack::new(pages, move |cx, change| {
            history.page_selected(cx, &category, change)
        });
        Tab::new(key, title, Element::new("category-pages", stack)).fixed()
    }

    /// Follows a page change in `category`'s stack. Visits are recorded where
    /// they are asked for, so a change made any other way only moves the mark.
    fn page_selected(
        &self,
        cx: &mut EventContext,
        category: &str,
        change: &SelectionChange,
    ) -> Result<(), RuntimeError> {
        let Some(page) = change.selected.clone() else {
            return Ok(());
        };
        self.0
            .shown
            .borrow_mut()
            .insert(category.to_owned(), page.clone());
        if *self.0.category.borrow() == category {
            self.0.list.follow(category, &page)?;
            self.shown_hook(cx)?;
        }
        Ok(())
    }

    /// Follows a category change: the page shown is the one that category
    /// showed last.
    pub(crate) fn category_selected(
        &self,
        cx: &mut EventContext,
        change: &SelectionChange,
    ) -> Result<(), RuntimeError> {
        let Some(category) = change.selected.clone() else {
            return Ok(());
        };
        let page = self.0.shown.borrow().get(&category).cloned();
        self.0.category.borrow_mut().clone_from(&category);
        match page {
            Some(page) => {
                self.0.list.follow(&category, &page)?;
                self.shown_hook(cx)
            }
            None => Ok(()),
        }
    }

    /// Opens `entry`'s page in a window of its own, or brings it back from it.
    pub(crate) fn detach_or_return(
        &self,
        ui: &mut Runtime,
        entry: &'static Entry,
    ) -> Result<(), RuntimeError> {
        let page = self.page_view(ui, entry)?;
        let window = ui.window_of(&page)?;
        let _receipt = if window == ui.primary_window() {
            ui.request_detach(&page, NativeWindowOptions::new(entry.title)?)?
        } else {
            ui.request_redock(&window)?
        };
        Ok(())
    }

    /// The mounted view of `entry`'s page.
    fn page_view(&self, ui: &Runtime, entry: &Entry) -> Result<WidgetId, RuntimeError> {
        let (category, _) =
            crate::catalogue::destination(entry.page).ok_or(RuntimeError::Unmounted)?;
        let strip = self
            .0
            .strips
            .borrow()
            .as_ref()
            .and_then(|strips| strips.pages.get(category.key))
            .cloned()
            .ok_or(RuntimeError::Unmounted)?;
        ui.find(&strip, &[entry.key])?
            .ok_or(RuntimeError::Unmounted)
    }

    /// Records a visit to `place`, labelled "Category › Page".
    fn record(&self, place: &Place) -> Result<(), RuntimeError> {
        let label = self.label(place);
        self.0.history.visit(place.clone(), label).map(|_| ())
    }

    /// Where a component at the addressable key `path` sits, as
    /// "Category › Page", for a component on a gallery page; `None` for the
    /// menu bar, dialogs and other content outside the pages.
    pub(crate) fn location(&self, path: &[String]) -> Option<String> {
        let at = path
            .iter()
            .position(|segment| segment == "category-pages")?;
        let category = path.get(at.checked_sub(1)?)?;
        let page = path.get(at + 1)?;
        Some(self.label(&(category.clone(), page.clone())))
    }

    fn label(&self, (category, page): &Place) -> String {
        let titles = self.0.titles.borrow();
        let title = |key: &String| titles.get(key).cloned().unwrap_or_else(|| key.clone());
        format!("{} › {}", title(category), title(page))
    }

    /// Resolves the stacks after mount and records the first place shown, so
    /// the first page change has somewhere to go back to.
    pub(crate) fn start(&self, ui: &Runtime, root: &WidgetId) -> Result<(), crate::GalleryError> {
        let top = crate::gallery::gallery_tabs(ui, root)?;
        let mut pages = HashMap::new();
        for (category, _) in self.0.first.borrow().iter() {
            // A page's own content may reuse a key; the address names the
            // category's strip exactly.
            let strip = crate::gallery::find_at(ui, &top, &[category.as_str(), "category-pages"])?;
            pages.insert(category.clone(), strip);
        }
        *self.0.strips.borrow_mut() = Some(Strips { top, pages });
        let first = self.0.first.borrow().first().cloned();
        if let Some(place) = first {
            self.0.category.borrow_mut().clone_from(&place.0);
            self.0.list.follow(&place.0, &place.1)?;
            self.record(&place)?;
        }
        Ok(())
    }

    /// Shows `place`: its category, then its page, each revealed by key
    /// in its stack, with the page list out of their way. A refusal is an error
    /// naming what could not be opened.
    pub(crate) fn show(
        &self,
        ui: &mut Runtime,
        (category, page): &Place,
    ) -> Result<(), RuntimeError> {
        let (top, strip) = {
            let strips = self.0.strips.borrow();
            let strips = strips.as_ref().ok_or(RuntimeError::Unmounted)?;
            let strip = strips
                .pages
                .get(category)
                .cloned()
                .ok_or(RuntimeError::Unmounted)?;
            (strips.top.clone(), strip)
        };
        self.0.sidebar.chosen()?;
        for (container, key) in [(&top, category.as_str()), (&strip, page.as_str())] {
            match ui.reveal_child(container, key)? {
                ChildReveal::AlreadyVisible | ChildReveal::Changed => {}
                refusal => {
                    return Err(ApplicationError::from(format!(
                        "Could not open {key}: {refusal:?}"
                    ))
                    .into());
                }
            }
        }
        Ok(())
    }

    /// Shows `place` from an event phase, after the event, and reports it in
    /// the status bar. The operation runs after the list the entry was chosen
    /// from has closed.
    pub(crate) fn restore_later(
        &self,
        cx: &mut EventContext,
        entry: &HistoryEntry<Place>,
        status: &Signal<String>,
    ) -> Result<(), RuntimeError> {
        let (history, place, status) = (self.clone(), entry.value().clone(), status.clone());
        let label = entry.label().to_owned();
        cx.defer(move |ui| {
            history.show(ui, &place)?;
            status.set(format!("Returned to {label}."))
        })
        .map(|_| ())
    }

    /// Goes back or forward and shows the entry, for a command action.
    pub(crate) fn step(
        &self,
        ui: &mut Runtime,
        back: bool,
        status: &Signal<String>,
    ) -> Result<(), RuntimeError> {
        let entry = if back {
            self.0.history.back()?
        } else {
            self.0.history.forward()?
        };
        let Some(entry) = entry else {
            return Ok(());
        };
        self.show(ui, entry.value())?;
        status.set(format!("Returned to {}.", entry.label()))
    }

    /// Follows a catalogue link, revealing a named control when the destination is a section.
    pub(crate) fn follow(
        &self,
        ui: &mut Runtime,
        page: crate::catalogue::Page,
        part: Option<&str>,
    ) -> Result<(), RuntimeError> {
        let (category, entry) = crate::catalogue::destination(page)
            .ok_or_else(|| ApplicationError::from("Unregistered gallery page".to_owned()))?;
        self.show(ui, &(category.key.to_owned(), entry.key.to_owned()))?;
        if let Some(key) = part {
            let owner = self.page_view(ui, entry)?;
            let target = ui
                .find_descendant(&owner, key)?
                .ok_or(RuntimeError::Unmounted)?;
            let outcome = ui.reveal_and_focus(&target)?;
            if !outcome.is_revealed() {
                return Err(
                    ApplicationError::from(format!("Could not reveal {key}: {outcome:?}")).into(),
                );
            }
        }
        self.record(&(category.key.to_owned(), entry.key.to_owned()))
    }

    /// Opens a "Go to" destination and records it as a visit.
    pub(crate) fn go_to(
        &self,
        ui: &mut Runtime,
        category: &str,
        page: &str,
    ) -> Result<(), RuntimeError> {
        let place = (category.to_owned(), page.to_owned());
        self.show(ui, &place)?;
        self.record(&place)
    }
}
