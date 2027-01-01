use super::*;

/// The part of a polygon inside every edge.
fn polygon(mut vertices: Vec<Pixel>, edges: [Edge; 4]) -> Vec<Pixel> {
    for edge in edges {
        let Some(mut previous) = vertices.last().copied() else {
            break;
        };
        let mut out = Vec::new();
        for next in vertices {
            if edge.holds(previous) != edge.holds(next) {
                out.push(edge.crossing(previous, next));
            }
            if edge.holds(next) {
                out.push(next);
            }
            previous = next;
        }
        vertices = out;
    }
    vertices
}
impl Axes {
    fn filled(&self, points: Vec<Pixel>, reach: f64, out: &mut Vec<Mark>) -> Result<(), DrawError> {
        let clipped = polygon(points, self.edges(reach));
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
        if let Some((start, end)) = clip(a, b, self.edges(reach)) {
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
        match &s.kind {
            Kind::Line => return self.line(s, scale),
            Kind::Horizontal(y) => {
                let y = self.y.pixel(*y)?;
                self.segment((0., y), (self.x.extent(), y), reach, &mut out)?;
            }
            Kind::Vertical(x) => {
                let x = self.x.pixel(*x)?;
                self.segment((x, 0.), (x, self.y.extent()), reach, &mut out)?;
            }
            Kind::Points => {
                let (left, right) = self.x.reached(reach)?;
                for (run, i) in s.within(left, right) {
                    out.extend(self.dot(s.runs()[run][i], reach)?);
                }
            }
            Kind::Bars(level, bars) => self.bars(*level, bars, reach, &mut out)?,
            Kind::Band(top) => {
                for run in reduce::reduced_runs(s, self.x, scale, reach)? {
                    self.band(s, top, &run, reach, &mut out)?;
                }
            }
            Kind::Area(level) => {
                let base = self.y.pixel(*level)?;
                for run in reduce::reduced_runs(s, self.x, scale, reach)? {
                    self.lobes(base, &run, reach, &mut out)?;
                }
            }
        }
        Ok(out)
    }

    fn bars(
        &self,
        level: f64,
        bars: &[(f64, f64, f64)],
        reach: f64,
        out: &mut Vec<Mark>,
    ) -> Result<(), DrawError> {
        let (w, h) = (self.x.extent(), self.y.extent());
        let base = self.y.pixel(level)?.clamp(-reach, h + reach);
        let (left, right) = self.x.reached(reach)?;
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
        Ok(())
    }

    /// The fill between a run's samples and its upper edge, `top` being that
    /// edge of every run.
    fn band(
        &self,
        s: &PlotSeries,
        top: &[Vec<f64>],
        run: &[(f64, f64)],
        reach: f64,
        out: &mut Vec<Mark>,
    ) -> Result<(), DrawError> {
        let i = s.run_from(run[0].0);
        let mut lower = Vec::new();
        let mut upper = Vec::new();
        for &sample in run {
            let j = s.runs()[i].partition_point(|p| p.0 < sample.0);
            lower.push(self.pixel(sample)?);
            upper.push(self.pixel((sample.0, top[i][j]))?);
        }
        if lower.len() == 1 {
            return self.segment(lower[0], upper[0], reach, out);
        }
        lower.extend(upper.into_iter().rev());
        self.filled(lower, reach, out)
    }

    /// The fills between a run and the baseline at `base`, divided where the
    /// run crosses it, or the dot of a lone sample.
    fn lobes(
        &self,
        base: f64,
        run: &[(f64, f64)],
        reach: f64,
        out: &mut Vec<Mark>,
    ) -> Result<(), DrawError> {
        if let [point] = run {
            out.extend(self.dot(*point, reach)?);
            return Ok(());
        }
        let first = self.pixel(run[0])?;
        let mut lobe = vec![(first.0, base), first];
        let mut previous = first;
        for &sample in &run[1..] {
            let next = self.pixel(sample)?;
            if (previous.1 < base) != (next.1 < base) {
                let t = (base - previous.1) / (next.1 - previous.1);
                let cross = (previous.0 + (next.0 - previous.0) * t, base);
                lobe.push(cross);
                self.filled(lobe, reach, out)?;
                lobe = vec![cross];
            }
            lobe.push(next);
            previous = next;
        }
        lobe.push((previous.0, base));
        self.filled(lobe, reach, out)
    }
}
