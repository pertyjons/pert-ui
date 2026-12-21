//! The surface editor's custom components: tiles that show a fill, the canvas
//! with direction handles, the color bar and the lightness slider.
use super::desk::Edit;
use super::gradient_editor::Editor;
use super::paint_model::{Place, Recipe, Shape, Target, solid_color};
use pert_ui::{
    OpaqueColor, Paint, PaintRole, Palette, Shape as Corners, ThemePaint, ThemeSource, component::*,
};

const TILE_RADIUS: f32 = 4.;

fn round(radius: f32) -> Result<Corners, DrawError> {
    Ok(Corners::rounded(Length::new(radius)?))
}

fn ring(
    p: &mut Painter,
    rect: Rect,
    width: f32,
    radius: f32,
    role: ColorRole,
) -> Result<(), DrawError> {
    let color = p.color(role);
    p.draw_shape(
        rect,
        round(radius)?,
        ShapeStyle::border(Length::new(width)?, color),
    )
}

/// A color over white and black halves, so that its transparency shows.
fn paint_color(p: &mut Painter, rect: Rect, color: Color) -> Result<(), DrawError> {
    if color.alpha() < 1. {
        p.fill_shape(rect, round(TILE_RADIUS)?, Color::WHITE)?;
        let half = Rect::new(rect.x(), rect.y(), rect.width() / 2., rect.height())?;
        p.fill_shape(half, round(TILE_RADIUS)?, Color::from_srgb8(0, 0, 0, 255))?;
    }
    p.fill_shape(rect, round(TILE_RADIUS)?, color)
}

/// What a tile shows.
pub(super) enum Face {
    /// A semantic icon, following any live glyph override.
    Icon(pert_ui::Icon),
    /// The fill a surface has now, drawn over another surface's where it overlays it.
    Surface(PaintRole, Option<PaintRole>),
    /// A recipe as the selected target would show it.
    Recipe(ThemePaint, ReadSignal<Target>),
    /// A palette color in the active mode.
    Color(ColorRole),
    /// A small window in a palette's colors, with the finish of its controls.
    Theme(Box<Palette>, Option<ThemePaint>),
}

/// What holds a tile down. Only its own release activates the tile.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Armed {
    Pointer,
    Key(KeyCode),
}

type Press = Box<dyn FnMut(&mut EventContext) -> Result<(), RuntimeError>>;

/// A picture that is pressed like a button, with an optional caption, a ring
/// while it is the chosen one and a dot while it has a value of its own.
pub(super) struct Tile {
    face: Face,
    /// The text color shown on a palette fill, found once.
    ink: Option<ColorRole>,
    name: String,
    caption: bool,
    size: Size,
    chosen: Option<ReadSignal<bool>>,
    marked: Option<ReadSignal<bool>>,
    palette: ReadSignal<Palette>,
    press: Press,
    is_chosen: bool,
    is_marked: bool,
    target: Target,
    shown: Palette,
    focused: bool,
    hovered: bool,
    armed: Option<Armed>,
}
impl Tile {
    pub(super) fn new(
        face: Face,
        name: impl Into<String>,
        size: Size,
        palette: ReadSignal<Palette>,
        press: impl FnMut(&mut EventContext) -> Result<(), RuntimeError> + 'static,
    ) -> Self {
        let ink = match face {
            Face::Color(role) => super::appearance::text_on(role),
            _ => None,
        };
        Self {
            face,
            ink,
            name: name.into(),
            caption: false,
            size,
            chosen: None,
            marked: None,
            palette,
            press: Box::new(press),
            is_chosen: false,
            is_marked: false,
            target: Target::Surface(PaintRole::ButtonFrame),
            shown: Palette::dark(),
            focused: false,
            hovered: false,
            armed: None,
        }
    }
    pub(super) fn captioned(mut self) -> Self {
        self.caption = true;
        self
    }
    pub(super) fn chosen(mut self, chosen: ReadSignal<bool>) -> Self {
        self.chosen = Some(chosen);
        self
    }
    pub(super) fn marked(mut self, marked: ReadSignal<bool>) -> Self {
        self.marked = Some(marked);
        self
    }
    fn paint_face(&self, p: &mut Painter, face: Rect) -> Result<(), DrawError> {
        match &self.face {
            Face::Icon(role) => {
                let (fill, ink) = if self.is_chosen {
                    (ColorRole::PrimaryContainer, ColorRole::OnPrimaryContainer)
                } else {
                    (ColorRole::Surface, ColorRole::OnSurface)
                };
                p.fill_shape(face, round(TILE_RADIUS)?, p.color(fill))?;
                let side = face.height().min(face.width()).min(32.);
                let origin = face.center().offset(-side / 2., -side / 2.)?;
                p.icon(
                    *role,
                    Rect::new(origin.x(), origin.y(), side, side)?,
                    p.color(ink),
                )?;
            }
            Face::Surface(role, under) => {
                for role in under.iter().chain([role]) {
                    if let Some(paint) = p.resolve_paint(*role, face) {
                        p.fill_shape(face, round(TILE_RADIUS)?, paint)?;
                    }
                }
            }
            Face::Recipe(paint, _) => {
                if let Some(paint) = paint.resolve(self.target.sample(), &self.shown, face) {
                    p.fill_shape(face, round(TILE_RADIUS)?, paint)?;
                }
            }
            Face::Color(role) => {
                paint_color(p, face, self.shown.color(*role))?;
                // A fill with a text color of its own shows that text on it.
                if let Some(ink) = self.ink {
                    let sample = p.text("Aa", None, TextStyle::Body)?;
                    let size = sample.size();
                    let at = Point::new(
                        face.x() + (face.width() - size.width()) / 2.,
                        face.y() + (face.height() - size.height()) / 2.,
                    )?;
                    sample.paint(p, at, self.shown.color(ink))?;
                }
            }
            Face::Theme(palette, finish) => {
                let color = |role| palette.color(role);
                p.fill_shape(face, round(TILE_RADIUS)?, color(ColorRole::Background))?;
                let window = Rect::new(
                    face.x() + 10.,
                    face.y() + 10.,
                    (face.width() - 20.).max(0.),
                    (face.height() - 20.).max(0.),
                )?;
                let style = ShapeStyle::border(Length::from(1), color(ColorRole::Outline))
                    .with_fill(color(ColorRole::Surface));
                p.draw_shape(window, round(TILE_RADIUS)?, style)?;
                let part = |x: f32, y: f32, w: f32, h: f32| {
                    Rect::new(window.x() + x, window.y() + y, w, h)
                };
                let bar = part(1., 1., (window.width() - 2.).max(0.), 11.)?;
                let finished = |role, rect| {
                    finish
                        .clone()
                        .unwrap_or_else(|| ThemePaint::solid(ThemeSource::BASE))
                        .resolve(role, palette, rect)
                        .unwrap_or(Paint::Solid(color(role.base())))
                };
                p.fill_shape(bar, round(3.)?, finished(PaintRole::FloatingTitle, bar))?;
                let ink = color(ColorRole::OnSurface);
                p.fill_rect(part(8., 19., 44., 3.)?, ink);
                p.fill_rect(part(8., 26., 30., 3.)?, color(ColorRole::Muted));
                let button = part(8., 36., 34., 13.)?;
                p.fill_shape(button, round(3.)?, finished(PaintRole::ButtonFrame, button))?;
                let accent = part(48., 36., 34., 13.)?;
                p.fill_shape(accent, round(3.)?, color(ColorRole::Primary))?;
            }
        }
        Ok(())
    }
    fn caption_height(&self) -> f32 {
        if self.caption { 20. } else { 0. }
    }
}
impl Component for Tile {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.shown = cx.read_paint(&self.palette)?;
        if let Face::Recipe(_, target) = &self.face {
            self.target = cx.read_paint(target)?;
        }
        if let Some(chosen) = &self.chosen {
            self.is_chosen = cx.read_paint(chosen)?;
        }
        if let Some(marked) = &self.marked {
            self.is_marked = cx.read_paint(marked)?;
        }
        self.focused = cx.focused();
        self.hovered = cx.hovered();
        Ok(())
    }
    fn focusable(&self) -> bool {
        true
    }
    fn cursor(&self, _: Point) -> Option<CursorIcon> {
        Some(CursorIcon::Pointer)
    }
    fn inspect(&self) -> ComponentDetails {
        let mut semantics = Semantics::new(SemanticRole::Button)
            .name(self.name.clone())
            .action(SemanticAction::Activate);
        if self.chosen.is_some() {
            semantics = semantics.value(SemanticValue::Bool(self.is_chosen));
        }
        if self.is_marked {
            semantics = semantics.description("Changed from what it follows");
        }
        ComponentDetails {
            semantics: Some(semantics),
            ..ComponentDetails::default()
        }
    }
    fn size_limits(&self) -> SizeLimits {
        SizeLimits::at_least(self.size)
    }
    fn measure(&self, cx: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        let mut width = self.size.width();
        if self.caption {
            let text = cx.text(&self.name, None, TextStyle::Caption)?;
            width = width.max(text.size().width() + 4.);
        }
        Ok(Size::new(
            width,
            self.size.height() + self.caption_height(),
        )?)
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        match event.kind() {
            PointerKind::Press(PointerButton::Primary)
                if self.armed.is_none() && cx.pointer_inside() =>
            {
                cx.capture_pointer()?;
                cx.request_focus();
                self.armed = Some(Armed::Pointer);
            }
            PointerKind::Release(PointerButton::Primary) if self.armed == Some(Armed::Pointer) => {
                self.armed = None;
                cx.release_pointer();
                if cx.pointer_inside() {
                    (self.press)(cx)?;
                }
            }
            _ => return Ok(InputOutcome::Ignored),
        }
        Ok(InputOutcome::Handled)
    }
    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        event: KeyEvent,
        keyboard: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        if event.transition == KeyTransition::Released {
            if self.armed != Some(Armed::Key(event.code)) {
                return Ok(InputOutcome::Ignored);
            }
            self.armed = None;
            (self.press)(cx)?;
            return Ok(InputOutcome::Handled);
        }
        let control = keyboard.control_key(event);
        // Escape takes a press back, whichever input holds it.
        if control == KeyCode::Escape && event.transition == KeyTransition::Pressed {
            return Ok(match self.armed.take() {
                Some(armed) => {
                    if armed == Armed::Pointer {
                        cx.release_pointer();
                    }
                    InputOutcome::Handled
                }
                None => InputOutcome::Ignored,
            });
        }
        if !matches!(control, KeyCode::Enter | KeyCode::Space)
            || keyboard.chord_modifiers(event) != Modifiers::default()
        {
            return Ok(InputOutcome::Ignored);
        }
        if event.transition == KeyTransition::Pressed && self.armed.is_none() {
            self.armed = Some(Armed::Key(event.code));
        }
        Ok(InputOutcome::Handled)
    }
    fn cancel_input(&mut self, _: &mut EventContext) {
        self.armed = None;
    }
    fn input_reset(&mut self) {
        self.armed = None;
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let size = p.size();
        let outer = Rect::new(
            0.,
            0.,
            size.width(),
            (size.height() - self.caption_height()).max(0.),
        )?;
        let face = outer.inset(4.into());
        if face.is_empty() {
            return Ok(());
        }
        self.paint_face(p, face)?;
        let edge = if self.hovered {
            ColorRole::OnSurface
        } else {
            ColorRole::Outline
        };
        ring(p, face, 1., TILE_RADIUS, edge)?;
        if self.is_chosen {
            ring(
                p,
                outer.inset(1.into()),
                2.,
                TILE_RADIUS + 2.,
                ColorRole::Primary,
            )?;
        }
        if self.focused {
            ring(p, outer, 1., TILE_RADIUS + 3., ColorRole::FocusRing)?;
        }
        if self.is_marked {
            let dot = Rect::new(face.x() + face.width() - 10., face.y() + 3., 7., 7.)?;
            let style = ShapeStyle::border(Length::from(1), p.color(ColorRole::Surface))
                .with_fill(p.color(ColorRole::Primary));
            p.draw_shape(dot, round(3.5)?, style)?;
        }
        if self.caption {
            let text = p.text(&self.name, None, TextStyle::Caption)?;
            let x = ((size.width() - text.size().width()) / 2.).max(0.);
            let ink = p.color(ColorRole::OnSurface);
            text.paint(p, Point::new(x, outer.height() + 1.)?, ink)?;
        }
        Ok(())
    }
}

/// What every editing component of the page shows.
#[derive(Clone)]
struct Shown {
    recipe: Recipe,
    target: Target,
    stop: usize,
    editable: bool,
    palette: Palette,
}
impl Shown {
    fn read(editor: &Editor, cx: &mut UpdateContext) -> Result<Self, RuntimeError> {
        Ok(Self {
            recipe: cx.read_paint(&editor.recipe())?,
            target: cx.read_paint(&editor.target())?,
            stop: cx.read_paint(&editor.stop())?,
            editable: cx.read_paint(&editor.editable())?,
            palette: cx.read_paint(&editor.palette())?,
        })
    }
    fn color(&self, source: ThemeSource) -> Color {
        solid_color(source, self.target.sample(), &self.palette)
    }
}

/// A drag in progress: which handle, and the undo step its moves share.
struct Drag {
    handle: usize,
    step: Edit,
    grab: [f32; 2],
    /// The color to choose again when the drag is taken back.
    stop: usize,
    /// Where the pointer was last, which the drag already follows.
    at: Point,
}

/// A component's drag and the failure of a cancellation, which has no one to
/// report it to until the next notification.
#[derive(Default)]
struct Dragging {
    current: Option<Drag>,
    failed: Option<RuntimeError>,
    notifier: Option<Notifier>,
    /// The keys whose press was for the control.
    held: Vec<KeyCode>,
}
impl Dragging {
    /// Whether a key is for the control: pressed plain, or with Shift for a
    /// larger step, and from then on until it is released. Control, Alt and
    /// Super chords belong to commands.
    fn admits(&mut self, event: KeyEvent, keyboard: &KeyboardState) -> bool {
        let with = keyboard.modifiers();
        match event.transition {
            KeyTransition::Pressed => {
                let admitted = !with.control && !with.alt && !with.super_key;
                if admitted {
                    self.held.push(event.code);
                }
                admitted
            }
            KeyTransition::Released => {
                self.held.retain(|code| *code != event.code);
                false
            }
            _ => self.held.contains(&event.code),
        }
    }
    fn update(&mut self, cx: &UpdateContext) {
        self.notifier.get_or_insert_with(|| cx.notifier());
    }
    /// The drag, if the pointer is somewhere else than it was: a move, or a
    /// release that no move came before.
    fn moved(&mut self, at: Point) -> Option<(usize, Edit, [f32; 2])> {
        let drag = self.current.as_mut().filter(|drag| drag.at != at)?;
        drag.at = at;
        Some((drag.handle, drag.step.clone(), drag.grab))
    }
    /// Keeps the drag's changes as one step.
    fn finish(&mut self, cx: &EventContext, editor: &Editor) -> Result<bool, RuntimeError> {
        let Some(drag) = self.current.take() else {
            return Ok(false);
        };
        cx.release_pointer();
        editor.desk().finish(&drag.step)?;
        Ok(true)
    }
    /// Escape takes the drag back; every other key waits for it to end.
    fn key(
        &mut self,
        cx: &EventContext,
        editor: &Editor,
        control: KeyCode,
    ) -> Result<bool, RuntimeError> {
        let Some(drag) = &self.current else {
            return Ok(false);
        };
        if control == KeyCode::Escape {
            let (step, stop) = (drag.step.clone(), drag.stop);
            self.current = None;
            cx.release_pointer();
            editor.abandon(&step, stop)?;
        }
        Ok(true)
    }
    /// Takes the drag back when focus, visibility or the component goes away.
    fn cancel(&mut self, cx: &EventContext, editor: &Editor) {
        self.held.clear();
        if let Some(drag) = self.current.take()
            && let Err(error) = editor.abandon(&drag.step, drag.stop)
        {
            self.failed = Some(error);
            if let Some(notifier) = &self.notifier {
                notifier.request();
            }
        }
        cx.invalidate(Invalidation::Paint);
    }
    fn report(&mut self) -> Result<(), RuntimeError> {
        self.failed.take().map_or(Ok(()), Err)
    }
}

fn handle_dot(
    p: &mut Painter,
    center: [f32; 2],
    fill: Color,
    active: bool,
) -> Result<(), DrawError> {
    let disk = |radius: f32| {
        Rect::new(
            center[0] - radius,
            center[1] - radius,
            2. * radius,
            2. * radius,
        )
    };
    let dark = Color::from_srgb8(0, 0, 0, 255);
    let edge = if active {
        p.color(ColorRole::Primary)
    } else {
        dark
    };
    let width = if active { 3. } else { 1. };
    p.fill_shape(disk(8. + width)?, round(8. + width)?, edge)?;
    p.fill_shape(disk(8.)?, round(8.)?, Color::WHITE)?;
    p.fill_shape(disk(5.5)?, round(5.5)?, fill)
}

/// The fill at a comfortable size, with handles that aim a linear ramp or
/// place and size a radial one.
pub(super) struct PaintCanvas {
    editor: Editor,
    shown: Option<Shown>,
    drag: Dragging,
    active: usize,
    focused: bool,
}
impl PaintCanvas {
    const MARGIN: f32 = 14.;
    const HEIGHT: f32 = 112.;
    pub(super) fn new(editor: &Editor) -> Self {
        Self {
            editor: editor.clone(),
            shown: None,
            drag: Dragging::default(),
            active: 0,
            focused: false,
        }
    }
    fn extent(size: Size) -> [f32; 2] {
        [size.width(), size.height()].map(|v| (v - 2. * Self::MARGIN).max(1.))
    }
    /// Handle positions within the fill, with their source colors.
    fn handles(recipe: &Recipe, size: [f32; 2]) -> Vec<([f32; 2], ThemeSource)> {
        let first = recipe.first();
        let last = recipe.stops.last().map_or(first, |stop| stop.1);
        match recipe.shape {
            Shape::Solid => Vec::new(),
            Shape::Linear { from, to } => {
                let mut handles = vec![(from.within(size), first), (to.within(size), last)];
                if let Some((center, _)) = recipe.shape.fixed() {
                    handles.push((center.within(size), ThemeSource::BASE));
                }
                handles
            }
            Shape::Radial { center, radii, .. } => {
                let [x, y] = center.within(size);
                let [rx, ry] = radii.within(size);
                vec![([x, y], first), ([x + rx, y], last), ([x, y + ry], last)]
            }
        }
    }
    /// Where a handle is drawn: one that lies outside waits at the edge.
    fn pinned(position: [f32; 2], size: [f32; 2]) -> [f32; 2] {
        let slack = Self::MARGIN - 5.;
        [0, 1].map(|axis| position[axis].clamp(-slack, size[axis] + slack))
    }
    fn move_handle(shape: Shape, handle: usize, to: [f32; 2], size: [f32; 2]) -> Shape {
        // The exact values reach this far too.
        let at = [0, 1].map(|axis| to[axis].clamp(-size[axis], 2. * size[axis]));
        if let Some((center, half)) = shape.fixed() {
            let [x, y] = center.within(size);
            return match handle {
                2 => Shape::from_fixed(center.moved_to(at, size), half),
                _ => {
                    let toward = [to[0] - x, to[1] - y];
                    let half = if handle == 0 {
                        toward.map(|v| -v)
                    } else {
                        toward
                    };
                    let length = 2. * half[0].hypot(half[1]);
                    if length < 1. {
                        shape
                    } else {
                        // As far as the exact length goes.
                        let scale = (Shape::LONGEST / length).min(1.);
                        Shape::from_fixed(center, half.map(|v| v * scale))
                    }
                }
            };
        }
        match (shape, handle) {
            (Shape::Linear { from, to }, 0) => Shape::Linear {
                from: from.moved_to(at, size),
                to,
            },
            (Shape::Linear { from, to }, _) => Shape::Linear {
                from,
                to: to.moved_to(at, size),
            },
            (
                Shape::Radial {
                    center,
                    radii,
                    inner,
                },
                handle,
            ) => {
                let [x, y] = center.within(size);
                let mut radii = radii;
                match handle {
                    0 => {
                        return Shape::Radial {
                            center: center.moved_to(at, size),
                            radii,
                            inner,
                        };
                    }
                    1 => radii = resize(radii, 0, (to[0] - x).abs(), size),
                    _ => radii = resize(radii, 1, (to[1] - y).abs(), size),
                }
                Shape::Radial {
                    center,
                    radii,
                    inner,
                }
            }
            (Shape::Solid, _) => shape,
        }
    }
    fn nearest(&self, at: [f32; 2], size: [f32; 2]) -> Option<(usize, [f32; 2])> {
        let shown = self.shown.as_ref().filter(|shown| shown.editable)?;
        // A handle is found where it is drawn and dragged from where it is.
        let distance = |position| {
            let [x, y] = Self::pinned(position, size);
            (x - at[0]).hypot(y - at[1])
        };
        Self::handles(&shown.recipe, size)
            .into_iter()
            .map(|(position, _)| position)
            .enumerate()
            .min_by(|(_, a), (_, b)| distance(*a).total_cmp(&distance(*b)))
            .filter(|(_, position)| distance(*position) <= 18.)
    }
    fn apply(
        &self,
        cx: &mut EventContext,
        step: Edit,
        handle: usize,
        to: [f32; 2],
        size: [f32; 2],
    ) -> Result<(), RuntimeError> {
        self.editor.change(cx, step, |recipe| {
            recipe.shape = Self::move_handle(recipe.shape, handle, to, size);
        })
    }
}
fn resize(radii: Place, axis: usize, length: f32, size: [f32; 2]) -> Place {
    let mut to = radii.within(size);
    to[axis] = length.max(radii.offset[axis]);
    let mut next = radii.moved_to(to, size);
    next.fraction[axis] = next.fraction[axis].clamp(0.01, 3.);
    next.fraction[1 - axis] = radii.fraction[1 - axis];
    next
}
impl Component for PaintCanvas {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.drag.update(cx);
        let shown = Shown::read(&self.editor, cx)?;
        let count = Self::handles(&shown.recipe, [1., 1.]).len();
        self.active = self.active.min(count.saturating_sub(1));
        self.focused = cx.focused();
        self.shown = Some(shown);
        Ok(())
    }
    fn focusable(&self) -> bool {
        self.shown
            .as_ref()
            .is_some_and(|shown| shown.editable && shown.recipe.is_ramp())
    }
    fn measure(&self, _: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(space.width().unwrap_or(420.), Self::HEIGHT)?)
    }
    fn size_limits(&self) -> SizeLimits {
        SizeLimits::at_least(Size::from([160, 112]))
    }
    fn cursor(&self, _: Point) -> Option<CursorIcon> {
        self.drag.current.is_some().then_some(CursorIcon::Grabbing)
    }
    fn inspect(&self) -> ComponentDetails {
        let Some(shown) = &self.shown else {
            return ComponentDetails::default();
        };
        let kind = match shown.recipe.shape {
            Shape::Solid => "Solid",
            Shape::Linear { .. } => "Linear gradient",
            Shape::Radial { .. } => "Radial gradient",
        };
        let colors: Vec<_> = shown
            .recipe
            .stops
            .iter()
            .map(|&(at, source)| format!("{} at {:.0}%", shown.color(source).to_hex(), at * 100.))
            .collect();
        ComponentDetails {
            semantics: Some(
                Semantics::new(SemanticRole::Image)
                    .name(format!("{kind}: {}", colors.join(", ")))
                    .description("Drag the handles, or press Space to choose one and the arrow keys to move it."),
            ),
            ..ComponentDetails::default()
        }
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        let (Some(point), Some(size)) = (cx.to_local(event.position()), cx.size()) else {
            return Ok(InputOutcome::Ignored);
        };
        let size = Self::extent(size);
        let at = [point.x() - Self::MARGIN, point.y() - Self::MARGIN];
        match event.kind() {
            PointerKind::Press(PointerButton::Primary)
                if self.drag.current.is_none() && cx.pointer_inside() =>
            {
                let Some((handle, position)) = self.nearest(at, size) else {
                    return Ok(InputOutcome::Ignored);
                };
                cx.capture_pointer()?;
                cx.request_focus();
                self.active = handle;
                self.drag.current = Some(Drag {
                    handle,
                    step: self.editor.desk().gesture(),
                    grab: [position[0] - at[0], position[1] - at[1]],
                    stop: self.editor.stop().get()?,
                    at: point,
                });
            }
            PointerKind::Move | PointerKind::Release(PointerButton::Primary)
                if self.drag.current.is_some() =>
            {
                if let Some((handle, step, grab)) = self.drag.moved(point) {
                    let to = [at[0] + grab[0], at[1] + grab[1]];
                    self.apply(cx, step, handle, to, size)?;
                }
                if event.kind() != PointerKind::Move {
                    self.drag.finish(cx, &self.editor)?;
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
        event: KeyEvent,
        keyboard: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        let admitted = self.drag.admits(event, keyboard);
        if event.transition == KeyTransition::Released {
            return Ok(InputOutcome::Ignored);
        }
        let control = keyboard.control_key(event);
        if self.drag.key(cx, &self.editor, control)? {
            return Ok(InputOutcome::Handled);
        }
        if !admitted {
            return Ok(InputOutcome::Ignored);
        }
        let Some(size) = cx.size().map(Self::extent) else {
            return Ok(InputOutcome::Ignored);
        };
        let Some(shown) = self.shown.clone().filter(|shown| shown.editable) else {
            return Ok(InputOutcome::Ignored);
        };
        let handles = Self::handles(&shown.recipe, size);
        if handles.is_empty() {
            return Ok(InputOutcome::Ignored);
        }
        let far = if keyboard.modifiers().shift { 10. } else { 1. };
        let by = match control {
            KeyCode::ArrowLeft => [-far, 0.],
            KeyCode::ArrowRight => [far, 0.],
            KeyCode::ArrowUp => [0., -far],
            KeyCode::ArrowDown => [0., far],
            KeyCode::Space => {
                self.active = (self.active + 1) % handles.len();
                cx.invalidate(Invalidation::Paint);
                return Ok(InputOutcome::Handled);
            }
            _ => return Ok(InputOutcome::Ignored),
        };
        let from = handles[self.active.min(handles.len() - 1)].0;
        let to = [0, 1].map(|axis| from[axis] + by[axis] * size[axis] / 100.);
        let step = self.editor.step(&format!("handle {}", self.active));
        self.apply(cx, step, self.active, to, size)?;
        Ok(InputOutcome::Handled)
    }
    fn cancel_input(&mut self, cx: &mut EventContext) {
        self.drag.cancel(cx, &self.editor);
    }
    fn deliver_notifications(&mut self, _: &mut EventContext) -> Result<(), RuntimeError> {
        self.drag.report()
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let size = p.size();
        let Some(shown) = &self.shown else {
            return Ok(());
        };
        let extent = Self::extent(size);
        let fill = Rect::new(Self::MARGIN, Self::MARGIN, extent[0], extent[1])?;
        let radius = p.metric(MetricRole::CornerRadius);
        if let Some(paint) =
            shown
                .recipe
                .paint()?
                .resolve(shown.target.sample(), &shown.palette, fill)
        {
            p.fill_shape(fill, round(radius)?, paint)?;
        }
        ring(p, fill, 1., radius, ColorRole::Outline)?;
        if self.focused {
            ring(
                p,
                Rect::from_size(size).inset(2.into()),
                2.,
                radius,
                ColorRole::FocusRing,
            )?;
        }
        if !shown.editable {
            return Ok(());
        }
        let handles = Self::handles(&shown.recipe, extent);
        let place = |[x, y]: [f32; 2]| [x + Self::MARGIN, y + Self::MARGIN];
        p.with_clip(Rect::from_size(size), |p| {
            if let [(first, _), rest @ ..] = &handles[..] {
                let from = place(Self::pinned(*first, extent));
                let spokes = match shown.recipe.shape {
                    Shape::Radial { .. } => rest,
                    _ => &rest[..rest.len().min(1)],
                };
                for (to, _) in spokes {
                    let to = place(Self::pinned(*to, extent));
                    if (to[0] - from[0]).hypot(to[1] - from[1]) < 1. {
                        continue;
                    }
                    let line = [Point::new(from[0], from[1])?, Point::new(to[0], to[1])?];
                    for (width, color) in [
                        (4., Color::from_srgb8(0, 0, 0, 150)),
                        (2., Color::from_srgb8(255, 255, 255, 230)),
                    ] {
                        p.stroke_polyline(&line, StrokeStyle::new(Length::new(width)?), color)?;
                    }
                }
            }
            for (index, (position, source)) in handles.iter().enumerate().rev() {
                let active = index == self.active && (self.focused || self.drag.current.is_some());
                let position = place(Self::pinned(*position, extent));
                handle_dot(p, position, shown.color(*source), active)?;
            }
            Ok(())
        })
    }
}

/// The ramp's colors with one draggable handle per stop.
pub(super) struct ColorBar {
    editor: Editor,
    shown: Option<Shown>,
    drag: Dragging,
    focused: bool,
}
impl ColorBar {
    const MARGIN: f32 = 12.;
    const TRACK: f32 = 26.;
    const HEIGHT: f32 = 56.;
    pub(super) fn new(editor: &Editor) -> Self {
        Self {
            editor: editor.clone(),
            shown: None,
            drag: Dragging::default(),
            focused: false,
        }
    }
    fn width(size: Size) -> f32 {
        (size.width() - 2. * Self::MARGIN).max(1.)
    }
}
impl Component for ColorBar {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.drag.update(cx);
        self.shown = Some(Shown::read(&self.editor, cx)?);
        self.focused = cx.focused();
        Ok(())
    }
    fn focusable(&self) -> bool {
        self.shown.as_ref().is_some_and(|shown| shown.editable)
    }
    fn measure(&self, _: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(space.width().unwrap_or(420.), Self::HEIGHT)?)
    }
    fn size_limits(&self) -> SizeLimits {
        SizeLimits::at_least(Size::from([160, 56]))
    }
    fn cursor(&self, _: Point) -> Option<CursorIcon> {
        self.drag.current.is_some().then_some(CursorIcon::Grabbing)
    }
    fn inspect(&self) -> ComponentDetails {
        let Some(shown) = &self.shown else {
            return ComponentDetails::default();
        };
        let Some((at, source)) = shown.recipe.stops.get(shown.stop) else {
            return ComponentDetails::default();
        };
        ComponentDetails {
            semantics: Some(
                Semantics::new(SemanticRole::Slider)
                    .name(format!(
                        "Color {} of {}",
                        shown.stop + 1,
                        shown.recipe.stops.len()
                    ))
                    .description("Arrow keys move the color, Up and Down choose another, Enter adds one and Delete removes it.")
                    .value(SemanticValue::Text(format!(
                        "{} at {:.0}%",
                        shown.color(*source).to_hex(),
                        at * 100.
                    ))),
            ),
            ..ComponentDetails::default()
        }
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        let (Some(point), Some(size)) = (cx.to_local(event.position()), cx.size()) else {
            return Ok(InputOutcome::Ignored);
        };
        let Some(shown) = self.shown.clone().filter(|shown| shown.editable) else {
            return Ok(InputOutcome::Ignored);
        };
        let width = Self::width(size);
        let at = (point.x() - Self::MARGIN) / width;
        match event.kind() {
            PointerKind::Press(PointerButton::Primary)
                if self.drag.current.is_none() && cx.pointer_inside() =>
            {
                cx.capture_pointer()?;
                cx.request_focus();
                let step = self.editor.desk().gesture();
                // The chosen handle wins where several share a place.
                let hit = shown
                    .recipe
                    .stops
                    .iter()
                    .enumerate()
                    .map(|(index, stop)| (index, ((stop.0 - at) * width).abs()))
                    .filter(|(_, distance)| *distance <= 9.)
                    .min_by(|a, b| {
                        a.1.total_cmp(&b.1)
                            .then((a.0 != shown.stop).cmp(&(b.0 != shown.stop)))
                    });
                let (grab, stop) = match hit {
                    Some((index, _)) => {
                        self.editor.choose_stop(index)?;
                        ((shown.recipe.stops[index].0 - at) * width, index)
                    }
                    None => {
                        if !self.editor.add_stop(cx, step.clone(), at)? {
                            cx.release_pointer();
                            return Ok(InputOutcome::Handled);
                        }
                        (0., shown.stop)
                    }
                };
                self.drag.current = Some(Drag {
                    handle: 0,
                    step,
                    grab: [grab, 0.],
                    stop,
                    at: point,
                });
            }
            PointerKind::Move | PointerKind::Release(PointerButton::Primary)
                if self.drag.current.is_some() =>
            {
                if let Some((_, step, grab)) = self.drag.moved(point) {
                    self.editor.move_stop(cx, step, at + grab[0] / width)?;
                }
                if event.kind() != PointerKind::Move {
                    self.drag.finish(cx, &self.editor)?;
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
        event: KeyEvent,
        keyboard: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        let admitted = self.drag.admits(event, keyboard);
        if event.transition == KeyTransition::Released {
            return Ok(InputOutcome::Ignored);
        }
        let control = keyboard.control_key(event);
        if self.drag.key(cx, &self.editor, control)? {
            return Ok(InputOutcome::Handled);
        }
        if !admitted {
            return Ok(InputOutcome::Ignored);
        }
        let Some(shown) = self.shown.clone().filter(|shown| shown.editable) else {
            return Ok(InputOutcome::Ignored);
        };
        let count = shown.recipe.stops.len();
        let Some(&(at, _)) = shown.recipe.stops.get(shown.stop) else {
            return Ok(InputOutcome::Ignored);
        };
        let far = if keyboard.modifiers().shift {
            0.1
        } else {
            0.01
        };
        match control {
            KeyCode::ArrowLeft | KeyCode::ArrowRight => {
                let by = if control == KeyCode::ArrowLeft {
                    -far
                } else {
                    far
                };
                let step = self.editor.step("stop");
                self.editor.move_stop(cx, step, at + by)?;
            }
            KeyCode::ArrowUp => self.editor.choose_stop((shown.stop + count - 1) % count)?,
            KeyCode::ArrowDown => self.editor.choose_stop((shown.stop + 1) % count)?,
            // Only the press itself, so that a held key changes one color.
            KeyCode::Enter | KeyCode::Delete | KeyCode::Backspace
                if event.transition == KeyTransition::Repeated => {}
            KeyCode::Enter => {
                let _added = self.editor.add_after(cx)?;
            }
            KeyCode::Delete | KeyCode::Backspace => self.editor.remove_stop(cx)?,
            _ => return Ok(InputOutcome::Ignored),
        }
        Ok(InputOutcome::Handled)
    }
    fn cancel_input(&mut self, cx: &mut EventContext) {
        self.drag.cancel(cx, &self.editor);
    }
    fn deliver_notifications(&mut self, _: &mut EventContext) -> Result<(), RuntimeError> {
        self.drag.report()
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let size = p.size();
        let Some(shown) = &self.shown else {
            return Ok(());
        };
        let width = Self::width(size);
        let track = Rect::new(Self::MARGIN, 4., width, Self::TRACK)?;
        if let Some(paint) =
            shown
                .recipe
                .bar()?
                .resolve(shown.target.sample(), &shown.palette, track)
        {
            p.fill_shape(track, round(TILE_RADIUS)?, paint)?;
        }
        ring(p, track, 1., TILE_RADIUS, ColorRole::Outline)?;
        if self.focused {
            ring(
                p,
                Rect::from_size(size).inset(1.into()),
                2.,
                TILE_RADIUS,
                ColorRole::FocusRing,
            )?;
        }
        let order = (0..shown.recipe.stops.len())
            .filter(|index| *index != shown.stop)
            .chain([shown.stop]);
        for index in order {
            let Some(&(at, source)) = shown.recipe.stops.get(index) else {
                continue;
            };
            let x = Self::MARGIN + at * width;
            let chosen = index == shown.stop;
            let edge = p.color(if chosen {
                ColorRole::Primary
            } else {
                ColorRole::OnSurface
            });
            let half = if chosen { 9. } else { 7. };
            let top = 4. + Self::TRACK;
            p.fill_triangle(
                [
                    Point::new(x, top - 7.)?,
                    Point::new(x + half - 2., top + 3.)?,
                    Point::new(x - half + 2., top + 3.)?,
                ],
                edge,
            )?;
            let swatch = Rect::new(x - half, top + 2., 2. * half, 2. * half)?;
            p.fill_shape(swatch, round(3.)?, edge)?;
            let border = if chosen { 3. } else { 2. };
            let color = shown.color(source);
            let backdrop = OpaqueColor::try_from(p.color(ColorRole::Surface)).ok();
            let color = match backdrop {
                Some(backdrop) => color.over(backdrop).into(),
                None => color,
            };
            p.fill_shape(swatch.inset(Length::new(border)?), round(2.)?, color)?;
        }
        Ok(())
    }
}

/// The surface's own color from darker to lighter, with the chosen amount.
pub(super) struct ToneSlider {
    editor: Editor,
    shown: Option<Shown>,
    tone: f32,
    drag: Dragging,
    focused: bool,
}
impl ToneSlider {
    /// The ends of the track. Larger amounts are typed in the number beside it.
    const LIMIT: f32 = 0.3;
    const MARGIN: f32 = 10.;
    pub(super) fn new(editor: &Editor) -> Self {
        Self {
            editor: editor.clone(),
            shown: None,
            tone: 0.,
            drag: Dragging::default(),
            focused: false,
        }
    }
    fn set(&self, cx: &mut EventContext, step: Edit, x: f32) -> Result<(), RuntimeError> {
        let Some(size) = cx.size() else {
            return Ok(());
        };
        let at = (x - Self::MARGIN) / (size.width() - 2. * Self::MARGIN).max(1.);
        let tone = (at.clamp(0., 1.) * 2. - 1.) * Self::LIMIT;
        // The middle holds the pointer, so the unchanged color is easy to hit.
        let tone = if tone.abs() < 0.012 { 0. } else { tone };
        self.editor.set_tone(cx, step, tone)
    }
}
impl Component for ToneSlider {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        self.drag.update(cx);
        self.shown = Some(Shown::read(&self.editor, cx)?);
        self.tone = cx.read_paint(&self.editor.tone())?;
        self.focused = cx.focused();
        Ok(())
    }
    fn focusable(&self) -> bool {
        true
    }
    fn measure(&self, _: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(space.width().unwrap_or(240.).min(240.), 32.)?)
    }
    fn size_limits(&self) -> SizeLimits {
        SizeLimits::at_least(Size::from([120, 32]))
    }
    fn inspect(&self) -> ComponentDetails {
        ComponentDetails {
            semantics: Some(
                Semantics::new(SemanticRole::Slider)
                    .name("Lightness")
                    .description("Darker to the left and lighter to the right. Backspace returns to the unchanged color.")
                    .value(SemanticValue::Text(format!("{:+.0}%", self.tone * 100.))),
            ),
            ..ComponentDetails::default()
        }
    }
    fn pointer_input(
        &mut self,
        cx: &mut EventContext,
        event: PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        let Some(point) = cx.to_local(event.position()) else {
            return Ok(InputOutcome::Ignored);
        };
        match event.kind() {
            PointerKind::Press(PointerButton::Primary)
                if self.drag.current.is_none() && cx.pointer_inside() =>
            {
                cx.capture_pointer()?;
                cx.request_focus();
                let step = self.editor.desk().gesture();
                self.drag.current = Some(Drag {
                    handle: 0,
                    step: step.clone(),
                    grab: [0., 0.],
                    stop: self.editor.stop().get()?,
                    at: point,
                });
                self.set(cx, step, point.x())?;
            }
            PointerKind::Move | PointerKind::Release(PointerButton::Primary)
                if self.drag.current.is_some() =>
            {
                if let Some((_, step, _)) = self.drag.moved(point) {
                    self.set(cx, step, point.x())?;
                }
                if event.kind() != PointerKind::Move {
                    self.drag.finish(cx, &self.editor)?;
                }
            }
            _ => return Ok(InputOutcome::Ignored),
        }
        Ok(InputOutcome::Handled)
    }
    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        event: KeyEvent,
        keyboard: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        let admitted = self.drag.admits(event, keyboard);
        if event.transition == KeyTransition::Released {
            return Ok(InputOutcome::Ignored);
        }
        let control = keyboard.control_key(event);
        if self.drag.key(cx, &self.editor, control)? {
            return Ok(InputOutcome::Handled);
        }
        if !admitted {
            return Ok(InputOutcome::Ignored);
        }
        let far = if keyboard.modifiers().shift {
            0.1
        } else {
            0.01
        };
        let tone = match control {
            KeyCode::ArrowLeft | KeyCode::ArrowDown => self.tone - far,
            KeyCode::ArrowRight | KeyCode::ArrowUp => self.tone + far,
            KeyCode::Backspace => 0.,
            _ => return Ok(InputOutcome::Ignored),
        };
        let step = self.editor.step("tone");
        self.editor.set_tone(cx, step, tone)?;
        Ok(InputOutcome::Handled)
    }
    fn cancel_input(&mut self, cx: &mut EventContext) {
        self.drag.cancel(cx, &self.editor);
    }
    fn deliver_notifications(&mut self, _: &mut EventContext) -> Result<(), RuntimeError> {
        self.drag.report()
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let size = p.size();
        let Some(shown) = &self.shown else {
            return Ok(());
        };
        let width = (size.width() - 2. * Self::MARGIN).max(1.);
        let track = Rect::new(Self::MARGIN, 8., width, 16.)?;
        let stops = [-1.0_f32, -0.5, 0., 0.5, 1.].map(|at| {
            let tone = ThemeSource::base_tone(at * Self::LIMIT).unwrap_or(ThemeSource::BASE);
            ((at + 1.) / 2., tone)
        });
        let recipe = Recipe::new(Shape::across(1., 0.), stops);
        if let Some(paint) = recipe
            .paint()?
            .resolve(shown.target.sample(), &shown.palette, track)
        {
            p.fill_shape(track, round(TILE_RADIUS)?, paint)?;
        }
        ring(p, track, 1., TILE_RADIUS, ColorRole::Outline)?;
        let middle = p.color(ColorRole::OnSurface);
        p.fill_rect(Rect::new(size.width() / 2. - 0.5, 4., 1., 24.)?, middle);
        let at = ((self.tone / Self::LIMIT).clamp(-1., 1.) + 1.) / 2.;
        let tone = ThemeSource::base_tone(self.tone.clamp(-1., 1.)).unwrap_or(ThemeSource::BASE);
        handle_dot(
            p,
            [Self::MARGIN + at * width, 16.],
            shown.color(tone),
            self.focused || self.drag.current.is_some(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_handle_moves_a_fixed_ramp_no_further_than_its_exact_length_goes() {
        let size = [300., 120.];
        for shape in [
            Shape::from_fixed(Place::at(0.5, 0.5), [2048., 0.]),
            Shape::from_fixed(Place::at(0.5, 0.5), [40., 30.]),
        ] {
            for handle in [0, 1] {
                for to in [[9000., 60.], [-9000., -9000.], [200., 70.]] {
                    let moved = PaintCanvas::move_handle(shape, handle, to, size);
                    let (_, [x, y]) = moved.fixed().unwrap();
                    assert!(2. * x.hypot(y) <= Shape::LONGEST + 0.01, "{moved:?}");
                }
            }
        }
        let near = PaintCanvas::move_handle(
            Shape::from_fixed(Place::at(0.5, 0.5), [40., 0.]),
            1,
            [200., 60.],
            size,
        );
        assert_eq!(near.fixed().unwrap().1, [50., 0.]);
    }
}
