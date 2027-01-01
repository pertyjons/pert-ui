//! The gallery: its menu bar, page list, pages and status bar, and the small
//! helpers the pages in `crate::pages` share.
use crate::GalleryError;
use crate::brand::BrandMark;
pub(crate) use crate::card::{aside_title, frame, intro, page, panel, section, stage, wide_page};
use crate::catalogue::{self, CATEGORIES, Entry, Page};
use crate::history::GalleryHistory;
use crate::pages::{
    chips::chips_and_choices,
    controls::{
        adaptive_form, colors, controls, field_status, input, parameter_families, progress,
        toolbar_page, typography,
    },
    data::{collections, drag_and_drop, file_browser, images, vector_shapes, virtual_list},
    layout::{
        NavigationTargets, layout, manipulation, navigation, region_layouts, scrolling, sections,
        splits, state, tool_windows, transforms,
    },
    properties::property_grid,
    surfaces::{floating_windows, menu_bar, transient_surfaces},
    text::{fonts_and_icons, number_inputs, text_editing, text_rendering_page},
    tools::{debug_overlay, profiling, themes, workspace_page},
};
use crate::search::{SearchTargets, search_items, search_picker};
use crate::shell::{self, ExamplePage, Frame, PageList, PageStack, Sidebar};
use pert_ui::commands::*;
use pert_ui::prelude::*;
use pert_ui::windowing::*;
use pert_ui::{
    DebugOverlay, Density, FontId, MotionPreference, ParameterId, ParameterSpec, TextRenderingMode,
    TextSource, ThemeMode, UiStrings, UiZoom,
};
use std::{cell::RefCell, collections::HashMap, rc::Rc};

/// The gallery's stack of categories, found once by its key below the root.
///
/// The frame around it (the page list, the dialogs, the palette, the search
/// and the history buttons) is the gallery's own composition and gains wrappers as
/// features are added, so it is not spelled out as an address; the key is
/// unique, and [`Runtime::find_descendant`] fails rather than guessing if it
/// ever repeats. Everything below it is found by its exact address.
pub(crate) fn gallery_tabs(ui: &Runtime, root: &WidgetId) -> Result<WidgetId, GalleryError> {
    ui.find_descendant(root, "gallery-tabs")?.ok_or_else(|| {
        ApplicationError::from("the gallery's category stack is not mounted".to_owned()).into()
    })
}

/// The address, below the category stack, of `path` inside the page `page` of
/// `category`: the category, its stack of pages, the page and the page frame
/// [`page`] builds. Pages reuse keys such as `help`, so only a
/// full address names one component.
pub(crate) fn page_address<'a>(category: &'a str, page: &'a str, path: &[&'a str]) -> Vec<&'a str> {
    let mut address = vec![category, "category-pages", page, "page", "sections"];
    address.extend_from_slice(path);
    address
}

/// The component at `address` below `from`, through
/// [`Runtime::find`]. A missing component is an application error
/// naming the address: the gallery's commands and links need these
/// components, and a composition change that moved one must fail at mount
/// rather than leave them doing nothing.
pub(crate) fn find_at(
    ui: &Runtime,
    from: &WidgetId,
    address: &[&str],
) -> Result<WidgetId, GalleryError> {
    ui.find(from, address)?.ok_or_else(|| {
        ApplicationError::from(format!(
            "the gallery has nothing at `{}`",
            address.join(" › ")
        ))
        .into()
    })
}

/// Finds a view of the State & tabs page's detach section; the detach
/// commands act on it.
fn view_of(ui: &Runtime, root: &WidgetId, key: &str) -> Result<WidgetId, GalleryError> {
    let top = gallery_tabs(ui, root)?;
    find_at(
        ui,
        &top,
        &page_address("layout-nav", "state", &["detach-view", "content", key]),
    )
}

pub(super) struct Gallery {
    inline_id: ParameterId,
    strip_ids: [ParameterId; 3],
    id: ParameterId,
    property_id: ParameterId,
    sun_id: ParameterId,
    spec: ParameterSpec<f32>,
    /// Optional font registered as the alternate face on the Fonts & icons page.
    alternate_font: Option<pert_ui::FontData>,
    /// The live pages' producer thread, which the host joins after `App::run`.
    producer: crate::live::ProducerHandle,
}
impl Gallery {
    pub(super) fn new() -> Result<Self, Box<dyn std::error::Error>> {
        #[cfg(feature = "noto")]
        let alternate_font = Some(pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO));
        #[cfg(not(feature = "noto"))]
        let alternate_font = None;
        Ok(Self {
            inline_id: ParameterId::new(2, 2, "inline-glide")?,
            strip_ids: [
                ParameterId::new(2, 3, "pan")?,
                ParameterId::new(2, 4, "send")?,
                ParameterId::new(2, 5, "level")?,
            ],
            id: ParameterId::new(2, 1, "amount")?,
            property_id: ParameterId::new(2, 6, "property-level")?,
            sun_id: ParameterId::new(2, 7, "sun-position")?,
            spec: ParameterSpec::new("Amount", -100.0, 100.0, 0.0)?,
            alternate_font,
            producer: crate::live::ProducerHandle::default(),
        })
    }
    pub(super) fn with_alternate_font(mut self, font: pert_ui::FontData) -> Self {
        self.alternate_font = Some(font);
        self
    }
    /// The handle through which the host joins the live producer thread once
    /// its event loop has returned; the thread exists after [`Self::mount`].
    pub(super) fn producer(&self) -> crate::live::ProducerHandle {
        self.producer.clone()
    }
    #[cfg(feature = "native")]
    pub(super) fn mount(self, ui: &mut Runtime) -> Result<WidgetId, GalleryError> {
        self.mount_for_host(ui, true)
    }

    pub(super) fn mount_for_host(
        self,
        ui: &mut Runtime,
        can_detach: bool,
    ) -> Result<WidgetId, GalleryError> {
        ui.set_profiling(true)?;
        let status = ui.signal("Toggle the page list at the top left.".to_owned());
        let detach = DetachDemo::new(ui, &status, can_detach)?;
        // Selecting a tab by key needs the runtime, which a command action has.
        let navigation_targets = NavigationTargets::default();
        let select_targets = navigation_targets.clone();
        let select_status = status.clone();
        let select_by_key = ui.register_command(
            "Select the General tab of the navigation demo",
            CommandScope::Application,
            Vec::new(),
            move |ui, _| {
                let strip = select_targets.get(NavigationTargets::STRIP)?;
                let outcome = ui.reveal_child(&strip, "general")?;
                select_status.set(format!("Select General by key: {outcome:?}"))
            },
        )?;
        // The command palette lists every registered command. The gallery binds
        // its own shortcut to a command that opens it, and registers one
        // "Go to" command per page, so searching the palette jumps across pages.
        let palette = CommandPaletteController::new(ui);
        let opener = palette.clone();
        let palette_command = ui.register_command(
            "Show all commands",
            CommandScope::Application,
            vec![KeyChord::primary('p').shifted()],
            move |ui, context| opener.open(ui, context),
        )?;
        // The gallery's history: the user's page changes and the Go to
        // commands are visits, and back, forward and the history list in the
        // menu bar show a place again without recording it.
        let sidebar = Sidebar::new(ui);
        let list = PageList::new(ui, &sidebar)?;
        let places = GalleryHistory::new(ui, list.clone(), &sidebar)?;
        let destinations = register_destinations(ui, &places, &status)?;
        // The search lists the gallery's content and commands in one picker,
        // each row labelled by kind; typing filters it.
        let search = QuickPickController::new(ui);
        let search_targets = SearchTargets::default();
        let search_command = register_search(ui, &search, &search_targets, &places, destinations)?;
        for (name, chord, back) in [
            ("Go back", KeyChord::navigate_back(), true),
            ("Go forward", KeyChord::navigate_forward(), false),
        ] {
            let (step_places, step_status) = (places.clone(), status.clone());
            ui.register_command(
                name,
                CommandScope::Application,
                vec![chord],
                move |ui, _| step_places.step(ui, back, &step_status),
            )?;
        }

        let (workload, producer) =
            crate::live::Workload::with_thread(ui, false, self.producer.clone())?;
        // The producer thread stays parked until a live page's Run toggle is on,
        // and ends when the host joins it or the runtime closes the bridges.
        workload
            .spawn(producer, None)
            .map_err(ApplicationError::new)?;
        let desk = crate::pages::tools::desk::ThemeDesk::new(ui, &status)?;
        let alternate_font = self
            .alternate_font
            .clone()
            .map(|data| ui.fonts().register(data))
            .transpose()?;
        let parts = PageParts {
            status: status.clone(),
            places: places.clone(),
            detach,
            navigation_targets,
            select_by_key,
            workload,
            desk,
            alternate_font,
            can_detach,
        };
        let mut categories = Vec::new();
        for category in CATEGORIES {
            let mut pages = Vec::new();
            for entry in category.pages {
                let content = self.content(ui, entry.page, &parts)?;
                let header = shell::header(entry, &places, can_detach);
                let children = [header, content.with_grow(1)];
                let body = Element::new("example-page", ExamplePage::new(children)).structural();
                let mut tab = places.page(entry.key, entry.title, body);
                if entry.page == Page::Live {
                    tab = tab.fixed();
                }
                pages.push(tab);
            }
            categories.push(places.category(category.key, category.title, pages));
        }
        let top_places = places.clone();
        let pages = PageStack::new(categories, move |cx, change| {
            top_places.category_selected(cx, change)
        });
        // The gallery's own menu bar holds the appearance settings and the
        // project information, with the pert-ui mark leading its title row;
        // zoom lives at the right end of the status bar.
        let about = DialogController::new(ui);
        let mark = Tooltip::new(
            Element::new("brand-mark", BrandMark::new(ui, about.clone())?),
            "About pert-ui",
        );
        let mounted_root = Rc::new(RefCell::new(None::<WidgetId>));
        let toggle_list = shell::sidebar_button(&sidebar, ui, &mounted_root)?;
        let lead = Row::new([toggle_list, Element::new("brand", mark)]).key("lead");
        let shortcuts = DialogController::new(ui);
        let guide = DialogController::new(ui);
        let menu = gallery_menu(
            ui,
            &about,
            &shortcuts,
            &guide,
            &palette_command,
            &search_command,
        )?;
        let footer = Toolbar::new(
            ui,
            [
                ToolGroup::new(
                    "status-text",
                    [Element::new("status", Label::new(status.read_only()))],
                )
                .collapse_first(),
                ToolGroup::spacer("status-spacer"),
                ToolGroup::new("zoom", zoom_controls(ui)?).essential(),
            ],
        )?;
        let body = RegionLayout::new()
            .fixed()
            .center(Element::new("gallery-tabs", pages))
            .bottom(Element::new("status-area", footer));
        let pages = list.element(ui, &places, &status)?;
        // Structural, so saved workspace paths stay as they were before the
        // page list existed.
        let body = Frame::new(
            &sidebar,
            pages,
            Element::new("gallery-regions", body).structural(),
        )
        .key("gallery-frame");
        // The mouse's back and forward buttons move through the history
        // anywhere over the body that does not use them itself.
        let (side_places, side_status) = (places.clone(), status.clone());
        let body = Element::new(
            "gallery-body",
            HistoryButtons::new(places.history(), body.structural(), move |cx, entry| {
                side_places.restore_later(cx, entry, &side_status)
            }),
        );
        // Each dialog anchors on the whole body, so it has the window to open in.
        let body = info_dialog(guide, body, "guide", "Using the gallery", GUIDE)?;
        let body = info_dialog(
            shortcuts,
            body,
            "shortcuts",
            "Keyboard shortcuts",
            SHORTCUTS,
        )?;
        let body = info_dialog(about, body, "about", "About pert-ui", &about_text())?;
        let body = Element::new("command-palette", CommandPalette::new(palette, body));
        let (back_places, back_status) = (places.clone(), status.clone());
        let navigator = HistoryNavigator::new(ui, places.history(), move |cx, entry| {
            back_places.restore_later(cx, entry, &back_status)
        })?
        .name("Gallery history");
        let body = search_picker(search, search_targets, body);
        let root = ui.mount_tree(Element::new(
            "gallery",
            MenuBar::new(ui, menu)?
                .leading(lead)
                .trailing(Element::new("gallery-history", navigator))
                .content(body),
        ))?;
        *mounted_root.borrow_mut() = Some(root.clone());
        ui.flush(std::time::Duration::ZERO)?;
        parts.detach.resolve(ui, &root)?;
        parts.navigation_targets.resolve(ui, &root)?;
        places.start(ui, &root)?;
        // Revealing focus before the native viewport exists can scroll past the intro.
        if ui.viewport().width() > 0. && ui.viewport().height() > 0. {
            ui.focus_next(FocusDirection::Forward)?;
        }
        Ok(root)
    }

    /// What `page_shown` shows below its header.
    fn content(
        &self,
        ui: &mut Runtime,
        page_shown: Page,
        parts: &PageParts,
    ) -> Result<Element, GalleryError> {
        let PageParts {
            status,
            places,
            detach,
            navigation_targets,
            select_by_key,
            workload,
            desk,
            alternate_font,
            can_detach,
        } = parts;
        Ok(match page_shown {
            Page::Welcome => crate::pages::start::welcome(ui, places)?,
            Page::Compose => crate::pages::start::compose(ui)?,
            Page::Remember => crate::pages::start::remember(ui)?,
            Page::Build => crate::pages::start::build(ui)?,
            Page::Layout => layout(ui, status)?,
            Page::Splits => splits(ui)?,
            Page::Shells => region_layouts(ui)?,
            Page::Scroll => scrolling(ui, status)?,
            Page::Sections => sections(ui)?,
            Page::Transforms => transforms(ui)?,
            Page::Manipulation => manipulation(ui)?,
            Page::State => state(
                ui,
                [&detach.detach_command, &detach.guarded_command],
                detach.receipt.read_only(),
                detach.note.read_only(),
                *can_detach,
            )?,
            Page::Navigation => navigation(ui, navigation_targets, select_by_key, *can_detach)?,
            Page::Breadcrumbs => page([crate::pages::chips::breadcrumb_section(ui, status)?]),
            Page::Keyboard => crate::pages::controls::keyboard(),
            Page::Buttons => crate::pages::controls::buttons(ui, status)?,
            Page::Controls => controls(ui)?,
            Page::Chips => chips_and_choices(ui, status)?,
            Page::Editing => text_editing(ui)?,
            Page::Documents => crate::pages::text::documents(ui)?,
            Page::Numbers => number_inputs(ui)?,
            Page::Input => input(ui, self.id.clone(), self.spec.clone(), status)?,
            Page::Families => parameter_families(ui, status)?,
            Page::Fields => field_status(ui)?,
            Page::Forms => adaptive_form(ui)?,
            Page::SignIn => page([crate::pages::text::sign_in_example(ui)?]),
            Page::Properties => property_grid(ui, self.property_id.clone())?,
            Page::Colors => colors(ui)?,
            Page::Toolbar => toolbar_page(ui, self.inline_id.clone(), self.strip_ids.clone())?,
            Page::Matrix => crate::pages::matrix::control_matrix(ui)?,
            Page::Menus => menu_bar(ui)?,
            Page::Popups => crate::pages::controls::popups(ui)?,
            Page::Surfaces => transient_surfaces(ui)?,
            Page::Windows => floating_windows(ui, desk, *can_detach)?,
            Page::ToolWindows => tool_windows(ui, *can_detach)?,
            Page::Progress => progress(ui)?,
            Page::Collections => collections(ui)?,
            Page::Tracker => crate::pages::tracker::pattern(ui)?,
            Page::Files => file_browser(ui)?,
            Page::FileDialog => page([crate::pages::data::files::file_dialog(ui)?]),
            Page::Dragdrop => drag_and_drop(ui)?,
            Page::Virtual => virtual_list(ui)?,
            Page::Text => typography(ui)?,
            Page::Fonts => fonts_and_icons(ui, alternate_font.clone())?,
            Page::Theme => themes()?,
            Page::SurfaceEditor => {
                wide_page([crate::pages::tools::gradient_editor::editor(ui, desk)?])
            }
            Page::Presets => wide_page([
                desk.toolbar(ui)?,
                crate::pages::tools::theme_studio::studio(desk)?,
                crate::pages::tools::palette_seeds(ui, desk)?,
            ]),
            Page::PaletteEditor => crate::pages::tools::appearance::palette(ui, desk)?,
            Page::MetricEditor => crate::pages::tools::appearance::metrics(ui, desk)?,
            Page::TypeEditor => {
                crate::pages::tools::appearance::typography(ui, status, alternate_font.clone())?
            }
            Page::Images => images(ui)?,
            Page::Shapes => vector_shapes()?,
            Page::ShadowEditor => crate::pages::shadow_editor::shadow_editor(ui)?,
            Page::Gradients => crate::pages::gradients::gradients(ui, self.sun_id.clone(), desk)?,
            Page::Meters => workload.widgets_element(ui)?,
            Page::Pixels => crate::pages::animation::pixels(ui)?,
            Page::Vectors => crate::pages::animation::vectors(ui)?,
            Page::Scrollers => crate::pages::animation::scrollers(ui)?,
            Page::Particles => crate::pages::animation::particles(ui)?,
            Page::Workspace => workspace_page(ui, places, *can_detach)?,
            Page::Profiling => profiling(ui, places),
            Page::Overlay => debug_overlay(ui)?,
            Page::Live => Container::new(workload.element()?)
                .padding(MetricRole::ContentMargin)
                .key("live-margin")
                .structural(),
            Page::TextRendering => text_rendering_page(ui)?,
        })
    }
}

/// What the pages share besides the runtime.
struct PageParts {
    status: Signal<String>,
    places: GalleryHistory,
    detach: DetachDemo,
    navigation_targets: NavigationTargets,
    select_by_key: CommandId,
    workload: crate::live::Workload,
    desk: crate::pages::tools::desk::ThemeDesk,
    alternate_font: Option<FontId>,
    can_detach: bool,
}

/// The commands that detach views of the State & tabs page, and what came of
/// the latest one. Detaching is not limited to tabs: any mounted view can move
/// to its own native window. A command needs the view's identity, which exists
/// after mount.
struct DetachDemo {
    retained: Rc<RefCell<Option<WidgetId>>>,
    /// Its description forbids it a window of its own.
    guarded: Rc<RefCell<Option<WidgetId>>>,
    receipt: Signal<Option<PresentationReceipt>>,
    note: Signal<String>,
    detach_command: CommandId,
    guarded_command: CommandId,
}
impl DetachDemo {
    fn new(
        ui: &mut Runtime,
        status: &Signal<String>,
        can_detach: bool,
    ) -> Result<Self, RuntimeError> {
        let receipt = ui.signal(None::<PresentationReceipt>);
        let note = ui.signal(
            if can_detach {
                "Choose a view to open in a separate window."
            } else {
                "Detaching views into separate OS windows is available in the desktop app."
            }
            .to_owned(),
        );
        // A refusal produces no receipt. Replace the previous window result
        // locally as well as reporting it in the gallery status bar.
        let report = {
            let (receipt, note, footer) = (receipt.clone(), note.clone(), status.clone());
            move |message: String| {
                receipt.set(None)?;
                note.set(message.clone())?;
                footer.set(message)
            }
        };
        let retained = Rc::new(RefCell::new(None::<WidgetId>));
        let guarded = Rc::new(RefCell::new(None::<WidgetId>));
        let command_view = retained.clone();
        let command_receipt = receipt.clone();
        let command_status = report.clone();
        let detach_command = ui.register_command(
            "Open the retained view in its own window",
            CommandScope::Application,
            vec![KeyChord::primary('d')],
            move |ui, _| {
                let Some(view) = command_view.borrow().clone() else {
                    return command_status("The view to detach is not mounted yet.".to_owned());
                };
                if ui.window_of(&view)? != ui.primary_window() {
                    return command_status("That view already has its own window.".to_owned());
                }
                let receipt =
                    ui.request_detach(&view, NativeWindowOptions::new("Detached view")?)?;
                command_receipt.set(Some(receipt))
            },
        )?;
        // The same request refuses a view whose description forbids its own window.
        let guarded_target = guarded.clone();
        let guarded_status = report;
        let guarded_command = ui.register_command(
            "Try to open the protected view in its own window",
            CommandScope::Application,
            Vec::new(),
            move |ui, _| {
                let Some(view) = guarded_target.borrow().clone() else {
                    return guarded_status("The protected view is not mounted yet.".to_owned());
                };
                let result = ui.request_detach(&view, NativeWindowOptions::new("Protected")?);
                guarded_status(match result {
                    Ok(_) => "The protected view was detached after all.".to_owned(),
                    Err(error) => format!("Detach refused: {error}"),
                })
            },
        )?;
        for command in [&detach_command, &guarded_command] {
            ui.command_enabled(command, move |_, _| Ok(can_detach))?;
        }
        Ok(Self {
            retained,
            guarded,
            receipt,
            note,
            detach_command,
            guarded_command,
        })
    }

    /// Finds the views once the gallery is mounted.
    fn resolve(&self, ui: &Runtime, root: &WidgetId) -> Result<(), GalleryError> {
        *self.retained.borrow_mut() = Some(view_of(ui, root, "detachable-view")?);
        *self.guarded.borrow_mut() = Some(view_of(ui, root, "guarded-view")?);
        Ok(())
    }
}

/// Registers one "Go to" command per page and returns each one's category title
/// and page. The gallery keeps its commands for its whole run.
fn register_destinations(
    ui: &mut Runtime,
    places: &GalleryHistory,
    status: &Signal<String>,
) -> Result<HashMap<CommandId, (&'static str, &'static Entry)>, RuntimeError> {
    let mut destinations = HashMap::new();
    for (category, entry) in catalogue::pages() {
        let (page, title) = (entry.key, entry.title);
        let (go_places, go_status) = (places.clone(), status.clone());
        let command = ui.register_command(
            format!("Go to: {title}"),
            CommandScope::Application,
            Vec::new(),
            move |ui, _| {
                go_places.go_to(ui, category.key, page)?;
                go_status.set(format!("Opened {title}."))
            },
        )?;
        destinations.insert(command, (category.title, entry));
    }
    Ok(destinations)
}

/// Registers the command that lists the gallery's content and commands, itself
/// left out, in one picker.
fn register_search(
    ui: &mut Runtime,
    search: &QuickPickController,
    targets: &SearchTargets,
    places: &GalleryHistory,
    destinations: HashMap<CommandId, (&'static str, &'static Entry)>,
) -> Result<CommandId, RuntimeError> {
    let (search, targets, places) = (search.clone(), targets.clone(), places.clone());
    let own_command = Rc::new(RefCell::new(None::<CommandId>));
    let own = own_command.clone();
    let command = ui.register_command(
        "Search the gallery",
        CommandScope::Application,
        vec![KeyChord::primary('f').shifted()],
        move |ui, context| {
            let (items, found) =
                search_items(ui, context, own.borrow().as_ref(), &places, &destinations)?;
            *targets.borrow_mut() = found;
            search.open(items)
        },
    )?;
    *own_command.borrow_mut() = Some(command.clone());
    Ok(command)
}

/// The gallery's menu bar: appearance settings, project information and help.
fn gallery_menu(
    ui: &Runtime,
    about: &DialogController,
    shortcuts: &DialogController,
    guide: &DialogController,
    palette: &CommandId,
    search: &CommandId,
) -> Result<Vec<MenuItem>, RuntimeError> {
    let theme = ui.theme();
    let (mode_theme, density_theme) = (theme.clone(), theme.clone());
    let modes = setting_rows(
        &theme.mode_binding()?,
        &[
            ("dark", "Dark", ThemeMode::Dark),
            ("light", "Light", ThemeMode::Light),
        ],
        move |mode| mode_theme.set_mode(mode),
    )?;
    let densities = setting_rows(
        &theme.density_binding()?,
        &[
            ("compact", "Compact", Density::Compact),
            ("standard", "Standard", Density::Standard),
            ("comfortable", "Comfortable", Density::Comfortable),
        ],
        move |density| density_theme.set_density(density),
    )?;
    let motion_settings = ui.ui_settings();
    let motions = setting_rows(
        &motion_settings.motion_binding()?,
        &[
            ("full", "Full", MotionPreference::Full),
            ("reduced", "Reduced", MotionPreference::Reduced),
        ],
        move |motion| motion_settings.set_motion(motion),
    )?;
    let text_settings = ui.ui_settings();
    let text_modes = setting_rows(
        &text_settings.text_rendering_binding()?,
        &[
            (
                "line-mask",
                "Original line mask",
                TextRenderingMode::LineMask,
            ),
            (
                "phase-line",
                "Phase-aware line mask",
                TextRenderingMode::PhaseLine,
            ),
        ],
        move |mode| text_settings.set_text_rendering(mode),
    )?;
    let language_settings = ui.ui_settings();
    let languages = setting_rows(
        &language_settings.strings_binding()?,
        &[
            ("english", "English", UiStrings::english()),
            ("swedish", "Svenska", crate::language::swedish()?),
        ],
        move |strings| language_settings.set_strings(strings),
    )?;
    let settings = ui.ui_settings();
    let overlays = setting_rows(
        &settings.debug_overlay_binding()?,
        &[
            ("off", "Off", DebugOverlay::Off),
            ("issues", "Validation issues", DebugOverlay::Issues),
            ("boxes", "Component boxes", DebugOverlay::Boxes),
        ],
        move |overlay| settings.set_debug_overlay(overlay),
    )?;
    let opener = |state: &DialogController| {
        let state = state.clone();
        move |_: &mut EventContext| {
            // Each session's outcome is only acknowledged; the next open needs it gone.
            state.take_outcome()?;
            state.open()
        }
    };
    Ok(vec![
        MenuItem::submenu(
            "settings",
            "Settings",
            vec![
                MenuItem::submenu("theme", "Theme", modes),
                MenuItem::submenu("density", "Density", densities),
                MenuItem::submenu("motion", "Motion", motions),
                MenuItem::separator(),
                MenuItem::submenu("overlay", "Debug overlay", overlays),
                MenuItem::submenu("language", "Library language", languages),
                MenuItem::separator(),
                MenuItem::submenu("text-rendering", "Text rendering", text_modes),
            ],
        ),
        MenuItem::submenu(
            "help",
            "Help",
            vec![
                MenuItem::new("shortcuts", "Keyboard shortcuts", opener(shortcuts)),
                MenuItem::new("guide", "Using the gallery", opener(guide)),
                MenuItem::command(ui, "commands", palette, |_, _| Ok(()))?,
                MenuItem::command(ui, "search", search, |_, _| Ok(()))?,
                MenuItem::separator(),
                MenuItem::new("about", "About", opener(about)),
            ],
        ),
    ])
}
/// Exclusive menu rows for one setting, drawn with the radio dot. Each row's
/// mark is derived from the setting's own signal, so it follows every change,
/// including one a workspace restore makes, not only a choice in this menu.
fn setting_rows<T: Clone + PartialEq + 'static>(
    current: &ReadSignal<T>,
    options: &[(&str, &str, T)],
    apply: impl Fn(T) -> Result<bool, RuntimeError> + 'static,
) -> Result<Vec<MenuItem>, RuntimeError> {
    let apply = Rc::new(apply);
    options
        .iter()
        .map(|(key, title, value)| {
            let apply = apply.clone();
            let (choice, option) = (value.clone(), value.clone());
            Ok(
                MenuItem::new(*key, *title, move |_| apply(choice.clone()).map(|_| ()))
                    .selected_signal(current.map(move |setting| *setting == option)?),
            )
        })
        .collect()
}
/// Joined segments that show a runtime setting and write it when one is
/// chosen. The control describes the setting, so it follows changes made
/// elsewhere, such as in the Settings menu.
pub(crate) fn setting_segments<T: Clone + Eq + 'static>(
    ui: &Runtime,
    key: &str,
    name: &str,
    current: &ReadSignal<T>,
    options: &[(T, &str)],
    apply: impl Fn(T) -> Result<bool, RuntimeError> + 'static,
) -> Element {
    let anchor = ui.signal(());
    let apply = Rc::new(apply);
    let choices: Vec<(T, String)> = options
        .iter()
        .map(|(value, title)| (value.clone(), (*title).to_owned()))
        .collect();
    let name = name.to_owned();
    Dynamic::new(current, move |_, value| {
        let choices = choices
            .iter()
            .map(|(value, title)| Choice::new(value.clone(), title.as_str()));
        let apply = apply.clone();
        match SegmentedControl::new(anchor.sibling(value.clone()), choices) {
            Ok(control) => control
                .on_change(move |_, chosen| apply(chosen.clone()).map(|_| ()))
                .key("segments")
                .with_label(name.as_str()),
            Err(error) => Label::new(error.to_string()).key("segments"),
        }
    })
    .key(key)
}
/// Zoom out, zoom in, reset and the current percentage, for the status bar.
fn zoom_controls(ui: &Runtime) -> Result<Vec<Element>, RuntimeError> {
    let mut controls = Vec::new();
    for (key, title, direction) in [
        ("zoom-out", "Zoom out", -1),
        ("zoom-in", "Zoom in", 1),
        ("zoom-reset", "Reset zoom to 100%", 0),
    ] {
        let settings = ui.ui_settings();
        let activate = move |_: &mut EventContext| {
            let zoom = settings.zoom()?;
            settings
                .set_zoom(match direction {
                    -1 => zoom.decreased(),
                    1 => zoom.increased(),
                    _ => UiZoom::default(),
                })
                .map(|_| ())
        };
        let icon = match direction {
            -1 => Icon::Remove,
            1 => Icon::Add,
            _ => Icon::Refresh,
        };
        controls.push(Element::new(key, Button::icon(icon, title, activate)));
    }
    // The percentage follows the zoom setting's signal, whoever changes it.
    let percent = ui
        .ui_settings()
        .zoom_binding()?
        .map(|zoom| format!("{:.0}%", zoom.get() * 100.0))?;
    controls.push(Element::new("zoom-value", Label::new(percent)));
    Ok(controls)
}
/// A modal dialog of paragraphs with a Close button, opened from the menu bar.
fn info_dialog(
    state: DialogController,
    anchor: Element,
    key: &str,
    title: &str,
    paragraphs: &[&str],
) -> Result<Element, RuntimeError> {
    let close = state.clone();
    let rows = paragraphs
        .iter()
        .enumerate()
        .map(|(index, text)| label(&format!("paragraph-{index}"), *text));
    let close = Button::new("Close", move |_| close.accept().map(|_| ()));
    let content = Column::new(rows).child(close.key("close")).key("content");
    Ok(Element::new(
        format!("{key}-dialog"),
        Dialog::new(state, anchor, Group::titled(title, content).key(key)),
    ))
}
fn about_text() -> [&'static str; 4] {
    [
        concat!(
            "pert-ui ",
            env!("CARGO_PKG_VERSION"),
            ": a Rust GUI library with general widgets and opinionated defaults, shaped by the needs of audio workstations."
        ),
        "This gallery composes every implemented widget family through the public pert-ui facade only.",
        concat!("License: ", env!("CARGO_PKG_LICENSE"), "."),
        concat!("Source: ", env!("CARGO_PKG_REPOSITORY")),
    ]
}
const SHORTCUTS: &[&str] = &[
    "Ctrl+K (Cmd+K on macOS) moves to the field that finds a component. Type a name, then Down and Up choose a page.",
    "Ctrl+B (Cmd+B on macOS) shows or hides the page list.",
    "Tab and Shift+Tab move focus. Arrows move within a group, such as the page list or a segmented control.",
    "F10 focuses this menu bar. Left and Right move between menus, Down opens one and Escape closes one level.",
    "Right-click or Shift+F10 opens a context menu where a page offers one.",
    "Alt+Left and Alt+Right (Cmd+[ and Cmd+] on macOS), or the mouse's side buttons, go back and forward through the pages visited; the clock icon at the right of the menu bar lists them.",
    "In the desktop app, Ctrl+D (Cmd+D on macOS) moves the single view on State & tabs into its own window.",
    "Ctrl+Shift+P (Cmd+Shift+P on macOS) opens the command palette: type to filter, Up and Down to choose, Enter to run. Its Go to commands open every gallery page.",
    "Ctrl+Shift+F (Cmd+Shift+F on macOS) searches the gallery's content and commands together: choose a button, a label, a field's value or a table row on any page to open the page and focus it.",
    "Escape closes this dialog.",
];
const GUIDE: &[&str] = &[
    "The list at the left holds every page. Type there to find a component by its name, such as MultiSelect or FileDialog.",
    "Each page says what its components are for and what to try first. Pages that start with a workbench let you change a component's options and copy the code that builds it.",
    "Open Code below an example to see the source it was built from, with the values and helpers it uses.",
    "In the desktop app, the button beside a page's title opens the page in its own window; closing the window brings it back.",
    "Settings changes the color theme, density, motion and text rendering and turns on the debug overlay. Zoom is at the right end of the status bar, which also reports what actions did.",
];

/// Optional keyboard-accessible detail beside an example.
pub(crate) fn help(key: &str, title: &str, body: &str) -> Element {
    Element::new(
        key,
        Collapsible::new(aside_title(title), label("explanation", body)).leading_icon(Icon::Info),
    )
}

pub(crate) fn label(key: &str, text: impl Into<TextSource>) -> Element {
    Element::new(key, Label::new(text))
}
/// A block an example arranges, in a color that stands out from the stage
/// around it, so that the space between and beside blocks can be seen.
pub(crate) fn tile(key: &str, title: impl Into<TextSource>) -> Element {
    Element::new(
        key,
        Container::new(Element::new(
            "label",
            Label::new(title).color_role(ColorRole::OnPrimaryContainer),
        ))
        .padding(Length::from(12))
        .size_limits(SizeLimits::at_least(Size::from([24, 24])))
        .background_role(ColorRole::PrimaryContainer),
    )
}
pub(crate) fn action(key: &str, text: impl Into<String>, status: &Signal<String>) -> Element {
    let text = text.into();
    let response = format!("{text} activated");
    let status = status.clone();
    Element::new(
        key,
        Button::new(text, move |_| status.set(response.clone())),
    )
}
pub(crate) fn toggle(key: &str, title: &str, value: &Signal<bool>) -> Element {
    Column::new([Toggle::new(value, title).key("toggle")]).key(key)
}
pub(crate) fn counter(ui: &Runtime, key: &str) -> Result<Element, RuntimeError> {
    counter_of(ui.signal(0u64), key)
}
/// A counter over an existing value, so that describing it again, as a
/// reordered strip does, shows the same count.
pub(crate) fn counter_of(value: Signal<u64>, key: &str) -> Result<Element, RuntimeError> {
    let caption = value.map(|value| format!("Count: {value}"))?;
    let increment = value.clone();
    Ok(Row::new([
        Button::new("Increment", move |_| {
            increment.update(|n| *n = n.saturating_add(1))
        })
        .key("increment"),
        Button::new("Reset", move |_| value.set(0)).key("reset"),
        Label::new(caption).key("count"),
    ])
    .key(key))
}
