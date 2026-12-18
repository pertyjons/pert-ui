//! A fixed document shared by the selection canvas and its controls.
use crate::gallery::{intro, section, stage};
use pert_ui::component::*;
use pert_ui::prelude::*;
use pert_ui::{AxisMapping, GeometryError, ViewScale, ViewTransform};

const WIDTH: f32 = 600.;
const HEIGHT: f32 = 240.;

#[derive(Clone, Copy, PartialEq)]
enum TileId {
    A,
    B,
    C,
    D,
}
impl TileId {
    fn label(self) -> &'static str {
        match self {
            Self::A => "A",
            Self::B => "B",
            Self::C => "C",
            Self::D => "D",
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Tile {
    id: TileId,
    rect: Rect,
    selected: bool,
}
type Tiles = [Tile; 4];

fn bounds(tiles: &Tiles) -> Result<Option<Rect>, GeometryError> {
    let mut group: Option<Rect> = None;
    for t in tiles.iter().filter(|t| t.selected) {
        group = Some(match group {
            None => t.rect,
            Some(r) => r.union(t.rect)?,
        });
    }
    Ok(group)
}

pub(super) fn composition(ui: &Runtime) -> Result<Element, RuntimeError> {
    let tile = |id, rect| Tile {
        id,
        rect,
        selected: false,
    };
    let initial = [
        tile(TileId::A, Rect::new(36., 45., 94., 62.)?),
        tile(TileId::B, Rect::new(165., 105., 70., 62.)?),
        tile(TileId::C, Rect::new(278., 32., 120., 52.)?),
        tile(TileId::D, Rect::new(465., 133., 92., 54.)?),
    ];
    let tiles = ui.signal(initial);
    let all = tiles.clone();
    let reset = tiles.clone();
    let enclosed = ui.signal(false);
    let count = tiles.map(|ts| format!("{} selected", ts.iter().filter(|t| t.selected).count()))?;
    let tools = arrangement_tools(&tiles)?;
    let overlay = ui.signal(true);
    let zoom = ui.signal(1u16);
    let home = Point::new(WIDTH / 2., HEIGHT / 2.)?;
    let canvas = Canvas {
        overlay: overlay.read_only(),
        floating: true,
        zoom: zoom.read_only(),
        factor: 1,
        center: home,
        arranged: std::cell::Cell::new(None),
        navigation: None,
        tiles,
        committed: initial,
        enclosed: enclosed.read_only(),
        drag: None,
    };
    Ok(section(
        "composition",
        "Select and arrange",
        [
            Wrap::new([
                Checkbox::new(&enclosed, "Fully enclosed").key("enclosed"),
                Button::new("Select all", move |_| {
                    all.update(|ts| {
                        for t in ts {
                            t.selected = true;
                        }
                    })
                })
                .key("select-tiles"),
                Button::new("Reset tiles", move |_| reset.set(initial)).key("reset-tiles"),
                Label::new(count).key("tile-count"),
            ])
            .key("selection-tools"),
            tools,
            Wrap::new([
                SegmentedControl::new(
                    &zoom,
                    [
                        Choice::new(1, "Fit"),
                        Choice::new(2, "2×"),
                        Choice::new(4, "4×"),
                    ],
                )?
                .key("sheet-zoom")
                .with_label("Sheet zoom"),
                Checkbox::new(&overlay, "Overlay map").key("overlay-overview"),
            ])
            .key("sheet-options"),
            stage("composition-stage", 360, canvas.key("tile-canvas")),
            intro(
                "instructions",
                "Drag across empty space to select tiles. Shift adds to a selection. Drag a selected tile to move the group. The rulers highlight the selection bounds. Zoom in and click or drag in the overview to pan. Turn off Overlay map to dock it below the sheet. Escape cancels the preview. Align within the selection or space tiles evenly across the sheet, including margins.",
            ),
        ],
    ))
}

#[derive(Clone, Copy)]
struct Drag {
    tracker: DragTracker,
    anchor: Point,
    hit: Option<TileId>,
    add: bool,
    enclosed: bool,
    preview: Tiles,
    band: Option<Rect>,
}

struct Canvas {
    overlay: ReadSignal<bool>,
    floating: bool,
    zoom: ReadSignal<u16>,
    factor: u16,
    center: Point,
    arranged: std::cell::Cell<Option<Size>>,
    navigation: Option<Pan>,
    tiles: Signal<Tiles>,
    committed: Tiles,
    enclosed: ReadSignal<bool>,
    drag: Option<Drag>,
}

fn view(size: Size) -> Result<ViewTransform, GeometryError> {
    let width = (size.width() - LEFT).max(0.);
    let height = (size.height() - TOP).max(0.);
    let k = (width / WIDTH)
        .min(height / HEIGHT)
        .clamp(ViewScale::MIN.get(), ViewScale::MAX.get());
    Ok(ViewTransform::new(
        ViewScale::new(k)?,
        Point::new(
            LEFT + (width - WIDTH * k) * 0.5,
            TOP + (height - HEIGHT * k) * 0.5,
        )?,
    ))
}

fn mapped(view: ViewTransform, rect: Rect) -> Result<Rect, GeometryError> {
    let p = view.apply(Point::new(rect.x(), rect.y())?)?;
    let k = view.scale().get();
    Rect::new(p.x(), p.y(), rect.width() * k, rect.height() * k)
}

impl Drag {
    // Always derive from the press snapshot, including when a band shrinks.
    fn preview(&mut self, original: Tiles, at: Point) -> Result<(), GeometryError> {
        self.preview = original;
        let moving = self.tracker.is_dragging();
        if let Some(hit) = self.hit {
            let selected = original.iter().any(|t| t.id == hit && t.selected);
            for t in &mut self.preview {
                if self.add && !moving {
                    t.selected ^= t.id == hit;
                } else if !(moving && selected) {
                    t.selected = t.id == hit || (self.add && t.selected);
                }
            }
            if moving && let Some(r) = bounds(&self.preview)? {
                let dx =
                    (at.x() - self.anchor.x()).clamp(-r.x(), (WIDTH - r.width()).max(0.) - r.x());
                let dy =
                    (at.y() - self.anchor.y()).clamp(-r.y(), (HEIGHT - r.height()).max(0.) - r.y());
                for t in self.preview.iter_mut().filter(|t| t.selected) {
                    t.rect = t.rect.offset(dx, dy)?;
                }
            }
        } else {
            self.band = moving
                .then(|| Rect::from_corners(self.anchor, at))
                .transpose()?;
            for t in &mut self.preview {
                t.selected = (self.add && t.selected)
                    || self.band.is_some_and(|r| {
                        if self.enclosed {
                            r.contains_rect(t.rect)
                        } else {
                            r.intersects(t.rect)
                        }
                    });
            }
        }
        Ok(())
    }
}
impl Canvas {
    fn overview(&self, size: Size) -> Result<Option<Overview>, GeometryError> {
        (self.factor > 1)
            .then(|| Overview::new(size, self.factor, self.center, self.floating))
            .transpose()
    }
    fn shown(&self) -> Tiles {
        self.drag.map_or(self.committed, |d| d.preview)
    }
    fn cancel(&mut self, cx: &EventContext) {
        if let Some(pan) = self.navigation.take() {
            self.center = pan.before;
            cx.release_pointer();
            cx.invalidate(Invalidation::Paint);
        }
        if self.drag.take().is_some() {
            cx.release_pointer();
            cx.invalidate(Invalidation::Paint);
        }
    }
}

impl Component for Canvas {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let factor = cx.read_paint(&self.zoom)?;
        let floating = cx.read_paint(&self.overlay)?;
        if factor != self.factor || floating != self.floating {
            self.floating = floating;
            if self.navigation.is_some() || self.drag.is_some() {
                self.input_reset();
                cx.cancel_input();
            }
            self.factor = factor;
            if factor == 1 {
                self.center = Point::new(WIDTH / 2., HEIGHT / 2.)?;
            } else if let Some(size) = self.arranged.get()
                && let Some(map) = self.overview(size)?
            {
                self.center = map.visible.center();
            }
        }
        let next = cx.read_paint(&self.tiles.read_only())?;
        if self.committed != next {
            self.committed = next;
            if self.drag.take().is_some() {
                cx.cancel_input();
            }
        }
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(
            space.width().unwrap_or(WIDTH),
            space.height().unwrap_or(HEIGHT),
        )?)
    }
    fn arrange(&self, _: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        self.arranged.set(Some(size));
        Ok(())
    }
    fn focusable(&self) -> bool {
        true
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        e: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        let size = cx.size().unwrap_or(Size::ZERO);
        if self.navigation.is_some()
            && matches!(e.kind(), PointerKind::Release(PointerButton::Primary))
        {
            self.navigation = None;
            cx.release_pointer();
            return Ok(InputOutcome::Handled);
        }
        let releasing = if matches!(e.kind(), PointerKind::Release(PointerButton::Primary)) {
            let drag = self.drag;
            self.cancel(cx);
            drag
        } else {
            None
        };
        let Some(p) = cx.to_local(e.position()) else {
            return Ok(InputOutcome::Ignored);
        };
        let overview = self.overview(size)?;
        if let Some(map) = overview
            && self.drag.is_none()
            && releasing.is_none()
        {
            if let Some(pan) = self.navigation {
                if matches!(e.kind(), PointerKind::Move) {
                    let at = map.map.invert(p)?;
                    let next = map.limit_center(at.offset(pan.offset.x(), pan.offset.y())?)?;
                    if next != self.center {
                        self.center = next;
                        cx.invalidate(Invalidation::Paint);
                    }
                }
                return Ok(InputOutcome::Handled);
            }
            if map.panel.contains(p) {
                if matches!(e.kind(), PointerKind::Press(PointerButton::Primary))
                    && map.frame.contains(p)
                {
                    let at = map.map.invert(p)?;
                    let target = if map.visible.contains(at) {
                        map.visible.center()
                    } else {
                        at
                    };
                    let offset = Point::new(target.x() - at.x(), target.y() - at.y())?;
                    cx.request_focus();
                    cx.capture_pointer()?;
                    self.navigation = Some(Pan {
                        before: self.center,
                        offset,
                    });
                    self.center = map.limit_center(target)?;
                    cx.invalidate(Invalidation::Paint);
                    return Ok(InputOutcome::Handled);
                }
                return Ok(InputOutcome::Ignored);
            }
        }
        let transform = match overview {
            Some(map) => map.transform,
            None => view(size)?,
        };
        let at = transform.invert(p)?;
        match e.kind() {
            PointerKind::Press(PointerButton::Primary) if self.drag.is_none() => {
                if p.x() < LEFT || p.y() < TOP {
                    return Ok(InputOutcome::Ignored);
                }
                let hit = self
                    .committed
                    .iter()
                    .rev()
                    .find(|t| t.rect.contains(at))
                    .map(|t| t.id);
                let d = Drag {
                    tracker: DragTracker::new(e.position()),
                    anchor: at,
                    hit,
                    add: cx.modifiers().shift,
                    enclosed: self.enclosed.get()?,
                    preview: self.committed,
                    band: None,
                };
                cx.request_focus();
                cx.capture_pointer()?;
                self.drag = Some(d);
            }
            PointerKind::Move if let Some(mut d) = self.drag => {
                if d.tracker.advance(e.position()) == DragStep::Pending {
                    return Ok(InputOutcome::Handled);
                }
                let before = (d.preview, d.band);
                d.preview(self.committed, at)?;
                self.drag = Some(d);
                if (d.preview, d.band) == before {
                    return Ok(InputOutcome::Handled);
                }
            }
            PointerKind::Release(PointerButton::Primary) if let Some(mut d) = releasing => {
                d.preview(self.committed, at)?;
                if self.tiles.get()? == self.committed {
                    self.tiles.set_changed(d.preview)?;
                }
            }
            _ => return Ok(InputOutcome::Ignored),
        }
        cx.invalidate(Invalidation::Paint);
        Ok(InputOutcome::Handled)
    }
    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        e: KeyEvent,
        keys: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        if (self.drag.is_some() || self.navigation.is_some())
            && e.transition == KeyTransition::Pressed
            && keys.control_key(e) == KeyCode::Escape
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
    fn input_reset(&mut self) {
        if let Some(pan) = self.navigation.take() {
            self.center = pan.before;
        }
        self.drag = None;
    }
    fn inspect(&self) -> ComponentDetails {
        let tiles = self.shown();
        let center = self
            .arranged
            .get()
            .and_then(|size| self.overview(size).ok().flatten())
            .map_or(self.center, |map| map.visible.center());
        let mut details = ComponentDetails {
            semantics: Some(
                Semantics::new(SemanticRole::Group)
                    .name("Tile selection")
                    .description(
                        "Drag empty space to select. Drag a tile to move. Escape cancels.",
                    ),
            ),
            ..ComponentDetails::default()
        };
        details
            .properties
            .insert("center-x".into(), InspectValue::Number(center.x().into()));
        details
            .properties
            .insert("zoom".into(), InspectValue::Number(self.factor.into()));
        details
            .properties
            .insert("center-y".into(), InspectValue::Number(center.y().into()));
        for t in tiles {
            details.properties.insert(
                format!("{}-y", t.id.label()),
                InspectValue::Number(t.rect.y().into()),
            );
            details.properties.insert(
                format!("{}-x", t.id.label()),
                InspectValue::Number(t.rect.x().into()),
            );
        }
        details.properties.insert(
            "selected".into(),
            InspectValue::Number(tiles.iter().filter(|t| t.selected).count() as f64),
        );
        details
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let overview = self.overview(p.size())?;
        let view = match overview {
            Some(map) => map.transform,
            None => view(p.size())?,
        };
        let tiles = self.shown();
        let primary = p.color(ColorRole::Primary);
        let ink = p.color(ColorRole::OnSurface);
        p.fill_rect(
            mapped(view, Rect::new(0., 0., WIDTH, HEIGHT)?)?,
            p.color(ColorRole::Surface),
        );
        for t in tiles {
            let r = mapped(view, t.rect)?;
            let color = if t.selected {
                primary
            } else {
                p.color(ColorRole::Secondary)
            };
            let fill = color.scale_alpha(if t.selected { 0.24 } else { 0.09 })?;
            p.draw_shape(
                r,
                Shape::rounded(Length::from(6)),
                ShapeStyle::fill(fill)
                    .with_border(Length::from(if t.selected { 3 } else { 1 }), color),
            )?;
            let text = p.text(t.id.label(), None, TextStyle::Heading)?;
            if r.width() >= text.size().width() && r.height() >= text.size().height() {
                text.paint(
                    p,
                    r.center()
                        .offset(-text.size().width() * 0.5, -text.size().height() * 0.5)?,
                    ink,
                )?;
            }
        }
        if let Some(r) = self.drag.and_then(|d| d.band) {
            p.draw_shape(
                mapped(view, r)?,
                Shape::RECTANGLE,
                ShapeStyle::fill(primary.scale_alpha(0.1)?).with_border(Length::from(1), primary),
            )?;
        }
        let bottom = p.size().height()
            - if overview.is_some() && !self.floating {
                STRIP
            } else {
                0.
            };
        rulers(p, view, bounds(&tiles)?, bottom)?;
        if let Some(map) = overview {
            map.paint(p, tiles)?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum Arrange {
    Left,
    CenterX,
    Right,
    Top,
    CenterY,
    Bottom,
    Across,
    Down,
}

impl Arrange {
    fn apply(self, mut tiles: Tiles) -> Result<Tiles, GeometryError> {
        let Some(group) = bounds(&tiles)? else {
            return Ok(tiles);
        };
        let mut selected: Vec<_> = tiles.iter_mut().filter(|t| t.selected).collect();
        if selected.len() < 2 {
            return Ok(tiles);
        }
        let offset: fn(Rect, Rect) -> (f32, f32) = match self {
            Self::Left => |g, r| (g.x() - r.x(), 0.),
            Self::CenterX => |g, r| (g.center().x() - r.center().x(), 0.),
            Self::Right => |g, r| ((g.x() + g.width()) - (r.x() + r.width()), 0.),
            Self::Top => |g, r| (0., g.y() - r.y()),
            Self::CenterY => |g, r| (0., g.center().y() - r.center().y()),
            Self::Bottom => |g, r| (0., (g.y() + g.height()) - (r.y() + r.height())),
            Self::Across | Self::Down => {
                // Include the sheet margins. Sort references, never the paint order.
                let across = matches!(self, Self::Across);
                let start = |r: Rect| if across { r.x() } else { r.y() };
                let length = |r: Rect| if across { r.width() } else { r.height() };
                let extent = if across { WIDTH } else { HEIGHT };
                let used: f32 = selected.iter().map(|t| length(t.rect)).sum();
                // The fixed tile sizes fit even when all are selected.
                selected.sort_by(|a, b| start(a.rect).total_cmp(&start(b.rect)));
                let gap = (extent - used) / (selected.len() + 1) as f32;
                let mut cursor = gap;
                for t in selected {
                    let delta = cursor - start(t.rect);
                    t.rect = if across {
                        t.rect.offset(delta, 0.)?
                    } else {
                        t.rect.offset(0., delta)?
                    };
                    cursor += length(t.rect) + gap;
                }
                return Ok(tiles);
            }
        };
        for t in selected {
            let (dx, dy) = offset(group, t.rect);
            t.rect = t.rect.offset(dx, dy)?;
        }
        Ok(tiles)
    }
}

fn arrangement_tools(tiles: &Signal<Tiles>) -> Result<Element, RuntimeError> {
    let multiple = tiles.map(|ts| ts.iter().filter(|t| t.selected).count() >= 2)?;
    let controls = [
        ("left", "Left", Arrange::Left),
        ("center-x", "Center X", Arrange::CenterX),
        ("right", "Right", Arrange::Right),
        ("top", "Top", Arrange::Top),
        ("center-y", "Center Y", Arrange::CenterY),
        ("bottom", "Bottom", Arrange::Bottom),
        ("across", "Space across", Arrange::Across),
        ("down", "Space down", Arrange::Down),
    ]
    .map(|(key, title, op)| {
        let tiles = tiles.clone();
        Button::new(title, move |_| {
            let next = op.apply(tiles.get()?)?;
            tiles.set_changed(next)?;
            Ok(())
        })
        .enabled(multiple.clone())
        .key(format!("align-{key}"))
    });
    Ok(Wrap::new(controls).key("arrangement-tools"))
}

const LEFT: f32 = 40.;
const TOP: f32 = 28.;

// Rulers use the same local origin and scale as the sheet. No separate
// increment state is needed when the available width changes.
fn rulers(
    p: &mut Painter,
    view: ViewTransform,
    group: Option<Rect>,
    bottom: f32,
) -> Result<(), DrawError> {
    let size = p.size();
    let ink = p.color(ColorRole::OnSurface);
    let muted = p.color(ColorRole::Muted);
    let accent = p.color(ColorRole::Primary);
    let background = p.color(ColorRole::SurfaceContainer);
    p.fill_rect(Rect::new(0., 0., size.width(), TOP)?, background);
    p.fill_rect(Rect::new(0., 0., LEFT, size.height())?, background);
    let scale = f64::from(view.scale().get());
    for horizontal in [true, false] {
        let (origin, limit, edge, end) = if horizontal {
            (view.offset().x(), WIDTH, LEFT, size.width())
        } else {
            (view.offset().y(), HEIGHT, TOP, bottom)
        };
        for (v, x) in ruler_ticks(origin, scale, limit, edge, end)? {
            let mark = if horizontal {
                Rect::new(x, TOP - 8., 1., 8.)?
            } else {
                Rect::new(LEFT - 8., x, 8., 1.)?
            };
            p.fill_rect(mark, muted);
            let label = p.text(&format!("{v:.0}"), None, TextStyle::Micro)?;
            let w = label.size().width();
            let h = label.size().height();
            let point = if horizontal {
                Point::new((x - w * 0.5).max(edge).min(end - w), (TOP - h - 6.) * 0.5)?
            } else {
                Point::new(LEFT - w - 11., (x - h * 0.5).max(edge).min(end - h))?
            };
            if point.x() >= (if horizontal { edge } else { 0. })
                && point.y() >= (if horizontal { 0. } else { edge })
                && point.x() + w <= size.width()
                && point.y() + h <= bottom
            {
                label.paint(p, point, ink)?;
            }
        }
        if let Some(selected) = group {
            let r = mapped(view, selected)?;
            let (start, length) = if horizontal {
                (r.x(), r.width())
            } else {
                (r.y(), r.height())
            };
            let from = start.max(edge);
            let to = (start + length).min(end);
            if to > from {
                let span = if horizontal {
                    Rect::new(from, TOP - 3., to - from, 3.)?
                } else {
                    Rect::new(LEFT - 3., from, 3., to - from)?
                };
                p.fill_rect(span, accent);
            }
        }
    }
    Ok(())
}

// Allow for rounding at both boundaries. Keep the final hairline inside.
fn ruler_ticks(
    origin: f32,
    scale: f64,
    limit: f32,
    edge: f32,
    end: f32,
) -> Result<impl Iterator<Item = (f64, f32)>, GeometryError> {
    let axis = AxisMapping::new(-f64::from(origin) / scale, scale)?;
    Ok(axis
        .ticks(f64::from(end) + 1., 52.)
        .filter_map(move |value| {
            let pixel = axis.pixel(value) as f32;
            ((0.0..=f64::from(limit)).contains(&value)
                && end >= edge + 1.
                && pixel >= edge - 0.001
                && pixel <= end + 0.001)
                .then(|| (value, pixel.clamp(edge, end - 1.)))
        }))
}

#[test]
fn ruler_marks_follow_the_sheet_at_both_fit_limits() {
    for size in [Size::from([481, 300]), Size::from([920, 300])] {
        let v = view(size).unwrap();
        let k = f64::from(v.scale().get());
        let marks = ruler_ticks(v.offset().x(), k, WIDTH, LEFT, size.width())
            .unwrap()
            .collect::<Vec<_>>();
        assert_eq!(marks.first().unwrap().0, 0.);
        assert_eq!(marks.last().unwrap().0, 600.);
        assert!(marks.last().unwrap().1 < size.width());
        let middle = marks.iter().find(|(value, _)| *value == 300.).unwrap();
        assert!((middle.1 - v.apply(Point::from_i16(300, 0)).unwrap().x()).abs() < 0.001);
        assert_eq!(
            ruler_ticks(v.offset().y(), k, HEIGHT, TOP, size.height())
                .unwrap()
                .next()
                .unwrap()
                .0,
            0.
        );
    }
}

#[derive(Clone, Copy)]
struct Pan {
    before: Point,
    offset: Point,
}
const STRIP: f32 = 84.;

#[derive(Clone, Copy)]
struct Overview {
    map: ViewTransform,
    transform: ViewTransform,
    panel: Rect,
    frame: Rect,
    visible: Rect,
}

impl Overview {
    fn new(size: Size, zoom: u16, center: Point, floating: bool) -> Result<Self, GeometryError> {
        let fit = view(size)?;
        let w = (size.width() - LEFT).max(0.);
        let h = (size.height() - TOP - if floating { 0. } else { STRIP }).max(0.);
        let scale =
            ViewScale::new((fit.scale().get() * f32::from(zoom)).min(ViewScale::MAX.get()))?;
        let k = scale.get();
        let origin = |focus: f32, extent: f32, total: f32| {
            let span = extent / k;
            if span >= total {
                (total - span) * 0.5
            } else {
                (focus - span * 0.5).clamp(0., total - span)
            }
        };
        let x = origin(center.x(), w, WIDTH);
        let y = origin(center.y(), h, HEIGHT);
        let visible = Rect::new(
            x.max(0.),
            y.max(0.),
            (w / k).min(WIDTH),
            (h / k).min(HEIGHT),
        )?;
        let available = if floating {
            (w - 16.).max(0.)
        } else {
            size.width()
        };
        let m = ((available - 16.) / WIDTH).clamp(ViewScale::MIN.get(), (STRIP - 16.) / HEIGHT);
        let panel = if floating {
            let width = WIDTH * m + 16.;
            Rect::new(
                size.width() - width - 8.,
                size.height() - STRIP - 8.,
                width,
                STRIP,
            )?
        } else {
            Rect::new(0., size.height() - STRIP, size.width(), STRIP)?
        };
        let map = ViewTransform::new(
            ViewScale::new(m)?,
            panel.center().offset(-WIDTH * m * 0.5, -HEIGHT * m * 0.5)?,
        );
        let frame = mapped(map, Rect::new(0., 0., WIDTH, HEIGHT)?)?;
        Ok(Self {
            map,
            panel,
            frame,
            visible,
            transform: ViewTransform::new(scale, Point::new(LEFT - x * k, TOP - y * k)?),
        })
    }
    fn limit_center(self, point: Point) -> Result<Point, GeometryError> {
        let (w, h) = (self.visible.width() / 2., self.visible.height() / 2.);
        Point::new(
            point.x().clamp(w, WIDTH - w),
            point.y().clamp(h, HEIGHT - h),
        )
    }
    fn paint(self, p: &mut Painter, tiles: Tiles) -> Result<(), DrawError> {
        p.draw_shape(
            self.panel,
            Shape::RECTANGLE,
            ShapeStyle::fill(p.color(ColorRole::SurfaceContainer))
                .with_border(Length::from(1), p.color(ColorRole::Outline)),
        )?;
        p.fill_rect(self.frame, p.color(ColorRole::Surface));
        for tile in tiles {
            p.fill_rect(
                mapped(self.map, tile.rect)?,
                p.color(if tile.selected {
                    ColorRole::Primary
                } else {
                    ColorRole::Muted
                }),
            );
        }
        let accent = p.color(ColorRole::Primary);
        p.draw_shape(
            mapped(self.map, self.visible)?,
            Shape::RECTANGLE,
            ShapeStyle::fill(accent.scale_alpha(0.16)?).with_border(Length::from(2), accent),
        )?;
        Ok(())
    }
}
