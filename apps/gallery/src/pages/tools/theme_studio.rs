//! Gallery-wide appearance presets and per-mode surface finishes.
use super::desk::ThemeDesk;
use super::paint_model::quick_starts;
use super::paint_widgets::{Face, Tile};
use crate::GalleryError;
use crate::gallery::{intro, panel};
use pert_ui::prelude::*;
use pert_ui::{PaintGroup, Palette, ThemeManager, ThemePaint};

#[derive(Clone, Copy)]
struct Preset {
    mode: ThemeMode,
    background: u32,
    surface: u32,
    control: u32,
    /// Selected rows of a collection that has keyboard focus.
    focused: u32,
    hover: u32,
    foreground: u32,
    accent: u32,
    on_accent: u32,
}

impl Preset {
    fn palette(&self) -> Palette {
        let mut palette = match self.mode {
            ThemeMode::Dark => Palette::dark(),
            ThemeMode::Light => Palette::light(),
        };
        use ColorRole::*;
        for (role, rgb) in [
            (Background, self.background),
            (Surface, self.surface),
            (SurfaceContainer, self.surface),
            (Tab, self.surface),
            (Button, self.control),
            (TabSelected, self.control),
            (Selection, self.control),
            (SelectionFocused, self.focused),
            (SurfaceHover, self.hover),
            (ButtonHover, self.hover),
            (OnSurface, self.foreground),
            (Primary, self.accent),
            (Link, self.accent),
            (FocusRing, self.accent),
            (OnPrimary, self.on_accent),
        ] {
            let [_, r, g, b] = rgb.to_be_bytes();
            palette = palette.with_color(role, Color::from_srgb8(r, g, b, 255));
        }
        palette
    }
}

const FINISHED: [PaintGroup; 2] = [PaintGroup::ControlSurface, PaintGroup::HeaderSurface];

/// A theme on the Presets page: its key, name, mode, palette and the finish
/// its button and title surfaces take, if any.
pub(crate) struct ReadyMade {
    pub(crate) key: &'static str,
    pub(crate) name: &'static str,
    pub(crate) mode: ThemeMode,
    pub(crate) palette: Palette,
    pub(crate) finish: Option<ThemePaint>,
}

impl ReadyMade {
    /// Replaces `theme`'s look in this theme's mode and switches to it.
    #[cfg(any(test, feature = "native"))]
    pub(crate) fn install(&self, theme: &ThemeManager) -> Result<(), RuntimeError> {
        install(theme, self.mode, self.palette, self.finish.as_ref())
    }
}

fn install(
    theme: &ThemeManager,
    mode: ThemeMode,
    palette: Palette,
    finish: Option<&ThemePaint>,
) -> Result<(), RuntimeError> {
    ThemeDesk::restore_mode(theme, mode)?;
    theme.set_palette(mode, palette)?;
    if let Some(paint) = finish {
        for group in FINISHED {
            theme.set_group_paint(mode, group, paint.clone())?;
        }
    }
    theme.set_mode(mode)?;
    Ok(())
}

/// The themes the Presets page offers, in its order.
pub(crate) fn ready_made() -> Result<Vec<ReadyMade>, GalleryError> {
    let mut gloss = None;
    for (key, _, recipe) in quick_starts()? {
        if key == "quick-gloss" {
            gloss = Some(recipe.paint()?);
        }
    }
    let dracula = Preset {
        mode: ThemeMode::Dark,
        background: 0x282a36,
        surface: 0x30323f,
        control: 0x44475a,
        focused: 0x574b8f,
        hover: 0x51556d,
        foreground: 0xf8f8f2,
        accent: 0xbd93f9,
        on_accent: 0x282a36,
    };
    let code = Preset {
        mode: ThemeMode::Light,
        background: 0xffffff,
        surface: 0xf8f8f8,
        control: 0xe5e5e5,
        focused: 0xcce4f7,
        hover: 0xcccccc,
        foreground: 0x3b3b3b,
        accent: 0x005fb8,
        on_accent: 0xffffff,
    };
    let aqua = Preset {
        mode: ThemeMode::Light,
        background: 0xe7eef5,
        surface: 0xf5f9fd,
        control: 0x96cefa,
        focused: 0x5fb3f5,
        hover: 0x76bdf1,
        foreground: 0x142d46,
        accent: 0x07539a,
        on_accent: 0xffffff,
    };
    let theme = |key, name, mode, palette, finish| ReadyMade {
        key,
        name,
        mode,
        palette,
        finish,
    };
    Ok(vec![
        theme(
            "studio-dark",
            "Built-in dark",
            ThemeMode::Dark,
            Palette::dark(),
            None,
        ),
        theme(
            "studio-light",
            "Built-in light",
            ThemeMode::Light,
            Palette::light(),
            None,
        ),
        theme(
            "studio-dracula",
            "Dracula",
            dracula.mode,
            dracula.palette(),
            None,
        ),
        theme(
            "studio-code",
            "VS Code Light Modern",
            code.mode,
            code.palette(),
            None,
        ),
        theme(
            "studio-aqua",
            "Classic Aqua",
            aqua.mode,
            aqua.palette(),
            gloss,
        ),
    ])
}

pub(crate) fn studio(desk: &ThemeDesk) -> Result<Element, GalleryError> {
    let theme = desk.theme();
    let mut tiles = Vec::new();
    for ReadyMade {
        key,
        name,
        mode,
        palette,
        finish,
    } in ready_made()?
    {
        let chosen = ReadSignal::combine(
            (
                &theme.mode_binding()?,
                &theme.palette_binding()?,
                desk.fills(),
            ),
            {
                let finish = finish.clone();
                move |(active, current, fills)| {
                    *active == mode
                        && *current == palette
                        && fills.only(mode, &FINISHED, finish.as_ref())
                }
            },
        )?;
        let (desk, paint) = (desk.clone(), finish.clone());
        tiles.push(
            Tile::new(
                Face::Theme(Box::new(palette), finish),
                name,
                Size::from([150, 96]),
                theme.palette_binding()?,
                move |cx| {
                    desk.replace(cx.now(), |theme| {
                        install(theme, mode, palette, paint.as_ref())
                    })?;
                    desk.say(format!(
                        "Applied {name}. Undo brings the previous theme back."
                    ))
                },
            )
            .captioned()
            .chosen(chosen)
            .key(key),
        );
    }
    Ok(panel(
        "theme-studio",
        "Ready-made themes",
        [
            intro(
                "studio-help",
                "Press a theme to try it on the whole gallery. Adjust it further under Palette and Surfaces & gradients.",
            ),
            Wrap::new(tiles).key("preset-options"),
        ],
    ))
}
