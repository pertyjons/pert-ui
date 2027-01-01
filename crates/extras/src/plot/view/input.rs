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
        for s in self.shown() {
            for (run, i) in s.within(left, right) {
                let (x, y) = s.runs()[run][i];
                for y in std::iter::once(y).chain(s.upper(run, i)) {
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
        match e.kind() {
            PointerKind::Move if self.drag.is_some() && !e.is_refresh() => {
                if let Some(drag) = &mut self.drag
                    && drag.tracker.advance(e.position()) != DragStep::Pending
                    && drag.legend.is_none()
                {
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
                let inside = a.area.contains(at) && !e.is_outside();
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
                return self.press(cx, e, a.area, at);
            }
            PointerKind::Release(PointerButton::Primary) if self.drag.is_some() => {
                self.release(cx, e, &a, at)?;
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
    /// Starts a drag of the data or along one axis, or a click on a legend entry.
    fn press(
        &mut self,
        cx: &mut EventContext,
        e: PointerEvent,
        area: Rect,
        at: Point,
    ) -> Result<InputOutcome, RuntimeError> {
        let legend = self.entry_at(area, at)?;
        let (right, bottom) = (area.x() + area.width(), area.y() + area.height());
        let beside = at.x() < area.x() && at.y() >= area.y() && at.y() <= bottom;
        let below = at.y() >= bottom && at.x() >= area.x() && at.x() <= right;
        if !area.contains(at) && !beside && !below && legend.is_none() {
            return Ok(InputOutcome::Ignored);
        }
        if legend.is_none() {
            self.legend_focus = None;
        }
        cx.request_focus();
        cx.capture_pointer()?;
        self.drag = Some(Drag {
            tracker: DragTracker::new(e.position()),
            last: at,
            origin: at,
            legend,
        });
        self.hover = None;
        cx.invalidate(Invalidation::Paint);
        Ok(InputOutcome::Handled)
    }
    /// Ends a press. One that did not drag clicks the legend entry it began on
    /// or moves the cursor, to a sample if one is near.
    fn release(
        &mut self,
        cx: &mut EventContext,
        e: PointerEvent,
        a: &Axes,
        at: Point,
    ) -> Result<(), RuntimeError> {
        cx.release_pointer();
        let Some(drag) = self.drag.take() else {
            return Ok(());
        };
        if drag.tracker.is_dragging() || e.is_outside() {
            return Ok(());
        }
        if let Some(id) = drag.legend {
            if self.entry_at(a.area, at)?.as_ref() == Some(&id) {
                self.legend_focus = Some(id.clone());
                self.toggle(cx, id)?;
            }
            return Ok(());
        }
        if !a.area.contains(at) || !a.area.contains(drag.origin) {
            return Ok(());
        }
        let hit = self.nearest(a, at)?.map(|(s, x, y)| (s.id().clone(), x, y));
        let x = match &hit {
            Some((_, x, _)) => *x,
            None => {
                a.x.value(f64::from(at.x() - a.area.x()).clamp(0., a.x.extent()))?
            }
        };
        self.move_cursor(cx, Some(x), hit)?;
        Ok(())
    }
    /// The x of the sample after the cursor, or before it, that is in the
    /// window.
    fn next_sample(&self, forward: bool) -> Option<f64> {
        let (low, high) = self.horizontal.bounds();
        // Without a cursor in the way, a sample at the window's edge counts.
        let from = match (forward, self.cursor) {
            (true, None) => low.next_down(),
            (true, Some(x)) => x.max(low.next_down()),
            (false, None) => high.next_up(),
            (false, Some(x)) => x.min(high.next_up()),
        };
        let candidates = self.shown().filter_map(|s| s.next_x(from, forward));
        let nearest = if forward {
            candidates.min_by(f64::total_cmp)
        } else {
            candidates.max_by(f64::total_cmp)
        };
        nearest.filter(|&x| self.horizontal.contains(x))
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
            || !e.transition.is_down()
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
                return match self.next_sample(key == KeyCode::ArrowRight) {
                    Some(x) => self.move_cursor(cx, Some(x), None),
                    None => Ok(InputOutcome::Ignored),
                };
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
