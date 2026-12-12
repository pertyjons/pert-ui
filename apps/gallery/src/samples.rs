//! Small consumer-authored components using the same public contract as built-ins.
use pert_ui::component::*;
use std::{cell::RefCell, time::Duration};

/// Status text in body typography, drawn by the components below.
#[derive(Default)]
struct Text {
    value: String,
    prepared: RefCell<Option<TextLayout>>,
}
impl Text {
    fn style(&self) -> TextStyle {
        TextStyle::Body
    }
    fn measure(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        Ok(cx
            .text(&self.value, available.width(), self.style())?
            .size())
    }
    fn arrange(&self, cx: &ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        *self.prepared.borrow_mut() = Some(cx.measurement().text(
            &self.value,
            Some(size.width()),
            self.style(),
        )?);
        Ok(())
    }
    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        if let Some(text) = self.prepared.borrow().as_ref() {
            text.paint(painter, Point::ZERO, painter.color(ColorRole::OnSurface))?;
        }
        Ok(())
    }
    fn details(&self) -> ComponentDetails {
        let mut details = ComponentDetails::default();
        details
            .properties
            .insert("text".into(), InspectValue::Text(self.value.clone()));
        details
    }
}

pub(super) struct Pulse {
    running: ReadSignal<bool>,
    active: bool,
    updates: u64,
}
impl Pulse {
    pub(super) fn new(running: ReadSignal<bool>) -> Self {
        Self {
            running,
            active: false,
            updates: 0,
        }
    }
}
impl Component for Pulse {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.active = cx.read_paint(&self.running)?;
        if self.active {
            // The count only picks the lit cell, so wrapping keeps the pulse going.
            self.updates = self.updates.wrapping_add(1);
            cx.wake_after(Duration::from_millis(250))?;
        }
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::from([320, 32]))
    }
    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        let width = painter.size().width();
        let cell = width / 12.0;
        for index in 0..12 {
            let color = if self.active && index == self.updates % 12 {
                painter.color(ColorRole::Primary)
            } else {
                painter.color(ColorRole::SurfaceHover)
            };
            painter.fill_rect(
                Rect::new(index as f32 * cell, 0.0, (cell - 4.0).max(0.0), 32.0)?,
                color,
            );
        }
        Ok(())
    }
    fn inspect(&self) -> ComponentDetails {
        let mut details = ComponentDetails::default();
        details
            .properties
            .insert("updates".into(), InspectValue::Number(self.updates as f64));
        details
            .properties
            .insert("running".into(), InspectValue::Bool(self.active));
        details
    }
}

#[derive(Default)]
pub(super) struct KeyPad {
    text: Text,
    focused: bool,
}
impl Component for KeyPad {
    fn focusable(&self) -> bool {
        true
    }
    fn size_limits(&self) -> SizeLimits {
        SizeLimits::at_least(Size::from([160, 100]))
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.focused = cx.focused();
        if !self.focused {
            self.text.value =
                "Click here or focus with Tab.\nHold several letter or arrow keys together.".into();
        }
        Ok(())
    }
    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        event: KeyEvent,
        keyboard: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        if event.code == KeyCode::Tab {
            return Ok(InputOutcome::Ignored);
        }
        self.text.value = format!(
            "Last: {:?} {:?}\nHeld: {:?}\nModifiers: {:?}",
            event.code,
            event.transition,
            keyboard.pressed().collect::<Vec<_>>(),
            keyboard.modifiers()
        );
        cx.invalidate(Invalidation::Layout);
        Ok(InputOutcome::Handled)
    }
    fn cancel_input(&mut self, cx: &mut EventContext) {
        self.text.value = "Input cancelled; no held actions.".into();
        cx.invalidate(Invalidation::Layout);
    }
    fn measure(
        &self,
        cx: &MeasureContext<'_>,
        available: Constraints,
    ) -> Result<Size, RuntimeError> {
        self.text.measure(cx, available)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        self.text.arrange(cx, size)
    }
    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        let size = painter.size();
        painter.fill_rect(
            Rect::from_size(size),
            painter.color(ColorRole::SurfaceHover),
        );
        if self.focused {
            painter.fill_rect(
                Rect::new(
                    0.0,
                    (size.height() - 2.0).max(0.0),
                    size.width(),
                    size.height().min(2.0),
                )?,
                painter.color(ColorRole::Primary),
            );
        }
        self.text.paint(painter)
    }
    fn inspect(&self) -> ComponentDetails {
        self.text.details()
    }
}

/// Three small panels, each drawn with one `Painter` operation and named
/// under it: a bar chart of solid fills, a sun clipped to its window and a
/// tinted coverage mask used as a texture.
pub(super) struct Canvas {
    mask: MaskImage,
}
impl Canvas {
    pub(super) fn new() -> Result<Self, DrawError> {
        // Diagonal stripes, fully covered and faint in turn.
        let pixels = (0..256)
            .map(|i| if (i / 16 + i % 16) % 4 < 2 { 255 } else { 70 })
            .collect();
        Ok(Self {
            mask: MaskImage::new(16, 16, pixels)?,
        })
    }
    const PANEL: f32 = 104.0;
    const GAP: f32 = 16.0;
    const HEIGHT: f32 = 96.0;
}
impl Component for Canvas {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(
            3.0 * Self::PANEL + 2.0 * Self::GAP,
            Self::HEIGHT + 22.0,
        )?)
    }
    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        let (panel, height) = (Self::PANEL, Self::HEIGHT);
        let left = |index: f32| index * (panel + Self::GAP);
        let ground = painter.color(ColorRole::SurfaceContainer);
        let primary = painter.color(ColorRole::Primary);
        let secondary = painter.color(ColorRole::Secondary);
        let muted = painter.color(ColorRole::Muted);
        for index in 0..3 {
            painter.fill_rect(Rect::new(left(index as f32), 0.0, panel, height)?, ground);
        }
        // Solid fills: a bar chart, one rectangle per bar.
        for (bar, value) in [0.45_f32, 0.8, 0.6, 0.95].into_iter().enumerate() {
            let tall = (height - 16.0) * value;
            let color = if bar == 3 { secondary } else { primary };
            painter.fill_rect(
                Rect::new(12.0 + 22.0 * bar as f32, height - 8.0 - tall, 14.0, tall)?,
                color,
            );
        }
        // A clip: a large sun and its horizon, cut to the panel's window.
        let window = Rect::new(left(1.0), 0.0, panel, height)?;
        painter.with_clip(window, |painter| {
            painter.fill_ellipse(Rect::new(left(1.0) + 22.0, 34.0, 96.0, 96.0)?, secondary)?;
            painter.fill_rect(Rect::new(left(1.0), 70.0, panel, 26.0)?, primary);
            Ok::<(), DrawError>(())
        })?;
        // A coverage mask: one 16 by 16 alpha pattern stretched and tinted.
        painter.draw_mask(
            &self.mask,
            Rect::new(left(2.0) + 8.0, 8.0, panel - 16.0, height - 16.0)?,
            primary,
        );
        for (index, name) in ["fill_rect", "with_clip", "draw_mask"]
            .into_iter()
            .enumerate()
        {
            let caption = painter.text(name, None, TextStyle::MonospaceCaption)?;
            let x = left(index as f32) + (panel - caption.size().width()) / 2.0;
            caption.paint(painter, Point::new(x, height + 4.0)?, muted)?;
        }
        Ok(())
    }
}

/// Reports the status of the latest operation receipt, such as a
/// `PresentationReceipt` or a `CommandReceipt`, without polling.
///
/// This is the gallery's one custom readout, kept as an explicit example of a
/// case a mapped `Label` cannot cover. A simple readout is
/// `Label::new(signal.map(format)?)`, but here the text depends on a signal
/// held inside another: the latest receipt is replaced on every operation, and
/// each receipt carries its own status binding. Reading both in `update`
/// subscribes this component to the current receipt's status, so it repaints
/// when that operation finishes, and a new receipt moves the subscription.
pub(super) struct ReceiptReadout<R, S> {
    source: ReadSignal<Option<R>>,
    status: fn(&R) -> ReadSignal<S>,
    format: fn(&S) -> String,
    idle: String,
    text: Text,
}
impl<R, S> ReceiptReadout<R, S> {
    /// Shows `idle` until `source` holds a receipt, then its `status` binding
    /// through `format`.
    pub(super) fn new(
        source: ReadSignal<Option<R>>,
        status: fn(&R) -> ReadSignal<S>,
        format: fn(&S) -> String,
        idle: impl Into<String>,
    ) -> Self {
        Self {
            source,
            status,
            format,
            idle: idle.into(),
            text: Text::default(),
        }
    }
}
impl<R: Clone + 'static, S: Clone + 'static> Component for ReceiptReadout<R, S> {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.text.value = match cx.read(&self.source)? {
            Some(receipt) => (self.format)(&cx.read(&(self.status)(&receipt))?),
            None => self.idle.clone(),
        };
        Ok(())
    }
    fn measure(&self, cx: &MeasureContext<'_>, a: Constraints) -> Result<Size, RuntimeError> {
        self.text.measure(cx, a)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, s: Size) -> Result<(), RuntimeError> {
        self.text.arrange(cx, s)
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        self.text.paint(p)
    }
    fn inspect(&self) -> ComponentDetails {
        self.text.details()
    }
}

/// Vector geometry drawn through the public `Painter` path API: fill rules, the
/// three caps and joins, ellipses, a rounded rectangle and a sampled trace. Paths
/// are rebuilt on each paint, which only happens when the theme or scale changes.
pub(super) struct VectorShapes;
impl VectorShapes {
    fn star(cx: f32, cy: f32, outer: f32) -> Result<Path, DrawError> {
        // A five-pointed star drawn in one stroke, so its center overlaps itself.
        let points = (0..5)
            .map(|i| {
                let angle = (-90.0 + 144.0 * i as f32).to_radians();
                Point::new(cx + outer * angle.cos(), cy + outer * angle.sin())
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Path::polygon(points)?)
    }
}
impl Component for VectorShapes {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(700.0, 196.0)?)
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let point = |x: f32, y: f32| Point::new(x, y);
        let length = |value: f32| Length::new(value);
        let primary = p.color(ColorRole::Primary);
        let secondary = p.color(ColorRole::Secondary);
        let outline = p.color(ColorRole::Outline);
        let muted = p.color(ColorRole::Muted);
        // Each shape is named below it, or beside it for the caps, so that
        // the picture says which rule, cap or join it shows.
        let caption = |p: &mut Painter, text: &str, x: f32, y: f32, centered: bool| {
            let layout = p.text(text, None, TextStyle::Caption)?;
            let left = if centered {
                x - layout.size().width() / 2.0
            } else {
                x
            };
            layout.paint(p, Point::new(left, y)?, muted)
        };
        // Fill rules: the same self-overlapping star, nonzero and even-odd.
        p.fill_path(&Self::star(40.0, 44.0, 34.0)?, FillRule::NonZero, primary)?;
        p.fill_path(&Self::star(120.0, 44.0, 34.0)?, FillRule::EvenOdd, primary)?;
        caption(p, "nonzero", 40.0, 76.0, true)?;
        caption(p, "even-odd", 120.0, 76.0, true)?;
        // Caps, top to bottom: butt, square and round, over a guide at the endpoints.
        for (row, (cap, name)) in [
            (LineCap::Butt, "butt cap"),
            (LineCap::Square, "square cap"),
            (LineCap::Round, "round cap"),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 116.0 + 26.0 * row as f32;
            p.stroke_polyline(
                &[point(20.0, y)?, point(120.0, y)?],
                StrokeStyle::new(length(10.0)?).with_cap(cap),
                secondary,
            )?;
            p.stroke_polyline(
                &[point(20.0, y)?, point(120.0, y)?],
                StrokeStyle::new(length(1.0)?),
                outline,
            )?;
            caption(p, name, 134.0, y - 8.0, false)?;
        }
        // Joins, left to right: miter, bevel and round.
        for (column, (join, name)) in [
            (LineJoin::Miter, "miter join"),
            (LineJoin::Bevel, "bevel join"),
            (LineJoin::Round, "round join"),
        ]
        .into_iter()
        .enumerate()
        {
            let x = 230.0 + 76.0 * column as f32;
            p.stroke_polyline(
                &[
                    point(x, 70.0)?,
                    point(x + 20.0, 20.0)?,
                    point(x + 40.0, 70.0)?,
                ],
                StrokeStyle::new(length(10.0)?).with_join(join),
                secondary,
            )?;
            caption(p, name, x + 20.0, 76.0, true)?;
        }
        // Ellipses and a rounded rectangle, stroked on their outlines.
        p.fill_ellipse(Rect::new(230.0, 112.0, 70.0, 50.0)?, primary)?;
        p.stroke_ellipse(
            Rect::new(320.0, 112.0, 70.0, 50.0)?,
            StrokeStyle::new(length(3.0)?),
            secondary,
        )?;
        caption(p, "filled ellipse", 265.0, 170.0, true)?;
        caption(p, "stroked ellipse", 355.0, 170.0, true)?;
        p.stroke_path(
            &Path::rounded_rect(Rect::new(480.0, 20.0, 80.0, 50.0)?, length(12.0)?)?,
            StrokeStyle::new(length(2.0)?),
            outline,
        )?;
        caption(p, "rounded rectangle", 520.0, 76.0, true)?;
        // A sampled trace, the shape of a scope or graph: one mask for all points.
        let trace = (0..=160)
            .map(|i| {
                let t = i as f32 / 160.0;
                point(
                    420.0 + 260.0 * t,
                    137.0 + 30.0 * (t * 18.0).sin() * (1.0 - t),
                )
            })
            .collect::<Result<Vec<_>, _>>()?;
        p.stroke_polyline(
            &trace,
            StrokeStyle::new(length(1.5)?).with_join(LineJoin::Round),
            primary,
        )?;
        caption(p, "sampled trace", 550.0, 170.0, true)
    }
    fn inspect(&self) -> ComponentDetails {
        ComponentDetails {
            semantics: Some(
                Semantics::new(SemanticRole::Image)
                    .name("Fill rules, caps, joins, ellipses and a trace"),
            ),
            ..ComponentDetails::default()
        }
    }
}

/// Analytic box shadows drawn through `Painter::shadow_shape`: rounded soft
/// elevation, chamfered negative spread, zero-blur offset and a colored glow.
pub(super) struct BoxShadows;
impl Component for BoxShadows {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(520.0, 120.0)?)
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let surface = p.color(ColorRole::Surface);
        let border = p.color(ColorRole::PanelBorder);
        let shadow_color = p.color(ColorRole::Shadow);
        let primary = p.color(ColorRole::Primary);
        let bw = Length::new(p.metric(MetricRole::BorderWidth))?;
        let r = Length::new(8.0)?;

        // 1. Soft rounded elevation.
        let r1 = Rect::new(20.0, 24.0, 96.0, 64.0)?;
        let s1 = Shape::rounded(r);
        p.shadow_shape(
            r1,
            s1,
            Shadow::new(Length::new(16.0)?).with_offset(Point::new(0.0, 6.0)?),
            shadow_color,
        );
        p.draw_shape(r1, s1, ShapeStyle::fill(surface).with_border(bw, border))?;

        // 2. Cut corner with negative spread.
        let r2 = Rect::new(148.0, 24.0, 96.0, 64.0)?;
        let s2 = Shape::rounded(r)
            .with_corner(CornerPosition::TopRight, Corner::cut(Length::new(16.0)?));
        p.shadow_shape(
            r2,
            s2,
            Shadow::new(Length::new(14.0)?)
                .with_offset(Point::new(0.0, 8.0)?)
                .with_spread(-2.0)?,
            shadow_color,
        );
        p.draw_shape(r2, s2, ShapeStyle::fill(surface).with_border(bw, border))?;

        // 3. Crisp zero-blur offset shadow.
        let r3 = Rect::new(276.0, 24.0, 96.0, 64.0)?;
        let s3 = Shape::rounded(Length::new(4.0)?);
        p.shadow_shape(
            r3,
            s3,
            Shadow::new(Length::new(0.0)?).with_offset(Point::new(5.0, 5.0)?),
            shadow_color,
        );
        p.draw_shape(r3, s3, ShapeStyle::fill(surface).with_border(bw, border))?;

        // 4. Soft accent glow.
        let r4 = Rect::new(404.0, 24.0, 96.0, 64.0)?;
        let s4 = Shape::rounded(r);
        let [pr, pg, pb, _] = primary.channels();
        p.shadow_shape(
            r4,
            s4,
            Shadow::new(Length::new(18.0)?),
            Color::from_linear(pr, pg, pb, 0.55)?,
        );
        p.draw_shape(r4, s4, ShapeStyle::fill(surface).with_border(bw, primary))
    }
    fn inspect(&self) -> ComponentDetails {
        ComponentDetails {
            semantics: Some(
                Semantics::new(SemanticRole::Image)
                    .name("Rounded elevation, cut-corner spread, zero-blur offset and accent glow"),
            ),
            ..ComponentDetails::default()
        }
    }
}

/// Coverage shadows cast by a path and a filled shape through
/// `Painter::shadow_path`: a soft offset shadow under a stroked trace and a
/// glow around a filled star.
pub(super) struct PathShadows;
impl Component for PathShadows {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(520.0, 120.0)?)
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let shadow_color = p.color(ColorRole::Shadow);
        let primary = p.color(ColorRole::Primary);
        let on_surface = p.color(ColorRole::OnSurface);

        // 1. A stroked trace lifted off the page by a soft offset shadow.
        let trace = (0..=96)
            .map(|i| {
                let t = i as f32 / 4.0;
                Point::new(
                    20.0 + t * 10.0,
                    64.0 - 34.0 * (t * 0.45).sin() * (1.0 - t / 40.0),
                )
            })
            .collect::<Result<Vec<_>, _>>()?;
        let trace = Path::polyline(trace)?;
        let style = StrokeStyle::new(Length::new(3.0)?)
            .with_cap(LineCap::Round)
            .with_join(LineJoin::Round);
        p.shadow_path(
            &trace,
            VectorStyle::Stroke(style),
            Shadow::new(Length::new(5.0)?).with_offset(Point::new(0.0, 6.0)?),
            shadow_color,
        )?;
        p.stroke_path(&trace, style, on_surface)?;

        // 2. A filled star with a glow of the accent color around it.
        let center = (420.0_f32, 60.0_f32);
        let star = (0..10)
            .map(|i| {
                let angle = std::f32::consts::PI * (i as f32 / 5.0 - 0.5);
                let radius = if i % 2 == 0 { 40.0 } else { 17.0 };
                Point::new(
                    center.0 + radius * angle.cos(),
                    center.1 + radius * angle.sin(),
                )
            })
            .collect::<Result<Vec<_>, _>>()?;
        let star = Path::polygon(star)?;
        let [pr, pg, pb, _] = primary.channels();
        p.shadow_path(
            &star,
            VectorStyle::Fill(FillRule::NonZero),
            Shadow::new(Length::new(12.0)?).with_spread(2.0)?,
            Color::from_linear(pr, pg, pb, 0.7)?,
        )?;
        p.fill_path(&star, FillRule::NonZero, primary)
    }
    fn inspect(&self) -> ComponentDetails {
        ComponentDetails {
            semantics: Some(
                Semantics::new(SemanticRole::Image)
                    .name("A trace with a soft shadow and a star with a glow"),
            ),
            ..ComponentDetails::default()
        }
    }
}

/// A row of three children that a binding can arrange wrongly on purpose, so the
/// development overlay has something to mark: the second child then overlaps the
/// first and the third hangs out below its parent.
pub(super) struct BrokenLayout {
    broken: ReadSignal<bool>,
    arranged_broken: bool,
    children: Vec<Element>,
}
impl BrokenLayout {
    const GAP: f32 = 8.0;
    pub(super) fn new(broken: ReadSignal<bool>, children: [Element; 3]) -> Self {
        Self {
            broken,
            arranged_broken: false,
            children: children.into(),
        }
    }
    fn sizes(cx: &MeasureContext<'_>) -> Result<Vec<Size>, RuntimeError> {
        (0..cx.len())
            .map(|index| cx.measure(index, Constraints::new(None, None)?))
            .collect()
    }
}
impl Component for BrokenLayout {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.arranged_broken = cx.read(&self.broken)?;
        Ok(())
    }
    fn take_children(&mut self) -> Vec<Element> {
        std::mem::take(&mut self.children)
    }
    fn clips_children(&self) -> bool {
        false
    }
    fn measure(&self, cx: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        let sizes = Self::sizes(cx)?;
        let width = sizes
            .iter()
            .map(|size| size.width() + Self::GAP)
            .sum::<f32>()
            - Self::GAP;
        let height = sizes.iter().map(|size| size.height()).fold(0.0, f32::max);
        Ok(Size::new(width.max(0.0), height)?)
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, _: Size) -> Result<(), RuntimeError> {
        let sizes = Self::sizes(cx.measurement())?;
        let mut x = 0.0;
        for (index, size) in sizes.iter().enumerate() {
            let (dx, dy) = match (self.arranged_broken, index) {
                (true, 1) => (-(sizes[0].width() / 2.0 + Self::GAP), 0.0),
                (true, 2) => (0.0, size.height() / 2.0),
                _ => (0.0, 0.0),
            };
            cx.place(index, Rect::new(x + dx, dy, size.width(), size.height())?)?;
            x += size.width() + Self::GAP;
        }
        Ok(())
    }
}
