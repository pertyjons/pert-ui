//! Live metric specimens. The drawing reads the same theme roles as the
//! controls. A fixed viewport keeps extreme edits from enlarging the form.
use MetricRole::*;
use pert_ui::{Gradient, component::*};

#[derive(Clone, Copy)]
pub(super) enum Diagram {
    Corners,
    Text,
    Spacing,
    Controls,
    Tabs,
    Tooltip,
    Scrollbar,
    Meters,
}

impl Component for Diagram {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }

    fn measure(&self, _: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(space.width().unwrap_or(272.), 120.)?)
    }

    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let bounds = Rect::from_size(p.size());
        if bounds.is_empty() {
            return Ok(());
        }
        p.fill_rect(bounds, p.color(ColorRole::SurfaceContainer));
        p.with_clip(bounds, |p| match self {
            Self::Corners => corners(p),
            Self::Text => type_sample(p),
            Self::Spacing => spacing(p),
            Self::Controls => controls(p),
            Self::Tabs => tabs(p),
            Self::Tooltip => tooltip(p),
            Self::Scrollbar => scrollbar(p),
            Self::Meters => meters(p),
        })
    }
}

fn caption(p: &mut Painter, text: &str, x: f32, y: f32) -> Result<(), DrawError> {
    let line = p.text(text, None, TextStyle::Caption)?;
    line.paint(
        p,
        Point::new(x - line.size().width() / 2., y - line.size().height() / 2.)?,
        p.color(ColorRole::OnSurface),
    )
}

fn corners(p: &mut Painter) -> Result<(), DrawError> {
    let shape = Shape::rounded(Length::new(p.metric(CornerRadius))?);
    let offset = (p.size().width() / 4.).min(66.);
    let mid = p.size().width() / 2.;
    for (x, role, ink, title) in [
        (mid - offset, BorderWidth, ColorRole::Outline, "Border"),
        (mid + offset, FocusWidth, ColorRole::FocusRing, "Focus"),
    ] {
        let rect = Rect::new(x - 44., 22., 88., 54.)?;
        p.fill_shape(rect, shape, p.color(ColorRole::Surface))?;
        p.draw_shape(
            rect,
            shape,
            ShapeStyle::border(Length::new(p.metric(role))?, p.color(ink)),
        )?;
        caption(p, title, x, 96.)?;
    }
    Ok(())
}

fn type_sample(p: &mut Painter) -> Result<(), DrawError> {
    let mut y = 8.;
    for (style, text) in [
        (TextStyle::Heading, "Heading"),
        (TextStyle::Body, "Body text for a paragraph"),
        (TextStyle::Caption, "Caption under a figure"),
        (TextStyle::Micro, "Micro label"),
        (TextStyle::Monospace, "Mono  0123456789"),
    ] {
        let line = p.text(text, None, style)?;
        line.paint(p, Point::new(16., y)?, p.color(ColorRole::OnSurface))?;
        y += line.size().height() + 2.;
    }
    Ok(())
}

fn spacing(p: &mut Painter) -> Result<(), DrawError> {
    let margin = p.metric(ContentMargin);
    let pad = p.metric(GroupPadding);
    let gap = p.metric(ItemGap);
    let section = p.metric(SectionGap);
    let width = ((p.size().width() - 2. * margin - section) / 2.).max(0.);
    let height = (p.size().height() - 2. * margin).max(0.);
    let inner = (width - 2. * pad).max(0.);
    let ink = p.color(ColorRole::Primary);
    for left in [margin, margin + width + section] {
        let group = Rect::new(left, margin, width, height)?;
        p.fill_rect(group, p.color(ColorRole::Surface));
        p.with_clip(group, |p| {
            let x = left + pad;
            let y = margin + pad;
            p.icon(Icon::Folder, Rect::new(x, y, 16., 16.)?, ink)?;
            let indent = 16. + p.metric(IconGap);
            p.fill_rect(
                Rect::new(x + indent, y + 4., (inner - indent).max(0.), 8.)?,
                ink,
            );
            for (row, fraction) in [(0., 1.), (1., 0.7)] {
                let top = y + 16. + gap + row * (8. + gap);
                p.fill_rect(
                    Rect::new(x, top, inner * fraction, 8.)?,
                    p.color(ColorRole::Outline),
                );
            }
            Ok::<_, DrawError>(())
        })?;
    }
    Ok(())
}

fn controls(p: &mut Painter) -> Result<(), DrawError> {
    let mid = p.size().width() / 2.;
    let dx = (mid / 2.).min(66.);
    let width = p.metric(ControlWidth);
    let height = p.metric(ControlHeight);
    let icon = p.metric(IconSize);
    let padded = icon + 2. * p.metric(ControlPaddingX);
    let tall = icon + 2. * p.metric(ControlPaddingY);
    let shape = Shape::rounded(4.into());
    p.fill_shape(
        Rect::new(mid - dx - width / 2., 49. - height / 2., width, height)?,
        shape,
        p.color(ColorRole::Primary),
    )?;
    p.fill_shape(
        Rect::new(mid + dx - padded / 2., 49. - tall / 2., padded, tall)?,
        shape,
        p.color(ColorRole::PrimaryContainer),
    )?;
    p.icon(
        Icon::Settings,
        Rect::new(mid + dx - icon / 2., 49. - icon / 2., icon, icon)?,
        p.color(ColorRole::OnPrimaryContainer),
    )?;
    caption(p, "Minimum", mid - dx, 96.)?;
    caption(p, "Icon + padding", mid + dx, 96.)
}

fn tabs(p: &mut Painter) -> Result<(), DrawError> {
    let w = (p.size().width() - 24.).max(0.);
    let h = p.metric(TabHeight);
    let gap = p.metric(TabGap);
    let divider = p.metric(ResizeWidth);
    let surface = p.color(ColorRole::Surface);
    let tab = (w / 3.).min(84.);
    for (x, fill, ink, name) in [
        (12., surface, ColorRole::OnSurface, "Files"),
        (
            12. + tab + gap,
            p.color(ColorRole::PrimaryContainer),
            ColorRole::OnPrimaryContainer,
            "Edit",
        ),
    ] {
        let rect = Rect::new(x, 12., tab, h)?;
        p.fill_rect(rect, fill);
        let line = p.text(name, None, TextStyle::Caption)?;
        p.with_clip(rect, |p| {
            line.paint(
                p,
                rect.center()
                    .offset(-line.size().width() / 2., -line.size().height() / 2.)?,
                p.color(ink),
            )
        })?;
    }
    let body = Rect::new(12., 12. + h, w, (96. - h).max(0.))?;
    p.fill_rect(body, surface);
    p.fill_rect(
        Rect::new(
            body.center().x() - divider / 2.,
            body.y(),
            divider,
            body.height(),
        )?,
        p.color(ColorRole::Primary),
    );
    Ok(())
}

fn tooltip(p: &mut Painter) -> Result<(), DrawError> {
    let mid = p.size().width() / 2.;
    let pad = p.metric(TooltipPadding);
    let width = p.metric(TooltipMaxWidth).min((2. * mid - 12.).max(1.));
    let line = p.text(
        "Open the folder containing the selected sample",
        Some((width - 2. * pad).max(1.)),
        TextStyle::Caption,
    )?;
    let height = line.size().height() + 2. * pad;
    let rect = Rect::new(
        mid - width / 2.,
        78. - p.metric(TooltipGap) - height,
        width,
        height,
    )?;
    p.fill_shape(rect, Shape::rounded(4.into()), p.color(ColorRole::Tooltip))?;
    p.with_clip(rect, |p| {
        line.paint(
            p,
            Point::new(rect.x() + pad, rect.y() + pad)?,
            p.color(ColorRole::OnTooltip),
        )
    })?;
    p.fill_shape(
        Rect::new(mid - 28., 78., 56., 30.)?,
        Shape::rounded(4.into()),
        p.color(ColorRole::PrimaryContainer),
    )?;
    p.icon(
        Icon::Folder,
        Rect::new(mid - 9., 84., 18., 18.)?,
        p.color(ColorRole::OnPrimaryContainer),
    )
}

fn scrollbar(p: &mut Painter) -> Result<(), DrawError> {
    let lane = p.metric(ScrollbarLane);
    let thumb = p.metric(ScrollbarThumb);
    let length = p.metric(ScrollbarMinimumThumb).min(96.);
    let x = p.size().width() - 16. - lane / 2.;
    p.fill_rect(
        Rect::new(x - lane / 2., 12., lane, 96.)?,
        p.color(ColorRole::Outline),
    );
    p.fill_rect(
        Rect::new(x - thumb / 2., 60. - length / 2., thumb, length)?,
        p.color(ColorRole::Primary),
    );
    let mid = x / 2.;
    caption(p, "Lane", mid, 26.)?;
    caption(p, "Minimum thumb", mid, 60.)?;
    for (y, inset) in [(26., lane), (60., thumb)] {
        let start = mid + 60.;
        p.fill_rect(
            Rect::new(start, y, (x - inset / 2. - start).max(0.), 1.)?,
            p.color(ColorRole::OnSurface),
        );
    }
    Ok(())
}

fn meters(p: &mut Painter) -> Result<(), DrawError> {
    let mid = p.size().width() / 2.;
    let start = mid - 108.;
    let ink = p.color(ColorRole::Primary);
    let good = p.color(ColorRole::Success);
    let gold = p.color(ColorRole::Warning);
    let meter = p.metric(MeterThickness);
    let bar = p.metric(ProgressHeight);
    p.fill_rect(
        Rect::new(start, 32. - meter / 2., 96., meter)?,
        Gradient::linear(
            Point::new(start, 32.)?,
            Point::new(start + 96., 32.)?,
            [(0., good), (1., gold)],
        )?,
    );
    p.fill_rect(
        Rect::new(start, 64. - bar / 2., 96., bar)?,
        p.color(ColorRole::Outline),
    );
    p.fill_rect(Rect::new(start, 64. - bar / 2., 64., bar)?, ink);
    caption(p, "Level / progress", start + 48., 96.)?;
    let side = p.metric(ColorAreaSize) / 3.;
    let strip = p.metric(ColorStripThickness) / 3.;
    let x = mid + 60. - (side + strip + 6.) / 2.;
    if side > 0. {
        // Keep the gradient endpoints distinct even for subpixel edits.
        let span = side.max(1.);
        p.fill_rect(
            Rect::new(x, 48. - side / 2., side, side)?,
            Gradient::linear(
                Point::new(x, 48.)?,
                Point::new(x + span, 48.)?,
                [(0., Color::WHITE), (1., ink)],
            )?,
        );
        p.fill_rect(
            Rect::new(x + side + 6., 48. - side / 2., strip, side)?,
            Gradient::linear(
                Point::new(x, 48. - side / 2.)?,
                Point::new(x, 48. - side / 2. + span)?,
                [(0., ink), (0.5, good), (1., gold)],
            )?,
        );
    }
    caption(p, "Picker (1/3)", mid + 60., 96.)
}
