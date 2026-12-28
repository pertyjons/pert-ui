//! The gauge's line of text below its scale.
use super::{Gauge, Reading};
use pert_ui::*;

pub(super) type Format = Box<dyn Fn(f32) -> String>;

/// The height the line takes, none while it is not shown.
pub(super) fn height<E>(
    shown: bool,
    text: impl FnOnce(&str, TextStyle) -> Result<TextLayout, E>,
) -> Result<f32, E> {
    if shown {
        Ok(text("0", TextStyle::Monospace)?.size().height())
    } else {
        Ok(0.)
    }
}

impl Gauge {
    /// The room for the scale itself, above the line.
    pub(super) fn face(&self, p: &Painter) -> Result<Size, DrawError> {
        let size = p.size();
        let line = height(self.readout.is_some(), |text, style| {
            p.text(text, None, style)
        })?;
        let below = line.min(size.height() / 2.);
        Ok(Size::new(size.width(), size.height() - below)?)
    }

    /// Draws, below a face that ends at `top`, the value in the middle and each
    /// end of the scale below its place in `ends`.
    pub(super) fn paint_readout(
        &self,
        p: &mut Painter,
        top: f32,
        ends: [f32; 2],
    ) -> Result<(), DrawError> {
        let Some(format) = &self.readout else {
            return Ok(());
        };
        let size = p.size();
        let line = Rect::new(0., top, size.width(), size.height() - top)?;
        if line.is_empty() {
            return Ok(());
        }
        let (value, role) = match self.needles[0].reading {
            Reading::Sample {
                value,
                quiet: false,
            } => (format(value), ColorRole::OnSurface),
            Reading::Sample { value, .. } => (format(value), ColorRole::Muted),
            _ => ("–".to_owned(), ColorRole::Muted),
        };
        let gap = p.metric(MetricRole::ItemGap);
        let value = p
            .fitted_text(
                &value,
                size.width(),
                TextStyle::Monospace,
                TextOverflow::Ellipsis,
            )?
            .into_layout();
        let left = ((size.width() - value.size().width()) / 2.).max(0.);
        let right = left + value.size().width();
        let limits = [self.scale.minimum(), self.scale.maximum()];
        let mut labels = Vec::new();
        for (limit, center) in limits.into_iter().zip(ends) {
            let label = p.text(&format(limit), None, TextStyle::MonospaceCaption)?;
            let width = label.size().width();
            let x = (center - width / 2.).clamp(0., (size.width() - width).max(0.));
            if x + width + gap <= left || x >= right + gap {
                labels.push((x, label));
            }
        }
        let (ink, muted) = (p.color(role), p.color(ColorRole::Muted));
        p.with_clip(line, |p| {
            for (x, label) in labels {
                let y = top + (line.height() - label.size().height()) / 2.;
                label.paint(p, Point::new(x, y)?, muted)?;
            }
            value.paint(p, Point::new(left, top)?, ink)
        })
    }
}
