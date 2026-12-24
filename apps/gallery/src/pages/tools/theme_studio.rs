//! Gallery-wide appearance presets and per-mode surface finishes.
use super::desk::{ThemeDesk, with_mode};
use super::paint_model::quick_starts;
use super::paint_widgets::{Face, Tile};
use crate::GalleryError;
use crate::gallery::{intro, panel};
use pert_ui::prelude::*;
use pert_ui::{ApplicationError, OpaqueColor, Palette, ThemeManager, ThemePaint};

#[derive(Clone, Copy)]
struct Preset {
    mode: ThemeMode,
    background: u32,
    surface: u32,
    /// Static fills on a surface, such as the segments that are not chosen.
    container: u32,
    control: u32,
    control_hover: u32,
    /// Selected rows of a collection without keyboard focus.
    selected: u32,
    /// Selected rows of a collection that has keyboard focus.
    focused: u32,
    /// An item under the pointer that is not a control of its own.
    hover: u32,
    foreground: u32,
    /// Supporting text, which rows keep when they are hovered or selected.
    muted: u32,
    /// Matched text, on the same rows.
    highlight: u32,
    /// Status inks, which rows keep too: error, warning, success and info.
    status: [u32; 4],
    /// Apart from every surface, and from the accent that fills pressed controls.
    focus_ring: u32,
    /// Behind selected text in a field, which may be hovered.
    text_selection: u32,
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
        let [error, warning, success, info] = self.status;
        for (role, rgb) in [
            (Background, self.background),
            (Surface, self.surface),
            (SurfaceContainer, self.container),
            (Tab, self.container),
            (Button, self.control),
            (TabSelected, self.control),
            (Selection, self.selected),
            (SelectionFocused, self.focused),
            (SurfaceHover, self.hover),
            (ButtonHover, self.control_hover),
            (OnSurface, self.foreground),
            (Muted, self.muted),
            (Highlight, self.highlight),
            (Error, error),
            (Warning, warning),
            (Success, success),
            (Info, info),
            (Primary, self.accent),
            (Link, self.accent),
            (FocusRing, self.focus_ring),
            (TextSelection, self.text_selection),
            (OnPrimary, self.on_accent),
        ] {
            let [_, r, g, b] = rgb.to_be_bytes();
            palette = palette.with_color(role, Color::from_srgb8(r, g, b, 255));
        }
        palette
    }
}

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
    #[cfg(feature = "native")]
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
    theme.update_theme(|theme| Ok(with_mode(theme, mode, palette, finish)))?;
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
        container: 0x21222c,
        control: 0x44475a,
        control_hover: 0x51556d,
        selected: 0x44475a,
        focused: 0x53478a,
        hover: 0x3b3e4e,
        foreground: 0xf8f8f2,
        muted: 0xc3c8de,
        highlight: 0xffb86c,
        status: [0xffb3b3, 0xffb86c, 0x50fa7b, 0x8be9fd],
        focus_ring: 0xf1fa8c,
        text_selection: 0x5a4f8c,
        accent: 0xbd93f9,
        on_accent: 0x282a36,
    };
    let code = Preset {
        mode: ThemeMode::Light,
        background: 0xffffff,
        surface: 0xf8f8f8,
        container: 0xe3e3e3,
        control: 0xcfcfcf,
        control_hover: 0xc2c2c2,
        selected: 0xc2dbf3,
        focused: 0xb9dcf9,
        hover: 0xebebeb,
        foreground: 0x3b3b3b,
        muted: 0x5c5c5c,
        highlight: 0x895000,
        status: [0xa1121f, 0x824a00, 0x1a5e2a, 0x055a75],
        focus_ring: 0x00264d,
        text_selection: 0xadd0ff,
        accent: 0x005fb8,
        on_accent: 0xffffff,
    };
    let aqua = Preset {
        mode: ThemeMode::Light,
        background: 0xe7eef5,
        surface: 0xf5f9fd,
        container: 0xd8e6f2,
        control: 0x96cefa,
        control_hover: 0x76bdf1,
        selected: 0xacd7fa,
        focused: 0x8cc8fa,
        hover: 0xc4ddf4,
        foreground: 0x142d46,
        muted: 0x35506b,
        highlight: 0x803a00,
        status: [0x8c0f1f, 0x6e3c00, 0x0f5224, 0x054d66],
        focus_ring: 0x0a1d30,
        text_selection: 0x9ec5fe,
        accent: 0x07539a,
        on_accent: 0xffffff,
    };
    // The rest of this one follows from its background, text and accent.
    let nord = {
        let color = |red, green, blue| {
            OpaqueColor::try_from(Color::from_srgb8(red, green, blue, 255))
                .map_err(ApplicationError::new)
        };
        let [night, snow, frost] = [
            color(0x2e, 0x34, 0x40)?,
            color(0xec, 0xef, 0xf4)?,
            color(0x88, 0xc0, 0xd0)?,
        ];
        Palette::from_base(night, snow, frost).map_err(ApplicationError::new)?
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
        theme("studio-nord", "Nord", ThemeMode::Dark, nord, None),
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
        let chosen = ReadSignal::combine((&theme.mode_binding()?, &theme.theme_binding()?), {
            let finish = finish.clone();
            move |(active, current)| {
                let look = with_mode(current.clone(), mode, palette, finish.as_ref());
                *active == mode && *current == look
            }
        })?;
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
