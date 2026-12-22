//! Start here: what the gallery offers and three short lessons whose code is
//! this file, cut up by `crate::code`.
use crate::card::{Beside, Sheet, page, section};
use crate::catalogue::Page;
use crate::code::{CodePanel, items, method};
use crate::gallery::label;
use crate::history::GalleryHistory;
use pert_ui::component::*;
use pert_ui::prelude::*;

mod artwork;
mod intro;
use artwork::Illustration;

const SOURCE: &str = include_str!("start.rs");
const FIRST_WINDOW: &str = include_str!("../../../../crates/pert-ui/examples/getting_started.rs");

/// What a visitor may want to build, and the pages that show how.
const GOALS: &[(Illustration, &str, &str, &[Page])] = &[
    (
        Illustration::Settings,
        "A form or settings",
        "Fields with labels, checks and errors.",
        &[Page::Fields, Page::Controls, Page::SignIn],
    ),
    (
        Illustration::Window,
        "An application window",
        "Menus, a toolbar and panels around the work.",
        &[Page::Shells, Page::Toolbar, Page::ToolWindows],
    ),
    (
        Illustration::Table,
        "Lists and tables",
        "From a few rows to a hundred thousand.",
        &[Page::Collections, Page::Dragdrop, Page::Files],
    ),
    (
        Illustration::Messages,
        "Dialogs and messages",
        "Dialogs, notifications and help.",
        &[Page::Surfaces, Page::Popups, Page::Progress],
    ),
    (
        Illustration::Signal,
        "Signals and controls",
        "Knobs, meters and waves.",
        &[Page::Input, Page::Numbers, Page::Meters, Page::Vectors],
    ),
    (
        Illustration::Landscape,
        "Drawing",
        "Shapes, gradients, images and zoom.",
        &[Page::Shapes, Page::Gradients, Page::Transforms],
    ),
    (
        Illustration::Palette,
        "A look of its own",
        "Colors, fills, sizes and typefaces.",
        &[Page::Presets, Page::PaletteEditor, Page::SurfaceEditor],
    ),
    (
        Illustration::Component,
        "Custom components",
        "Measure, paint and respond.",
        &[Page::Build, Page::Text, Page::Keyboard],
    ),
];

pub(crate) fn welcome(ui: &Runtime, places: &GalleryHistory) -> Result<Element, RuntimeError> {
    let mut cards = Vec::new();
    for &(art, title, about, pages) in GOALS {
        let links = pages.iter().filter_map(|&target| {
            let (_, entry) = crate::catalogue::destination(target)?;
            let places = places.clone();
            let link = Link::new(entry.title, move |cx| {
                let places = places.clone();
                cx.defer(move |ui| places.follow(ui, target, None))
                    .map(|_| ())
            });
            Some(link.key(entry.key))
        });
        let rows = Column::new([
            art.key("illustration"),
            Label::new(title)
                .style(TextStyle::Heading)
                .key("goal-title"),
            Label::new(about)
                .color_role(ColorRole::Muted)
                .key("goal-about"),
            Column::new(links).gap(2).key("links"),
        ]);
        cards.push(
            Container::new(rows.key("goal"))
                .padding(MetricRole::GroupPadding)
                .size_limits(SizeLimits::new(
                    Size::from([234, 258]),
                    Constraints::new(Some(234.0), None)?,
                )?)
                .background_role(ColorRole::SurfaceContainer)
                .border_role(ColorRole::PanelBorder)
                .shadow_role(
                    Shadow::new(Length::from(4)).with_offset(Point::new(0., 2.)?),
                    ColorRole::Shadow,
                )
                .key(format!("goal {title}")),
        );
    }
    let goals = Column::new([
        intro::banner(ui)?,
        Label::new("What do you want to build?")
            .style(TextStyle::Heading)
            .key("goals-title"),
        Wrap::new(cards).key("goal-cards"),
    ]);
    let steps = [
        (
            "find",
            Icon::Search,
            "Find: open the page list and search for a component such as Slider or MultiSelect.",
        ),
        (
            "try",
            Icon::Tune,
            "Try: change the options of a workbench and watch the preview and its code change together.",
        ),
        (
            "read",
            Icon::Copy,
            "Read: open Code below any example. It is cut from the source that built what you see.",
        ),
        (
            "learn",
            Icon::PlayArrow,
            "Learn: three short lessons, Compose a view, Give it state and Build your own, cover the rest.",
        ),
    ];
    let steps = steps
        .map(|(key, icon, text)| Label::new(RichText::new().icon(icon).gap().text(text)).key(key));
    let window = Group::titled(
        "A whole program",
        Column::new([
            label(
                "window-about",
                "This opens a window with two fields and a button. Both fields and the button share two signals.",
            ),
            CodePanel::new(|| FIRST_WINDOW.trim_end().to_owned()).key("window-code"),
        ])
        .key("window-rows"),
    );
    Ok(page([
        goals.key("goals"),
        Group::titled("How to use the gallery", Column::new(steps).key("steps")).key("how"),
        window.key("first-window").with_searchable(false),
    ]))
}

// The steps of the first lesson. Each adds one idea to the one before it.

fn step_element() -> Element {
    Label::new("Hello").key("greeting")
}

fn step_column() -> Element {
    Column::new([
        Label::new("Hello").key("greeting"),
        Label::new("Welcome back").key("message"),
    ])
    .key("texts")
}

fn step_group() -> Element {
    let texts = Column::new([
        Label::new("Welcome back").key("message"),
        Label::new("You have two new messages.")
            .style(TextStyle::Caption)
            .key("news"),
    ]);
    Group::titled("Hello", texts.key("texts")).key("card")
}

fn step_row() -> Element {
    let actions = Row::new([
        Element::spacer("space"),
        Button::new("Later", |_| Ok(())).key("later"),
        Button::new("Read", |_| Ok(())).key("read"),
    ]);
    let content = Column::new([
        Label::new("You have two new messages.").key("news"),
        actions.key("actions"),
    ])
    .align(Align::Stretch);
    Group::titled("Hello", content.key("content")).key("card")
}

/// Title, explanation, the function's name and what it builds.
type Step = (&'static str, &'static str, &'static str, fn() -> Element);
const STEPS: &[Step] = &[
    (
        "Element",
        "A component describes what to show: here a Label. Giving it a key with .key(…) makes it an element, which is what containers hold. The key is how the library recognizes the element when the view is described again, so it names the content and not its position.",
        "step_element",
        step_element,
    ),
    (
        "Container",
        "Column places its children below each other, with the theme's gap between them. Row places them beside each other and Wrap breaks lines. Keys are unique among siblings, so two columns can both have a \"title\".",
        "step_column",
        step_column,
    ),
    (
        "Nesting",
        "A container is an element too, so views nest. Group frames its content and names it. Builder methods such as .style(…) come before the key and change one thing each; everything else keeps the theme's defaults.",
        "step_group",
        step_group,
    ),
    (
        "Space",
        "A spacer takes the width that is left, which pushes the buttons to the end. Align::Stretch makes the column's children as wide as the column, so the row has width to give away. A Button takes the action it runs.",
        "step_row",
        step_row,
    ),
];

pub(crate) fn compose(ui: &Runtime) -> Result<Element, RuntimeError> {
    let step = ui.signal(0_usize);
    let choices = STEPS
        .iter()
        .enumerate()
        .map(|(index, (title, ..))| Choice::new(index, format!("{}. {title}", index + 1)));
    let steps = SegmentedControl::new(&step, choices)?
        .key("compose-step")
        .with_label("Step");
    let about = step.map(|&step| STEPS[step].1.to_owned())?;
    let code = step.map(|&step| items(SOURCE, &[STEPS[step].2]))?;
    let previous = step.map(|&step| {
        step.checked_sub(1)
            .map(|i| items(SOURCE, &[STEPS[i].2]))
            .unwrap_or_default()
    })?;
    let shown = Dynamic::new(&step, |_, &step| {
        Container::new((STEPS[step].3)()).key(format!("step-{step}"))
    });
    Ok(page([
        lesson("compose-lesson", "A view, one idea at a time", steps, about, shown.key("compose-shown"), CodePanel::bound(code).compared_to(previous))?,
        Group::titled(
            "Mount it",
            Column::new([
                label(
                    "mount-about",
                    "App opens a window and hands you its Runtime. Mounting an element shows it; the window needs nothing more. A window's content usually sits in a ScrollArea, so it can be reached when the window is small.",
                ),
                CodePanel::new(|| MOUNT.to_owned()).key("mount-code"),
            ])
            .key("mount-rows"),
        )
        .key("mount")
        .with_searchable(false),
    ]))
}

const MOUNT: &str = "\
use pert_ui::prelude::*;

fn main() -> Result<(), AppError> {
    App::new(\"Hello\", |ui| {
        ui.mount_tree(
            Column::new([
                Label::new(\"Hello\").key(\"greeting\"),
                Button::new(\"Close\", |cx| cx.close_window().map(|_| ())).key(\"close\"),
            ])
            .key(\"content\"),
        )?;
        Ok(())
    })
    .run()
}";

/// The frame of a lesson: its steps, what the step says, the result and the
/// code beside it.
fn lesson(
    key: &str,
    title: &str,
    steps: Element,
    about: ReadSignal<String>,
    shown: Element,
    code: CodePanel,
) -> Result<Element, RuntimeError> {
    let result = Sheet::new([
        Label::new("Result")
            .style(TextStyle::Caption)
            .key("result-title"),
        Container::new(shown)
            .padding(MetricRole::GroupPadding)
            .background_role(ColorRole::SurfaceContainer)
            .border_role(ColorRole::PanelBorder)
            .key("result-frame"),
    ])
    .gap(MetricRole::ItemGap);
    let source = Column::new([
        Label::new("Code")
            .style(TextStyle::Caption)
            .key("source-title"),
        code.key("lesson-code").with_searchable(false),
    ]);
    let body = crate::card::Sheet::new([
        steps,
        Label::new(about).key("lesson-about"),
        Beside::new(
            result.key("lesson-result"),
            300.0,
            source.key("lesson-source"),
            420.0,
        )
        .key("lesson-body"),
    ]);
    Ok(Group::titled(title, body.gap(MetricRole::SectionGap).key("lesson")).key(key))
}

pub(crate) fn remember(ui: &Runtime) -> Result<Element, RuntimeError> {
    Ok(page([
        one_value(ui)?,
        derived(ui)?,
        guests(ui)?,
        state_guide(),
    ]))
}

fn state_guide() -> Element {
    let rules = [
        (
            "Signal",
            "Store a value the interface owns, such as a search query.",
        ),
        (
            "signal.map",
            "Compute a value from one signal, such as the guest count.",
        ),
        (
            "ReadSignal::combine",
            "Compute a value from several signals, such as width × height.",
        ),
        (
            "Show",
            "Show or hide a single element, such as an empty-list message.",
        ),
        (
            "Dynamic",
            "Switch between different views, as in Compose a view.",
        ),
        (
            "Each",
            "Build one element per item, such as a chip for each guest.",
        ),
        (
            "Parameter",
            "Edit a value the application owns, with a range, a default and a drag preview. The application owns undo.",
        ),
    ];
    let rows = rules.into_iter().map(|(api, use_case)| {
        Beside::new(
            Label::new(api).style(TextStyle::Monospace).key("api"),
            186.,
            label("use-case", use_case),
            220.,
        )
        .key(api)
    });
    Group::titled("Which one do I use?", Sheet::new(rows).key("rules")).key("which")
}

fn one_value(ui: &Runtime) -> Result<Element, RuntimeError> {
    let volume = ui.signal(5_i64);
    let louder = volume.clone();
    Ok(section(
        "one-value",
        "One value, three places",
        [
            label(
                "one-value-about",
                "The field writes the signal, the button writes it too, and the text follows both. Nothing is wired between the three.",
            ),
            Wrap::new([
                IntegerInput::new(&volume)
                    .range(0, 10)?
                    .stepper(true)
                    .key("volume")
                    .with_label("Volume"),
                Button::new("Louder", move |_| {
                    louder.update(|value| *value = (*value + 1).min(10))
                })
                .key("louder"),
                Label::new(volume.map(|value| format!("Volume: {value}"))?).key("volume-text"),
            ])
            .key("one-value-row"),
        ],
    ))
}

fn derived(ui: &Runtime) -> Result<Element, RuntimeError> {
    let width = ui.signal(4_i64);
    let height = ui.signal(3_i64);
    let area = ReadSignal::combine((&width, &height), |(width, height)| width * height)?;
    let large = area.map(|area| *area > 50)?;
    let reset = (width.clone(), height.clone());
    Ok(section(
        "derived",
        "A value computed from others",
        [
            label(
                "derived-about",
                "The area is never stored. It is combined from the two fields, and the button is enabled from the area.",
            ),
            Wrap::new([
                IntegerInput::new(&width)
                    .range(0, 20)?
                    .stepper(true)
                    .key("width")
                    .with_label("Width"),
                IntegerInput::new(&height)
                    .range(0, 20)?
                    .stepper(true)
                    .key("height")
                    .with_label("Height"),
                Label::new(area.map(|area| format!("Area: {area}"))?).key("area-text"),
                Button::new("Shrink", move |_| {
                    reset.0.set(4)?;
                    reset.1.set(3)
                })
                .enabled(large)
                .key("shrink"),
            ])
            .key("derived-row"),
        ],
    ))
}

fn guests(ui: &Runtime) -> Result<Element, RuntimeError> {
    let name = ui.signal(String::new());
    let guests = ui.signal(vec!["Ada".to_owned(), "Grace".to_owned()]);
    let count = guests.map(|guests| format!("{} on the list", guests.len()))?;
    let empty = guests.map(Vec::is_empty)?;
    // A name can be added once.
    let can_add = ReadSignal::combine((&name, &guests), |(name, guests)| {
        !name.trim().is_empty() && !guests.iter().any(|guest| guest == name.trim())
    })?;
    let (typed, list) = (name.clone(), guests.clone());
    let add = Button::new("Add", move |_| {
        let guest = typed.get()?.trim().to_owned();
        list.update(|guests| guests.push(guest))?;
        typed.set(String::new())
    });
    let remove = guests.clone();
    let rows = Each::new(&guests, Clone::clone, move |_, guest| {
        let (list, removed) = (remove.clone(), guest.clone());
        Chip::removable(guest.clone(), move |_| {
            list.update(|guests| guests.retain(|guest| *guest != removed))
        })
    });
    Ok(section(
        "guests",
        "A list that follows its signal",
        [
            label(
                "guests-about",
                "Each describes one chip per guest, keyed by the name, and describes them again when the list changes. Show adds the note only while the list is empty.",
            ),
            Wrap::new([
                TextField::new(&name)
                    .placeholder("A guest's name")
                    .key("guest-name")
                    .with_label("Guest"),
                add.enabled(can_add).key("add-guest"),
                Label::new(count).key("guest-count"),
            ])
            .key("guest-row"),
            rows.within(|chips| Wrap::new(chips).key("chips"))
                .key("guest-list"),
            Show::new(empty, |_| label("note", "Nobody yet.")).key("no-guests"),
        ],
    ))
}

/// Five stars that edit a number. This is the third lesson's component: it
/// uses nothing that is not public.
struct Rating {
    value: Signal<u8>,
    shown: u8,
    /// The star under the pointer, previewed before it is chosen.
    help: PartTooltip<u8>,
    focused: bool,
    /// The arrow keys this component acts on until they are released.
    held: Vec<KeyCode>,
}

impl Rating {
    const STARS: u8 = 5;
    const SIDE: f32 = 32.0;

    fn new(value: &Signal<u8>) -> Self {
        Self {
            value: value.clone(),
            shown: 0,
            help: PartTooltip::new().shadow_role(Shadow::POPUP, ColorRole::Shadow),
            focused: false,
            held: Vec::new(),
        }
    }

    fn star_at(&self, point: Point) -> u8 {
        (point.x() / Self::SIDE).floor().clamp(0.0, 4.0) as u8 + 1
    }

    fn outline(left: f32) -> Result<Path, DrawError> {
        let center = Self::SIDE / 2.0;
        let points = (0..10).map(|corner| {
            let radius = if corner % 2 == 0 { 13.0 } else { 5.5 };
            let angle = (corner as f32 * 36.0 - 90.0).to_radians();
            Point::new(
                left + center + radius * angle.cos(),
                center + radius * angle.sin(),
            )
        });
        Ok(Path::polygon(points.collect::<Result<Vec<_>, _>>()?)?)
    }
}

impl Component for Rating {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.shown = cx.read_paint(&self.value.read_only())?;
        self.focused = cx.focused();
        let part = self
            .help
            .hovered()
            .copied()
            .map(|star| {
                let left = Self::SIDE * f32::from(star - 1);
                Rect::new(left, 0.0, Self::SIDE, Self::SIDE).map(|rect| (star, rect))
            })
            .transpose()?;
        if self.help.update(cx, part, false, |star| {
            format!("Rate {star} of {}", Self::STARS)
        })? {
            cx.request_children(self.help.panel().into_iter().collect());
        }
        Ok(())
    }

    fn child_surface(&self, key: &str) -> Option<SurfaceKind> {
        (key == "help").then_some(SurfaceKind::Tooltip)
    }

    fn dismiss_surface(
        &mut self,
        cx: &mut EventContext,
        _: SurfaceDismissal,
    ) -> Result<(), RuntimeError> {
        self.help.dismiss(cx);
        Ok(())
    }

    fn arrange(&self, cx: &mut ArrangeContext<'_>, _: Size) -> Result<(), RuntimeError> {
        self.help.arrange(cx, 0)
    }

    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(Self::SIDE * f32::from(Self::STARS), Self::SIDE)?)
    }

    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        let lit = self.help.hovered().copied().unwrap_or(self.shown);
        for star in 1..=Self::STARS {
            let path = Self::outline(Self::SIDE * f32::from(star - 1))?;
            let role = if star <= lit {
                ColorRole::Primary
            } else {
                ColorRole::Outline
            };
            let color = painter.color(role);
            painter.fill_path(&path, FillRule::NonZero, color)?;
        }
        if self.focused {
            let line = Rect::new(0.0, Self::SIDE - 2.0, painter.size().width(), 2.0)?;
            let color = painter.color(ColorRole::FocusRing);
            painter.fill_rect(line, color);
        }
        Ok(())
    }

    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        let star = cx
            .to_local(event.position())
            .filter(|_| cx.pointer_inside())
            .map(|point| self.star_at(point));
        match event.kind() {
            PointerKind::Press(button) => {
                self.help.point(cx, star);
                self.help.dismiss(cx);
                if button != PointerButton::Primary {
                    return Ok(InputOutcome::Ignored);
                }
                cx.request_focus();
                if let Some(star) = star {
                    self.value.set(star)?;
                }
            }
            PointerKind::Move => self.help.point(cx, star),
            PointerKind::Leave => self.help.point(cx, None),
            _ => return Ok(InputOutcome::Ignored),
        }
        Ok(InputOutcome::Handled)
    }

    fn hover_changed(&mut self, cx: &mut EventContext, hovered: bool) {
        if !hovered {
            self.help.point(cx, None);
        }
    }

    fn keyboard_event(
        &mut self,
        _: &mut EventContext,
        event: KeyEvent,
        keyboard: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        let next = match keyboard.control_key(event) {
            KeyCode::ArrowRight => (self.shown + 1).min(Self::STARS),
            KeyCode::ArrowLeft => self.shown.saturating_sub(1),
            _ => return Ok(InputOutcome::Ignored),
        };
        // A press with a modifier, such as Alt+Left, belongs to a command. A
        // key that is held already stays this component's until its release.
        match event.transition {
            KeyTransition::Pressed if keyboard.modifiers() != Modifiers::default() => {
                return Ok(InputOutcome::Ignored);
            }
            KeyTransition::Pressed => self.held.push(event.code),
            _ if !self.held.contains(&event.code) => return Ok(InputOutcome::Ignored),
            KeyTransition::Released => self.held.retain(|code| *code != event.code),
            _ => {}
        }
        if event.transition != KeyTransition::Released {
            self.value.set_changed(next)?;
        }
        Ok(InputOutcome::Handled)
    }

    fn cancel_input(&mut self, _: &mut EventContext) {
        self.held.clear();
    }

    fn focusable(&self) -> bool {
        true
    }

    fn inspect(&self) -> ComponentDetails {
        let semantics =
            Semantics::new(SemanticRole::Slider)
                .name("Rating")
                .value(SemanticValue::Number {
                    value: f64::from(self.shown),
                    minimum: Some(0.0),
                    maximum: Some(f64::from(Self::STARS)),
                });
        ComponentDetails {
            semantics: Some(semantics),
            ..ComponentDetails::default()
        }
    }
}

fn use_rating(rating: &Signal<u8>) -> Result<Element, RuntimeError> {
    let text = rating.map(|stars| format!("{stars} of 5"))?;
    Ok(Row::new([
        Rating::new(rating).key("rating"),
        Label::new(text).key("rating-text"),
    ])
    .key("rated"))
}

/// Title, explanation, live annotation and the parts of this file that belong to it.
type Part = (
    &'static str,
    &'static str,
    fn(u8) -> String,
    &'static [(&'static str, &'static str)],
);
const PARTS: &[Part] = &[
    (
        "State",
        "A component is a struct with the Component trait. It keeps the bindings it was given and what it last read from them; the runtime keeps the component itself between frames.",
        |n| format!("Signal<u8>  →  {n}"),
        &[("struct", "Rating")],
    ),
    (
        "Update",
        "update reads the bindings. Reading subscribes the component to changes. read_paint requests a repaint while keeping the measured size.",
        |n| format!("read_paint  →  shown = {n}"),
        &[("Component", "update")],
    ),
    (
        "Measure",
        "measure answers how large the component wants to be within the space it is offered. This one always has the same size; a component with text or children measures them here.",
        |_| {
            format!(
                "{} × {} px  ·  {} equal cells",
                Rating::SIDE * f32::from(Rating::STARS),
                Rating::SIDE,
                Rating::STARS
            )
        },
        &[("Component", "measure")],
    ),
    (
        "Paint",
        "paint records drawing. Colors are asked for by role, so the component follows the theme. What is recorded is kept and reused until something invalidates it.",
        |n| format!("{n} active  ·  {} dimmed at rest", Rating::STARS - n),
        &[("Component", "paint"), ("Rating", "outline")],
    ),
    (
        "Pointer",
        "pointer_input handles presses and moves in the component's own coordinates. Writing the signal is enough: the update and the paint follow by themselves. A change of its own state, like the preview, invalidates explicitly.",
        |n| format!("Hover to preview. Click to change the saved rating ({n})."),
        &[
            ("Component", "pointer_input"),
            ("Component", "hover_changed"),
            ("Rating", "star_at"),
        ],
    ),
    (
        "Help for each star",
        "Rest on a star, then slide to another. PartTooltip shares one panel across the stars. It waits half a second on entry and switches immediately while visible. A click or Escape hides it until you leave the star.",
        |_| "Pause on a star for 500 ms, then slide to its neighbor.".to_owned(),
        &[
            ("Component", "child_surface"),
            ("Component", "dismiss_surface"),
            ("Component", "arrange"),
        ],
    ),
    (
        "Keyboard",
        "Everything a pointer can do needs a key. A focusable component takes part in Tab navigation and receives the keys while it has focus.",
        |n| {
            format!(
                "Focus the stars to see the underline. ← {}    → {}",
                n.saturating_sub(1),
                (n + 1).min(Rating::STARS)
            )
        },
        &[("Component", "keyboard_event"), ("Component", "focusable")],
    ),
    (
        "Meaning",
        "inspect tells tests, search and tools what the component is: its role, its name and its value.",
        |n| format!("Slider  ·  Rating  ·  {n} of {}", Rating::STARS),
        &[("Component", "inspect")],
    ),
    (
        "Use",
        "It is used like any component: give it a key to make it an element, and bind it to a signal that others read too.",
        |n| format!("One signal feeds the stars and the label “{n} of 5”."),
        &[("fn", "use_rating")],
    ),
];

pub(crate) fn build(ui: &Runtime) -> Result<Element, RuntimeError> {
    let part = ui.signal(0_usize);
    let choices = PARTS
        .iter()
        .enumerate()
        .map(|(index, (title, ..))| Choice::new(index, format!("{}. {title}", index + 1)));
    let parts = Select::new(ui, &part, choices)?
        .key("build-step")
        .with_label("Part");
    let step = |key: &str, title: &str, icon, forward: bool| {
        let part_of = part.clone();
        let more = part.map(move |&at| {
            if forward {
                at + 1 < PARTS.len()
            } else {
                at > 0
            }
        })?;
        let button = Button::new(title, move |_| {
            part_of.update(|at| *at = if forward { *at + 1 } else { *at - 1 })
        });
        // The arrow points the way the button moves: before Previous, after Next.
        let button = if forward {
            button.trailing_icon(icon)
        } else {
            button.leading_icon(icon)
        };
        Ok::<_, RuntimeError>(button.enabled(more).key(key))
    };
    let controls = Wrap::new([
        step("build-back", "Previous", Icon::ChevronLeft, false)?,
        parts,
        step("build-next", "Next", Icon::ChevronRight, true)?,
    ]);
    let about = part.map(|&part| PARTS[part].1.to_owned())?;
    let code = part.map(|&part| {
        let parts = PARTS[part].3.iter().map(|&(kind, name)| match kind {
            "struct" | "fn" => items(SOURCE, &[name])
                .split("\n\nimpl")
                .next()
                .unwrap_or("")
                .to_owned(),
            owner => method(SOURCE, owner, "Rating", name),
        });
        parts.collect::<Vec<_>>().join("\n\n")
    })?;
    let rating = ui.signal(3_u8);
    let note = ReadSignal::combine((&part, &rating), |(part, rating)| PARTS[*part].2(*rating))?;
    let shown = Column::new([
        use_rating(&rating)?,
        Label::new(note).style(TextStyle::Caption).key("part-note"),
    ])
    .key("build-shown");
    Ok(page([
        lesson(
            "build-lesson",
            "Build a star rating",
            controls.key("build-controls"),
            about,
            shown,
            CodePanel::bound(code),
        )?,
        Group::titled(
            "The whole component",
            Collapsible::new(
                "Code",
                CodePanel::new(|| items(SOURCE, &["Rating", "use_rating"])).key("whole-code"),
            )
            .persist(false)
            .key("whole"),
        )
        .key("whole-rating")
        .with_searchable(false),
    ]))
}
