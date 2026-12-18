//! Interactive manipulation using the same public helpers as the example editors.
use crate::gallery::{intro, page, section, stage};
use pert_ui::GeometryError;
use pert_ui::component::*;
use pert_ui::prelude::*;

pub(crate) fn manipulation(ui: &Runtime) -> Result<Element, RuntimeError> {
    let snap = ui.signal(true);
    let resize = ui.signal(true);
    let scroll = ui.signal(true);
    let limits = ui.signal(true);
    let feedback = ui.signal(true);
    let tolerance = ui.signal(8u16);
    let reset = ui.signal(false);
    let initial = Rect::new(44., 48., 132., 76.)?;
    let board = Board {
        tip: ui.signal(String::new()),
        snap: snap.read_only(),
        resize: resize.read_only(),
        scroll: scroll.read_only(),
        limits: limits.read_only(),
        feedback: feedback.read_only(),
        tolerance: tolerance.read_only(),
        reset: reset.read_only(),
        generation: false,
        handles: true,
        show_values: true,
        radius: 8,
        initial,
        card: initial,
        pan: Point::ZERO,
        hover: None,
        drag: None,
        tick: None,
    };
    let board_section = section(
        "board",
        "Move, resize and align",
        [
            Wrap::new([
                Checkbox::new(&snap, "Snap to center").key("snap"),
                Checkbox::new(&resize, "Handles").key("handles"),
                Checkbox::new(&limits, "Limit size").key("limits"),
                Checkbox::new(&scroll, "Edge scroll").key("scroll"),
                Checkbox::new(&feedback, "Readout").key("feedback"),
            ])
            .key("options"),
            Wrap::new([
                Label::new("Snap and path tolerance").key("caption"),
                SegmentedControl::new(
                    &tolerance,
                    [
                        Choice::new(3, "3 px"),
                        Choice::new(8, "8 px"),
                        Choice::new(16, "16 px"),
                    ],
                )?
                .key("tolerance")
                .with_label("Snap and path tolerance"),
                Button::new("Reset canvas", move |_| reset.set(!reset.get()?)).key("reset-board"),
            ])
            .key("settings"),
            stage("board-stage", 320, board.key("manipulation-board")),
            intro(
                "help",
                "Drag to see position or size. Right-click during a drag to hide the floating value. Hold the card near an edge to scroll. Escape cancels. Move over the line to see the nearest point and distance along the path. Limit size caps resizes at 220 × 128 px. If resizing the window hides the card, use Reset canvas.",
            ),
        ],
    );
    Ok(page([board_section, super::composition::composition(ui)?]))
}

#[derive(Clone, Copy, PartialEq)]
struct Drag {
    tracker: DragTracker,
    dismissed: bool,
    handle: Option<ResizeHandle>,
    original_pan: Point,
    anchor: Point,
    pointer: Point,
    preview: Rect,
    guides: SnapGuides,
}

struct Board {
    tip: Signal<String>,
    snap: ReadSignal<bool>,
    resize: ReadSignal<bool>,
    scroll: ReadSignal<bool>,
    limits: ReadSignal<bool>,
    feedback: ReadSignal<bool>,
    tolerance: ReadSignal<u16>,
    reset: ReadSignal<bool>,
    generation: bool,
    handles: bool,
    show_values: bool,
    radius: u16,
    initial: Rect,
    card: Rect,
    pan: Point,
    hover: Option<Point>,
    drag: Option<Drag>,
    tick: Option<Point>,
}

impl Board {
    fn tip_anchor(&self) -> Option<Point> {
        self.drag
            .filter(|d| d.tracker.is_dragging() && !d.dismissed && self.show_values)
            .map(|d| d.pointer)
    }
    fn canvas_height(&self, size: Size) -> f32 {
        let strip = if !self.show_values {
            0.
        } else if size.width() < 480. {
            60.
        } else {
            36.
        };
        (size.height() - strip).max(0.)
    }
    fn target(size: Size) -> Result<Rect, GeometryError> {
        Rect::new((size.width() * 0.72 - 80.).max(12.), 100., 160., 96.)
    }
    fn shown(&self) -> Rect {
        self.drag.map_or(self.card, |d| d.preview)
    }
    fn local(&self, r: Rect) -> Result<Rect, GeometryError> {
        r.offset(-self.pan.x(), -self.pan.y())
    }
    fn hit(&self, p: Point) -> Result<Option<ResizeHandle>, RuntimeError> {
        if self.handles {
            Ok(ResizeHandle::pick(
                self.local(self.card)?,
                p,
                Length::from(8),
            )?)
        } else {
            Ok(None)
        }
    }
    fn cancel(&mut self, cx: &EventContext) {
        if let Some(drag) = self.drag.take() {
            self.pan = drag.original_pan;
            self.tick = None;
            cx.cancel_timer();
            cx.release_pointer();
            cx.invalidate(Invalidation::Layout);
        }
    }

    // Always compute from the press and committed card. A stationary
    // pointer can move through document space as the view scrolls.
    fn preview(&mut self, cx: &EventContext, mut drag: Drag) -> Result<(), RuntimeError> {
        let size = cx.size().unwrap_or(Size::ZERO);
        let area = Size::new(size.width(), self.canvas_height(size))?;
        // Reserve a strip of the card for a return drag after a release outside.
        let visible = |v: f32, extent: f32| {
            let margin = 16_f32.min(extent / 2.);
            v.clamp(margin, extent - margin)
        };
        let at = Point::new(
            visible(drag.pointer.x(), area.width()) + self.pan.x(),
            visible(drag.pointer.y(), area.height()) + self.pan.y(),
        )?;
        let delta = Point::new(at.x() - drag.anchor.x(), at.y() - drag.anchor.y())?;
        let next = if let Some(h) = drag.handle {
            let min = Size::from([64, 40]);
            let limits = if self.limits.get()? {
                SizeLimits::new(min, Constraints::bounded(Size::from([220, 128])))?
            } else {
                SizeLimits::at_least(min)
            };
            h.resize(self.card, delta, limits)?
        } else {
            let moved = self.card.offset(delta.x(), delta.y())?;
            if self.snap.get()? {
                let center = moved.center();
                drag.guides = SnapGuides::nearest(
                    center,
                    [Self::target(size)?.center()],
                    Length::from(self.radius),
                );
                let snapped = drag.guides.apply(center);
                moved.offset(snapped.x() - center.x(), snapped.y() - center.y())?
            } else {
                drag.guides = SnapGuides::default();
                moved
            }
        };
        drag.preview = next;
        if self.drag != Some(drag) {
            if !drag.dismissed && self.show_values {
                let value = if drag.handle.is_some() {
                    format!("{:.0} × {:.0} px", next.width(), next.height())
                } else {
                    format!("X {:.0}   Y {:.0}", next.x(), next.y())
                };
                self.tip.set_changed(value)?;
            }
            self.drag = Some(drag);
            cx.invalidate(if self.tip_anchor().is_some() {
                Invalidation::Layout
            } else {
                Invalidation::Paint
            });
        }
        let step = if drag.handle.is_none() && self.scroll.get()? {
            EdgeScroll::at(drag.pointer, area)
        } else {
            None
        };
        let step = step
            .map(|step| self.scrolled(step))
            .transpose()?
            .filter(|pan| *pan != self.pan);
        if step.is_some() && self.tick.is_none() {
            cx.set_timer(EdgeScroll::INTERVAL)?;
        }
        if step.is_none() {
            cx.cancel_timer();
        }
        self.tick = step;
        Ok(())
    }

    fn scrolled(&self, step: EdgeScroll) -> Result<Point, GeometryError> {
        let d = step.delta();
        Point::new(
            (self.pan.x() + d.x()).clamp(-160., 160.),
            (self.pan.y() + d.y()).clamp(-80., 80.),
        )
    }
}

impl Component for Board {
    fn take_children(&mut self) -> Vec<Element> {
        let value = Label::new(self.tip.read_only())
            .style(TextStyle::Micro)
            .color_role(ColorRole::OnTooltip);
        vec![Container::help_panel(value.key("value")).key("drag-tip")]
    }
    fn child_surface(&self, key: &str) -> Option<SurfaceKind> {
        (key == "drag-tip").then_some(SurfaceKind::Tooltip)
    }
    fn child_visible(&self, _: &str) -> bool {
        self.tip_anchor().is_some()
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        if let Some(at) = self.tip_anchor()
            && !cx.is_empty()
        {
            let viewport = cx.measurement().viewport();
            let width = cx
                .measurement()
                .metric(MetricRole::TooltipMaxWidth)
                .min(viewport.width());
            let tip = cx.measure(0, Constraints::new(Some(width), Some(viewport.height()))?)?;
            let x = at.x().clamp(0., size.width());
            let y = at.y().clamp(0., size.height());
            cx.set_help_anchor(Rect::new(x - 5., y - 5., 10., 10.)?);
            cx.place(0, Rect::from_size(tip))?;
        }
        Ok(())
    }
    fn dismiss_surface(
        &mut self,
        cx: &mut EventContext,
        why: SurfaceDismissal,
    ) -> Result<(), RuntimeError> {
        // Escape reaches help before the focused owner. Another button
        // dismisses only the readout for the rest of this gesture.
        if why == SurfaceDismissal::Escape {
            self.cancel(cx);
        } else if let Some(drag) = &mut self.drag {
            drag.dismissed = true;
        }
        Ok(())
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let generation = cx.read(&self.reset)?;
        if generation != self.generation {
            self.generation = generation;
            self.input_reset();
            cx.cancel_input();
            self.card = self.initial;
            self.pan = Point::ZERO;
        }
        self.handles = cx.read_paint(&self.resize)?;
        self.show_values = cx.read(&self.feedback)?;
        self.radius = cx.read_paint(&self.tolerance)?;
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(
            space.width().unwrap_or(600.),
            space.height().unwrap_or(320.),
        )?)
    }
    fn cursor(&self, at: Point) -> Option<CursorIcon> {
        let handle = match self.drag {
            Some(drag) => drag.handle,
            None => self.hit(at).ok()?,
        };
        match handle {
            Some(handle) => Some(handle.cursor_icon()),
            None if self.drag.is_some() || self.local(self.card).ok()?.contains(at) => {
                Some(CursorIcon::Move)
            }
            _ => None,
        }
    }
    fn focusable(&self) -> bool {
        true
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        let Some(p) = cx.to_local(event.position()) else {
            return Ok(InputOutcome::Ignored);
        };
        match event.kind() {
            PointerKind::Press(PointerButton::Primary) if self.drag.is_none() => {
                let handle = self.hit(p)?;
                if handle.is_none() && !self.local(self.card)?.contains(p) {
                    return Ok(InputOutcome::Ignored);
                }
                let anchor = p.offset(self.pan.x(), self.pan.y())?;
                cx.request_focus();
                cx.capture_pointer()?;
                self.hover = None;
                self.drag = Some(Drag {
                    dismissed: false,
                    tracker: DragTracker::new(event.position()),
                    handle,
                    original_pan: self.pan,
                    anchor,
                    pointer: p,
                    preview: self.card,
                    guides: SnapGuides::default(),
                });
                cx.invalidate(Invalidation::Paint);
            }
            PointerKind::Move => {
                if let Some(mut drag) = self.drag {
                    if drag.tracker.advance(event.position()) != DragStep::Pending {
                        drag.pointer = p;
                        self.preview(cx, drag)?;
                    }
                } else {
                    let hover = cx.pointer_inside().then_some(p);
                    if self.hover != hover {
                        self.hover = hover;
                        cx.invalidate(Invalidation::Paint);
                    }
                    return Ok(InputOutcome::Ignored);
                }
            }
            PointerKind::Release(PointerButton::Primary) if self.drag.is_some() => {
                self.card = self.shown();
                self.drag = None;
                self.tick = None;
                cx.cancel_timer();
                cx.release_pointer();
                cx.invalidate(Invalidation::Layout);
            }
            _ => return Ok(InputOutcome::Ignored),
        }
        Ok(InputOutcome::Handled)
    }

    fn timer_elapsed(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        if let (Some(step), Some(drag)) = (self.tick.take(), self.drag) {
            self.pan = step;
            cx.invalidate(Invalidation::Paint);
            self.preview(cx, drag)?;
        }
        Ok(())
    }
    fn hover_changed(&mut self, cx: &mut EventContext, hovered: bool) {
        if !hovered && self.hover.take().is_some() {
            cx.invalidate(Invalidation::Paint);
        }
    }
    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        event: KeyEvent,
        keys: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        if self.drag.is_some()
            && event.transition == KeyTransition::Pressed
            && keys.control_key(event) == KeyCode::Escape
        {
            self.cancel(cx);
            return Ok(InputOutcome::Handled);
        }
        Ok(InputOutcome::Ignored)
    }
    fn focus_lost(&mut self, cx: &mut EventContext) -> Result<(), RuntimeError> {
        self.cancel(cx);
        Ok(())
    }
    fn cancel_input(&mut self, cx: &mut EventContext) {
        self.cancel(cx);
    }
    fn input_reset(&mut self) {
        if let Some(drag) = self.drag.take() {
            self.pan = drag.original_pan;
        }
        self.tick = None;
        self.hover = None;
    }
    fn inspect(&self) -> ComponentDetails {
        let r = self.shown();
        ComponentDetails {
            semantics: Some(
                Semantics::new(SemanticRole::Group)
                    .name("Move and resize card")
                    .description("Drag the card or its handles. Escape cancels."),
            ),
            properties: [
                ("x".into(), InspectValue::Number(r.x().into())),
                ("width".into(), InspectValue::Number(r.width().into())),
                ("pan".into(), InspectValue::Number(self.pan.x().into())),
            ]
            .into(),
            ..ComponentDetails::default()
        }
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let size = p.size();
        let primary = p.color(ColorRole::Primary);
        let ink = p.color(ColorRole::OnSurface);
        let surface = p.color(ColorRole::Surface);
        let accent = p.color(ColorRole::Success);
        let muted = p.color(ColorRole::Muted);
        let dot = p.color(ColorRole::Outline);
        p.fill_rect(Rect::from_size(size), surface);
        let mut x = (-self.pan.x()).rem_euclid(20.);
        while x < size.width() {
            let mut y = (-self.pan.y()).rem_euclid(20.);
            while y < size.height() {
                p.fill_rect(Rect::new(x, y, 1.5, 1.5)?, dot);
                y += 20.;
            }
            x += 20.;
        }
        let target = self.local(Self::target(size)?)?;
        let r = self.shown();
        let card = self.local(r)?;
        let status = if target.contains_rect(card) {
            "Inside"
        } else if target.intersects(card) {
            "Overlap"
        } else {
            "Target"
        };
        let shape = Shape::rounded(Length::from(8));
        p.draw_shape(
            target,
            shape,
            ShapeStyle::fill(accent.scale_alpha(0.13)?).with_border(Length::from(2), accent),
        )?;
        let caption = p.text(status, None, TextStyle::Body)?;
        caption.paint(
            p,
            target
                .center()
                .offset(-caption.size().width() / 2., -caption.size().height() / 2.)?,
            ink,
        )?;
        let gap = if size.width() < 480. { "\n" } else { "     " };
        let mut readout = format!(
            "{status}     X {:.0}    Y {:.0}{gap}Size {:.0} × {:.0}      Scroll {:.0}, {:.0}",
            r.x(),
            r.y(),
            r.width(),
            r.height(),
            self.pan.x(),
            self.pan.y()
        );
        let points = [(0.06, 234.), (0.34, 205.), (0.54, 254.), (0.93, 225.)];
        let mut path = [Point::ZERO; 4];
        for (pt, (x, y)) in path.iter_mut().zip(points) {
            *pt = Point::new(size.width() * x - self.pan.x(), y - self.pan.y())?;
        }
        let projection = self
            .hover
            .filter(|at| !card.contains(*at))
            .and_then(|at| at.project_onto_polyline(&path));
        let near = projection.is_some_and(|hit| hit.distance <= f64::from(self.radius));
        p.stroke_polyline(
            &path,
            StrokeStyle::new(Length::from(if near { 4 } else { 2 })),
            if near { primary } else { muted },
        )?;
        for pt in path {
            p.fill_ellipse(Rect::new(pt.x() - 4., pt.y() - 4., 8., 8.)?, muted)?;
        }
        if let (Some(at), Some(hit)) = (self.hover, projection) {
            readout = format!(
                "{}    Segment {}{gap}Distance {:.1} px    Along path {:.1} px",
                if near { "Hit" } else { "Miss" },
                hit.segment + 1,
                hit.distance,
                hit.along
            );
            p.stroke_polyline(&[at, hit.point], StrokeStyle::new(Length::from(1)), primary)?;
            p.fill_ellipse(
                Rect::new(hit.point.x() - 6., hit.point.y() - 6., 12., 12.)?,
                primary,
            )?;
        }
        p.draw_shape(card, shape, ShapeStyle::fill(primary))?;
        let title = p.text("Drag me", None, TextStyle::Body)?;
        if card.width() >= title.size().width() + 12. && card.height() >= title.size().height() + 8.
        {
            title.paint(
                p,
                card.center()
                    .offset(-title.size().width() / 2., -title.size().height() / 2.)?,
                p.color(ColorRole::OnPrimary),
            )?;
        }
        if self.handles {
            for handle in ResizeHandle::ALL {
                let point = handle.position(card)?;
                p.draw_shape(
                    Rect::new(point.x() - 4., point.y() - 4., 8., 8.)?,
                    Shape::RECTANGLE,
                    ShapeStyle::fill(surface).with_border(Length::from(1), primary),
                )?;
            }
        }
        if let Some(drag) = self.drag {
            if let Some(x) = drag.guides.x() {
                p.fill_rect(Rect::new(x - self.pan.x(), 0., 1., size.height())?, accent);
            }
            if let Some(y) = drag.guides.y() {
                p.fill_rect(Rect::new(0., y - self.pan.y(), size.width(), 1.)?, accent);
            }
        }
        if self.show_values {
            let text = p.text(&readout, None, TextStyle::Body)?;
            let y = self.canvas_height(size);
            p.fill_rect(
                Rect::new(0., y, size.width(), size.height() - y)?,
                p.color(ColorRole::SurfaceContainer),
            );
            text.paint(p, Point::new(10., y + 8.)?, ink)?;
        }
        Ok(())
    }
}
