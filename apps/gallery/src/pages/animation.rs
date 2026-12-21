//! Interactive Amiga-inspired effects. Only the preview follows the frame clock.
use crate::gallery::{label, page, section};
use pert_ui::{MotionPreference, TextSource, component::*, prelude::*};
use std::{collections::HashMap, f32::consts::TAU, rc::Rc, time::Duration};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Effect {
    Plasma,
    Tunnel,
    Wave,
    Wireframe,
    Rubber,
    Sine,
    Spiral,
    Stars,
    Landscape,
}

impl Effect {
    fn title(self) -> &'static str {
        match self {
            Self::Plasma => "Plasma",
            Self::Tunnel => "Tunnel",
            Self::Wave => "Waveform",
            Self::Wireframe => "Wireframe",
            Self::Rubber => "Rubber vectors",
            Self::Sine => "Sine scroll",
            Self::Spiral => "Ribbon scroll",
            Self::Stars => "Starfield",
            Self::Landscape => "Dot landscape",
        }
    }

    fn keys(self) -> &'static str {
        match self {
            Self::Plasma => {
                "Arrows tune frequency and depth   ·   Shift speeds up   ·   Space changes palette"
            }
            Self::Tunnel => {
                "Arrows steer and accelerate   ·   Shift boosts   ·   Hold Space to warp"
            }
            Self::Wave => {
                "Left/right adjust speed   ·   Up/down adjust amplitude   ·   Space changes palette"
            }
            Self::Wireframe | Self::Rubber => {
                "Arrows rotate   ·   Shift + arrows roll and zoom   ·   Space changes shape"
            }
            Self::Sine | Self::Spiral => {
                "Arrows change speed and height   ·   Shift + arrows adjust wavelength and size   ·   Space changes palette"
            }
            Self::Stars => "Arrows steer   ·   Shift boosts   ·   Hold Space to warp",
            Self::Landscape => {
                "Arrows turn and tilt   ·   Shift raises waves   ·   Space sends a ripple"
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Playback {
    effect: Effect,
    paused: bool,
    enlarged: bool,
    reset: u64,
}

pub(crate) fn pixels(ui: &Runtime) -> Result<Element, RuntimeError> {
    Ok(page([section(
        "amiga",
        "Amiga pixels",
        player(ui, Effect::Plasma, Effect::Tunnel)?,
    )]))
}

pub(crate) fn vectors(ui: &Runtime) -> Result<Element, RuntimeError> {
    Ok(page([section(
        "amiga",
        "Neon vectors",
        player(ui, Effect::Wireframe, Effect::Rubber)?,
    )]))
}

pub(crate) fn scrollers(ui: &Runtime) -> Result<Element, RuntimeError> {
    Ok(page([section(
        "amiga",
        "Copper bars & chrome type",
        player(ui, Effect::Sine, Effect::Spiral)?,
    )]))
}

pub(crate) fn particles(ui: &Runtime) -> Result<Element, RuntimeError> {
    Ok(page([section(
        "amiga",
        "Points in space",
        player(ui, Effect::Stars, Effect::Landscape)?,
    )]))
}

fn player(ui: &Runtime, first: Effect, second: Effect) -> Result<Vec<Element>, RuntimeError> {
    // Keep the existing 1 and 2 shortcuts for the two mesh demos.
    let waves = first == Effect::Wireframe;
    let playback = ui.signal(Playback {
        effect: if waves { Effect::Wave } else { first },
        paused: true,
        enlarged: false,
        reset: 0,
    });
    let motion = ui.ui_settings().motion_binding()?;
    let greeting = ui.signal(
        "AMIGA FOREVER!   *   GREETINGS TO 4MAT, JOGEIR LILJEDAHL AND THE C64 SCENE   *   "
            .to_owned(),
    );
    let action = |key: &'static str, caption: TextSource, change: fn(&mut Playback)| {
        let target = playback.clone();
        Button::new(caption, move |_| target.update(change)).key(key)
    };
    let select = |key: &'static str, number: u8, effect: Effect| {
        let target = playback.clone();
        Button::new(format!("{number}  {}", effect.title()), move |_| {
            target.update(|s| s.effect = effect)
        })
        .key(key)
    };
    let mut effects = vec![select("first", 1, first), select("second", 2, second)];
    if waves {
        effects.push(select("wave", 3, Effect::Wave));
    }
    let controls = Wrap::new(
        effects.into_iter().chain([
            action(
                "pause",
                playback
                    .read_only()
                    .map(|s| {
                        if s.paused {
                            "Play".to_owned()
                        } else {
                            "Pause".to_owned()
                        }
                    })?
                    .into(),
                |s| s.paused = !s.paused,
            ),
            action("reset", "Reset".into(), |s| {
                s.reset = s.reset.wrapping_add(1)
            }),
            action(
                "enlarge",
                playback
                    .read_only()
                    .map(|s| {
                        if s.enlarged {
                            "Shrink".to_owned()
                        } else {
                            "Enlarge".to_owned()
                        }
                    })?
                    .into(),
                |s| s.enlarged = !s.enlarged,
            ),
        ]),
    )
    .key("transport");
    let hint = ReadSignal::combine((&playback, &motion), |(s, m)| {
        let mode = if *m == MotionPreference::Reduced {
            "Still (reduced motion)"
        } else if s.paused {
            "Paused"
        } else {
            "Playing"
        };
        format!("{mode}   /   {}     {}", s.effect.title(), s.effect.keys())
    })?;
    let preview = Screen {
        current: playback.get()?,
        playback,
        motion,
        first,
        second,
        greeting: greeting
            .read_only()
            .map(|text| Rc::new(text.chars().map(glyph).collect()))?,
        message: Rc::default(),
        scene: Scene::default(),
        last: None,
        held: HashMap::new(),
        drag: None,
        focused: false,
    };
    let mut items = vec![
        controls,
        Element::new("amiga-screen", preview).with_label("Animation preview"),
        label("instructions", hint),
    ];
    if first == Effect::Sine {
        items.push(
            TextField::new(greeting)
                .key("greeting")
                .with_label("Scroll text"),
        );
        items.push(label(
            "alphabet",
            "Bitmap font: A–Z, 0–9 and common punctuation. Other characters display as ?.",
        ));
    }
    items.push(label(
        "shortcuts",
        "Click to play or drag to steer. With preview focus, P plays or pauses, R resets, F enlarges and Esc shrinks.",
    ));
    if waves {
        items.push(
            Collapsible::new(
                "Waveform drawing code",
                crate::code::CodePanel::new(|| include_str!("wave.rs").to_owned())
                    .key("wave-source"),
            )
            .persist(false)
            .key("wave-code")
            .with_searchable(false),
        );
    }
    Ok(items)
}

struct Screen {
    playback: Signal<Playback>,
    current: Playback,
    motion: ReadSignal<MotionPreference>,
    first: Effect,
    second: Effect,
    greeting: ReadSignal<Rc<Vec<[u8; 5]>>>,
    message: Rc<Vec<[u8; 5]>>,
    scene: Scene,
    last: Option<Duration>,
    // Physical keys own releases. Several can hold the same direction.
    held: HashMap<KeyCode, KeyCode>,
    drag: Option<Point>,
    focused: bool,
}

impl Screen {
    fn release_controls(&mut self) {
        self.held.clear();
        self.drag = None;
    }

    fn down(&self, control: KeyCode) -> bool {
        self.held.values().any(|&key| key == control)
    }

    fn warp(&self) -> bool {
        matches!(self.current.effect, Effect::Stars | Effect::Tunnel) && self.down(KeyCode::Space)
    }

    fn shift(&self) -> bool {
        self.down(KeyCode::ShiftLeft) || self.down(KeyCode::ShiftRight)
    }
    fn steer(&mut self, dt: f32, tap: Option<KeyCode>) {
        use KeyCode::*;
        let down = |code| {
            f32::from(match tap {
                Some(arrow) => arrow == code,
                None => self.down(code),
            })
        };
        self.scene.steer(
            self.current.effect,
            (down(ArrowRight) - down(ArrowLeft)) * dt,
            (down(ArrowUp) - down(ArrowDown)) * dt,
            self.shift(),
        );
    }
}

impl Component for Screen {
    fn focusable(&self) -> bool {
        true
    }
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let state = cx.read(&self.playback.read_only())?;
        if state.effect != self.current.effect || state.reset != self.current.reset {
            self.scene = Scene::default();
            self.last = None;
        }
        self.current = state;
        self.focused = cx.focused();
        if !self.focused {
            self.release_controls();
        }
        if matches!(state.effect, Effect::Sine | Effect::Spiral) {
            self.message = cx.read_paint(&self.greeting)?;
        }
        if cx.read_paint(&self.motion)? == MotionPreference::Reduced || state.paused {
            self.last = None;
        } else {
            let now = cx.now();
            if let Some(last) = self.last.replace(now) {
                // Don't integrate a long hidden interval on reveal.
                let dt = now.saturating_sub(last).as_secs_f32().min(0.1);
                self.steer(dt, None);
                let turbo = self.shift()
                    && matches!(
                        state.effect,
                        Effect::Tunnel | Effect::Stars | Effect::Plasma
                    );
                self.scene.time += dt;
                self.scene.travel += dt
                    * self.scene.speed
                    * if turbo { 2.5 } else { 1. }
                    * if self.warp() { 4. } else { 1. };
            }
            cx.animate()?;
        }
        Ok(())
    }
    fn measure(&self, _: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        let width = space.width().unwrap_or(640.);
        Ok(Size::new(
            width,
            (width * 0.8).min(if self.current.enlarged { 768. } else { 352. }) + 32.,
        )?)
    }
    fn keyboard_event(
        &mut self,
        cx: &mut EventContext,
        event: KeyEvent,
        keyboard: &KeyboardState,
    ) -> Result<InputOutcome, RuntimeError> {
        use KeyCode::*;
        let mods = keyboard.modifiers();
        if matches!(
            event.transition,
            KeyTransition::Released | KeyTransition::UnmatchedRelease
        ) {
            if self.held.remove(&event.code).is_none() {
                return Ok(InputOutcome::Ignored);
            }
        } else if self.held.contains_key(&event.code) {
            return Ok(InputOutcome::Handled);
        } else if event.transition != KeyTransition::Pressed
            || mods.control
            || mods.alt
            || mods.super_key
        {
            return Ok(InputOutcome::Ignored);
        } else {
            let code = keyboard.control_key(event);
            match code {
                Digit1 => self.playback.update(|s| s.effect = self.first)?,
                Digit2 => self.playback.update(|s| s.effect = self.second)?,
                Digit3 if self.first == Effect::Wireframe => {
                    self.playback.update(|s| s.effect = Effect::Wave)?
                }
                KeyP => self.playback.update(|s| s.paused = !s.paused)?,
                KeyR => self
                    .playback
                    .update(|s| s.reset = s.reset.wrapping_add(1))?,
                KeyF => self.playback.update(|s| s.enlarged = !s.enlarged)?,
                Escape if self.current.enlarged => self.playback.update(|s| s.enlarged = false)?,
                Space => match self.current.effect {
                    Effect::Stars | Effect::Tunnel => (),
                    Effect::Landscape => self.scene.ripple = self.scene.time,
                    _ => self.scene.variant = (self.scene.variant + 1) % 3,
                },
                ArrowLeft | ArrowRight | ArrowUp | ArrowDown => {
                    // A tap steps only its own direction, even when paused.
                    // Another physical key holding it adds no second step.
                    if !self.down(code) {
                        self.steer(0.05, Some(code));
                    }
                }
                ShiftLeft | ShiftRight => (),
                _ => return Ok(InputOutcome::Ignored),
            }
            self.held.insert(event.code, code);
        }
        cx.invalidate(Invalidation::Paint);
        Ok(InputOutcome::Handled)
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
            PointerKind::Press(PointerButton::Primary) if cx.pointer_inside() => {
                cx.capture_pointer()?;
                cx.request_focus();
                self.playback.update(|s| s.paused = false)?;
                self.drag = Some(p);
            }
            PointerKind::Move if let Some(old) = self.drag => {
                self.scene.steer(
                    self.current.effect,
                    (p.x() - old.x()) / 180.,
                    (old.y() - p.y()) / 180.,
                    self.shift(),
                );
                self.drag = Some(p);
                cx.invalidate(Invalidation::Paint);
            }
            PointerKind::Release(PointerButton::Primary) if self.drag.take().is_some() => {
                cx.release_pointer()
            }
            _ => return Ok(InputOutcome::Ignored),
        }
        Ok(InputOutcome::Handled)
    }
    fn cancel_input(&mut self, cx: &mut EventContext) {
        self.release_controls();
        self.last = None;
        cx.invalidate(Invalidation::Paint);
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let size = p.size();
        let w = size.width();
        let h = (size.height() - 32.).max(0.);
        let rect = Rect::from_size(size);
        p.fill_rect(rect, Color::from_srgb8(6, 5, 23, 255));
        let effect = self.current.effect;
        if effect == Effect::Wave {
            let size = Size::new(w, h)?;
            p.with_clip(Rect::from_size(size), |p| {
                super::wave::draw(p, size, self.scene.travel, self.scene.y, self.scene.variant)
            })?;
        } else if matches!(effect, Effect::Wireframe | Effect::Rubber) {
            p.with_clip(Rect::new(0., 0., w, h)?, |p| {
                self.scene.vectors(p, w, h, effect == Effect::Rubber)
            })?;
        } else {
            let scale = (w / 320.).min(h / 256.);
            let image = RasterImage::from_srgba8(
                320,
                256,
                self.scene
                    .raster(effect, &self.message, self.shift(), self.warp()),
            )?;
            p.draw_image(
                &image,
                Rect::new(
                    (w - 320. * scale) / 2.,
                    (h - 256. * scale) / 2.,
                    320. * scale,
                    256. * scale,
                )?,
                ImageSampling::Nearest,
            );
        }
        let mut x = 8.;
        use KeyCode::*;
        for (code, caption) in [
            (ArrowLeft, "←"),
            (ArrowUp, "↑"),
            (ArrowDown, "↓"),
            (ArrowRight, "→"),
            (ShiftLeft, "Shift"),
            (Space, "Space"),
        ] {
            let text = p.text(caption, None, TextStyle::Caption)?;
            let width = text.size().width() + 14.;
            if x + width > w {
                break;
            }
            let active = self.down(code) || (code == ShiftLeft && self.shift());
            let ink = if active {
                Color::from_srgb8(255, 60, 142, 255)
            } else {
                Color::from_srgb8(40, 39, 76, 255)
            };
            p.fill_rect(Rect::new(x, h + 4., width, 23.)?, ink);
            text.paint(
                p,
                Point::new(x + 7., h + 15. - text.size().height() / 2.)?,
                Color::WHITE,
            )?;
            x += width + 4.;
        }
        if self.focused {
            p.focus_ring(rect, Shape::rounded(Length::from(2)))?;
        }
        Ok(())
    }
}

struct Scene {
    time: f32,
    travel: f32,
    speed: f32,
    x: f32,
    y: f32,
    roll: f32,
    zoom: f32,
    variant: u8,
    ripple: f32,
}
impl Default for Scene {
    fn default() -> Self {
        Self {
            time: 0.,
            travel: 0.,
            speed: 1.,
            x: 0.,
            y: 0.,
            roll: 0.,
            zoom: 1.,
            variant: 0,
            ripple: -10.,
        }
    }
}
impl Scene {
    fn steer(&mut self, effect: Effect, dx: f32, dy: f32, shift: bool) {
        use Effect::*;
        match effect {
            Wireframe | Rubber | Sine | Spiral if shift => {
                self.roll = (self.roll + dx * 2.).rem_euclid(TAU);
                self.zoom = (self.zoom + dy).clamp(0.5, 2.);
            }
            Wireframe | Rubber => {
                self.x = (self.x + dx * 2.).rem_euclid(TAU);
                self.y = (self.y + dy * 2.).rem_euclid(TAU);
            }
            Wave => {
                self.speed = (self.speed + dx * 2.).clamp(0.1, 4.);
                self.y = (self.y + dy).clamp(-1., 1.);
            }
            Sine | Spiral => {
                self.speed = (self.speed + dx * 2.).clamp(-4., 4.);
                self.y = (self.y + dy).clamp(-1., 1.);
            }
            Tunnel => {
                self.x = (self.x + dx).clamp(-1., 1.);
                self.speed = (self.speed + dy).clamp(0., 4.);
            }
            _ => {
                self.x = (self.x + dx).clamp(-1., 1.);
                self.y = (self.y + dy).clamp(-1., 1.);
            }
        }
    }

    fn vectors(&self, p: &mut Painter, w: f32, h: f32, rubber: bool) -> Result<(), DrawError> {
        let t = self.time;
        let (sy, cy) = (self.x + 0.6 + t * 0.58).sin_cos();
        let (sx, cx) = (self.y + 0.42 + t * 0.4).sin_cos();
        let (sr, cr) = self.roll.sin_cos();
        let sides = match self.variant {
            0 => 4,
            1 => 6,
            _ => 12,
        };
        let rings = if rubber { 28 } else { 10 };
        let mut rails = vec![Vec::new(); sides];
        let stroke = StrokeStyle::new(Length::new((h / 240.).max(1.))?);
        for row in 0..=rings {
            let v = row as f32 / rings as f32;
            let y = 2. * v - 1.;
            let twist = if rubber {
                (y * 2.7 + t * 2.).sin() * 1.25
            } else {
                0.
            };
            let radius = match self.variant {
                0 => 1.15,
                1 => 1. - 0.65 * y.abs(),
                _ => 0.78 + 0.26 * (y * 5.).cos(),
            };
            let mut line = Vec::new();
            for (i, rail) in rails.iter_mut().enumerate() {
                let a = TAU * (i as f32 + 0.5) / sides as f32 + twist;
                let (x, z) = (radius * a.cos(), radius * a.sin());
                let (x, z) = (cy * x - sy * z, sy * x + cy * z);
                let (y, z) = (cx * y - sx * z, sx * y + cx * z);
                let scale = w.min(h) * self.zoom * 1.35 / (4.7 - z);
                let point = Point::new(
                    w / 2. + (x * cr - y * sr) * scale,
                    h / 2. + (y * cr + x * sr) * scale,
                )?;
                rail.push(point);
                line.push(point);
            }
            line.push(line[0]);
            let ink = Color::from_srgb8((50. + 205. * v) as u8, (245. - 190. * v) as u8, 255, 255);
            p.stroke_polyline(&line, stroke, ink)?;
        }
        for rail in rails {
            p.stroke_polyline(&rail, stroke, Color::from_srgb8(255, 215, 172, 255))?;
        }
        Ok(())
    }

    fn raster(&self, effect: Effect, message: &[[u8; 5]], shift: bool, warp: bool) -> Vec<u8> {
        let mut frame = Frame::new();
        let t = self.travel;
        match effect {
            Effect::Plasma | Effect::Tunnel => {
                let palette: [Rgb; 256] =
                    std::array::from_fn(|i| spectrum(i as f32 / 256. + self.variant as f32 / 3.));
                let freq = 0.052 + self.x * 0.032;
                let center = (
                    160. + 85. * self.x + 24. * (t * 0.7).sin(),
                    128. + 24. * t.cos(),
                );
                for y in 0..256 {
                    for x in 0..320 {
                        let dx = x as f32 - center.0;
                        let dy = y as f32 - center.1;
                        let r = (dx * dx + dy * dy).sqrt();
                        let rgb = if effect == Effect::Plasma {
                            let wave = (dx * freq + t).sin()
                                + (dy * 0.057 - t * 1.7).cos()
                                + ((dx + dy) * 0.036 + t * 1.3).sin()
                                + (r * 0.082 - t * 2.).cos();
                            palette[((wave * (40. + 25. * self.y) + t * 55.) as i32 & 255) as usize]
                        } else {
                            let depth = 200. / r.max(1.);
                            let u = dy.atan2(dx) * 16. / TAU + t * 0.65 + depth * 0.17;
                            let v = depth - t * 2.4;
                            let grid = u.rem_euclid(1.).min(v.rem_euclid(1.));
                            let light = if grid < 0.042 {
                                1.
                            } else if (u.floor() + v.floor()).rem_euclid(2.) < 1. {
                                0.59
                            } else {
                                0.29
                            };
                            let c =
                                palette[(((depth * 22. + t * 40. + u * 4.) as i32) & 255) as usize];
                            shade(c, light * (r / 75.).min(1.))
                        };
                        frame.dot(x, y, rgb);
                    }
                }
            }
            Effect::Sine | Effect::Spiral => {
                self.scroll(&mut frame, message, effect == Effect::Spiral)
            }
            Effect::Stars => {
                for i in 0..1500 {
                    let seed = i as f32;
                    let z = (seed * 0.618034 - t * 0.24).rem_euclid(1.) + 0.015;
                    let x = ((seed * 0.41421357).fract() - 0.5) * 230. / z;
                    let y = ((seed * 0.7320508).fract() - 0.5) * 190. / z;
                    let glow = shade(
                        spectrum(seed * 0.023).map(|c| c.saturating_add(95)),
                        1.45 - z,
                    );
                    let len = if warp { 28 } else { 2 };
                    for j in (0..len).rev() {
                        let f = j as f32 / len as f32;
                        frame.dot(
                            (160. + self.x * 135. + x * (1. - f * len as f32 * 0.005)) as i32,
                            (128. - self.y * 110. + y * (1. - f * len as f32 * 0.005)) as i32,
                            shade(glow, 1. - f),
                        );
                    }
                }
            }
            Effect::Landscape => {
                let (s, c) = (self.x * 2. + t * 0.18).sin_cos();
                for row in 0..72 {
                    for col in 0..72 {
                        let (x, z) = (col as f32 - 36., row as f32 - 36.);
                        let r = (x * x + z * z).sqrt();
                        let d = r - (t - self.ripple) * 26.;
                        let wave = (x * 0.22 + t * 2.).sin() + (z * 0.28 + t).cos();
                        let y = wave * if shift { 7. } else { 3. } - 12. * (-d * d / 8.).exp();
                        let (x, z) = (c * x - s * z, s * x + c * z);
                        let scale = 220. / (76. + z);
                        let px = (160. + x * scale) as i32;
                        let py = (80. + (y - z * (0.35 + self.y * 0.32) + 14.) * scale) as i32;
                        let color = spectrum(0.45 + wave * 0.14 + z * 0.006);
                        frame.dot(px, py, color);
                        if scale > 3. {
                            frame.dot(px + 1, py, color);
                            frame.dot(px, py + 1, color);
                        }
                    }
                }
            }
            Effect::Wave | Effect::Wireframe | Effect::Rubber => {
                unreachable!("vectors go directly to Painter")
            }
        }
        frame.0
    }
}

type Rgb = [u8; 3];
fn spectrum(phase: f32) -> Rgb {
    [0., 0.33, 0.67].map(|offset| (143. + 112. * ((phase + offset) * TAU).cos()) as u8)
}
fn shade(rgb: Rgb, light: f32) -> Rgb {
    rgb.map(|c| (c as f32 * light) as u8)
}

struct Frame(Vec<u8>);
impl Frame {
    fn new() -> Self {
        Self([6, 5, 23, 255].repeat(320 * 256))
    }
    fn dot(&mut self, x: i32, y: i32, rgb: Rgb) {
        if (0..320).contains(&x) && (0..256).contains(&y) {
            let offset = (y * 320 + x) as usize * 4;
            self.0[offset..offset + 3].copy_from_slice(&rgb);
        }
    }
}

impl Scene {
    fn scroll(&self, frame: &mut Frame, message: &[[u8; 5]], spiral: bool) {
        let t = self.time;
        let tint = self.variant as f32 / 3.;
        // Each copper bar changes colour by scanline.
        for i in 0..12 {
            let phase = i as f32 * 0.52;
            let y = 128. + (phase + t * 1.7).sin() * 104.;
            for line in -7i32..=7 {
                let light = (1. - (line as f32 / 8.).abs()).powf(1.7);
                let rgb = shade(spectrum(tint + phase * 0.13), light * 0.8);
                for x in 0..320 {
                    frame.dot(x, y as i32 + line, rgb);
                }
            }
        }
        // A bouncing checker sphere behind the type, with a tilted polar axis.
        let cx = 160. + 118. * (t * 1.3).sin();
        let cy = 213. - 168. * (t * 2.4 + 1.5).sin().abs();
        for row in -32..=32 {
            for col in -32..=32 {
                let x = col as f32 / 32.;
                let y = row as f32 / 32.;
                let depth = 1. - x * x - y * y;
                if depth < 0. {
                    continue;
                }
                let z = depth.sqrt();
                let latitude = (0.8 * y - 0.6 * x).asin() * 16. / TAU;
                let longitude = (0.8 * x + 0.6 * y).atan2(z) * 16. / TAU + t * 3.;
                let tile = if (latitude.floor() + longitude.floor()).rem_euclid(2.) < 1. {
                    [252, 249, 255]
                } else {
                    [242, 35, 78]
                };
                let light = (0.32 + 0.74 * z - 0.35 * x - 0.38 * y).max(0.22);
                frame.dot(cx as i32 + col, cy as i32 + row, shade(tile, light));
            }
        }
        let letters = message;
        if letters.is_empty() {
            return;
        }
        let scale = (5. * self.zoom).round() as i32;
        let pitch = 6 * scale;
        let advance = self.travel * 65.;
        let first = (advance / pitch as f32).floor() as i64;
        let amplitude = 1. + self.y;
        let frequency = 1. + 0.65 * self.roll.sin();
        for index in -2..(360 / pitch + 3) {
            let columns =
                letters[(first + i64::from(index)).rem_euclid(letters.len() as i64) as usize];
            let origin = (index * pitch) as f32 - advance.rem_euclid(pitch as f32);
            let phase = origin * frequency * 0.019 + t * 2.;
            let (sin, cos) = (phase.cos() * 0.72 * amplitude).sin_cos();
            for depth in (0..=3).rev() {
                for x in 0..5 * scale {
                    let column = columns[(x / scale) as usize];
                    let px = origin + x as f32;
                    let wave = (px * frequency * 0.025 + t * 2.).sin() * 26. * amplitude;
                    for y in 0..7 * scale {
                        if column & (1 << (y / scale)) == 0 {
                            continue;
                        }
                        let dy = (y - 7 * scale / 2) as f32;
                        let (u, v) = if spiral {
                            let dx = (x - 5 * scale / 2) as f32;
                            (
                                origin + 2.5 * scale as f32 + dx * cos - dy * sin
                                    + phase.cos() * 10. * amplitude,
                                128. + phase.sin() * 48. * amplitude + dx * sin + dy * cos,
                            )
                        } else {
                            (px, 128. + wave + dy)
                        };
                        let f = y as f32 / (7 * scale) as f32;
                        let mut rgb = if f < 0.5 {
                            [80. + 340. * f, 140. + 220. * f, 255.]
                        } else {
                            [255., 80. + 340. * (f - 0.5), 30. + 300. * (f - 0.5)]
                        }
                        .map(|v| v as u8);
                        rgb.rotate_left(self.variant as usize);
                        if depth > 0 {
                            rgb = shade(rgb, 0.12);
                        }
                        let (u, v) = (u.round() as i32 + depth, v.round() as i32 + depth);
                        frame.dot(u, v, rgb);
                        if spiral {
                            frame.dot(u + 1, v, rgb);
                            frame.dot(u, v + 1, rgb);
                        }
                    }
                }
            }
        }
    }
}

// Five columns, low bit at the top. The alphabet is local to this effect.
fn glyph(ch: char) -> [u8; 5] {
    match ch.to_ascii_uppercase() {
        'A' => [126, 9, 9, 9, 126],
        'B' => [127, 73, 73, 73, 54],
        'C' => [62, 65, 65, 65, 34],
        'D' => [127, 65, 65, 34, 28],
        'E' => [127, 73, 73, 73, 65],
        'F' => [127, 9, 9, 9, 1],
        'G' => [62, 65, 73, 73, 58],
        'H' => [127, 8, 8, 8, 127],
        'I' => [65, 65, 127, 65, 65],
        'J' => [32, 64, 65, 63, 1],
        'K' => [127, 8, 20, 34, 65],
        'L' => [127, 64, 64, 64, 64],
        'M' => [127, 2, 12, 2, 127],
        'N' => [127, 4, 8, 16, 127],
        'O' => [62, 65, 65, 65, 62],
        'P' => [127, 9, 9, 9, 6],
        'Q' => [62, 65, 81, 33, 94],
        'R' => [127, 9, 25, 41, 70],
        'S' => [38, 73, 73, 73, 50],
        'T' => [1, 1, 127, 1, 1],
        'U' => [63, 64, 64, 64, 63],
        'V' => [31, 32, 64, 32, 31],
        'W' => [127, 32, 24, 32, 127],
        'X' => [99, 20, 8, 20, 99],
        'Y' => [3, 4, 120, 4, 3],
        'Z' => [97, 81, 73, 69, 67],
        '0' => [62, 81, 73, 69, 62],
        '1' => [64, 66, 127, 64, 64],
        '2' => [98, 81, 73, 73, 70],
        '3' => [34, 65, 73, 73, 54],
        '4' => [24, 20, 18, 127, 16],
        '5' => [39, 69, 69, 69, 57],
        '6' => [62, 73, 73, 73, 50],
        '7' => [1, 113, 9, 5, 3],
        '8' => [54, 73, 73, 73, 54],
        '9' => [38, 73, 73, 73, 62],
        ' ' => [0; 5],
        '-' => [8; 5],
        '*' => [20, 8, 62, 8, 20],
        '!' => [0, 0, 95, 0, 0],
        '.' => [0, 0, 64, 0, 0],
        ',' => [0, 64, 32, 0, 0],
        ':' => [0, 0, 36, 0, 0],
        _ => [2, 1, 89, 9, 6],
    }
}
