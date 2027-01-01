//! Menus, popovers and help that opens beside its anchor.
use crate::gallery::{intro, page, section};
use pert_ui::component::*;
use pert_ui::prelude::*;

pub(crate) fn popups(ui: &Runtime) -> Result<Element, RuntimeError> {
    let status = ui.signal("Choose an action from the menu.".to_owned());
    let menu_status = status.clone();
    let open = ui.signal(false);
    let popover_action = |caption: &str, visible: bool| {
        let target = open.clone();
        Button::new(caption, move |_| target.set(visible))
    };
    let row = |key: &str, name: &str, action: Element| {
        Wrap::new([
            Container::new(Label::new(name).style(TextStyle::Caption).key("label"))
                .preferred_size(Size::from([110, 22]))
                .key("caption"),
            action,
        ])
        .key(key)
    };
    let menu = Menu::new(
        ui,
        "Actions",
        vec![
            MenuItem::new("apply", "Apply", move |_| {
                menu_status.set("Apply selected.".into())
            }),
            MenuItem::new("unavailable", "Unavailable", |_| Ok(())).disabled(),
        ],
    )?;
    let help = Tooltip::new(
        Button::new("Hover or focus for help", |_| Ok(())).key("help-trigger"),
        "Help appears after 500 ms, uses no polling and never takes focus.",
    );
    let trigger = popover_action("Open popover", true).key("popover-trigger");
    let content = Column::new([
        Label::new("This surface escapes the page clip. Escape or an outside click closes it.")
            .key("explanation"),
        popover_action("Close", false).key("close-popover"),
    ]);
    let popover = Popover::new(open, trigger, content.key("popover-content"));
    Ok(page([
        tooltip_sides()?,
        section(
            "surfaces",
            "Menus, popovers and delayed help",
            [
                row("menu-row", "Menu", menu.key("action-menu")),
                Label::new(status.read_only()).key("menu-status"),
                row("help-row", "Tooltip", help.key("help-tooltip")),
                row("popover-row", "Popover", popover.key("popover-demo")),
            ],
        ),
    ]))
}

/// Each tile starts its own delay. The whole grid remains the placement
/// anchor so help always clears the other tiles.
struct HelpCompass {
    help: PartTooltip<usize>,
    anchor: Option<Rect>,
}

impl Component for HelpCompass {
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        if matches!(event.kind(), PointerKind::Move | PointerKind::Press(_)) {
            // Layout refreshes deliver a move even for a stationary pointer.
            let anchor = cx.size().map(Rect::from_size);
            if self.anchor != anchor {
                self.anchor = anchor;
                self.help.point(cx, None);
            }
            let tile = cx
                .to_local(event.position())
                .zip(self.anchor)
                .filter(|(point, rect)| rect.contains(*point) && cx.pointer_inside())
                .map(|(point, rect)| {
                    let third = |at: f32, extent: f32| {
                        if at < extent / 3. {
                            0
                        } else if at > extent * 2. / 3. {
                            2
                        } else {
                            1
                        }
                    };
                    third(point.y(), rect.height()) * 3 + third(point.x(), rect.width())
                });
            // A visible tooltip keeps its side. End the previous hover before
            // starting another so placement uses the new pointer position.
            if self.help.hovered().copied() != tile {
                self.help.point(cx, None);
                self.help.point(cx, tile);
            }
            if matches!(event.kind(), PointerKind::Press(_)) {
                self.help.dismiss(cx);
            }
        } else if matches!(event.kind(), PointerKind::Leave | PointerKind::Scroll(_)) {
            self.help.point(cx, None);
        }
        Ok(InputOutcome::Ignored)
    }

    fn cancel_input(&mut self, cx: &mut EventContext) {
        self.help.point(cx, None);
    }

    fn hover_changed(&mut self, cx: &mut EventContext, inside: bool) {
        if !inside {
            self.help.point(cx, None);
        }
    }

    fn dismiss_surface(
        &mut self,
        cx: &mut EventContext,
        _: SurfaceDismissal,
    ) -> Result<(), RuntimeError> {
        self.help.dismiss(cx);
        Ok(())
    }

    fn child_surface(&self, key: &str) -> Option<SurfaceKind> {
        (key == "help").then_some(SurfaceKind::Tooltip)
    }

    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let part = self.help.hovered().copied().zip(self.anchor);
        if self
            .help
            .update(cx, part, false, |_| "Help on the side you chose".into())?
        {
            cx.request_children(self.help.panel().into_iter().collect());
        }
        Ok(())
    }

    fn arrange(&self, cx: &mut ArrangeContext<'_>, _: Size) -> Result<(), RuntimeError> {
        self.help.arrange(cx, 0)
    }

    fn measure(&self, _: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(space.width().unwrap_or(270.).min(270.), 126.)?)
    }

    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let w = p.size().width() / 3.;
        let h = p.size().height() / 3.;
        if w < 4. || h < 4. {
            return Ok(());
        }
        for (index, label) in ["NW", "N", "NE", "W", "N", "E", "SW", "S", "SE"]
            .into_iter()
            .enumerate()
        {
            let rect = Rect::new(
                (index % 3) as f32 * w + 1.,
                (index / 3) as f32 * h + 1.,
                w - 2.,
                h - 2.,
            )?;
            let (fill, ink) = if self.help.hovered() == Some(&index) {
                (ColorRole::PrimaryContainer, ColorRole::OnPrimaryContainer)
            } else {
                (ColorRole::SurfaceContainer, ColorRole::OnSurface)
            };
            p.fill_shape(rect, Shape::rounded(4.into()), p.color(fill))?;
            let text = p.text(label, None, TextStyle::Body)?;
            let size = text.size();
            if size.width() <= rect.width() && size.height() <= rect.height() {
                text.paint(
                    p,
                    rect.center()
                        .offset(-size.width() / 2., -size.height() / 2.)?,
                    p.color(ink),
                )?;
            }
        }
        Ok(())
    }
}

/// One large anchor whose help shows on the compass side the pointer chose.
fn tooltip_sides() -> Result<Element, RuntimeError> {
    Ok(section(
        "tooltip-sides",
        "Where help appears",
        [
            intro(
                "sides-help",
                "Rest the pointer on a tile for half a second. The letters show the preferred side. The center prefers north. If space is tight, help opens on another side. Move to another tile to try a different side.",
            ),
            Element::new(
                "sides-target",
                HelpCompass {
                    help: PartTooltip::new().shadow_role(pert_ui::Shadow::POPUP, ColorRole::Shadow),
                    anchor: None,
                },
            ),
        ],
    ))
}
