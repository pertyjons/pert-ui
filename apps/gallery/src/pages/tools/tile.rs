//! A tile that shows a fill, a color, an icon or a theme and is pressed like a
//! button, and the outlines it shares with the surface editor's components.
use super::paint_model::Target;
use pert_ui::{Paint, PaintRole, Palette, Shape as Corners, ThemePaint, ThemeSource, component::*};

pub(super) const TILE_RADIUS: f32 = 4.;

pub(super) fn round(radius: f32) -> Result<Corners, DrawError> {
    Ok(Corners::rounded(Length::new(radius)?))
}

pub(super) fn ring(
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
    Icon(Icon),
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
