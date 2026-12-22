//! Dialogs, notifications, floating windows and menu examples.
use crate::gallery::{frame, intro, label, page, section, stage};
use crate::pages::tools::desk::ThemeDesk;
use crate::samples::Canvas;
use pert_ui::commands::*;
use pert_ui::component::{
    ArrangeContext, Component, Corner, CornerPosition, DrawError, MeasureContext, Painter, Rect,
    Shape, UpdateContext,
};
use pert_ui::prelude::*;
use pert_ui::windowing::*;
use pert_ui::{FillRule, Gradient, Path};

// Menu callbacks run before dispatch. Watch every queued invocation until
// completion and only write the status line during event delivery.
struct CommandStatusLine {
    message: Signal<String>,
    receipts: Signal<Vec<CommandReceipt>>,
}

impl CommandStatusLine {
    fn report(
        &self,
    ) -> impl FnMut(&mut EventContext, CommandReceipt) -> Result<(), RuntimeError> + 'static {
        let receipts = self.receipts.clone();
        move |_, receipt| receipts.update(|queue| queue.push(receipt))
    }
}

impl Component for CommandStatusLine {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        if cx.children().is_empty() {
            cx.request_children(vec![Element::new(
                "menu-bar-status",
                Label::new(self.message.read_only()),
            )]);
        }
        for receipt in cx.read(&self.receipts.read_only())? {
            if cx.read(&receipt.status_binding())? != CommandStatus::Pending {
                cx.notifier().request();
                break;
            }
        }
        Ok(())
    }

    fn deliver_notifications(&mut self, _: &mut EventContext) -> Result<(), RuntimeError> {
        let mut pending = Vec::new();
        for receipt in self.receipts.get()? {
            match receipt.status() {
                CommandStatus::Pending => pending.push(receipt),
                CommandStatus::Finished(Ok(CommandOutcome::Invoked)) => (),
                CommandStatus::Finished(Err(error)) => {
                    self.message.set(format!("Command failed: {error}"))?
                }
                CommandStatus::Finished(Ok(_)) => self.message.set("Command unavailable".into())?,
                CommandStatus::Cancelled => self.message.set("Command cancelled".into())?,
            }
        }
        self.receipts.set(pending)
    }
}

#[test]
fn queued_failure_reaches_the_status_line() -> Result<(), Box<dyn std::error::Error>> {
    let mut ui = crate::noto_runtime();
    let command = ui.register_command("Fail", CommandScope::Application, vec![], |_, _| {
        Err(RuntimeError::Exhausted)
    })?;
    let line = CommandStatusLine {
        message: ui.signal(String::new()),
        receipts: ui.signal(Vec::new()),
    };
    let receipts = line.receipts.clone();
    let mut report = line.report();
    let button = ui.mount_tree(Element::new("target", Button::new("Target", |_| Ok(()))))?;
    ui.mount_tree(Element::new("line", line))?;
    ui.flush(std::time::Duration::ZERO)?;
    ui.event(&button, |cx| {
        let receipt = cx.invoke_command(&command, cx.command_context(CommandSource::Menu))?;
        assert_eq!(receipt.status(), CommandStatus::Pending);
        report(cx, receipt)
    })??;
    ui.flush(std::time::Duration::ZERO)?;
    assert!(receipts.get()?.is_empty());
    let label = ui
        .inspect()
        .components
        .into_iter()
        .find(|c| c.key == "menu-bar-status")
        .unwrap();
    assert_eq!(
        label.details.properties.get("text"),
        Some(&pert_ui::InspectValue::Text(format!(
            "Command failed: {}",
            RuntimeError::Exhausted
        )))
    );
    Ok(())
}

/// A radio row's `on_change`: reports the user's choice on the status line.
fn chose(
    status: &Signal<String>,
    zoom: &'static str,
) -> impl FnMut(&mut EventContext, bool) -> Result<(), RuntimeError> + 'static {
    let status = status.clone();
    move |_, _| status.set(format!("You chose {zoom}."))
}

/// A single drawing in document coordinates. Both the grid and the
/// landscape scale around the center of the viewport.
struct Sketch {
    grid: ReadSignal<bool>,
    zoom: ReadSignal<u32>,
    show_grid: bool,
    scale: f32,
}

impl Component for Sketch {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.show_grid = cx.read_paint(&self.grid)?;
        self.scale = cx.read_paint(&self.zoom)? as f32 / 100.;
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(space.width().unwrap_or(480.), 160.)?)
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let bounds = Rect::from_size(p.size());
        if bounds.is_empty() || self.scale <= 0. {
            return Ok(());
        }
        let center = bounds.center();
        let scale = self.scale;
        let at = |x: f32, y: f32| center.offset(x * scale, y * scale);
        p.with_clip(bounds, |p| {
            let sky = p.color(ColorRole::Surface);
            let blue = p.color(ColorRole::Primary);
            let gold = p.color(ColorRole::Warning);
            p.fill_rect(
                bounds,
                Gradient::linear(
                    at(0., -80.)?,
                    at(0., 65.)?,
                    [
                        (0., sky.mix(blue, 0.28)?),
                        (0.7, sky.mix(gold, 0.23)?),
                        (1., sky),
                    ],
                )?,
            );
            let sun = at(56., -41.)?;
            p.fill_ellipse(Rect::new(sun.x(), sun.y(), 36. * scale, 36. * scale)?, gold)?;
            // Each silhouette closes below the drawing, leaving the sky
            // visible around the sheet at half size.
            for (ridge, tint) in [
                ([22., -18., 12., -47., 7., -23., 13., -11., 26.], 0.42),
                ([28., 6., -11., 24., -16., 16., 0., 32., 23.], 0.72),
                ([32., 40., 18., 45., 25., 39., 13., 27., 36.], 1.),
            ] {
                let mut points = Vec::new();
                for (i, y) in ridge.into_iter().enumerate() {
                    points.push(at(i as f32 * 52. - 208., y)?);
                }
                points.extend([at(208., 80.)?, at(-208., 80.)?]);
                p.fill_path(
                    &Path::polygon(points)?,
                    FillRule::NonZero,
                    sky.mix(blue, tint)?,
                )?;
            }
            if self.show_grid {
                let step = 24. * scale;
                let ink = p.color(ColorRole::OnSurface).scale_alpha(0.18)?;
                let (w, h) = (bounds.width(), bounds.height());
                let mut x = center.x().rem_euclid(step);
                while x < w {
                    p.fill_rect(Rect::new(x, 0., 1., h)?, ink);
                    x += step;
                }
                let mut y = center.y().rem_euclid(step);
                while y < h {
                    p.fill_rect(Rect::new(0., y, w, 1.)?, ink);
                    y += step;
                }
            }
            Ok(())
        })
    }
}

/// An application menu bar over a small document: command rows with live
/// shortcuts and enablement, submenus, separators, check and radio settings and
/// a title that runs an action directly.
pub(crate) fn menu_bar(ui: &mut Runtime) -> Result<Element, crate::GalleryError> {
    let status = ui.signal("Press a title, or focus the document and press F10.".to_owned());
    let dirty = ui.signal(false);
    let grid = ui.signal(true);
    let zoom = ui.signal(100u32);
    let sketches = ui.signal(0u32);
    // Commands own the shortcuts; the menu rows present them and follow their
    // enablement, and the chords work without opening a menu.
    let (new_status, new_dirty, count) = (status.clone(), dirty.clone(), sketches.clone());
    let new = ui.register_command(
        "New sketch",
        CommandScope::Application,
        vec![KeyChord::primary('n')],
        move |_, _| {
            let number = count.get()? + 1;
            count.set(number)?;
            new_dirty.set(true)?;
            new_status.set(format!("Created sketch {number}; Save is now available."))
        },
    )?;
    let (save_status, save_dirty) = (status.clone(), dirty.clone());
    let save = ui.register_command(
        "Save",
        CommandScope::Application,
        vec![KeyChord::primary('s')],
        move |_, _| {
            save_dirty.set(false)?;
            save_status.set("Saved.".to_owned())
        },
    )?;
    ui.command_enabled_signal(&save, dirty.read_only())?;
    let line = CommandStatusLine {
        message: status.clone(),
        receipts: ui.signal(Vec::new()),
    };
    let recent = |key: &str, name: &str| {
        let status = status.clone();
        let name = name.to_owned();
        MenuItem::new(key, name.clone(), move |_| {
            status.set(format!("Opened {name}."))
        })
    };
    let about_status = status.clone();
    let sync_status = status.clone();
    let sync = Tooltip::new(
        Element::new(
            "menu-bar-sync",
            Button::icon(Icon::Refresh, "Synchronize", move |_| {
                sync_status.set("Synchronized from the bar's trailing slot.".to_owned())
            })
            .frameless(),
        ),
        "Synchronize",
    );
    let bar = MenuBar::new(
        ui,
        vec![
            MenuItem::submenu(
                "file",
                "File",
                vec![
                    MenuItem::command(ui, "new", &new, line.report())?,
                    MenuItem::submenu(
                        "recent",
                        "Open recent",
                        vec![
                            recent("first", "boing-ball.sketch"),
                            recent("second", "copper-bars.sketch"),
                        ],
                    ),
                    MenuItem::separator(),
                    MenuItem::command(ui, "save", &save, line.report())?.leading_icon(Icon::Save),
                ],
            ),
            MenuItem::submenu(
                "view",
                "View",
                vec![
                    // `on_change` reports the user's own choice, never an
                    // application write.
                    MenuItem::toggle("grid", grid.clone(), "Show grid").on_change({
                        let status = status.clone();
                        move |_, shown| {
                            status.set(format!(
                                "You turned the grid {}.",
                                if shown { "on" } else { "off" }
                            ))
                        }
                    }),
                    MenuItem::separator(),
                    MenuItem::radio("zoom-50", zoom.clone(), 50, "50%")
                        .on_change(chose(&status, "50%")),
                    MenuItem::radio("zoom-100", zoom.clone(), 100, "100%")
                        .on_change(chose(&status, "100%")),
                    MenuItem::radio("zoom-200", zoom.clone(), 200, "200%")
                        .on_change(chose(&status, "200%")),
                ],
            ),
            MenuItem::new("about", "About", move |_| {
                about_status
                    .set("pert-ui menu bar: a title can also run an action.".to_owned())
                    .map(|_| ())
            }),
        ],
    )?
    .trailing(Element::new("menu-bar-sync-tip", sync));
    let document = crate::card::Sheet::new([
        Sketch {
            grid: grid.read_only(),
            zoom: zoom.read_only(),
            show_grid: false,
            scale: 1.,
        }
        .key("sketch"),
        Wrap::new([
            Button::new("Focus document for F10", |_| Ok(())).key("document-focus"),
            Label::new(
                grid.map(|grid| format!("Grid {}.", if *grid { "shown" } else { "hidden" }))?,
            )
            .key("grid-setting"),
            Label::new(zoom.map(|zoom| format!("Zoom {zoom}%."))?).key("zoom-setting"),
        ])
        .key("view-settings"),
        Element::new("menu-bar-messages", line),
    ])
    .gap(MetricRole::ItemGap);
    Ok(page([frame(
        "menu-bar-example",
        "A menu bar above its document",
        [
            crate::gallery::help(
                "menu-bar-help",
                "Keyboard navigation and the trailing action",
                "The Settings and Help menus at the top of the gallery use this component too. Titles open on press; while one is open, moving the pointer to another switches. A stationary pointer leaves keyboard navigation in control. F10 moves focus to the titles, Left/Right move between them and Down opens. Inside a menu, Left/Right at the edge move to the neighboring menu. Escape closes one level; choosing a command returns focus to the document. Shortcuts are the commands' own chords and also work with the menus closed. The synchronize button at the right of the bar sits in its trailing slot: an ordinary Tab stop that F10 and the title arrows skip.",
            ),
            stage(
                "menu-bar-stage",
                360,
                Element::new(
                    "menu-bar",
                    bar.content(Element::new(
                        "document",
                        Container::new(Element::new("document-content", document))
                            .padding(MetricRole::ContentMargin),
                    )),
                ),
            ),
        ],
    )]))
}
pub(crate) fn transient_surfaces(ui: &Runtime) -> Result<Element, RuntimeError> {
    let dialog = DialogController::new(ui);
    let alert = DialogController::new(ui);
    let nested = DialogController::new(ui);
    let local = DialogController::new(ui);
    let banner = ui.signal(true);
    let queue = ToastController::new(ui);
    let status = ui.signal("Try dialogs, nested menus and notifications.".to_owned());
    fn opener(key: &str, title: &str, state: &DialogController) -> Element {
        let state = state.clone();
        Element::new(
            key,
            Button::new(title, move |_| {
                // This demo displays each retained outcome before the next opening.
                state.take_outcome()?;
                state.open()
            }),
        )
    }
    let accept = dialog.clone();
    let cancel = dialog.clone();
    let banner_close = banner.clone();
    let banner_show = banner.clone();
    let toast_queue = queue.clone();
    let action_queue = queue.clone();
    let toast_status = status.clone();
    let context_status = status.clone();
    let menu_status = status.clone();
    let tinted = ui.signal(false);
    let paper = tinted.map(|on| {
        if *on {
            ColorRole::PrimaryContainer
        } else {
            ColorRole::Surface
        }
    })?;
    let content = page([
        section(
            "dialogs",
            "Modal task and safe confirmation",
            [
                Element::new(
                    "task-dialog",
                    Dialog::new(
                        dialog.clone(),
                        opener("open-task", "Open dialog", &dialog),
                        Element::new(
                            "task",
                            Column::new([
                                label("heading", "Dialog content uses ordinary components"),
                                Element::new(
                                    "draft",
                                    TextField::new(ui.signal("Editable local draft".to_owned())),
                                ),
                                Element::new(
                                    "nested-confirmation",
                                    AlertDialog::new(
                                        nested.clone(),
                                        opener("open-nested", "Nested confirmation", &nested),
                                        "Nested confirmation",
                                        "Escape closes this level first.",
                                        "Confirm",
                                    ),
                                ),
                                Element::new(
                                    "task-actions",
                                    Row::new([
                                        Element::new(
                                            "task-cancel",
                                            Button::new("Cancel", move |_| {
                                                cancel.cancel().map(|_| ())
                                            }),
                                        ),
                                        Element::new(
                                            "task-accept",
                                            Button::new("Accept", move |_| {
                                                accept.accept().map(|_| ())
                                            }),
                                        ),
                                    ]),
                                ),
                            ]),
                        ),
                    ),
                ),
                Element::new(
                    "task-result",
                    Label::new(
                        dialog
                            .status()
                            .map(|status| dialog_state("Task dialog", status))?,
                    ),
                ),
                Element::new(
                    "alert-dialog",
                    AlertDialog::new(
                        alert.clone(),
                        opener("open-alert", "Open confirmation", &alert),
                        "Delete starfield.s?",
                        "Cancel has initial focus. This demo does not delete application data.",
                        "Delete",
                    ),
                ),
                Element::new(
                    "alert-result",
                    Label::new(
                        alert
                            .status()
                            .map(|status| dialog_state("Confirmation", status))?,
                    ),
                ),
            ],
        ),
        section(
            "local-dialog",
            "Block one document",
            [
                intro(
                    "local-help",
                    "Open the dialog and try editing the title. The checkbox outside the document still works.",
                ),
                Checkbox::new(tinted, "Tint the paper").key("paper-tint"),
                stage(
                    "local-stage",
                    232,
                    Dialog::new(
                        local.clone(),
                        Container::new(
                            Column::new([
                                opener("open-local", "Open view dialog", &local),
                                Field::new(
                                    TextField::new(ui.signal("Midnight Copper".to_owned()))
                                        .key("note-title"),
                                )
                                .label("Title")
                                .key("note-field"),
                                label(
                                    "note-body",
                                    "We followed the lakeside trail until the last peaks caught the light.",
                                ),
                            ])
                            .key("note-content"),
                        )
                        .padding(MetricRole::GroupPadding)
                        .background_role_signal(paper)
                        .key("local-view"),
                        Column::new([
                            label("blocked-note", "Editing is paused for this document."),
                            Button::new("Close view dialog", {
                                let local = local.clone();
                                move |_| local.cancel().map(|_| ())
                            })
                            .key("local-close"),
                        ])
                        .key("local-panel"),
                    )
                    .view_modal()
                    .key("local-owner"),
                ),
            ],
        ),
        section(
            "nested-menus",
            "Context menu and nested action menus",
            [
                Element::new(
                    "nested-menu",
                    Menu::new(
                        ui,
                        "Nested actions",
                        vec![
                            MenuItem::new("disabled", "Unavailable", |_| Ok(())).disabled(),
                            MenuItem::submenu(
                                "more",
                                "More",
                                vec![MenuItem::submenu(
                                    "deeper",
                                    "More options",
                                    vec![MenuItem::new("apply", "Apply", move |_| {
                                        menu_status.set("Nested action applied.".into())
                                    })],
                                )],
                            ),
                        ],
                    )?,
                ),
                {
                    let context_menu = ContextMenu::new(
                        ui,
                        Element::new(
                            "context-target",
                            Button::new("Right-click here, or use Shift+F10", |_| Ok(())),
                        ),
                        vec![MenuItem::submenu(
                            "actions",
                            "Actions",
                            vec![MenuItem::new("inspect", "Inspect", move |_| {
                                context_status
                                    .set("Context action selected.".into())
                                    .map(|_| ())
                            })],
                        )],
                    )?;
                    let opener = context_menu.controller();
                    Element::new(
                        "context-row",
                        Row::new([
                            Element::new("context-example", context_menu),
                            Element::new(
                                "context-open",
                                Button::new("Open it from code", move |cx| {
                                    // The same menu, opened by a button with the
                                    // context the button's press captured.
                                    opener
                                        .open(None, &cx.command_context(CommandSource::Menu))
                                        .map(|_| ())
                                }),
                            ),
                        ]),
                    )
                },
            ],
        ),
        section(
            "notifications",
            "Persistent banner and timed notifications",
            [
                Element::new(
                    "banner",
                    Banner::new(
                        "This banner stays until dismissed.",
                        [Element::new(
                            "dismiss-banner",
                            Button::new("Dismiss", move |_| banner_close.set(false)),
                        )],
                    )
                    .visible_signal(banner.read_only()),
                ),
                Element::new(
                    "show-banner",
                    Button::new("Restore banner", move |_| banner_show.set(true)),
                ),
                Element::new(
                    "post-toast",
                    Button::new("Show notification", move |_| {
                        toast_queue.push(Toast::new(
                            "A notification with five seconds of visible lifetime.",
                        ))?;
                        Ok(())
                    }),
                ),
                Element::new(
                    "post-action-toast",
                    Button::new("Show actionable notification", move |_| {
                        let status = toast_status.clone();
                        action_queue.push(
                            Toast::new("Hover or focus pauses expiry.")
                                .action("Apply", move |_| {
                                    status.set("Notification action applied.".into())
                                }),
                        )?;
                        Ok(())
                    }),
                ),
                label(
                    "toast-help",
                    format!(
                        "Up to {} visible notifications; up to {} waiting. Tab/Up/Down navigate, Enter acts, Delete dismisses.",
                        ToastController::MAX_VISIBLE,
                        ToastController::MAX_PENDING,
                    ),
                ),
            ],
        ),
        Element::new("transient-status", Label::new(status.read_only())),
    ]);
    Ok(Element::new(
        "notification-host",
        ToastHost::new(queue, content),
    ))
}

const WINDOW_NOTES_TEXT: &str = "This editor keeps its text and scroll state when minimized.
Tabs, splits and modal surfaces use the same public API inside a window.";
const WINDOWS_HELP: &str = "Overlapping windows: drag titles, resize corners, or minimize. Closed windows are removed; restart the gallery to recreate them.";
const RESTORED_MESSAGE: &str = "Restored minimized windows. Closed windows stay closed.";
/// The title and action share a layout so the paint can end at the icon center.
struct OutputTitle {
    children: Vec<Element>,
    icon_center: std::cell::Cell<f32>,
}

impl Component for OutputTitle {
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.children)
    }

    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }

    fn measure(&self, cx: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        let label = cx.measure(0, space)?;
        let info = cx.measure(1, Constraints::default())?;
        Ok(Size::new(
            cx.metric(MetricRole::ControlPaddingX) + label.width() + info.width(),
            label.height().max(info.height()),
        )?)
    }

    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        let info = cx.measure(1, Constraints::default())?;
        let width = info.width().min(size.width());
        let left = size.width() - width;
        let padding = cx
            .measurement()
            .metric(MetricRole::ControlPaddingX)
            .min(left);
        let label = cx.measure(0, Constraints::default())?;
        let height = label.height().min(size.height());
        cx.place(
            0,
            Rect::new(
                padding,
                (size.height() - height) * 0.5,
                left - padding,
                height,
            )?,
        )?;
        cx.place(1, Rect::new(left, 0., width, size.height())?)?;
        self.icon_center.set(left + width * 0.5);
        Ok(())
    }

    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let end = self.icon_center.get();
        if end > 0. {
            let gradient = pert_ui::Gradient::linear(
                Point::default(),
                Point::new(end, 0.)?,
                [(0., Color::ACCENT), (1., Color::SURFACE)],
            )?;
            let corner = Corner::round(Length::new(p.metric(MetricRole::CornerRadius))?);
            p.fill_shape(
                Rect::from_size(p.size()),
                Shape::RECTANGLE.with_corner(CornerPosition::TopLeft, corner),
                gradient,
            )?;
        }
        Ok(())
    }
}

pub(crate) fn floating_windows(
    ui: &Runtime,
    desk: &ThemeDesk,
) -> Result<Element, crate::GalleryError> {
    let message = ui.signal("Drag a title bar; resize at the bottom-right corner.".to_owned());
    let value = ui.signal(1.0_f64);
    let enabled = ui.signal(true);
    let lock = ui.signal(true);
    let info = message.clone();
    let menu_message = message.clone();
    let output = FloatingWindow::new(
        ui,
        "output-window",
        "Out-1",
        Element::new(
            "output-content",
            Container::new(Element::new(
                "output-controls",
                Column::new([
                    Element::new(
                        "output-level",
                        InlineDecimal::new(value.clone()).label("Level"),
                    ),
                    Element::new(
                        "output-options",
                        Row::new([
                            Element::new(
                                "output-enabled",
                                Checkbox::new(enabled.clone(), "Enabled"),
                            ),
                            Element::new("output-muted", Toggle::new(ui.signal(false), "Mute")),
                        ]),
                    ),
                    Element::new(
                        "output-pan",
                        InlineDecimal::new(ui.signal(0.0)).label("Balance"),
                    ),
                    Element::new(
                        "output-footer",
                        Row::new([
                            Element::new(
                                "download",
                                Button::icon(Icon::Download, "Export", |_| Ok(())),
                            ),
                            Element::new("link", Button::icon(Icon::Link, "Link", |_| Ok(()))),
                        ]),
                    ),
                ]),
            ))
            .padding(MetricRole::GroupPadding),
        ),
    )
    .title_paint(Color::SURFACE)
    .position(Point::new(20.0, 20.0)?)?
    .initial_size(Size::from([340, 240]))?
    .size_limits(SizeLimits::at_least(Size::from([280, 180])))
    .minimizable(true)
    .resizable(lock.read_only())
    .drag_area(Element::new(
        "output-title",
        OutputTitle {
            children: vec![
                Element::new(
                    "caption",
                    Label::new("Out-1").color_role(ColorRole::OnButton),
                )
                .structural(),
                Element::new(
                    "output-info",
                    Tooltip::new(
                        Element::new(
                            "info",
                            Button::icon(Icon::Info, "Information", move |_| {
                                info.set(
                                    "The window contains ordinary numeric controls and bindings."
                                        .into(),
                                )
                            })
                            .frameless(),
                        ),
                        "Information",
                    ),
                ),
            ],
            icon_center: Default::default(),
        },
    ))
    .title_action(Element::new(
        "output-menu",
        Menu::icon(
            ui,
            Icon::MoreHorizontal,
            "More actions",
            vec![MenuItem::new("inspect", "Inspect", move |_| {
                menu_message
                    .set("Window actions use ordinary menus.".into())
                    .map(|_| ())
            })],
        )?,
    ));
    let first_state = output.controller();
    let dialog = DialogController::new(ui);
    let open_dialog = dialog.clone();
    let cancel = dialog.clone();
    let notes = ui.signal(WINDOW_NOTES_TEXT.to_owned());
    let properties = FloatingWindow::new(
        ui,
        "properties-window",
        "Properties",
        Element::new(
            "properties-tabs",
            Tabs::new([
                Tab::new(
                    "properties-general",
                    "General",
                    Element::new(
                        "properties-dialog",
                        Dialog::new(
                            dialog,
                            Element::new(
                                "properties-general-content",
                                Container::new(Element::new(
                                    "properties-form",
                                    Column::new([
                                        Element::new(
                                            "properties-name",
                                            TextField::new(ui.signal("Workbench 1.3".to_owned())),
                                        )
                                        .with_label("View name"),
                                        Element::new(
                                            "properties-value",
                                            InlineDecimal::new(value).label("Shared level"),
                                        ),
                                        Element::new(
                                            "properties-enabled",
                                            Checkbox::new(enabled, "Enabled"),
                                        ),
                                        Element::new(
                                            "open-window-dialog",
                                            Button::new("Open local dialog", move |_| {
                                                open_dialog.take_outcome()?;
                                                open_dialog.open()
                                            }),
                                        ),
                                    ]),
                                ))
                                .padding(MetricRole::GroupPadding),
                            ),
                            Element::new(
                                "dialog-body",
                                Column::new([
                                    Element::new(
                                        "dialog-text",
                                        Label::new("Dialog inside a floating window"),
                                    ),
                                    Element::new(
                                        "dialog-dismiss",
                                        Button::new("Close dialog", move |_| {
                                            cancel.cancel().map(|_| ())
                                        }),
                                    ),
                                ]),
                            ),
                        )
                        .view_modal(),
                    ),
                ),
                Tab::new(
                    "properties-editor",
                    "Editor",
                    Element::new(
                        "editor-split",
                        SplitPane::new(
                            SplitAxis::LeftRight,
                            Element::new("notes", TextArea::new(notes)),
                            Element::new(
                                "preview",
                                Group::titled("Preview", Element::new("drawing", Canvas::new()?)),
                            ),
                        ),
                    ),
                ),
            ])
            .detachable(crate::SUPPORTS_DETACH),
        ),
    )
    .position(Point::new(320.0, 140.0)?)?
    .initial_size(Size::from([400, 300]))?
    .size_limits(SizeLimits::at_least(Size::from([300, 220])))
    .minimizable(true);
    let properties_state = properties.controller();
    let palette = FloatingWindow::new(
        ui,
        "palette-window",
        "Quick controls",
        Element::new(
            "palette-controls",
            Group::new(Element::new(
                "palette-actions",
                Row::new([
                    Element::new("palette-save", Button::icon(Icon::Save, "Save", |_| Ok(()))),
                    Element::new(
                        "palette-settings",
                        Button::icon(Icon::Settings, "Settings", |_| Ok(())),
                    ),
                    Element::new("palette-add", Button::icon(Icon::Add, "Add", |_| Ok(()))),
                ]),
            )),
        ),
    )
    .position(Point::new(20.0, 300.0)?)?
    .decorated(false)
    .drag_area(Element::new(
        "palette-drag",
        Label::new("Quick controls — drag here"),
    ))
    .fixed_size(Size::from([280, 110]))?;
    // The theme editor's handle, so that its undo and display cover these too.
    let (header_desk, hover_desk) = (desk.clone(), desk.clone());
    let header_recipe = pert_ui::ThemePaint::linear(
        pert_ui::ThemePoint::fraction(0., 0.)?,
        pert_ui::ThemePoint::fraction(1., 0.)?,
        [
            (0., pert_ui::ThemeSource::base_tone(0.12)?),
            (1., pert_ui::ThemeSource::BASE),
        ],
    )?;
    let restore_message = message.clone();
    Ok(Element::new(
        "windows-page",
        Container::new(frame(
            "floating-example",
            "A workspace with floating panels",
            [stage(
                "floating-stage",
                610,
                Element::new(
                    "windows-regions",
                    RegionLayout::new()
                        .fixed()
                        .top(Element::new(
                            "windows-toolbar",
                            Column::new([
                                intro("windows-help", WINDOWS_HELP),
                                Element::new(
                                    "window-options",
                                    Wrap::new([
                                        Element::new(
                                            "window-resize-permission",
                                            Checkbox::new(lock, "Allow Out-1 resizing"),
                                        ),
                                        Button::new("Toggle title gradient", move |cx| {
                                            let group = pert_ui::PaintGroup::HeaderSurface;
                                            header_desk.replace(cx.now(), |theme| {
                                                let mode = theme.mode()?;
                                                if theme
                                                    .group_paint_override(mode, group)?
                                                    .is_some()
                                                {
                                                    theme.reset_group_paint(mode, group)?;
                                                } else {
                                                    let recipe = header_recipe.clone();
                                                    theme.set_group_paint(mode, group, recipe)?;
                                                }
                                                Ok(())
                                            })
                                        })
                                        .key("toggle-header-gradient"),
                                        Button::new("Toggle flat title hover", move |cx| {
                                            let role = pert_ui::PaintRole::FloatingTitleHover;
                                            hover_desk.replace(cx.now(), |theme| {
                                                let mode = theme.mode()?;
                                                if theme.paint_override(mode, role)?.is_some() {
                                                    theme.reset_paint(mode, role)?;
                                                } else {
                                                    let flat = pert_ui::ThemeSource::BASE;
                                                    let flat = pert_ui::ThemePaint::solid(flat);
                                                    theme.set_paint(mode, role, flat)?;
                                                }
                                                Ok(())
                                            })
                                        })
                                        .key("toggle-header-hover"),
                                        Element::new(
                                            "restore-windows",
                                            Button::new("Restore minimized", move |_| {
                                                for state in [&first_state, &properties_state] {
                                                    if state.status().get()?
                                                        == WindowStatus::Minimized
                                                    {
                                                        state.restore()?;
                                                    }
                                                }
                                                restore_message.set(RESTORED_MESSAGE.into())
                                            }),
                                        ),
                                    ]),
                                ),
                            ]),
                        ))
                        .center(Element::new(
                            "window-layer",
                            WindowLayer::new([output, properties, palette]),
                        ))
                        .bottom(Element::new(
                            "window-message",
                            Label::new(message.read_only()),
                        )),
                ),
            )
            .structural()],
        ))
        .padding(MetricRole::ContentMargin),
    ))
}

/// What a dialog's status means to the person trying the example.
fn dialog_state(name: &str, status: &DialogStatus) -> String {
    let state = match status {
        DialogStatus::Idle => "not opened yet",
        DialogStatus::Open => "open",
        DialogStatus::Finished(DialogOutcome::Accepted) => "accepted",
        DialogStatus::Finished(DialogOutcome::Cancelled) => "cancelled",
        DialogStatus::Finished(DialogOutcome::Dismissed(_)) => "closed without a choice",
        DialogStatus::Finished(DialogOutcome::Failed(_)) => "could not stay open",
    };
    format!("{name}: {state}")
}
