//! A synthetic signal shared by the Welcome illustration and the vector player.
use pert_ui::{Gradient, component::*};
use std::f32::consts::TAU;

pub(super) fn draw(
    p: &mut Painter,
    size: Size,
    travel: f32,
    height_adjustment: f32,
    variant: u8,
) -> Result<(), DrawError> {
    let (w, h) = (size.width(), size.height());
    if w < 2. || h < 2. {
        return Ok(());
    }
    let rgb = |r, g, b| Color::from_srgb8(r, g, b, 255);
    let (low, high) = match variant {
        0 => (rgb(167, 96, 255), rgb(61, 245, 236)),
        1 => (rgb(254, 69, 148), rgb(255, 209, 94)),
        _ => (rgb(48, 136, 255), rgb(162, 255, 115)),
    };
    let origin = Point::default();
    let bottom = Point::new(0., h)?;
    let right = Point::new(w, 0.)?;
    let base = rgb(11, 15, 40);
    p.fill_rect(
        Rect::from_size(size),
        Gradient::linear(
            origin,
            Point::new(w, h)?,
            [
                (0., base.mix(low, 0.12)?),
                (0.54, base),
                (1., base.mix(high, 0.06)?),
            ],
        )?,
    );
    let unit = (h / 190.).clamp(0.7, 2.4);
    let grid = Color::WHITE.with_alpha(0.065)?;
    for i in 1..16 {
        p.fill_rect(Rect::new(w * i as f32 / 16., 0., 1., h)?, grid);
    }
    for i in 1..8 {
        p.fill_rect(Rect::new(0., h * i as f32 / 8., w, 1.)?, grid);
    }

    // Sample the same function for the glow, fill, curve and travelling tip.
    // The full wave repeats every five seconds at the default speed.
    let amplitude = 0.33 + height_adjustment * 0.14;
    let phase = (travel / 5.).rem_euclid(1.);
    let at = |u: f32, offset: f32| {
        let t = TAU * (u - phase) + offset;
        let signal = (3. * t).sin() * 0.64 + (5. * t + 0.9).sin() * 0.26 + (9. * t).cos() * 0.1;
        Point::new(
            w * u,
            h * (0.5 - amplitude * signal * (0.38 + 0.62 * (u * TAU * 0.5).sin())),
        )
    };
    let steps = (w / 2.).clamp(96., 512.) as usize;
    let curve = |offset| {
        (0..=steps)
            .map(|i| at(i as f32 / steps as f32, offset))
            .collect::<Result<Vec<_>, _>>()
    };
    let stroke = |width| {
        Ok::<_, DrawError>(StrokeStyle::new(Length::new(width)?).with_join(LineJoin::Round))
    };
    for (shift, ink) in [(0.23, low), (-0.2, high)] {
        p.stroke_polyline(&curve(shift)?, stroke(unit)?, ink.with_alpha(0.42)?)?;
    }
    let line = curve(0.)?;
    let area = Path::polygon(line.iter().copied().chain([Point::new(w, h)?, bottom]))?;
    p.fill_path(
        &area,
        FillRule::NonZero,
        Gradient::linear(
            origin,
            bottom,
            [
                (0., high.with_alpha(0.46)?),
                (0.58, low.with_alpha(0.18)?),
                (1., low.with_alpha(0.)?),
            ],
        )?,
    )?;
    let head = (0.735 + 2. * phase).fract();
    let tip = at(head, 0.)?;
    p.stroke_polyline(&line, stroke(6. * unit)?, low.with_alpha(0.14)?)?;
    p.stroke_polyline(
        &line,
        stroke(1.7 * unit)?,
        Gradient::linear(origin, right, [(0., low), (0.48, high), (1., low)])?,
    )?;
    // Stroke only the part behind the tip. Split the trail at the edge,
    // keeping the gradient in the same coordinates across both pieces.
    for u in [head, head + 1.] {
        let start = u - 0.25;
        if start >= 1. {
            continue;
        }
        let from = (start.max(0.) * steps as f32).floor() as usize;
        let to = (u.min(1.) * steps as f32).ceil() as usize;
        p.stroke_polyline(
            &line[from..=to],
            stroke(2.2 * unit)?,
            Gradient::linear(
                Point::new(w * start, 0.)?,
                Point::new(w * u, 0.)?,
                [
                    (0., high.with_alpha(0.)?),
                    (0.96, high),
                    (1., Color::WHITE),
                    (1., Color::WHITE.with_alpha(0.)?),
                ],
            )?,
        )?;
    }
    let radius = unit * 16.;
    for x in [tip.x(), tip.x() - w, tip.x() + w] {
        if x + radius <= 0. || x - radius >= w {
            continue;
        }
        let halo = Gradient::radial(
            Point::new(x, tip.y())?,
            Size::new(radius, radius)?,
            0.,
            [
                (0., Color::WHITE),
                (0.19, Color::WHITE),
                (0.2, high),
                (0.34, high.with_alpha(0.45)?),
                (1., high.with_alpha(0.)?),
            ],
        )?;
        p.fill_rect(
            Rect::new(x - radius, tip.y() - radius, 2. * radius, 2. * radius)?,
            halo,
        );
    }
    Ok(())
}
