use super::*;

impl Plot {
    fn show(
        &mut self,
        cx: &mut EventContext,
        x: PlotAxis,
        y: PlotAxis,
    ) -> Result<InputOutcome, RuntimeError> {
        if self.horizontal == x && self.vertical == y {
            return Ok(InputOutcome::Ignored);
        }
        if let PlotX::Linked(link) = &self.x {
            link.set_window(x)?;
        }
        self.horizontal = x;
        self.vertical = y;
        self.hover = None;
        cx.invalidate(Invalidation::Paint);
        self.emit(cx, PlotEvent::View(x, y))?;
        Ok(InputOutcome::Handled)
    }
    fn move_cursor(
        &mut self,
        cx: &mut EventContext,
        value: Option<f64>,
        hit: Option<(PlotSeriesId, f64, f64)>,
    ) -> Result<InputOutcome, RuntimeError> {
        if self.cursor == value && hit.is_none() {
            return Ok(InputOutcome::Ignored);
        }
        if let PlotX::Linked(link) = &self.x {
            link.set_cursor(value)?;
        }
        self.cursor = value;
        let event = if let Some((id, x, y)) = hit {
            PlotEvent::Point(self.data.clone(), id, x, y)
        } else {
            PlotEvent::Cursor(value)
        };
        cx.invalidate(Invalidation::Paint);
        self.emit(cx, event)?;
        Ok(InputOutcome::Handled)
    }
    fn navigate(
        &mut self,
        cx: &mut EventContext,
        a: &Axes,
        at: Point,
        pan: (f64, f64),
        factor: f64,
    ) -> Result<InputOutcome, RuntimeError> {
        let x = if at.x() < a.area.x() {
            self.horizontal
        } else {
            a.x.navigate(
                self.x.limits(),
                pan.0,
                factor,
                f64::from(at.x() - a.area.x()),
            )?
        };
        let y = if at.y() > a.area.y() + a.area.height() {
            self.vertical
        } else {
            a.y.navigate(
                self.limits,
                pan.1,
                factor,
                f64::from(a.area.height() - (at.y() - a.area.y())),
            )?
        };
        self.show(cx, x, y)
    }
    pub(super) fn nearest(
        &self,
        a: &Axes,
        at: Point,
    ) -> Result<Option<(&PlotSeries, f64, f64)>, GeometryError> {
        let mut best = None;
        let mut radius = 8.;
        let px = f64::from(at.x() - a.area.x());
        let left = a.x.value((px - 8.).max(0.))?;
        let right = a.x.value((px + 8.).min(a.x.extent()))?;
        for s in self
            .data
            .series()
            .iter()
            .filter(|s| !self.hidden.contains(s.id()))
        {
            let runs = s.runs();
            let start = runs.partition_point(|r| r[r.len() - 1].0 < left);
            for (offset, r) in runs[start..]
                .iter()
                .take_while(|r| r[0].0 <= right)
                .enumerate()
            {
                let first = r.partition_point(|v| v.0 < left);
                for (i, &(x, y)) in r[first..].iter().take_while(|v| v.0 <= right).enumerate() {
                    let top = if let Kind::Band(edges) = &s.kind {
                        Some(edges[start + offset][first + i])
                    } else {
                        None
                    };
                    for y in std::iter::once(y).chain(top) {
                        if !self.vertical.contains(y) {
                            continue;
                        }
                        let distance = a.point(x, y)?.distance(at);
                        if distance <= radius {
                            radius = distance;
                            best = Some((s, x, y));
                        }
                    }
                }
            }
        }
        Ok(best)
    }
    pub(super) fn pointer(
        &mut self,
        cx: &mut EventContext,
        e: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        if !self.enabled {
            return Ok(InputOutcome::Ignored);
        }
        let Some(at) = cx.to_local(e.position()) else {
            return Ok(InputOutcome::Ignored);
        };
        let Some(a) = self.axes(cx.size().unwrap_or(Size::ZERO))? else {
            self.cancel_input(cx);
            return Ok(InputOutcome::Ignored);
        };
        let inside = a.area.contains(at) && !e.is_outside();
        match e.kind() {
            PointerKind::Move if self.drag.is_some() && !e.is_refresh() => {
                if let Some(drag) = &mut self.drag
                    && drag.tracker.advance(e.position()) != DragStep::Pending
                {
                    if drag.legend.is_some() {
                        return Ok(InputOutcome::Handled);
                    }
                    let last = std::mem::replace(&mut drag.last, at);
                    let origin = drag.origin;
                    self.navigate(
                        cx,
                        &a,
                        origin,
                        (f64::from(last.x() - at.x()), f64::from(at.y() - last.y())),
                        1.,
                    )?;
                }
            }
            PointerKind::Move | PointerKind::Leave => {
                let hover =
                    (inside && e.kind() == PointerKind::Move && self.drag.is_none()).then_some(at);
                if self.hover != hover {
                    self.hover = hover;
                    cx.invalidate(Invalidation::Paint);
                }
                return Ok(InputOutcome::Ignored);
            }
            PointerKind::Press(PointerButton::Primary)
                if !e.is_outside() && self.drag.is_none() =>
            {
                let mut target = None;
                if !inside {
                    for (i, s) in self.data.series().iter().enumerate() {
                        if self.entry(a.area, i)?.is_some_and(|r| r.contains(at)) {
                            target = Some(s.id().clone());
                            break;
                        }
                    }
                }
                let gutter = (at.x() < a.area.x()
                    && at.y() >= a.area.y()
                    && at.y() <= a.area.y() + a.area.height())
                    || (at.y() >= a.area.y() + a.area.height()
                        && at.x() >= a.area.x()
                        && at.x() <= a.area.x() + a.area.width());
                if !inside && !gutter && target.is_none() {
                    return Ok(InputOutcome::Ignored);
                }
                if target.is_none() {
                    self.legend_focus = None;
                }
                cx.request_focus();
                cx.capture_pointer()?;
                self.drag = Some(Drag {
                    tracker: DragTracker::new(e.position()),
                    last: at,
                    origin: at,
                    legend: target,
                });
                self.hover = None;
                cx.invalidate(Invalidation::Paint);
            }
            PointerKind::Release(PointerButton::Primary) if self.drag.is_some() => {
                cx.release_pointer();
                if let Some(drag) = self.drag.take()
                    && !drag.tracker.is_dragging()
                    && !e.is_outside()
                {
                    if let Some(id) = drag.legend {
                        if let Some(i) = self.data.series().iter().position(|s| s.id() == &id)
                            && self.entry(a.area, i)?.is_some_and(|r| r.contains(at))
                        {
                            self.legend_focus = Some(id.clone());
                            self.toggle(cx, id)?;
                        }
                    } else if inside && a.area.contains(drag.origin) {
                        let hit = self
                            .nearest(&a, at)?
                            .map(|(s, x, y)| (s.id().clone(), x, y));
                        let x = match &hit {
                            Some((_, x, _)) => *x,
                            None => {
                                a.x.value(f64::from(at.x() - a.area.x()).clamp(0., a.x.extent()))?
                            }
                        };
                        self.move_cursor(cx, Some(x), hit)?;
                    }
                }
            }
            PointerKind::Scroll(delta) if self.drag.is_none() => {
                if cx.modifiers().primary() {
                    return self.navigate(
                        cx,
                        &a,
                        at,
                        (0., 0.),
                        (-f64::from(delta.y()) / 200.).clamp(-24., 24.).exp2(),
                    );
                }
                let pan = if cx.modifiers().shift && delta.x() == 0. {
                    (delta.y().into(), 0.)
                } else {
                    (delta.x().into(), -f64::from(delta.y()))
                };
                return self.navigate(cx, &a, at, pan, 1.);
            }
            PointerKind::Pinch(amount) if self.drag.is_none() => {
                return self.navigate(cx, &a, at, (0., 0.), amount.get().into());
            }
            _ => return Ok(InputOutcome::Ignored),
        }
        Ok(InputOutcome::Handled)
    }
    pub(super) fn key_event(
        &mut self,
        cx: &mut EventContext,
        e: KeyEvent,
        keys: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        let mods = keys.chord_modifiers(e);
        if !self.enabled
            || !cx.focused()
            || mods.control
            || mods.super_key
            || mods.alt
            || !matches!(
                e.transition,
                KeyTransition::Pressed | KeyTransition::Repeated
            )
        {
            return Ok(InputOutcome::Ignored);
        }
        let key = keys.control_key(e);
        if key == KeyCode::Space
            && self.drag.is_none()
            && let Some(id) = self.legend_focus.clone()
        {
            if e.transition == KeyTransition::Pressed {
                self.toggle(cx, id)?;
            }
            return Ok(InputOutcome::Handled);
        }
        if key == KeyCode::Escape {
            if self.drag.is_some() {
                self.cancel_input(cx);
                return Ok(InputOutcome::Handled);
            }
            return self.move_cursor(cx, None, None);
        }
        if self.drag.is_some() {
            return Ok(InputOutcome::Ignored);
        }
        let Some(a) = self.axes(cx.size().unwrap_or(Size::ZERO))? else {
            return Ok(InputOutcome::Ignored);
        };
        let (dx, dy, factor) = match key {
            KeyCode::Home => return self.show(cx, self.x.limits(), self.limits),
            KeyCode::ArrowLeft | KeyCode::ArrowRight if mods.shift => {
                let forward = key == KeyCode::ArrowRight;
                let candidate = self
                    .data
                    .series()
                    .iter()
                    .filter(|s| !self.hidden.contains(s.id()))
                    .flat_map(|s| {
                        s.runs().iter().flatten().map(|v| v.0).chain(
                            if let Kind::Vertical(x) = s.kind {
                                Some(x)
                            } else {
                                None
                            },
                        )
                    })
                    .filter(|&x| {
                        self.horizontal.contains(x)
                            && self
                                .cursor
                                .is_none_or(|cursor| if forward { x > cursor } else { x < cursor })
                    })
                    .min_by(|a, b| {
                        if forward {
                            a.total_cmp(b)
                        } else {
                            b.total_cmp(a)
                        }
                    });
                if let Some(x) = candidate {
                    return self.move_cursor(cx, Some(x), None);
                }
                return Ok(InputOutcome::Ignored);
            }
            KeyCode::ArrowLeft => (-48., 0., 1.),
            KeyCode::ArrowRight => (48., 0., 1.),
            KeyCode::ArrowUp => (0., 48., 1.),
            KeyCode::ArrowDown => (0., -48., 1.),
            KeyCode::Equal => (0., 0., 2.),
            KeyCode::Minus => (0., 0., 0.5),
            _ => return Ok(InputOutcome::Ignored),
        };
        let mut at = a.area.center();
        if let Some(x) = self.cursor.filter(|&x| self.horizontal.contains(x)) {
            at = Point::new(a.area.x() + a.x.pixel(x)? as f32, at.y())?;
        }
        self.navigate(cx, &a, at, (dx, dy), factor)
    }
}
