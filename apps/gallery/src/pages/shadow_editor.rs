//! The shadow editor: one `Shadow` cast by text, a box or a path, its
//! parameters on sliders, a few effects to start from and the code that makes
//! what the preview shows.
use crate::card::{Beside, Sheet, choose, page, panel, pick};
use crate::code::CodePanel;
use crate::gallery::label;
use pert_ui::{component::*, parameter::*, prelude::*};
use std::rc::Rc;

type Choices = &'static [(&'static str, &'static str)];

const CASTERS: Choices = &[
    ("text", "Text"),
    ("box", "Box"),
    ("inner", "Inner"),
    ("stroke", "Line"),
    ("fill", "Star"),
];
const COLORS: Choices = &[
    ("shadow", "Theme shadow"),
    ("primary", "Primary"),
    ("secondary", "Secondary"),
    ("text", "Text color"),
    ("black", "Black"),
    ("white", "White"),
];

/// The size of the preview's text, in logical pixels.
const TEXT_SIZE: f32 = 44.0;

/// A starting point: the parameters of one kind of effect.
#[derive(PartialEq)]
struct Effect {
    key: &'static str,
    name: &'static str,
    blur: f32,
    x: f32,
    y: f32,
    spread: f32,
    color: &'static str,
    opacity: f32,
}
impl Effect {
    fn values(&self) -> [f32; 5] {
        [self.blur, self.x, self.y, self.spread, self.opacity]
    }
}

const EFFECTS: [Effect; 5] = [
    Effect {
        key: "drop",
        name: "Drop shadow",
        blur: 4.0,
        x: 4.0,
        y: 5.0,
        spread: 0.0,
        color: "black",
        opacity: 0.9,
    },
    Effect {
        key: "hard",
        name: "Hard shadow",
        blur: 0.0,
        x: 4.0,
        y: 4.0,
        spread: 0.0,
        color: "secondary",
        opacity: 1.0,
    },
    Effect {
        key: "glow",
        name: "Glow",
        blur: 12.0,
        x: 0.0,
        y: 0.0,
        spread: 2.0,
        color: "primary",
        opacity: 1.0,
    },
    Effect {
        key: "outline",
        name: "Outline",
        blur: 0.0,
        x: 0.0,
        y: 0.0,
        spread: 2.0,
        color: "primary",
        opacity: 1.0,
    },
    Effect {
        key: "lifted",
        name: "Lifted",
        blur: 11.0,
        x: 0.0,
        y: 16.0,
        spread: 3.0,
        color: "black",
        opacity: 0.9,
    },
];

/// Keep the readout, preset match, preview and code on the same steps.
#[derive(Clone, Copy)]
enum Precision {
    HalfPixel,
    FivePercent,
}
impl Precision {
    fn round(self, value: f32) -> f32 {
        let scale = match self {
            Self::HalfPixel => 2.,
            Self::FivePercent => 20.,
        };
        let rounded = (value * scale).round() / scale;
        if rounded == 0. { 0. } else { rounded }
    }
}

const RANGES: [(&str, f32, f32, Precision); 5] = [
    ("Blur radius", 0.0, 32.0, Precision::HalfPixel),
    ("Offset x", -24.0, 24.0, Precision::HalfPixel),
    ("Offset y", -24.0, 24.0, Precision::HalfPixel),
    ("Spread", -8.0, 16.0, Precision::HalfPixel),
    ("Opacity", 0.0, 1.0, Precision::FivePercent),
];

/// What the editor shows, with the slider values rounded to the steps the
/// code names, so the preview and the code agree.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ShadowSettings {
    caster: &'static str,
    blur: f32,
    x: f32,
    y: f32,
    spread: f32,
    color: &'static str,
    opacity: f32,
    text: String,
}

/// The shadow's color: a theme role that follows the theme, or a literal.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Tint {
    Role(ColorRole),
    Literal(Color),
}

/// A number as Rust source, always with a decimal point.
fn number(value: f32) -> String {
    format!("{value:?}")
}

impl ShadowSettings {
    /// Compare the rounded editor values. Presets leave the caster and its
    /// text alone, but set every slider, even opacity for a theme color.
    fn preset(&self) -> Option<&'static Effect> {
        let values = [self.blur, self.x, self.y, self.spread, self.opacity];
        EFFECTS
            .iter()
            .find(|effect| effect.color == self.color && effect.values() == values)
    }

    fn shadow(&self) -> Result<Shadow, crate::GalleryError> {
        let mut shadow = Shadow::new(Length::new(self.blur)?);
        if self.x != 0.0 || self.y != 0.0 {
            shadow = shadow.with_offset(Point::new(self.x, self.y)?);
        }
        if self.spread != 0.0 {
            shadow = shadow.with_spread(self.spread)?;
        }
        Ok(shadow)
    }
    fn shadow_code(&self) -> String {
        let mut code = format!("Shadow::new(Length::new({})?)", number(self.blur));
        if self.x != 0.0 || self.y != 0.0 {
            code.push_str(&format!(
                "\n    .with_offset(Point::new({}, {})?)",
                number(self.x),
                number(self.y)
            ));
        }
        if self.spread != 0.0 {
            code.push_str(&format!("\n    .with_spread({})?", number(self.spread)));
        }
        code
    }
    fn tint(&self) -> Result<Tint, crate::GalleryError> {
        Ok(match self.color {
            "primary" => Tint::Role(ColorRole::Primary),
            "secondary" => Tint::Role(ColorRole::Secondary),
            "text" => Tint::Role(ColorRole::OnSurface),
            "black" => Tint::Literal(Color::from_linear(0.0, 0.0, 0.0, self.opacity)?),
            "white" => Tint::Literal(Color::from_linear(1.0, 1.0, 1.0, self.opacity)?),
            _ => Tint::Role(ColorRole::Shadow),
        })
    }
    fn role_code(&self) -> Option<&'static str> {
        match self.color {
            "primary" => Some("ColorRole::Primary"),
            "secondary" => Some("ColorRole::Secondary"),
            "text" => Some("ColorRole::OnSurface"),
            "black" | "white" => None,
            _ => Some("ColorRole::Shadow"),
        }
    }
    fn literal_code(&self) -> String {
        let channel = if self.color == "white" { "1.0" } else { "0.0" };
        format!(
            "Color::from_linear({channel}, {channel}, {channel}, {})?",
            number(self.opacity)
        )
    }

    /// The code that builds what [`Self::show`] shows.
    fn code(&self) -> String {
        let shadow = format!("let shadow = {};", self.shadow_code());
        let (method, color) = match self.role_code() {
            Some(role) => ("shadow_role", role.to_owned()),
            None => ("shadow", self.literal_code()),
        };
        match self.caster {
            "box" => format!(
                "{shadow}\nContainer::new(Element::new(\"content\", Column::new([])))\n    \
                 .preferred_size(Size::new(160.0, 96.0)?)\n    \
                 .background_role(ColorRole::Surface)\n    \
                 .border_role(ColorRole::PanelBorder)\n    \
                 .{method}(shadow, {color})\n    .key(\"sample\")"
            ),
            "inner" | "stroke" | "fill" => {
                let (figure, draw) = if self.caster == "inner" {
                    (
                        "let rect = Rect::new(60.0, 12.0, 160.0, 96.0)?;\n    let shape = Shape::rounded(Length::from(16));",
                        "p.fill_shape(rect, shape, p.color(ColorRole::Surface).mix(Color::WHITE, 0.19)?)?;\n    p.inner_shadow_shape(rect, shape, shadow, color);\n    Ok(())",
                    )
                } else if self.caster == "stroke" {
                    (
                        "let trace = (0..=64)\n        .map(|i| {\n            let t = i as f32 / 64.0;\n            Point::new(16.0 + 248.0 * t, 60.0 - 36.0 * (t * 12.0).sin())\n        })\n        .collect::<Result<Vec<_>, _>>()?;\n    let figure = Path::polyline(trace)?;\n    let style = StrokeStyle::new(Length::new(4.0)?)\n        .with_cap(LineCap::Round)\n        .with_join(LineJoin::Round);",
                        "p.shadow_path(&figure, VectorStyle::Stroke(style), shadow, color)?;\n    p.stroke_path(&figure, style, p.color(ColorRole::OnSurface))",
                    )
                } else {
                    (
                        "let star = (0..10)\n        .map(|i| {\n            let angle = std::f32::consts::PI * (i as f32 / 5.0 - 0.5);\n            let radius = if i % 2 == 0 { 48.0 } else { 20.0 };\n            Point::new(140.0 + radius * angle.cos(), 60.0 + radius * angle.sin())\n        })\n        .collect::<Result<Vec<_>, _>>()?;\n    let figure = Path::polygon(star)?;",
                        "p.shadow_path(&figure, VectorStyle::Fill(FillRule::NonZero), shadow, color)?;\n    p.fill_path(&figure, FillRule::NonZero, p.color(ColorRole::OnSurface))",
                    )
                };
                let color = match self.role_code() {
                    Some(role) => format!("p.color({role})"),
                    None => self.literal_code(),
                };
                format!(
                    "// In a component's paint, which a 280 × 120 size measures:\nfn paint(&self, p: &mut Painter) -> Result<(), DrawError> {{\n    {figure}\n    {}\n    let color = {color};\n    {draw}\n}}",
                    shadow.replace("\n    ", "\n        ")
                )
            }
            _ => format!(
                "{shadow}\nlet text = TextSpan::new({:?}).size(Length::new({})?);\nLabel::new(RichText::new().span(text))\n    \
                 .{method}(shadow, {color})\n    .key(\"sample\")",
                self.text,
                number(TEXT_SIZE)
            ),
        }
    }

    /// The preview: the caster with its shadow.
    fn show(&self) -> Result<Element, crate::GalleryError> {
        let shadow = self.shadow()?;
        let tint = self.tint()?;
        Ok(match self.caster {
            "box" => {
                let card = Container::new(Element::new("content", Column::new([])))
                    .preferred_size(Size::new(160.0, 96.0)?)
                    .background_role(ColorRole::Surface)
                    .border_role(ColorRole::PanelBorder);
                match tint {
                    Tint::Role(role) => card.shadow_role(shadow, role),
                    Tint::Literal(color) => card.shadow(shadow, color),
                }
                .key("sample")
            }
            "inner" | "stroke" | "fill" => Figure {
                kind: match self.caster {
                    "inner" => FigureKind::Well,
                    "stroke" => FigureKind::Wave,
                    _ => FigureKind::Star,
                },
                shadow,
                tint,
            }
            .key("sample"),
            _ => {
                let text = TextSpan::new(self.text.clone()).size(Length::new(TEXT_SIZE)?);
                let label = Label::new(RichText::new().span(text));
                match tint {
                    Tint::Role(role) => label.shadow_role(shadow, role),
                    Tint::Literal(color) => label.shadow(shadow, color),
                }
                .key("sample")
            }
        })
    }
}

#[derive(Clone, Copy, PartialEq)]
enum FigureKind {
    Well,
    Wave,
    Star,
}

/// A custom drawing whose shadow follows the editor settings.
#[derive(PartialEq)]
struct Figure {
    kind: FigureKind,
    shadow: Shadow,
    tint: Tint,
}
impl Component for Figure {
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        if *self == next {
            return None;
        }
        *self = next;
        Some(Invalidation::Paint)
    }
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(280.0, 120.0)?)
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let color = match self.tint {
            Tint::Role(role) => p.color(role),
            Tint::Literal(color) => color,
        };
        if self.kind == FigureKind::Well {
            let rect = Rect::new(60.0, 12.0, 160.0, 96.0)?;
            let shape = Shape::rounded(Length::from(16));
            p.fill_shape(
                rect,
                shape,
                p.color(ColorRole::Surface).mix(Color::WHITE, 0.19)?,
            )?;
            p.inner_shadow_shape(rect, shape, self.shadow, color);
            Ok(())
        } else if self.kind == FigureKind::Star {
            let star = (0..10)
                .map(|i| {
                    let angle = std::f32::consts::PI * (i as f32 / 5.0 - 0.5);
                    let radius = if i % 2 == 0 { 48.0 } else { 20.0 };
                    Point::new(140.0 + radius * angle.cos(), 60.0 + radius * angle.sin())
                })
                .collect::<Result<Vec<_>, _>>()?;
            let figure = Path::polygon(star)?;
            p.shadow_path(
                &figure,
                VectorStyle::Fill(FillRule::NonZero),
                self.shadow,
                color,
            )?;
            p.fill_path(&figure, FillRule::NonZero, p.color(ColorRole::OnSurface))
        } else {
            let trace = (0..=64)
                .map(|i| {
                    let t = i as f32 / 64.0;
                    Point::new(16.0 + 248.0 * t, 60.0 - 36.0 * (t * 12.0).sin())
                })
                .collect::<Result<Vec<_>, _>>()?;
            let figure = Path::polyline(trace)?;
            let style = StrokeStyle::new(Length::new(4.0)?)
                .with_cap(LineCap::Round)
                .with_join(LineJoin::Round);
            p.shadow_path(&figure, VectorStyle::Stroke(style), self.shadow, color)?;
            p.stroke_path(&figure, style, p.color(ColorRole::OnSurface))
        }
    }
    fn inspect(&self) -> ComponentDetails {
        let name = match self.kind {
            FigureKind::Well => "A rounded box with the edited inner shadow",
            FigureKind::Star => "A star casting the edited shadow",
            FigureKind::Wave => "A wave casting the edited shadow",
        };
        ComponentDetails {
            semantics: Some(Semantics::new(SemanticRole::Image).name(name)),
            ..ComponentDetails::default()
        }
    }
}

/// The room around the preview, so a wide shadow shows whole.
struct Stage(Vec<Element>);
impl Stage {
    const HEIGHT: f32 = 240.0;
}
impl Component for Stage {
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        // Keep a steady backdrop between the black shadows and light ink
        // in dark mode, even when switching presets.
        let backdrop = p
            .color(ColorRole::SurfaceContainer)
            .mix(Color::WHITE, 0.10)?;
        p.fill_rect(Rect::from_size(p.size()), backdrop);
        Ok(())
    }
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.0)
    }
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(&self, cx: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        let child = cx.measure(0, Constraints::new(space.width(), None)?)?;
        let width = space.width().unwrap_or(child.width());
        Ok(Size::new(width, child.height().max(Self::HEIGHT))?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        let child = cx.measure(0, Constraints::new(Some(size.width()), None)?)?;
        let width = child.width().min(size.width());
        let height = child.height().min(size.height());
        let x = ((size.width() - width) / 2.0).round();
        let y = ((size.height() - height) / 2.0).round();
        cx.place(0, Rect::new(x, y, width, height)?)
    }
}

/// The Shadow editor page.
pub(crate) fn shadow_editor(ui: &mut Runtime) -> Result<Element, crate::GalleryError> {
    let first = &EFFECTS[0];
    let starts = first.values();
    let mut parameters = Vec::new();
    let mut hosts = Vec::new();
    for (index, ((name, low, high, _), start)) in RANGES.into_iter().zip(starts).enumerate() {
        let id = ParameterId::new(2, 10 + index as u128, name.to_lowercase().replace(' ', "-"))?;
        let (parameter, host) = ui.parameter(id, ParameterSpec::new(name, low, high, start)?)?;
        parameters.push(parameter);
        hosts.push(host);
    }
    let hosts = Rc::new(hosts);
    let caster = ui.signal("text");
    let color = ui.signal(first.color);
    let text = ui.signal(String::from("Shadow"));
    let value = |index: usize| -> Result<ReadSignal<f32>, RuntimeError> {
        let (_, _, _, precision) = RANGES[index];
        parameters[index]
            .snapshot()
            .map(move |snapshot| precision.round(snapshot.effective))
    };
    let (blur, x, y, spread, opacity) = (value(0)?, value(1)?, value(2)?, value(3)?, value(4)?);
    let settings = ReadSignal::combine(
        (&caster, &blur, &x, &y, &spread, &color, &opacity, &text),
        |(caster, blur, x, y, spread, color, opacity, text)| ShadowSettings {
            caster,
            blur: *blur,
            x: *x,
            y: *y,
            spread: *spread,
            color,
            opacity: *opacity,
            text: text.clone(),
        },
    )?;

    let preset = settings.map(ShadowSettings::preset)?;
    let title = preset.map(|matched| {
        format!(
            "Preset · {}",
            matched.map_or("Custom", |effect| effect.name)
        )
    })?;
    let mut effects = Vec::new();
    for effect in &EFFECTS {
        let (hosts, color) = (hosts.clone(), color.clone());
        // Both markers occupy the same icon slot so a change never reflows
        // the buttons under a pointer or a keyboard gesture.
        let caption = preset.map(move |matched| {
            let mark = if *matched == Some(effect) {
                Icon::RadioChecked
            } else {
                Icon::RadioUnchecked
            };
            RichText::new().icon(mark).gap().text(effect.name)
        })?;
        effects.push(
            Button::new(caption, move |_| {
                for (host, value) in hosts.iter().zip(effect.values()) {
                    host.write_base(value)?;
                }
                color.set(effect.color)
            })
            .key(format!("effect-{}", effect.key)),
        );
    }
    let sliders = parameters
        .iter()
        .zip(RANGES)
        .map(|(parameter, (name, _, _, precision))| {
            let format = NumberFormat::new(
                "-24.00",
                move |value| format!("{:.2}", precision.round(value)),
                |text| text.parse().map_err(|_| NumberInputError::InvalidNumber),
            );
            choose(
                name,
                Slider::new(parameter.clone())
                    .format(format)
                    .show_value(true)
                    .key("control"),
            )
        });
    let options = Column::new(
        [
            choose(
                "Cast by",
                SegmentedControl::new(
                    &caster,
                    CASTERS
                        .iter()
                        .map(|(value, name)| Choice::new(*value, *name)),
                )?
                .key("control"),
            ),
            Field::new(Wrap::new(effects).key("effects"))
                .label(title)
                .key("bench-start-from"),
        ]
        .into_iter()
        .chain(sliders)
        .chain([
            pick(ui, "Color", &color, COLORS)?,
            label(
                "opacity-note",
                "Opacity applies to black and white; a theme role keeps its own.",
            ),
            choose("Text", TextField::new(&text).key("control")),
        ]),
    )
    .align(Align::Stretch)
    .key("shadow-options");

    // Each caster is another kind of component, so it is keyed apart, in a
    // column, which does not clip the shadow as a container would.
    let preview = Dynamic::new(settings.clone(), |_, settings| {
        let shown = settings
            .show()
            .unwrap_or_else(|error| label("sample", format!("Not possible: {error}")));
        Column::new([shown]).key(settings.caster)
    })
    .key("shadow-preview")
    .structural();
    let stage = Container::new(Stage(vec![preview]).key("shadow-stage"))
        .background_role(ColorRole::SurfaceContainer)
        .border_role(ColorRole::PanelBorder)
        .key("shadow-frame");
    let code = CodePanel::bound(settings.map(ShadowSettings::code)?)
        .key("shadow-code")
        .with_searchable(false);
    let detail = Sheet::new([stage, code])
        .full()
        .gap(MetricRole::ItemGap)
        .key("shadow-detail");
    Ok(page([panel(
        "shadow-editor",
        "Shadow editor",
        [
            label(
                "shadow-about",
                "Choose Box for an outer shadow or Inner to shade the inside of a rounded box. Try Glow with both offsets at zero for an even rim. The code follows the preview.",
            ),
            Beside::new(options, 280.0, detail, 320.0).key("shadow-body"),
        ],
    )]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(caster: &'static str, color: &'static str) -> ShadowSettings {
        ShadowSettings {
            caster,
            blur: 6.0,
            x: 3.0,
            y: -4.5,
            spread: 2.0,
            color,
            opacity: 0.5,
            text: String::from("Shadow"),
        }
    }

    #[test]
    fn the_code_names_every_parameter_and_the_color() {
        for (caster, _) in CASTERS {
            for (color, _) in COLORS {
                let code = settings(caster, color).code();
                assert!(code.contains("Shadow::new(Length::new(6.0)?)"), "{code}");
                assert!(code.contains("Point::new(3.0, -4.5)"), "{code}");
                assert!(code.contains(".with_spread(2.0)?"), "{code}");
                match *color {
                    "black" | "white" => assert!(code.contains(", 0.5)?"), "{code}"),
                    _ => assert!(code.contains("ColorRole::"), "{code}"),
                }
            }
        }
    }

    #[test]
    fn a_plain_shadow_leaves_out_what_it_does_not_change() {
        let mut plain = settings("text", "shadow");
        (plain.x, plain.y, plain.spread) = (0.0, 0.0, 0.0);
        let code = plain.code();
        assert!(
            !code.contains("with_offset") && !code.contains("with_spread"),
            "{code}"
        );
    }

    #[test]
    fn presets_leave_a_visible_shadow_on_every_caster() -> Result<(), Box<dyn std::error::Error>> {
        use pert_ui::{ThemeMode, Viewport, cpu::CpuRenderer};

        let render = |mode, settings: &ShadowSettings| -> Result<_, Box<dyn std::error::Error>> {
            let mut ui = crate::noto_runtime();
            ui.theme().set_mode(mode)?;
            ui.set_viewport(Viewport::new(320., Stage::HEIGHT, 1.)?)?;
            let sample = Column::new([settings.show()?]).key("caster");
            ui.mount_tree(Stage(vec![sample]).key("stage"))?;
            ui.flush(ui.now())?;
            Ok(CpuRenderer::new().render(&ui.paint()?)?)
        };
        for mode in [ThemeMode::Dark, ThemeMode::Light] {
            for (caster, _) in CASTERS {
                let mut sample = settings(caster, "black");
                sample.opacity = 0.;
                let plain = render(mode, &sample)?;
                for effect in &EFFECTS {
                    let shaded = render(
                        mode,
                        &ShadowSettings {
                            blur: effect.blur,
                            x: effect.x,
                            y: effect.y,
                            spread: effect.spread,
                            color: effect.color,
                            opacity: effect.opacity,
                            ..sample.clone()
                        },
                    )?;
                    // Require a patch of changed pixels, not just faint blur
                    // tails or a few antialiased edges.
                    let changed = shaded
                        .pixels()
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .zip(plain.pixels().as_chunks::<4>().0)
                        .filter(|(a, b)| (0..3).any(|c| a[c].abs_diff(b[c]) >= 24))
                        .count();
                    assert!(
                        changed >= 80,
                        "{mode:?} {caster} {}: {changed}",
                        effect.name
                    );
                }
            }
        }
        Ok(())
    }

    #[test]
    fn every_effect_is_within_the_slider_ranges() {
        for effect in &EFFECTS {
            let values = effect.values();
            for ((name, low, high, precision), value) in RANGES.into_iter().zip(values) {
                assert_eq!(precision.round(value), value);
                assert!((low..=high).contains(&value), "{} {name}", effect.name);
            }
            assert!(COLORS.iter().any(|(key, _)| *key == effect.color));
        }
    }
}
