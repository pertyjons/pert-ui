//! Gallery-wide appearance presets and per-mode surface finishes.
use crate::gallery::{label, section, stage};
use pert_ui::prelude::*;
use pert_ui::windowing::{FloatingWindow, WindowLayer};
use pert_ui::{
    AppError, PaintGroup, Palette, ThemeManager, ThemeMode, ThemePaint, ThemePoint, ThemeSource,
};

struct Preset {
    mode: ThemeMode,
    background: u32,
    surface: u32,
    control: u32,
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

fn finish(
    theme: &ThemeManager,
    mode: ThemeMode,
    group: PaintGroup,
    paint: Option<&ThemePaint>,
) -> Result<(), RuntimeError> {
    if let Some(paint) = paint {
        theme.set_group_paint(mode, group, paint.clone())?;
    } else {
        theme.reset_group_paint(mode, group)?;
    }
    Ok(())
}

pub(crate) fn studio(ui: &Runtime) -> Result<Element, AppError> {
    let theme = ui.theme();
    let gloss = ThemePaint::linear(
        ThemePoint::fraction(0., 0.)?,
        ThemePoint::fraction(0., 1.)?,
        [
            (0., ThemeSource::base_tone(0.13)?),
            (0.48, ThemeSource::base_tone(0.04)?),
            (0.5, ThemeSource::base_tone(-0.06)?),
            (1., ThemeSource::BASE),
        ],
    )?;
    let presets = [
        (
            "studio-dracula",
            "Dracula",
            Preset {
                mode: ThemeMode::Dark,
                background: 0x282a36,
                surface: 0x30323f,
                control: 0x44475a,
                hover: 0x51556d,
                foreground: 0xf8f8f2,
                accent: 0xbd93f9,
                on_accent: 0x282a36,
            },
            None,
        ),
        (
            "studio-code",
            "VS Code Light Modern",
            Preset {
                mode: ThemeMode::Light,
                background: 0xffffff,
                surface: 0xf8f8f8,
                control: 0xe5e5e5,
                hover: 0xcccccc,
                foreground: 0x3b3b3b,
                accent: 0x005fb8,
                on_accent: 0xffffff,
            },
            None,
        ),
        (
            "studio-aqua",
            "Classic Aqua",
            Preset {
                mode: ThemeMode::Light,
                background: 0xe7eef5,
                surface: 0xf5f9fd,
                control: 0x96cefa,
                hover: 0x76bdf1,
                foreground: 0x142d46,
                accent: 0x07539a,
                on_accent: 0xffffff,
            },
            Some(gloss.clone()),
        ),
    ]
    .map(|(key, name, preset, paint)| {
        let theme = theme.clone();
        Button::new(name, move |_| {
            theme.set_palette(preset.mode, preset.palette())?;
            theme.reset_group_paint(preset.mode, PaintGroup::PanelSurface)?;
            for group in [PaintGroup::ControlSurface, PaintGroup::HeaderSurface] {
                finish(&theme, preset.mode, group, paint.as_ref())?;
            }
            for &role in pert_ui::PaintRole::ALL {
                theme.reset_paint(preset.mode, role)?;
            }
            theme.set_mode(preset.mode)?;
            Ok(())
        })
        .key(key)
    });
    let finish_button = |key, title, group, paint: Option<ThemePaint>| {
        let theme = theme.clone();
        Button::new(title, move |_| {
            finish(&theme, theme.mode()?, group, paint.as_ref())
        })
        .key(key)
    };
    let controls = [
        finish_button(
            "flat-controls",
            "Flat controls",
            PaintGroup::ControlSurface,
            None,
        ),
        finish_button(
            "gloss-controls",
            "Glossy controls",
            PaintGroup::ControlSurface,
            Some(gloss.clone()),
        ),
    ];
    let titles = [
        finish_button(
            "flat-titles",
            "Flat titles",
            PaintGroup::HeaderSurface,
            None,
        ),
        finish_button(
            "gloss-titles",
            "Glossy titles",
            PaintGroup::HeaderSurface,
            Some(gloss),
        ),
    ];
    let preview = FloatingWindow::new(
        ui,
        "studio-preview-window",
        "Surface preview",
        Element::new("preview-controls", Wrap::new(controls)),
    )
    .fixed_size(Size::from([280, 100]))?
    .closable(false)
    .movable(false);
    let reset = theme;
    Ok(section(
        "theme-studio",
        "Theme studio",
        [
            Element::new("preset-options", Wrap::new(presets)),
            label(
                "finish-help",
                "Try a finish on buttons and choice controls, or on floating window titles. Changes apply throughout the gallery in the active color mode.",
            ),
            Element::new("title-finishes", Wrap::new(titles)),
            stage(
                "studio-preview",
                100,
                Element::new("preview-layer", WindowLayer::new([preview])),
            ),
            Button::new("Restore built-in theme for this mode", move |_| {
                let mode = reset.mode()?;
                reset.set_palette(
                    mode,
                    match mode {
                        ThemeMode::Dark => Palette::dark(),
                        ThemeMode::Light => Palette::light(),
                    },
                )?;
                for group in [
                    PaintGroup::ControlSurface,
                    PaintGroup::HeaderSurface,
                    PaintGroup::PanelSurface,
                ] {
                    finish(&reset, mode, group, None)?;
                }
                for &role in pert_ui::PaintRole::ALL {
                    reset.reset_paint(mode, role)?;
                }
                Ok(())
            })
            .key("restore-studio"),
        ],
    ))
}
