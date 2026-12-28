use crate::*;

struct Dot {
    corner: CornerPosition,
    color: ColorRole,
    source: ReadSignal<bool>,
    shown: bool,
}

/// A single child with passive status dots in its corners.
///
/// Reserves the theme's `ItemGap` on all sides, including while dots
/// are hidden. Dots use that margin and add no focus stop or action.
/// Keep the meaning in the child's caption or adjacent text as well.
/// Use a separate button for an actionable indicator.
///
/// ```
/// # use pert_ui_widgets as pert_ui;
/// use pert_ui::prelude::*;
/// let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(pert_ui::FontData::from_static(pert_ui_noto::SANS), pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO))?);
/// let dirty = ui.signal(true);
/// let save = Button::new("Save changes", |_| Ok(())).key("save");
/// let control = Badged::new(save)
///     .indicator(CornerPosition::TopRight, ColorRole::Primary, dirty.read_only());
/// ui.mount_tree(control.key("status"))?;
/// dirty.set(false)?;
/// ui.flush(std::time::Duration::ZERO)?;
/// # Ok::<(), RuntimeError>(())
/// ```
#[must_use]
pub struct Badged {
    frame: Container,
    dots: Vec<Dot>,
}
description_debug!(Badged);
impl Badged {
    /// Wraps one child with no indicators. The margin stays constant as
    /// indicators change. A zero item gap hides all dots.
    pub fn new(child: Element) -> Self {
        Self {
            frame: Container::new(child)
                .padding(MetricRole::ItemGap)
                .framing_content(),
            dots: Vec::new(),
        }
    }

    /// Sets the color and visibility binding for one corner, replacing its
    /// previous description. Changes to visibility request paint only.
    /// The signal belongs to the mounting runtime. A foreign signal reports
    /// [`RuntimeError::ForeignRuntime`] on update.
    pub fn indicator(
        mut self,
        corner: CornerPosition,
        color: ColorRole,
        visible: impl Into<ReadSignal<bool>>,
    ) -> Self {
        self.dots.retain(|d| d.corner != corner);
        self.dots.push(Dot {
            corner,
            color,
            source: visible.into(),
            shown: false,
        });
        self
    }
}
impl Component for Badged {
    fn presence(&self, children: &[Presence]) -> Presence {
        match children {
            [] | [Presence::Hidden] => Presence::Hidden,
            // The frame keeps its padding and dots around empty content.
            _ => Presence::Shown,
        }
    }
    fn take_children(&mut self) -> Vec<Element> {
        self.frame.take_children()
    }
    fn reconcile(&mut self, next: Self) -> Option<Invalidation> {
        if self.dots.len() == next.dots.len()
            && self.dots.iter().all(|d| {
                next.dots.iter().any(|n| {
                    n.corner == d.corner && n.color == d.color && n.source.same_source(&d.source)
                })
            })
        {
            return None;
        }
        self.dots = next.dots;
        Some(Invalidation::Paint)
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        for dot in &mut self.dots {
            dot.shown = cx.read_paint(&dot.source)?;
        }
        Ok(())
    }
    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
        self.frame.measure_limits(cx)
    }
    fn measure(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        self.frame.measure(cx, available)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        self.frame.arrange(cx, size)
    }
    fn paint_foreground(&self, p: &mut Painter) -> Result<(), DrawError> {
        let size = p.size();
        let d = p
            .metric(MetricRole::ItemGap)
            .min(size.width() * 0.5)
            .min(size.height() * 0.5);
        if d == 0. {
            return Ok(());
        }
        for dot in self.dots.iter().filter(|d| d.shown) {
            let right = size.width() - d;
            let bottom = size.height() - d;
            let (x, y) = match dot.corner {
                CornerPosition::TopLeft => (0., 0.),
                CornerPosition::TopRight => (right, 0.),
                CornerPosition::BottomRight => (right, bottom),
                CornerPosition::BottomLeft => (0., bottom),
                _ => continue,
            };
            p.fill_ellipse(Rect::new(x, y, d, d)?, p.color(dot.color))?;
        }
        Ok(())
    }
}
