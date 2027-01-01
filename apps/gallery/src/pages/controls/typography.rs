//! Text styles and a custom component that draws through `Painter`.
use crate::gallery::{intro, label, page, section};
use crate::samples::Canvas;
use pert_ui::component::*;
use pert_ui::prelude::*;

/// The size, in logical pixels, of a text style's metric, read when measured
/// and painted so that it follows the theme.
struct StyleSize(TextStyle);
impl StyleSize {
    fn text(size: f32) -> String {
        if size.fract() == 0.0 {
            format!("{size} px")
        } else {
            format!("{size:.1} px")
        }
    }
}
impl Component for StyleSize {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(&self, cx: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        let text = Self::text(cx.metric(self.0.metric()));
        Ok(cx.text(&text, None, TextStyle::MonospaceCaption)?.size())
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let text = Self::text(p.metric(self.0.metric()));
        let layout = p.text(&text, None, TextStyle::MonospaceCaption)?;
        let muted = p.color(ColorRole::Muted);
        layout.paint(p, Point::new(0.0, 0.0)?, muted)
    }
}

/// Every text style, largest first, with its name, its size and a sample.
fn specimen_ladder() -> Result<Element, RuntimeError> {
    let styles = [
        ("Heading", TextStyle::Heading, "Heading — Body family"),
        (
            "Body",
            TextStyle::Body,
            "Body — Åäö, café, Ελληνικά, Кириллица",
        ),
        ("Monospace", TextStyle::Monospace, "Monospace — 0123456789"),
        ("Caption", TextStyle::Caption, "Caption — supporting text"),
        (
            "MonospaceCaption",
            TextStyle::MonospaceCaption,
            "MonospaceCaption — 0123456789",
        ),
        (
            "Micro",
            TextStyle::Micro,
            "Micro — a small badge or tick label",
        ),
        (
            "MonospaceMicro",
            TextStyle::MonospaceMicro,
            "MonospaceMicro — 0123456789",
        ),
    ];
    let cells = styles.into_iter().flat_map(|(name, style, sample)| {
        [
            Label::new(name)
                .style(TextStyle::MonospaceCaption)
                .color_role(ColorRole::Muted)
                .key(format!("{name}-name")),
            StyleSize(style).key(format!("{name}-size")),
            Label::new(sample)
                .style(style)
                .key(format!("{name}-sample")),
        ]
    });
    Ok(Grid::new(
        [Track::CONTENT, Track::CONTENT, Track::weighted(1.0)?],
        cells,
    )?
    .column_gap(MetricRole::SectionGap)
    .row_gap(MetricRole::ItemGap)
    .key("ladder"))
}

pub(crate) fn typography(ui: &Runtime) -> Result<Element, crate::GalleryError> {
    Ok(page([
        crate::pages::bench::text_label(ui)?,
        section(
            "typography",
            "Typography",
            [
                intro(
                    "ladder-help",
                    "Each text style is a theme role with its own size metric, shown here in logical pixels; Shape & measurements changes them.",
                ),
                specimen_ladder()?,
                label(
                    "wrapping",
                    "Long labels wrap automatically. Resize this window to see text reflow while controls preserve their state.",
                ),
                Element::new(
                    "table",
                    Grid::new(
                        [
                            Track::CONTENT,
                            // Narrow enough to stay inside the section at the
                            // narrowest width the page sweep lays out.
                            Track::fixed(72.into()),
                            Track::fixed(88.into()),
                        ],
                        [
                            "Item", "Count", "Value", "Input A", "12", "0.25", "Input B", "8",
                            "-1.50", "Total", "20", "42.00",
                        ]
                        .into_iter()
                        .enumerate()
                        .map(|(i, text)| {
                            Element::new(
                                format!("cell-{i}"),
                                Label::new(text).style(TextStyle::Monospace),
                            )
                        }),
                    )?,
                ),
            ],
        ),
        section(
            "drawing",
            "Custom drawing through Painter",
            [
                intro(
                    "help",
                    "A custom component paints through Painter. Each panel uses one operation: solid rectangles, a clip that cuts a sun to its window, and a coverage mask tinted with a theme color. The colors are theme roles, so the drawing follows the theme.",
                ),
                Element::new("canvas", Canvas::new()?),
            ],
        ),
    ]))
}
