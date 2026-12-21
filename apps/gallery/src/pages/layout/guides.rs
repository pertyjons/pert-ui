//! Annotations for the working examples. Read the actual allocation after
//! layout, without duplicating the sizing rules of the containers.
use pert_ui::{Gradient, Notifier, component::*, prelude::*, windowing::SplitAxis};
use std::{
    cell::{Cell, OnceCell},
    rc::Rc,
};

#[derive(Clone, Copy, PartialEq)]
struct Allocation {
    rect: Rect,
    minimum: Size,
}

#[derive(Clone)]
struct Sample {
    notify: Rc<OnceCell<Notifier>>,
    value: Signal<Option<Allocation>>,
}
impl Sample {
    fn request(&self) {
        if let Some(notify) = self.notify.get() {
            notify.request();
        }
    }
}

/// A transparent single-child wrapper. The parent still sees the tile's
/// grow weight, intrinsic measurement and hard limits.
struct MeasureTile {
    tile: Option<Element>,
    sample: Sample,
    minimum: Cell<Size>,
}
impl Component for MeasureTile {
    fn take_children(&mut self) -> Vec<Element> {
        self.tile.take().into_iter().collect()
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.sample.notify.get_or_init(|| cx.notifier());
        Ok(())
    }
    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
        cx.limits(0)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        self.minimum.set(cx.measurement().limits(0)?.minimum());
        self.sample.request();
        cx.place(0, Rect::from_size(size))
    }
    fn deliver_notifications(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        if let (Some(at), Some(size)) = (cx.position_in_parent(), cx.size()) {
            self.sample.value.set_changed(Some(Allocation {
                rect: Rect::new(at.x(), at.y(), size.width(), size.height())?,
                minimum: self.minimum.get(),
            }))?;
        }
        Ok(())
    }
}

pub(in crate::pages) enum Guide {
    Row,
    Column,
    Wrap,
    Split(SplitAxis),
    Scroll(ReadSignal<Point>),
}

struct Diagram {
    content: Option<Element>,
    guide: Guide,
    samples: Vec<Sample>,
    placed: Vec<Allocation>,
    offset: Point,
}

impl Guide {
    pub(in crate::pages) fn around(self, ui: &impl StateOwner, content: Element) -> Element {
        let mut samples = Vec::new();
        let content = content.map_children(|tile| {
            let sample = Sample {
                notify: Rc::default(),
                value: ui.signal(None),
            };
            samples.push(sample.clone());
            let grow = tile.grow();
            let key = format!("measure-{}", tile.key());
            MeasureTile {
                tile: Some(tile),
                sample,
                minimum: Cell::new(Size::ZERO),
            }
            .key(key)
            .structural()
            .with_grow(grow)
        });
        Diagram {
            content: Some(content),
            guide: self,
            samples,
            placed: Vec::new(),
            offset: Point::ZERO,
        }
        .key("diagram")
        .structural()
    }
}

impl Component for Diagram {
    fn take_children(&mut self) -> Vec<Element> {
        self.content.take().into_iter().collect()
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.placed.clear();
        for sample in &self.samples {
            if let Some(placement) = cx.read_paint(&sample.value.read_only())? {
                self.placed.push(placement);
            }
        }
        if let Guide::Scroll(offset) = &self.guide {
            self.offset = cx.read_paint(offset)?;
        }
        Ok(())
    }
    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
        cx.limits(0)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        // A wider row can move a fixed-size tile without arranging it again.
        for sample in &self.samples {
            sample.request();
        }
        cx.place(0, Rect::from_size(size))
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        if matches!(self.guide, Guide::Split(_) | Guide::Scroll(_)) {
            return Ok(());
        }
        let size = p.size();
        if size.width() == 0. || size.height() == 0. {
            return Ok(());
        }
        let spare = p.color(ColorRole::Success).scale_alpha(0.13)?;
        p.fill_rect(
            Rect::from_size(size),
            Gradient::linear(
                Point::ZERO,
                Point::new(size.width(), size.height())?,
                [(0., spare), (1., spare.scale_alpha(0.25)?)],
            )?,
        );
        if let [first, .., last] = self.placed.as_slice() {
            let a = first.rect;
            let b = last.rect;
            let right = b.x() + b.width();
            let bottom = b.y() + b.height();
            let margins = match self.guide {
                Guide::Row => [
                    Rect::new(0., a.y(), a.x().max(0.), a.height())?,
                    Rect::new(right, b.y(), (size.width() - right).max(0.), b.height())?,
                ],
                Guide::Column => [
                    Rect::new(a.x(), 0., a.width(), a.y().max(0.))?,
                    Rect::new(b.x(), bottom, b.width(), (size.height() - bottom).max(0.))?,
                ],
                _ => [Rect::from_size(Size::ZERO); 2],
            };
            for margin in margins {
                dimension(
                    p,
                    margin,
                    matches!(self.guide, Guide::Column),
                    ColorRole::Success,
                )?;
            }
        }
        for pair in self.placed.windows(2) {
            let (a, b) = (pair[0].rect, pair[1].rect);
            let vertical = matches!(self.guide, Guide::Column)
                || matches!(self.guide, Guide::Wrap) && b.y() > a.y();
            let gap = if vertical {
                let start = a.y() + a.height();
                Rect::new(0., start, size.width(), (b.y() - start).max(0.))?
            } else {
                let start = a.x() + a.width();
                Rect::new(
                    start,
                    a.y().min(b.y()),
                    (b.x() - start).max(0.),
                    a.height().max(b.height()),
                )?
            };
            dimension(p, gap, vertical, ColorRole::Warning)?;
        }
        Ok(())
    }
    fn paint_foreground(&self, p: &mut Painter) -> Result<(), DrawError> {
        match self.guide {
            Guide::Split(axis) => {
                let vertical = axis == SplitAxis::TopBottom;
                for (i, pane) in self.placed.iter().enumerate() {
                    let r = pane.rect;
                    let min = pane.minimum;
                    let limit = if vertical {
                        Rect::new(
                            r.center().x() - r.width().min(36.) / 2.,
                            if i == 0 {
                                r.y()
                            } else {
                                r.y() + r.height() - min.height()
                            },
                            r.width().min(36.),
                            min.height(),
                        )?
                    } else {
                        Rect::new(
                            if i == 0 {
                                r.x()
                            } else {
                                r.x() + r.width() - min.width()
                            },
                            r.center().y() - r.height().min(36.) / 2.,
                            min.width(),
                            r.height().min(36.),
                        )?
                    };
                    dimension(p, limit, vertical, ColorRole::Warning)?;
                    let (extent, minimum) = if vertical {
                        (r.height(), min.height())
                    } else {
                        (r.width(), min.width())
                    };
                    let text = p.text(
                        &format!("{extent:.0} px   ·   min {minimum:.0}"),
                        None,
                        TextStyle::MonospaceCaption,
                    )?;
                    if text.size().width() + 16. <= r.width()
                        && text.size().height() + 60. <= r.height()
                    {
                        text.paint(
                            p,
                            Point::new(
                                r.center().x() - text.size().width() / 2.,
                                r.y() + r.height() - text.size().height() - 10.,
                            )?,
                            p.color(ColorRole::OnPrimaryContainer),
                        )?;
                    }
                }
            }
            Guide::Scroll(_) => {
                if let Some(content) = self.placed.first() {
                    let size = p.size();
                    let offset = self.offset;
                    let rect = content.rect;
                    let (w, h) = (size.width(), size.height());
                    if w < 24. || h < 24. {
                        return Ok(());
                    }
                    let tint = p.color(ColorRole::Primary).scale_alpha(0.48)?;
                    let clear = tint.scale_alpha(0.)?;
                    for (hidden, x, y, dx, dy) in [
                        (offset.y(), 0., 0., 0., 12.),
                        (rect.height() - h - offset.y(), 0., h, 0., -12.),
                        (offset.x(), 0., 0., 12., 0.),
                        (rect.width() - w - offset.x(), w, 0., -12., 0.),
                    ] {
                        if hidden > 0.5 {
                            let band = Rect::new(
                                x.min(x + dx),
                                y.min(y + dy),
                                if dx == 0. { w } else { 12. },
                                if dy == 0. { h } else { 12. },
                            )?;
                            p.fill_rect(
                                band,
                                Gradient::linear(
                                    Point::new(x, y)?,
                                    Point::new(x + dx, y + dy)?,
                                    [(0., tint), (1., clear)],
                                )?,
                            );
                        }
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
}

fn dimension(
    p: &mut Painter,
    rect: Rect,
    vertical: bool,
    role: ColorRole,
) -> Result<(), DrawError> {
    if rect.is_empty() {
        return Ok(());
    }
    let color = p.color(role);
    p.fill_rect(rect, color.scale_alpha(0.18)?);
    let at = rect.center();
    let (length, cross) = if vertical {
        (rect.height(), rect.width())
    } else {
        (rect.width(), rect.height())
    };
    if length < 2. || cross < 10. {
        return Ok(());
    }
    if role == ColorRole::Success && length >= 40. {
        let label = p.text(
            &format!("{length:.0} px"),
            None,
            TextStyle::MonospaceCaption,
        )?;
        let w = label.size().width();
        let h = label.size().height();
        if vertical && cross >= 2. * w + 16. && length >= h + 4. {
            label.paint(p, at.offset(6., -h / 2.)?, p.color(ColorRole::OnSurface))?;
        } else if !vertical && length >= w + 4. && cross >= 2. * h + 4. {
            label.paint(
                p,
                at.offset(-w / 2., -h - 2.)?,
                p.color(ColorRole::OnSurface),
            )?;
        }
    }
    let mark = |along, across, w, h| {
        if vertical {
            Rect::new(at.x() + across, rect.y() + along, h, w)
        } else {
            Rect::new(rect.x() + along, at.y() + across, w, h)
        }
    };
    p.fill_rect(mark(0., -0.5, length, 1.)?, color);
    for edge in [0., length - 1.] {
        p.fill_rect(mark(edge, -5., 1., 10.)?, color);
    }
    Ok(())
}
