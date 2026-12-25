use super::*;

// Clip against each edge before converting to the scene's f32 coordinates.
fn polygon(mut vertices: Vec<Pixel>, width: f64, height: f64, reach: f64) -> Vec<Pixel> {
    for (x_axis, edge, lower) in [
        (true, -reach, true),
        (true, width + reach, false),
        (false, -reach, true),
        (false, height + reach, false),
    ] {
        let Some(mut prev) = vertices.last().copied() else {
            break;
        };
        let coord = |p: Pixel| if x_axis { p.0 } else { p.1 };
        let inside = |p| {
            if lower {
                coord(p) >= edge
            } else {
                coord(p) <= edge
            }
        };
        let mut out = Vec::new();
        for next in vertices {
            if inside(prev) != inside(next) {
                let t = (edge - coord(prev)) / (coord(next) - coord(prev));
                out.push(if x_axis {
                    (edge, prev.1 + (next.1 - prev.1) * t)
                } else {
                    (prev.0 + (next.0 - prev.0) * t, edge)
                });
            }
            if inside(next) {
                out.push(next);
            }
            prev = next;
        }
        vertices = out;
    }
    vertices
}
impl Axes {
    fn filled(&self, points: Vec<Pixel>, reach: f64, out: &mut Vec<Mark>) -> Result<(), DrawError> {
        let clipped = polygon(points, self.x.extent(), self.y.extent(), reach);
        if clipped.len() >= 3 {
            let points = clipped
                .into_iter()
                .map(|p| self.local(p))
                .collect::<Result<Vec<_>, _>>()?;
            out.push(Mark::Fill(Path::polygon(points)?));
        }
        Ok(())
    }

    fn segment(
        &self,
        a: Pixel,
        b: Pixel,
        reach: f64,
        out: &mut Vec<Mark>,
    ) -> Result<(), DrawError> {
        if let Some((start, end)) = clip(a, b, self.x.extent(), self.y.extent(), reach) {
            out.push(Mark::Line(Path::polyline([
                self.local(start)?,
                self.local(end)?,
            ])?));
        }
        Ok(())
    }

    pub(super) fn marks(&self, s: &PlotSeries, scale: f64) -> Result<Vec<Mark>, DrawError> {
        let mut out = Vec::new();
        let reach = s.style.reach(scale);
        let (w, h) = (self.x.extent(), self.y.extent());
        match &s.kind {
            Kind::Line => return self.line(s, scale),
            Kind::Horizontal(y) => {
                let y = self.y.pixel(*y)?;
                self.segment((0., y), (w, y), reach, &mut out)?;
            }
            Kind::Vertical(x) => {
                let x = self.x.pixel(*x)?;
                self.segment((x, 0.), (x, h), reach, &mut out)?;
            }
            Kind::Points => {
                if let Some(run) = s.runs().first() {
                    let left = self.x.value(-reach)?;
                    let right = self.x.value(w + reach)?;
                    let start = run.partition_point(|p| p.0 < left);
                    for &p in run[start..].iter().take_while(|p| p.0 <= right) {
                        let px = self.pixel(p)?;
                        if px.1 >= -reach && px.1 <= h + reach {
                            let at = self.local(px)?;
                            out.push(Mark::Dot(Rect::new(at.x() - 3., at.y() - 3., 6., 6.)?));
                        }
                    }
                }
            }
            Kind::Bars(level, bars) => {
                let base = self.y.pixel(*level)?.clamp(-reach, h + reach);
                let left = self.x.value(-reach)?;
                let right = self.x.value(w + reach)?;
                let first = bars.partition_point(|b| b.1 < left);
                for &(a, b, y) in bars[first..].iter().take_while(|b| b.0 <= right) {
                    let x1 = self.x.pixel(a)?.max(-reach);
                    let x2 = self.x.pixel(b)?.min(w + reach);
                    let tip = self.y.pixel(y)?.clamp(-reach, h + reach);
                    let rect = Rect::from_corners(self.local((x1, base))?, self.local((x2, tip))?)?;
                    if !rect.is_empty() {
                        out.push(Mark::Bar(rect));
                    }
                }
            }
            Kind::Band(top) => {
                for run in reduce::reduced_runs(s, self.x, scale, reach)? {
                    let i = s.runs().partition_point(|r| r[r.len() - 1].0 < run[0].0);
                    let mut lower = Vec::new();
                    let mut upper = Vec::new();
                    for &sample in run.iter() {
                        let j = s.runs()[i].partition_point(|p| p.0 < sample.0);
                        lower.push(self.pixel(sample)?);
                        upper.push(self.pixel((sample.0, top[i][j]))?);
                    }
                    if lower.len() == 1 {
                        self.segment(lower[0], upper[0], reach, &mut out)?;
                    } else {
                        lower.extend(upper.into_iter().rev());
                        self.filled(lower, reach, &mut out)?;
                    }
                }
            }
            Kind::Area(level) => {
                let base = self.y.pixel(*level)?;
                for run in reduce::reduced_runs(s, self.x, scale, reach)? {
                    let first = self.pixel(run[0])?;
                    if run.len() == 1 {
                        if first.1 >= -reach && first.1 <= h + reach {
                            let at = self.local(first)?;
                            out.push(Mark::Dot(Rect::new(at.x() - 3., at.y() - 3., 6., 6.)?));
                        }
                        continue;
                    }
                    let mut lobe = vec![(first.0, base), first];
                    let mut prev = first;
                    for &p in run.iter().skip(1) {
                        let next = self.pixel(p)?;
                        if (prev.1 < base) != (next.1 < base) {
                            let t = (base - prev.1) / (next.1 - prev.1);
                            let cross = (prev.0 + (next.0 - prev.0) * t, base);
                            lobe.push(cross);
                            self.filled(lobe, reach, &mut out)?;
                            lobe = vec![cross];
                        }
                        lobe.push(next);
                        prev = next;
                    }
                    lobe.push((prev.0, base));
                    self.filled(lobe, reach, &mut out)?;
                }
            }
        }
        Ok(out)
    }
}
