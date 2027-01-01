//! Interactive gradient controls, a layered landscape and material samples.
use crate::GalleryError;
use crate::gallery::{intro, page, section};
use crate::pages::tools::desk::ThemeDesk;
use pert_ui::{
    Gradient, GradientExtend, PaintGroup, ThemePaint, ThemePoint, ThemeSource, component::*,
    parameter::*, prelude::*,
};

/// The size of a gradient swatch: as wide as its place, up to 480 pixels.
fn swatch_size(space: Constraints) -> Result<Size, RuntimeError> {
    Ok(Size::new(space.width().unwrap_or(480.).min(480.), 88.)?)
}
struct Swatch(Gradient);
/// The shared stops along a line across the whole painted width, so that
/// the stop marks below it sit where each color is.
struct Across;
impl Component for Across {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        swatch_size(space)
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let width = p.size().width().min(480.);
        let across = Gradient::linear(Point::default(), Point::new(width, 0.)?, stops())?;
        Swatch(across).paint(p)
    }
}
impl Component for Swatch {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        swatch_size(space)
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let size = p.size();
        let rect = Rect::new(0., 0., size.width().min(480.), size.height().min(88.))?;
        p.fill_shape(rect, Shape::rounded(Length::new(8.)?), self.0.clone())
    }
}
const STOPS: [(f32, [u8; 3]); 4] = [
    (0., [42, 61, 168]),
    (0.44, [138, 76, 213]),
    (0.75, [243, 102, 138]),
    (1., [255, 202, 112]),
];
fn stops() -> [(f32, Color); 4] {
    STOPS.map(|(at, color)| (at, rgb(color)))
}
/// The color stops as marks below a swatch as wide as the gradient's line,
/// each at its offset and in its color.
struct StopMarks;
impl Component for StopMarks {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(space.width().unwrap_or(480.).min(480.), 14.)?)
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        const MARK: f32 = 10.;
        let width = p.size().width().min(480.);
        let edge = p.color(ColorRole::OnSurface);
        for (at, color) in stops() {
            let x = (at * width - MARK / 2.).clamp(0., width - MARK);
            let mark = Rect::new(x, 2., MARK, MARK)?;
            p.fill_shape(mark, Shape::rounded(Length::new(2.)?), edge)?;
            let inner = Rect::new(x + 1.5, 3.5, MARK - 3., MARK - 3.)?;
            p.fill_shape(inner, Shape::rounded(Length::new(1.)?), color)?;
        }
        Ok(())
    }
}
/// Linear, radial and sweep gradients over the same stops, and a short
/// linear one, side by side, each named and with a line on its colors.
fn kinds() -> Result<Element, GalleryError> {
    const TWO: std::num::NonZeroU16 = std::num::NonZeroU16::new(2).unwrap();
    let round = Gradient::radial(Point::new(155., 44.)?, Size::from([250, 92]), 0., stops())
        .map_err(DrawError::from)?;
    let sweep =
        Gradient::sweep(Point::new(240., 44.)?, -90., 360., stops()).map_err(DrawError::from)?;
    let fixed = Gradient::linear(Point::default(), Point::new(40., 0.)?, stops())
        .map_err(DrawError::from)?;
    // `None` draws the shared stops across the swatch's own width.
    let kind = |key: &str, title: &str, about: &str, paint: Option<Gradient>, marks: bool| {
        let swatch = match paint {
            Some(paint) => Swatch(paint).key("swatch"),
            None => Across.key("swatch"),
        };
        let mut parts = vec![Label::new(title).key("name"), swatch];
        if marks {
            parts.push(StopMarks.key("stops"));
        }
        parts.push(
            Label::new(about)
                .style(TextStyle::Caption)
                .color_role(ColorRole::Muted)
                .key("kind-about"),
        );
        Column::new(parts).key(key)
    };
    Ok(section(
        "kinds",
        "Linear, radial and sweep",
        [
            intro(
                "kinds-help",
                "Three geometries over the same four color stops, which are marked under the linear one; it spans its whole width. Where a gradient's geometry ends, its extend mode decides the color: Pad, the default, keeps the end colors, as the short linear ramp shows.",
            ),
            Element::new(
                "kinds-grid",
                Grid::equal(
                    TWO,
                    Length::from(240),
                    [
                        kind(
                            "linear",
                            "Linear",
                            "Along a line from the left edge to the right.",
                            None,
                            true,
                        ),
                        kind(
                            "radial",
                            "Radial",
                            "Outward from a centre, here in a flattened ellipse.",
                            Some(round),
                            false,
                        ),
                        kind(
                            "sweep",
                            "Sweep",
                            "Around a centre, starting straight up; the seam is where the turn ends and begins.",
                            Some(sweep),
                            false,
                        ),
                        kind(
                            "fixed",
                            "Linear, only 40 px long",
                            "A linear gradient only 40 px long: Pad keeps its last color for the rest.",
                            Some(fixed),
                            false,
                        ),
                    ],
                )?,
            ),
        ],
    ))
}

#[derive(Clone, Copy, PartialEq)]
enum Sky {
    Afterglow,
    Fjord,
    Moonrise,
}

struct LandscapeColors {
    zenith: Color,
    haze: Color,
    light: Color,
    ridge: Color,
    water: Color,
}

fn rgb([r, g, b]: [u8; 3]) -> Color {
    Color::from_srgb8(r, g, b, 255)
}

impl Sky {
    fn next(self) -> Self {
        match self {
            Self::Afterglow => Self::Fjord,
            Self::Fjord => Self::Moonrise,
            Self::Moonrise => Self::Afterglow,
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::Afterglow => "Afterglow",
            Self::Fjord => "Arctic fjord",
            Self::Moonrise => "Moonrise",
        }
    }
    fn colors(self) -> LandscapeColors {
        let (zenith, haze, light, ridge, water) = match self {
            Self::Afterglow => (
                [47, 34, 98],
                [251, 137, 115],
                [255, 227, 158],
                [87, 55, 102],
                [45, 43, 96],
            ),
            Self::Fjord => (
                [10, 55, 93],
                [111, 216, 191],
                [221, 255, 205],
                [28, 96, 112],
                [14, 59, 87],
            ),
            Self::Moonrise => (
                [20, 20, 58],
                [155, 130, 201],
                [237, 231, 255],
                [63, 60, 108],
                [34, 32, 74],
            ),
        };
        LandscapeColors {
            zenith: rgb(zenith),
            haze: rgb(haze),
            light: rgb(light),
            ridge: rgb(ridge),
            water: rgb(water),
        }
    }
}

struct Landscape {
    palette: ReadSignal<Sky>,
    position: ReadSignal<f32>,
    sky: Sky,
    sun: f32,
}

impl Component for Landscape {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.sky = cx.read_paint(&self.palette)?;
        self.sun = cx.read_paint(&self.position)?;
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(space.width().unwrap_or(680.), 165.)?)
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        p.with_clip(Rect::from_size(p.size()), |p| {
            self.sky.paint_scene(p, self.sun)
        })
    }
}

pub(super) fn welcome_scene(p: &mut Painter) -> Result<(), DrawError> {
    Sky::Afterglow.paint_scene(p, 0.68)
}

impl Sky {
    fn paint_scene(self, p: &mut Painter, position: f32) -> Result<(), DrawError> {
        let size = p.size();
        let (w, h) = (size.width(), size.height());
        if w <= 0. || h <= 0. {
            return Ok(());
        }
        let c = self.colors();
        let horizon = h * 0.69;
        let sun = Point::new(
            w * (0.12 + 0.76 * position),
            h * (0.46 - 0.23 * (std::f32::consts::PI * position).sin()),
        )?;
        let sky = Gradient::linear(
            Point::default(),
            Point::new(0., horizon)?,
            [(0., c.zenith), (0.62, c.ridge), (1., c.haze)],
        )?;
        p.fill_rect(Rect::from_size(size), sky);
        let radius = 0.47 * h;
        let halo = Gradient::radial(
            sun,
            Size::new(radius, radius)?,
            0.,
            [
                (0., c.light),
                (0.25, c.light),
                (0.25, Color::from_srgb8(255, 225, 206, 82)),
                (1., Color::from_srgb8(255, 225, 206, 0)),
            ],
        )?;
        p.fill_rect(
            Rect::new(sun.x() - radius, sun.y() - radius, 2. * radius, 2. * radius)?,
            halo,
        );
        for (left, peak, top, right) in [
            (-0.10, 0.12, 0.46, 0.36),
            (0.11, 0.39, 0.59, 0.64),
            (0.49, 0.80, 0.43, 1.13),
            (0.76, 0.97, 0.55, 1.24),
        ] {
            p.fill_triangle(
                [
                    Point::new(w * left, horizon)?,
                    Point::new(w * peak, h * top)?,
                    Point::new(w * right, horizon)?,
                ],
                c.ridge,
            )?;
        }
        let water = Gradient::linear(
            Point::new(0., horizon)?,
            Point::new(0., h)?,
            [(0., c.haze), (0.18, c.ridge), (1., c.water)],
        )?;
        p.fill_rect(Rect::new(0., horizon, w, h - horizon)?, water);
        for (depth, half) in [(0.04, 0.34), (0.11, 0.24), (0.19, 0.16), (0.30, 0.09)] {
            let half = half * radius;
            let y = horizon + (h - horizon) * depth;
            let glint = Gradient::linear(
                Point::new(sun.x() - half, y)?,
                Point::new(sun.x() + half, y)?,
                [(0., c.haze), (0.5, c.light), (1., c.haze)],
            )?;
            p.fill_shape(
                Rect::new(sun.x() - half, y, 2. * half, 1.5)?,
                Shape::rounded(Length::from(1)),
                glint,
            )?;
        }
        Ok(())
    }
}

enum Finish {
    SpectrumRail,
    Enamel,
    OpalBorder { hovered: bool },
}

/// Paint the backdrop while the ordinary child owns input, focus and semantics.
struct GradientControl {
    child: Option<Element>,
    finish: Finish,
}
impl Component for GradientControl {
    fn take_children(&mut self) -> Vec<Element> {
        self.child.take().into_iter().collect()
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        if let Finish::OpalBorder { hovered } = &mut self.finish {
            *hovered = cx.hovered();
        }
        Ok(())
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let size = p.size();
        let (w, h) = (size.width(), size.height());
        if w <= 0. || h <= 0. {
            return Ok(());
        }
        let full = Rect::from_size(size);
        let rounded = Shape::rounded(Length::new(p.metric(MetricRole::CornerRadius))?);
        let (bounds, stops) = match self.finish {
            Finish::OpalBorder { .. } if p.focus_within() => (
                full,
                [rgb([28, 101, 105]), rgb([62, 76, 144]), rgb([119, 51, 114])],
            ),
            Finish::OpalBorder { .. } => {
                return p.fill_shape(full, rounded, p.color(ColorRole::Button));
            }
            Finish::SpectrumRail => {
                let height = h.min(20.);
                (
                    Rect::new(0., (h - height) / 2., w, height)?,
                    [
                        rgb([99, 83, 184]),
                        rgb([237, 128, 139]),
                        rgb([255, 205, 108]),
                    ],
                )
            }
            Finish::Enamel => (
                full,
                [rgb([67, 47, 143]), rgb([122, 56, 139]), rgb([141, 62, 84])],
            ),
        };
        let gradient = Gradient::linear(
            Point::default(),
            Point::new(w, 0.)?,
            [(0., stops[0]), (0.52, stops[1]), (1., stops[2])],
        )?;
        p.fill_shape(bounds, rounded, gradient)
    }
    fn paint_foreground(&self, p: &mut Painter) -> Result<(), DrawError> {
        let Finish::OpalBorder { hovered } = self.finish else {
            return Ok(());
        };
        let size = p.size();
        // Leave the button's keyboard focus ring visible outside the gradient.
        let inset = if p.focus_within() {
            p.metric(MetricRole::FocusWidth) + Painter::FOCUS_CONTRAST_WIDTH
        } else {
            0.
        };
        let w = size.width() - 2. * inset;
        let h = size.height() - 2. * inset;
        if w <= 0. || h <= 0. {
            return Ok(());
        }
        let rim = Gradient::linear(
            Point::new(inset, inset)?,
            Point::new(inset + w, inset + h)?,
            [
                (0., rgb([85, 236, 210])),
                (0.42, rgb([135, 177, 255])),
                (0.74, rgb([234, 150, 246])),
                (1., rgb([255, 204, 125])),
            ],
        )?;
        let mut style = ShapeStyle::border(Length::from(2), rim);
        if hovered {
            // The translucent wash lets the native pressed face show through.
            // Fade to clear around the caption for legibility in either theme.
            let wash = Gradient::linear(
                Point::new(inset, 0.)?,
                Point::new(inset + w, 0.)?,
                [
                    (0., Color::from_srgb8(255, 151, 77, 212)),
                    (0.45, Color::from_srgb8(255, 151, 77, 0)),
                    (0.55, Color::from_srgb8(52, 204, 191, 0)),
                    (1., Color::from_srgb8(52, 204, 191, 212)),
                ],
            )?;
            style = style.with_fill(wash);
        }
        p.draw_shape(
            Rect::new(inset, inset, w, h)?,
            Shape::rounded(Length::new(
                (p.metric(MetricRole::CornerRadius) - inset).max(0.),
            )?),
            style,
        )
    }
}

const INITIAL_SUN: f32 = 0.68;

/// A landscape that follows a palette and a parameter, with ordinary controls
/// over painted backdrops.
fn horizon(ui: &mut Runtime, id: ParameterId) -> Result<Element, GalleryError> {
    let palette = ui.signal(Sky::Afterglow);
    let (position, host) = ui.parameter(
        id,
        ParameterSpec::new("Sun position", 0_f32, 1., INITIAL_SUN)?,
    )?;
    let landscape = Element::new(
        "landscape",
        Landscape {
            palette: palette.read_only(),
            position: position.snapshot().map(|s| s.effective)?,
            sky: Sky::Afterglow,
            sun: INITIAL_SUN,
        },
    );
    let button_palette = palette.clone();
    let button = Button::new("Change sky", move |_| {
        button_palette.update(|sky| *sky = sky.next())
    })
    .frameless();
    let controls = Element::new(
        "sky-controls",
        Wrap::new([
            Element::new(
                "palette-button-surface",
                GradientControl {
                    child: Some(Element::new("next-sky", button)),
                    finish: Finish::Enamel,
                },
            ),
            Element::new(
                "reset-button-surface",
                GradientControl {
                    child: Some(Element::new(
                        "reset-sun",
                        Button::new("Reset sun", move |_| host.write_base(INITIAL_SUN)).frameless(),
                    )),
                    finish: Finish::OpalBorder { hovered: false },
                },
            ),
            Element::new(
                "sky-name",
                Label::new(palette.map(|p| p.name().to_owned())?),
            ),
        ]),
    );
    let slider = Element::new(
        "sun-rail",
        GradientControl {
            child: Some(Element::new("sun-position", Slider::new(position))),
            finish: Finish::SpectrumRail,
        },
    );
    Ok(section(
        "landscape-demo",
        "Horizon",
        [
            landscape,
            controls,
            Element::new("sun-label", Label::new("Sun position")),
            slider,
        ],
    ))
}

/// A paint for every control surface, applied to and removed from the theme.
fn control_surfaces(desk: &ThemeDesk) -> Result<Element, GalleryError> {
    let raised = ThemePaint::linear(
        ThemePoint::fraction(0., 0.)?,
        ThemePoint::fraction(0., 1.)?,
        [
            (0., ThemeSource::base_tone(0.08)?),
            (1., ThemeSource::base_tone(-0.12)?),
        ],
    )?;
    // The theme editor's handle, so that its undo and display cover these too.
    let (apply, reset) = (desk.clone(), desk.clone());
    let group = PaintGroup::ControlSurface;
    Ok(section(
        "control-theme",
        "Control surfaces",
        [
            Button::new("Apply raised controls", move |cx| {
                apply.replace(cx.now(), |theme| {
                    theme
                        .set_group_paint(theme.mode()?, group, raised.clone())
                        .map(|_| ())
                })
            })
            .key("apply-control-theme"),
            Button::new("Restore control surfaces", move |cx| {
                reset.replace(cx.now(), |theme| {
                    theme.reset_group_paint(theme.mode()?, group).map(|_| ())
                })
            })
            .key("reset-control-theme"),
        ],
    ))
}

/// What a gradient does past its geometry: mirrored and repeated stops.
fn materials() -> Result<Element, GalleryError> {
    let metal = Gradient::linear(
        Point::default(),
        Point::new(65., 28.)?,
        [
            (0., rgb([32, 47, 62])),
            (0.36, rgb([114, 151, 160])),
            (0.53, rgb([231, 240, 228])),
            (1., rgb([70, 86, 106])),
        ],
    )
    .map_err(DrawError::from)?
    .with_extend(GradientExtend::Reflect);
    let ink = rgb([35, 37, 66]);
    let coral = rgb([245, 136, 110]);
    let stripes = Gradient::linear(
        Point::default(),
        Point::new(30., 15.)?,
        [(0., ink), (0.55, ink), (0.55, coral), (1., coral)],
    )
    .map_err(DrawError::from)?
    .with_extend(GradientExtend::Repeat);
    let material = |key: &str, title: &str, paint| {
        Element::new(
            key,
            Column::new([
                Element::new("name", Label::new(title)),
                Element::new("sample", Swatch(paint)),
            ]),
        )
    };
    Ok(section(
        "materials",
        "Pattern & finish",
        [Element::new(
            "finishes",
            Wrap::new([
                material("metal", "Brushed silver · reflected light", metal),
                material("stripes", "Screen print · repeating hard stops", stripes),
            ]),
        )],
    ))
}

/// Overlapping shapes, which show that a group fades as one picture.
struct LayerOverlapSample;
impl Component for LayerOverlapSample {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(space.width().unwrap_or(280.).min(280.), 84.)?)
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let size = p.size();
        let sweep = Gradient::sweep(
            Point::new(size.width() * 0.5, size.height() * 0.5)?,
            -45.,
            360.,
            stops(),
        )?;
        p.fill_rect(Rect::from_size(size), sweep);
        p.fill_shape(
            Rect::new(14., 12., 120., 58.)?,
            Shape::rounded(Length::from(8)),
            rgb([42, 128, 224]),
        )?;
        p.fill_shape(
            Rect::new(82., 20., 120., 54.)?,
            Shape::rounded(Length::from(8)),
            rgb([238, 108, 77]),
        )
    }
}

fn clips_and_opacity(ui: &Runtime) -> Result<Element, GalleryError> {
    // Isolated group opacity and mixed rounded/cut child clipping.
    let group_opacity = ui.signal(Opacity::new(0.7)?);
    let clip_shape = Shape::RECTANGLE
        .with_corner(CornerPosition::TopLeft, Corner::round(Length::from(16)))
        .with_corner(CornerPosition::TopRight, Corner::cut(Length::from(14)))
        .with_corner(CornerPosition::BottomRight, Corner::round(Length::from(16)))
        .with_corner(CornerPosition::BottomLeft, Corner::cut(Length::from(14)));
    let clipped_card = Element::new(
        "clipped-group",
        Container::new(Element::new("overlap", LayerOverlapSample))
            .preferred_size(Size::new(280., 84.)?)
            .background_role(ColorRole::SurfaceContainer)
            .border_role(ColorRole::PanelBorder)
            .clip_shape(clip_shape)
            .opacity_signal(group_opacity.read_only()),
    );
    let op_button = |key: &str, label: &str, value: f32| {
        let sig = group_opacity.clone();
        Button::new(label, move |_| {
            let next = Opacity::new(value).unwrap_or(Opacity::OPAQUE);
            sig.set(next)
        })
        .key(key)
    };
    Ok(section(
        "clips-opacity",
        "Rounded clips & group opacity",
        [
            clipped_card,
            Element::new(
                "opacity-controls",
                Wrap::new([
                    op_button("opacity-100", "Opacity 100%", 1.0),
                    op_button("opacity-70", "Opacity 70%", 0.7),
                    op_button("opacity-35", "Opacity 35%", 0.35),
                ]),
            ),
        ],
    ))
}

pub(crate) fn gradients(
    ui: &mut Runtime,
    id: ParameterId,
    desk: &ThemeDesk,
) -> Result<Element, GalleryError> {
    Ok(page([
        horizon(ui, id)?,
        kinds()?,
        control_surfaces(desk)?,
        materials()?,
        clips_and_opacity(ui)?,
    ]))
}
