//! A live gradient draft shared by the preview and the group assignment buttons.
use crate::gallery::{label, section};
use pert_ui::{
    AppError, Gradient, GradientError, GradientExtend, GradientSpace, PaintGroup, PaintRole,
    ThemeCoord, ThemePaint, ThemePoint, component::*, prelude::*,
};

pub(super) const SURFACES: &[(PaintRole, &str)] = {
    use PaintRole::*;
    &[
        (ButtonFrame, "Button · resting"),
        (ButtonFrameHover, "Button · hovered"),
        (ButtonFramePressed, "Button · pressed"),
        (ButtonFrameDisabled, "Button · disabled"),
        (SelectFrame, "Select · resting"),
        (SelectFrameHover, "Select · hovered"),
        (SelectFrameDisabled, "Select · disabled"),
        (MultiSelectFrame, "Multi-select · resting"),
        (MultiSelectFrameHover, "Multi-select · hovered"),
        (MultiSelectFrameDisabled, "Multi-select · disabled"),
        (PanelBackground, "Panel / container"),
        (PopupBackground, "Popup · background"),
        (FloatingTitle, "Floating title · resting"),
        (FloatingTitleHover, "Floating title · hovered"),
    ]
};

// The public list also includes future roles, which get a fallback caption.
fn surface_title(role: PaintRole) -> String {
    SURFACES
        .iter()
        .find(|(candidate, _)| *candidate == role)
        .map_or_else(|| format!("{role:?}"), |(_, name)| (*name).to_owned())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Direction {
    Solid,
    Horizontal,
    Vertical,
    Diagonal,
    Angled,
    Radial,
}

// A point relative to the surface, with optional offsets in logical pixels.
#[derive(Clone, Copy, PartialEq)]
struct Placement {
    fraction: [f32; 2],
    offset: [f32; 2],
}

impl Placement {
    fn relative(x: f32, y: f32) -> Self {
        Self {
            fraction: [x, y],
            offset: [0.; 2],
        }
    }
    fn theme(self) -> Result<ThemePoint, GradientError> {
        Ok(ThemePoint::new(
            ThemeCoord::new(self.fraction[0], self.offset[0])?,
            ThemeCoord::new(self.fraction[1], self.offset[1])?,
        ))
    }
    fn at(self, size: Size) -> [f32; 2] {
        [
            self.fraction[0] * size.width() + self.offset[0],
            self.fraction[1] * size.height() + self.offset[1],
        ]
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Geometry {
    Solid,
    Linear {
        from: Placement,
        to: Placement,
    },
    Ellipse {
        center: Placement,
        radii: Placement,
        inner: f32,
    },
}

#[derive(Clone, Copy, PartialEq)]
struct Draft {
    geometry: Geometry,
    space: GradientSpace,
    extend: GradientExtend,
    start: Color,
    middle: Option<(f32, Color)>,
    end: Color,
}

impl Draft {
    fn stops(self) -> impl Iterator<Item = (f32, Color)> {
        std::iter::once((0., self.start))
            .chain(self.middle)
            .chain([(1., self.end)])
    }

    fn recipe(self) -> Result<ThemePaint, GradientError> {
        let stops: Vec<_> = self.stops().map(|(at, color)| (at, color.into())).collect();
        let paint = match self.geometry {
            Geometry::Solid => return Ok(ThemePaint::solid(self.start)),
            Geometry::Linear { from, to } => ThemePaint::linear(from.theme()?, to.theme()?, stops),
            Geometry::Ellipse {
                center,
                radii,
                inner,
            } => ThemePaint::radial(center.theme()?, radii.theme()?, inner, stops),
        }?;
        Ok(paint.with_space(self.space).with_extend(self.extend))
    }
}

struct Preview {
    draft: ReadSignal<Draft>,
    current: Draft,
}

impl Component for Preview {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.current = cx.read_paint(&self.draft)?;
        Ok(())
    }

    fn inspect(&self) -> ComponentDetails {
        let kind = match self.current.geometry {
            Geometry::Solid => "Solid",
            Geometry::Linear { .. } => "Linear gradient",
            Geometry::Ellipse { .. } => "Elliptical gradient",
        };
        let colors = if matches!(self.current.geometry, Geometry::Solid) {
            self.current.start.to_hex()
        } else {
            self.current
                .stops()
                .map(|(at, color)| format!("{} at {:.0}%", color.to_hex(), at * 100.))
                .collect::<Vec<_>>()
                .join(", ")
        };
        ComponentDetails {
            semantics: Some(Semantics::new(SemanticRole::Image).name(format!("{kind}: {colors}"))),
            ..ComponentDetails::default()
        }
    }

    fn measure(&self, _: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(space.width().unwrap_or(420.).min(420.), 84.)?)
    }

    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let size = p.size();
        if size.width() == 0. || size.height() == 0. {
            return Ok(());
        }
        let stops: Vec<_> = self.current.stops().collect();
        let gradient = match self.current.geometry {
            Geometry::Solid => {
                p.fill_rect(Rect::from_size(size), self.current.start);
                return Ok(());
            }
            Geometry::Linear { from, to } => {
                let [x, y] = from.at(size);
                let [u, v] = to.at(size);
                Gradient::linear(Point::new(x, y)?, Point::new(u, v)?, stops)
            }
            Geometry::Ellipse {
                center,
                radii,
                inner,
            } => {
                let [x, y] = center.at(size);
                let [rx, ry] = radii.at(size);
                Gradient::radial(Point::new(x, y)?, Size::new(rx, ry)?, inner, stops)
            }
        }?
        .with_space(self.current.space)
        .with_extend(self.current.extend);
        p.fill_rect(Rect::from_size(size), gradient);
        Ok(())
    }
}

pub(crate) fn editor(ui: &Runtime, status: &Signal<String>) -> Result<Element, AppError> {
    let start = ui.signal(Color::from_srgb8(50, 90, 150, 255));
    let middle = ui.signal(Color::from_srgb8(104, 100, 164, 255));
    let end = ui.signal(Color::from_srgb8(72, 142, 143, 255));
    let use_middle = ui.signal(false);
    let position = ui.signal(50_i64);
    let direction = ui.signal(Direction::Horizontal);
    let angle = ui.signal(45_i64);
    let length = ui.signal(80_i64);
    let cx = ui.signal(50_i64);
    let cy = ui.signal(50_i64);
    let rx = ui.signal(50_i64);
    let ry = ui.signal(50_i64);
    let inner = ui.signal(0_i64);
    let space = ui.signal(GradientSpace::Oklab);
    let extend = ui.signal(GradientExtend::Pad);
    let geometry = ReadSignal::combine(
        (&direction, &angle, &length, &cx, &cy, &rx, &ry, &inner),
        |&(direction, degrees, length, cx, cy, rx, ry, inner)| {
            let percent = |n: i64| n as f32 / 100.;
            let center = Placement::relative(percent(cx), percent(cy));
            match direction {
                Direction::Solid => Geometry::Solid,
                Direction::Radial => Geometry::Ellipse {
                    center,
                    radii: Placement::relative(percent(rx), percent(ry)),
                    inner: percent(inner),
                },
                Direction::Angled => {
                    let (sin, cos) = (degrees as f32).to_radians().sin_cos();
                    let half = length as f32 / 2.;
                    Geometry::Linear {
                        from: Placement {
                            offset: [-half * cos, -half * sin],
                            ..center
                        },
                        to: Placement {
                            offset: [half * cos, half * sin],
                            ..center
                        },
                    }
                }
                Direction::Horizontal | Direction::Vertical | Direction::Diagonal => {
                    Geometry::Linear {
                        from: Placement::relative(0., 0.),
                        to: Placement::relative(
                            f32::from(direction != Direction::Vertical),
                            f32::from(direction != Direction::Horizontal),
                        ),
                    }
                }
            }
        },
    )?;
    let angled = direction.map(|d| *d == Direction::Angled)?;
    let ellipse = direction.map(|d| *d == Direction::Radial)?;
    let positioned = direction.map(|d| matches!(d, Direction::Angled | Direction::Radial))?;
    let number = |key, title, value: Signal<i64>, low, high| -> Result<Element, AppError> {
        Ok(Element::new(
            key,
            InlineInteger::new(value)
                .label(title)
                .range(low, high)?
                .stepper(true),
        ))
    };
    let placement = Column::new([
        Element::new(
            "angle-settings",
            View::new(Element::new(
                "fields",
                Wrap::new([
                    number("gradient-angle", "Angle (°)", angle, 0, 360)?,
                    number("gradient-length", "Length (px)", length, 1, 2048)?,
                ]),
            ))
            .visible_signal(angled),
        ),
        Element::new(
            "center-settings",
            View::new(Element::new(
                "fields",
                Wrap::new([
                    number("gradient-center-x", "Center X (%)", cx, 0, 100)?,
                    number("gradient-center-y", "Center Y (%)", cy, 0, 100)?,
                ]),
            ))
            .visible_signal(positioned),
        ),
        Element::new(
            "ellipse-settings",
            View::new(Element::new(
                "fields",
                Wrap::new([
                    number("gradient-radius-x", "Radius X (%)", rx, 1, 200)?,
                    number("gradient-radius-y", "Radius Y (%)", ry, 1, 200)?,
                    number("gradient-inner", "Inner radius (%)", inner, 0, 99)?,
                ]),
            ))
            .visible_signal(ellipse),
        ),
    ]);
    let draft = ReadSignal::combine(
        (
            &start,
            &middle,
            &end,
            &use_middle,
            &position,
            geometry,
            &space,
            &extend,
        ),
        |&(start, color, end, enabled, percent, geometry, space, extend)| Draft {
            geometry,
            space,
            extend,
            start,
            middle: enabled.then_some((percent as f32 / 100., color)),
            end,
        },
    )?;
    let picker = |key, title, color: &Signal<Color>, enabled: Permission| {
        Element::new(
            key,
            Row::new([
                label("caption", title),
                Element::new(
                    "picker",
                    ColorPicker::new(color)
                        .name(title)
                        .enabled(enabled)
                        .into_popover(),
                ),
            ])
            .gap(MetricRole::ItemGap),
        )
    };
    let ramp = direction.map(|geometry| *geometry != Direction::Solid)?;
    let middle_enabled = Permission::from(use_middle.read_only()).and(ramp.clone());
    let colors = [
        picker(
            "gradient-start",
            "Start color",
            &start,
            Permission::allowed(),
        ),
        picker("gradient-end", "End color", &end, ramp.clone().into()),
        Element::new(
            "gradient-use-middle",
            Checkbox::new(&use_middle, "Middle stop").enabled(ramp.clone()),
        ),
        picker(
            "gradient-middle",
            "Middle color",
            &middle,
            middle_enabled.clone(),
        ),
        Element::new(
            "gradient-position",
            InlineInteger::new(position)
                .label("Middle (%)")
                .range(1, 99)?
                .stepper(true)
                .enabled(middle_enabled),
        ),
    ];
    let assignments = [
        (
            "assign-controls",
            "Apply to controls",
            PaintGroup::ControlSurface,
        ),
        (
            "assign-titles",
            "Apply to titles",
            PaintGroup::HeaderSurface,
        ),
        ("assign-panels", "Apply to panels", PaintGroup::PanelSurface),
    ]
    .map(|(key, title, group)| {
        let theme = ui.theme();
        let draft = draft.clone();
        let status = status.clone();
        Button::new(title, move |_| {
            let paint = draft.get()?.recipe().map_err(ApplicationError::new)?;
            let mode = theme.mode()?;
            theme.set_group_paint(mode, group, paint)?;
            status.set(format!("Applied the paint to {group:?} in {mode:?} mode."))
        })
        .key(key)
    });
    let all = {
        let theme = ui.theme();
        let draft = draft.clone();
        let status = status.clone();
        Button::new("Apply to every surface", move |_| {
            let mode = theme.mode()?;
            let recipe = draft.get()?.recipe().map_err(ApplicationError::new)?;
            let mut groups = Vec::new();
            for &role in PaintRole::ALL {
                if let Some(group) = role.group() {
                    if !groups.contains(&group) {
                        theme.set_group_paint(mode, group, recipe.clone())?;
                        groups.push(group);
                    }
                    theme.reset_paint(mode, role)?;
                } else {
                    theme.set_paint(mode, role, recipe.clone())?;
                }
            }
            status.set(format!(
                "Applied the paint to every surface in {mode:?} mode."
            ))
        })
        .key("assign-every-surface")
    };
    let selected = ui.signal(PaintRole::ButtonFrame);
    let tiles = PaintRole::ALL
        .iter()
        .map(|&role| -> Result<Element, RuntimeError> {
            let title = surface_title(role);
            let selected = selected.clone();
            let caption = selected.map(move |current| {
                if *current == role {
                    RichText::new().icon(Icon::Check).gap().text(title.clone())
                } else {
                    RichText::from(title.clone())
                }
            })?;
            let sample = Container::default()
                .background_paint_role(role)
                .preferred_size(Size::from([150, 25]));
            let sample = if role == PaintRole::FloatingTitleHover {
                Container::new(sample.key("overlay"))
                    .background_paint_role(PaintRole::FloatingTitle)
            } else {
                sample
            };
            Ok(Element::new(
                format!("surface-{role:?}"),
                Column::new([
                    sample.border_role(ColorRole::Outline).key("fill"),
                    Button::new(caption, move |_| selected.set(role))
                        .frameless()
                        .key("choose"),
                ]),
            ))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let role_actions = [
        {
            let selected = selected.clone();
            let draft = draft.clone();
            let theme = ui.theme();
            let status = status.clone();
            Button::new("Apply to selected surface", move |_| {
                let role = selected.get()?;
                let mode = theme.mode()?;
                theme.set_paint(
                    mode,
                    role,
                    draft.get()?.recipe().map_err(ApplicationError::new)?,
                )?;
                status.set(format!("Applied the paint to {role:?} in {mode:?} mode."))
            })
            .key("assign-role")
        },
        {
            let theme = ui.theme();
            let status = status.clone();
            let selected = selected.clone();
            Button::new("Clear surface override", move |_| {
                let mode = theme.mode()?;
                let role = selected.get()?;
                theme.reset_paint(mode, role)?;
                status.set(format!("Cleared the {role:?} override in {mode:?} mode."))
            })
            .key("clear-role")
        },
    ];
    let group_reset = {
        let theme = ui.theme();
        let status = status.clone();
        let selected = selected.clone();
        let grouped = selected.map(|role| role.group().is_some())?;
        Button::new("Clear selected family's finish", move |_| {
            if let Some(group) = selected.get()?.group() {
                let mode = theme.mode()?;
                theme.reset_group_paint(mode, group)?;
                status.set(format!(
                    "Restored the {group:?} palette fills in {mode:?} mode."
                ))?;
            }
            Ok(())
        })
        .enabled(grouped)
        .key("reset-selected-family")
    };
    let active = ui
        .theme()
        .mode_binding()?
        .map(|mode| format!("{mode:?} mode"))?;
    let target = selected.map(|role| format!("Selected surface · {}", surface_title(*role)))?;
    let overview = section(
        "surface-overview",
        "Current surface fills",
        [
            label("mode", active),
            Element::new("surface-grid", Wrap::new(tiles)),
        ],
    );
    let draft_editor = section(
        "gradient-editor",
        "Draft paint",
        [
            label("editing-target", target),
            Element::new(
                "gradient-direction",
                InlineSelect::new(
                    ui,
                    direction,
                    [
                        Choice::new(Direction::Solid, "Solid color"),
                        Choice::new(Direction::Horizontal, "Left to right"),
                        Choice::new(Direction::Vertical, "Top to bottom"),
                        Choice::new(Direction::Diagonal, "Diagonal"),
                        Choice::new(Direction::Angled, "Custom angle"),
                        Choice::new(Direction::Radial, "Ellipse"),
                    ],
                )?
                .label("Geometry"),
            ),
            Element::new("gradient-placement", placement),
            Element::new(
                "gradient-sampling",
                Wrap::new([
                    InlineSelect::new(
                        ui,
                        space,
                        [
                            Choice::new(GradientSpace::Oklab, "Oklab"),
                            Choice::new(GradientSpace::Linear, "Linear RGB"),
                            Choice::new(GradientSpace::Srgb, "sRGB"),
                        ],
                    )?
                    .enabled(ramp.clone())
                    .label("Interpolation")
                    .key("gradient-space"),
                    InlineSelect::new(
                        ui,
                        extend,
                        [
                            Choice::new(GradientExtend::Pad, "Hold ends"),
                            Choice::new(GradientExtend::Repeat, "Repeat"),
                            Choice::new(GradientExtend::Reflect, "Mirror"),
                        ],
                    )?
                    .enabled(ramp)
                    .label("Outside stops")
                    .key("gradient-extend"),
                ]),
            ),
            Element::new("gradient-stops", Wrap::new(colors)),
            Element::new(
                "gradient-preview",
                Preview {
                    current: draft.get()?,
                    draft,
                },
            ),
            label(
                "gradient-assignment-help",
                "Choose a family, or replace every surface fill in this mode (including individual overrides).",
            ),
            Element::new(
                "gradient-assignments",
                Wrap::new(assignments.into_iter().chain([all, group_reset])),
            ),
            label(
                "gradient-role-help",
                "An individual override takes precedence over the family finish.",
            ),
            Element::new("gradient-role-actions", Wrap::new(role_actions)),
        ],
    );
    let limits = SizeLimits::new(Size::ZERO, Constraints::new(Some(534.), None)?)?;
    Ok(Element::new(
        "paint-workspace",
        Form::new([
            Container::new(overview)
                .size_limits(limits)
                .key("surface-list"),
            Container::new(draft_editor)
                .size_limits(limits)
                .key("draft-controls"),
        ]),
    ))
}
