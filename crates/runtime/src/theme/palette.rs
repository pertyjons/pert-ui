//! Color roles and the built-in palettes.

use crate::{
    Color, OpaqueColor,
    theme::{
        base,
        metrics::{PerMode, ThemeMode},
        seed::{self, Class},
    },
};

crate::tables::roles! {
    /// Semantic color token resolved by [`crate::Painter::color`].
    ///
    /// Accent roles (`Primary`, `Error`, ...) are strong fills for active or
    /// selected state and status indication. Their `*Container` counterparts are
    /// subdued static fills for noninteractive content; neutral `SurfaceContainer`
    /// likewise separates static panels from `Button`. Every `On*` role is paired
    /// with its fill: the built-in palettes keep each pair at a WCAG contrast ratio
    /// of at least 4.5:1. Color semantics belong in fills and icons; labels on
    /// enabled neutral buttons should keep `OnButton`.
    ///
    /// Some roles follow another role by default, as their documentation states and
    /// [`ColorRole::follows`] reports: until a follower is overridden itself, it
    /// takes its source's current color, including an override of the source.
    /// Every other role has its own built-in value per mode. Following copies a
    /// color and never computes one: changing an accent does not generate shades and
    /// does not change roles with their own value, such as `OnPrimary` or
    /// `PrimaryContainer`; customize those when needed.
    #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
    #[non_exhaustive]
    pub enum ColorRole {
        /// Main accent and active action fill.
        Primary = accent(Color::ACCENT, c(0.025, 0.16, 0.55)),
        /// Text and icons on Primary.
        OnPrimary = fixed(Color::BACKGROUND, c(1.0, 1.0, 1.0)),
        /// Supporting accent.
        Secondary = secondary(c(0.45, 0.20, 0.75), c(0.30, 0.055, 0.46)),
        /// Text and icons on Secondary.
        OnSecondary = fixed(Color::BACKGROUND, c(1.0, 1.0, 1.0)),
        /// Error indication. Built-in controls also paint error messages in this
        /// role directly on neutral backgrounds and selected rows, so the
        /// built-in palettes keep it at 4.5:1 against Background, Surface,
        /// SurfaceHover, SurfaceContainer, Selection and SelectionFocused.
        Error = fixed(c(0.98, 0.43, 0.38), c(0.51, 0.022, 0.03)),
        /// Text and icons on Error.
        OnError = fixed(Color::BACKGROUND, c(1.0, 1.0, 1.0)),
        /// Warning indication. Built-in controls also paint warning messages in
        /// this role directly on neutral backgrounds, so the built-in palettes
        /// keep it at 4.5:1 against Background, Surface and SurfaceContainer.
        Warning = fixed(c(0.95, 0.48, 0.06), c(0.34, 0.09, 0.0)),
        /// Text and icons on Warning.
        OnWarning = fixed(Color::BACKGROUND, c(1.0, 1.0, 1.0)),
        /// Neutral informational accent.
        Info = fixed(c(0.08, 0.48, 0.65), c(0.02, 0.20, 0.34)),
        /// Text and icons on Info.
        OnInfo = fixed(Color::BACKGROUND, c(1.0, 1.0, 1.0)),
        /// Successful outcome indication.
        Success = fixed(c(0.08, 0.55, 0.22), c(0.02, 0.22, 0.065)),
        /// Text and icons on Success.
        OnSuccess = fixed(Color::BACKGROUND, c(1.0, 1.0, 1.0)),
        /// Window background. Text on it uses `OnSurface`.
        Background = neutral(Color::BACKGROUND, c(0.92, 0.94, 0.97)),
        /// Group and panel background.
        Surface = neutral(Color::SURFACE, c(1.0, 1.0, 1.0)),
        /// Ordinary text on the window background, neutral panels and labels. The
        /// foregrounds of buttons, tabs, selections and the subdued `*Container`
        /// fills follow it by default, so changing it changes ordinary text
        /// everywhere.
        OnSurface = neutral(Color::TEXT, c(0.015, 0.02, 0.03)),
        /// Hovered neutral surface or divider. Built-in palettes keep it visibly
        /// apart from `Surface`, `Background` and `SurfaceContainer`, since a
        /// hover is painted over each of them.
        SurfaceHover = neutral(Color::SURFACE_HOVER, c(0.71, 0.76, 0.84)),
        /// Supporting and disabled text. Built-in palettes provide normal-text
        /// contrast against Background, Surface, SurfaceHover and SurfaceContainer.
        /// Custom palettes choose their own contrast; this role is also used by
        /// text-field placeholders.
        Muted = neutral(c(0.57, 0.61, 0.68), c(0.10, 0.13, 0.17)),
        /// Neutral separator or border.
        Outline = neutral(Color::MUTED, c(0.24, 0.28, 0.34)),
        /// Keyboard focus indicator, independent of the `Primary` accent.
        ///
        /// Built-in controls draw a single inward outline with this color and
        /// [`MetricRole::FocusWidth`](crate::MetricRole::FocusWidth). Custom components use
        /// [`Painter::focus_ring`](crate::Painter::focus_ring). Thin dividers also
        /// use this color during dragging. Built-in palettes distinguish the
        /// outline from the pressed fill, even when both use the same accent hue.
        FocusRing = accent(c(0.20, 0.54, 1.0), c(0.01, 0.075, 0.36)),
        /// Optional inner stroke color for custom artwork drawn with
        /// [`Painter::focus_contrast`](crate::Painter::focus_contrast). Built-in
        /// focus outlines do not read this role.
        FocusRingContrast = fixed(Color::BACKGROUND, c(1.0, 1.0, 1.0)),
        /// Resting enabled action-control fill. Disabled framed `Button`s
        /// and dropdowns use `Surface` with an `Outline` border instead.
        Button = neutral(Color::BUTTON, c(0.46, 0.58, 0.77)),
        /// Hovered action control fill.
        ButtonHover = neutral(Color::BUTTON_HOVER, c(0.36, 0.48, 0.68)),
        /// Text on resting or hovered enabled buttons. Follows `OnSurface` by default.
        /// Disabled `Button` content uses `Muted`.
        OnButton = follows(ColorRole::OnSurface),
        /// Fill of an action control while it is pressed: buttons, inline toggles,
        /// stepper buttons, a chip's remove button and an activatable swatch's
        /// outline. Follows `Primary` by default, so a pressed control takes the
        /// accent; an inline toggle that is on already has it and shows a step away
        /// from it while the two are equal. Override it when the accent is too close to `Button` for a press
        /// to show.
        ButtonPressed = follows(ColorRole::Primary),
        /// Text and icons on `ButtonPressed`. Follows `OnPrimary` by default,
        /// keeping the pressed pair readable wherever `Primary` and `OnPrimary` are.
        OnButtonPressed = follows(ColorRole::OnPrimary),
        /// Fill of the segments of a segmented choice that are not chosen.
        Tab = neutral(Color::TAB, c(0.84, 0.87, 0.92)),
        /// Fill of the chosen segment of a segmented choice, of a read-only inline
        /// toggle that is on and of an expanded tool window's stripe button. A tab strip
        /// uses neither fill: its selected title is outlined in `Divider` with a
        /// `Primary` accent.
        TabSelected = accent(Color::TAB_SELECTED, c(0.64, 0.77, 0.95)),
        /// Text of tab titles, segments and stripe buttons. Follows `OnSurface`
        /// by default.
        OnTab = follows(ColorRole::OnSurface),
        /// Fill behind the selected rows of a list, a tree, a table or a file
        /// browser. Selection
        /// stays while the pointer and the keyboard move elsewhere, so it is
        /// quieter than `Primary`, which marks the row a menu or a choice popup
        /// would act on, and separate from `TabSelected`, which marks the chosen
        /// segment or expanded tool window. A list, tree, table or file browser uses
        /// it while keyboard focus is elsewhere.
        Selection = accent(c(0.040, 0.0845, 0.152), c(0.64, 0.77, 0.95)),
        /// Fill behind the selected rows of a list, a tree, a table or a file
        /// browser while it has keyboard focus, and behind the highlighted row
        /// of a quick pick, which the keyboard acts on. While focused, the
        /// active selected row also gets an `OnSelection` band. A table with an
        /// active column outlines that cell instead, focused or not. Built-in
        /// palettes give it more of the accent than `Selection` at the same
        /// relative luminance, so content that is readable on one is as readable
        /// on the other. The role does not follow `Selection`: a
        /// custom palette that overrides `Selection` alone keeps the built-in
        /// or seeded accent here, so it normally overrides both.
        SelectionFocused = accent(c(0.0208, 0.0834, 0.2215), c(0.55, 0.79, 1.0)),
        /// Text and icons on `Selection` and `SelectionFocused`. Follows
        /// `OnSurface` by default, so a selected row keeps the color of the rows
        /// around it. Also the band around the active row or cell of a selection.
        OnSelection = follows(ColorRole::OnSurface),
        /// Resting border of panels and floating surfaces, visible without
        /// selection or focus. Follows `Divider` by default; override it to frame
        /// floating surfaces more strongly than separators.
        PanelBorder = follows(ColorRole::Divider),
        /// Fixed panel and noninteractive content separators.
        Divider = neutral(c(0.20, 0.24, 0.30), c(0.30, 0.35, 0.43)),
        /// Fill of tooltip help, the base of `PaintRole::TooltipBackground`.
        /// Follows `Surface` by default.
        Tooltip = follows(ColorRole::Surface),
        /// Text on tooltip help. Follows `OnSurface` by default.
        OnTooltip = follows(ColorRole::OnSurface),
        /// Outline of tooltip help. Follows `Divider` by default, as
        /// `PanelBorder` does, so help is framed like the other floating panels
        /// until either role is overridden.
        TooltipBorder = follows(ColorRole::Divider),
        /// Resting resize grip, distinct from a fixed separator.
        ResizeHandle = neutral(c(0.40, 0.46, 0.55), c(0.16, 0.21, 0.28)),
        /// Hovered resize grip and track.
        ResizeHandleHover = neutral(c(0.60, 0.68, 0.78), c(0.055, 0.11, 0.20)),
        /// Static neutral fill for noninteractive content such as table cells, tiles
        /// and region panels. Visually distinct from `Button`, so it does not read as
        /// an action.
        SurfaceContainer = neutral(c(0.028, 0.034, 0.047), c(0.78, 0.82, 0.88)),
        /// Text and icons on SurfaceContainer. Follows `OnSurface` by default.
        OnSurfaceContainer = follows(ColorRole::OnSurface),
        /// Static, subdued Primary-tinted fill for highlighted noninteractive content.
        PrimaryContainer = accent(c(0.03, 0.07, 0.16), c(0.70, 0.80, 1.0)),
        /// Text and icons on PrimaryContainer. Follows `OnSurface` by default.
        OnPrimaryContainer = follows(ColorRole::OnSurface),
        /// Static, subdued Secondary-tinted fill.
        SecondaryContainer = secondary(c(0.08, 0.035, 0.13), c(0.85, 0.72, 0.95)),
        /// Text and icons on SecondaryContainer. Follows `OnSurface` by default.
        OnSecondaryContainer = follows(ColorRole::OnSurface),
        /// Static, subdued fill for error banners and callouts.
        ErrorContainer = fixed(c(0.14, 0.02, 0.025), c(1.0, 0.72, 0.70)),
        /// Text and icons on ErrorContainer. Follows `OnSurface` by default.
        OnErrorContainer = follows(ColorRole::OnSurface),
        /// Static, subdued fill for warning banners and callouts.
        WarningContainer = fixed(c(0.13, 0.07, 0.01), c(1.0, 0.85, 0.55)),
        /// Text and icons on WarningContainer. Follows `OnSurface` by default.
        OnWarningContainer = follows(ColorRole::OnSurface),
        /// Static, subdued fill for informational banners and callouts.
        InfoContainer = fixed(c(0.02, 0.08, 0.11), c(0.70, 0.90, 1.0)),
        /// Text and icons on InfoContainer. Follows `OnSurface` by default.
        OnInfoContainer = follows(ColorRole::OnSurface),
        /// Static, subdued fill for success banners and callouts.
        SuccessContainer = fixed(c(0.02, 0.09, 0.04), c(0.72, 0.95, 0.75)),
        /// Text and icons on SuccessContainer. Follows `OnSurface` by default.
        OnSuccessContainer = follows(ColorRole::OnSurface),
        /// Fill behind selected text in editors and labels.
        ///
        /// Selected text keeps the surrounding foreground weight instead of inverting
        /// to an accent fill, so a selection inside a paragraph stays as readable as
        /// the text around it. Distinct from `Primary`, which marks an active control.
        TextSelection = accent(c(0.03, 0.103, 0.345), c(0.45, 0.63, 0.95)),
        /// Text and icons on TextSelection. Follows `OnSurface` by default, so
        /// selected text keeps the color of the text around it.
        OnTextSelection = follows(ColorRole::OnSurface),
        /// Resting scrollbar thumb. Translucent in the built-in palettes, so the bar
        /// stays in view without covering the content beneath it.
        ScrollbarThumb = neutral(ca(0.60, 0.68, 0.78, 0.35), ca(0.05, 0.08, 0.13, 0.45)),
        /// Scrollbar thumb while the pointer is over its bar or dragging it. More
        /// opaque than `ScrollbarThumb` in the built-in palettes, which is how the
        /// bar shows that it can be dragged.
        ScrollbarThumbHover = neutral(ca(0.60, 0.68, 0.78, 0.8), ca(0.05, 0.08, 0.13, 0.80)),
        /// Link text on the surrounding `Surface` or `Background`. Distinct from
        /// `OnSurface` so a link reads as navigation, and kept at a WCAG contrast
        /// ratio of at least 4.5:1 on both in the built-in palettes.
        Link = accent(c(0.30, 0.55, 1.0), c(0.02, 0.12, 0.55)),
        /// Matched text inside ordinary text, such as what a search or filter
        /// found, from [`RichText::highlighted`](crate::RichText::highlighted).
        /// Differs from `OnSurface` in hue, and is kept at a WCAG contrast ratio of
        /// at least 4.5:1 on `Surface`, `SurfaceHover` and `Background` in the
        /// built-in palettes.
        Highlight = fixed(c(0.95, 0.55, 0.08), c(0.25, 0.08, 0.0)),
        /// Veil a modal surface draws over the content it blocks: a modal
        /// `Dialog` and a modal quick pick fill the region
        /// they are laid out over with it, beneath their own panel, which is
        /// the window for an application-modal surface. Translucent black in both
        /// built-in modes and unchanged by seed colors; an override's alpha is
        /// kept, so a transparent color removes the dimming without changing what
        /// the surface blocks.
        Scrim = fixed(ca(0.0, 0.0, 0.0, 0.35), ca(0.0, 0.0, 0.0, 0.35)),
        /// Outer drop-shadow color used by built-in elevated surfaces (popovers,
        /// menus, selects, dialogs, toasts, decorated floating windows and floating
        /// tool-window frames). Translucent black in both built-in modes (stronger
        /// in dark mode, softer in light mode) and unchanged by seed colors; an
        /// override's alpha is kept, so a transparent color disables built-in
        /// surface shadows cleanly.
        Shadow = fixed(ca(0.0, 0.0, 0.0, 0.55), ca(0.0, 0.0, 0.0, 0.25)),
    }
    pub(crate) const COLOR_ROLES;
    pub(crate) const COLOR_SOURCES: [Source];
}

pub(crate) const COLOR_ROLE_COUNT: usize = COLOR_ROLES.len();
// Color dependencies are `u64` masks with one bit per role; past 64 roles the
// shift would panic in debug builds and alias another role in release builds.
const _: () = assert!(
    COLOR_ROLE_COUNT <= u64::BITS as usize,
    "color roles no longer fit one u64 dependency mask"
);
impl ColorRole {
    /// All supported roles for palette or metrics editors, in declaration order.
    pub const ALL: &'static [Self] = &COLOR_ROLES;

    /// This role's bit in a color dependency mask.
    pub(crate) const fn mask(self) -> u64 {
        1 << self as usize
    }
    /// Returns the role this role follows by default, or `None` when it has its
    /// own built-in value in each mode.
    ///
    /// A follower without an override takes its source's current color, so an
    /// override of the source also changes it. A source never follows another
    /// role itself. The result describes the built-in defaults and does not
    /// depend on any palette's overrides.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::ColorRole;
    ///
    /// assert_eq!(ColorRole::ButtonPressed.follows(), Some(ColorRole::Primary));
    /// assert_eq!(ColorRole::FocusRing.follows(), None);
    /// ```
    pub const fn follows(self) -> Option<Self> {
        match COLOR_SOURCES[self as usize] {
            Source::Own { .. } => None,
            Source::Follows(source) => Some(source),
        }
    }
}

/// A role's built-in default: its own value per mode, or another role whose
/// current color it takes.
#[derive(Clone, Copy)]
pub(crate) enum Source {
    Own {
        class: Class,
        colors: PerMode<Color>,
    },
    Follows(ColorRole),
}
const fn own(class: Class, dark: Color, light: Color) -> Source {
    Source::Own {
        class,
        colors: PerMode { dark, light },
    }
}
const fn accent(dark: Color, light: Color) -> Source {
    own(Class::Accent, dark, light)
}
const fn secondary(dark: Color, light: Color) -> Source {
    own(Class::Secondary, dark, light)
}
const fn neutral(dark: Color, light: Color) -> Source {
    own(Class::Neutral, dark, light)
}
const fn fixed(dark: Color, light: Color) -> Source {
    own(Class::Fixed, dark, light)
}
const fn follows(source: ColorRole) -> Source {
    Source::Follows(source)
}

const _: () = {
    let mut index = 0;
    while index < COLOR_ROLE_COUNT {
        if let Source::Follows(source) = COLOR_SOURCES[index] {
            assert!(
                matches!(COLOR_SOURCES[source as usize], Source::Own { .. }),
                "a followed color role must have its own default"
            );
        }
        index += 1;
    }
};

/// Complete, owned color palette with validated linear RGBA values.
///
/// A palette starts from one built-in mode's defaults, [`Palette::dark`] or
/// [`Palette::light`], or from those defaults recolored from seed colors,
/// [`Palette::from_seeds`], or from colors solved around an application's own
/// background, text and accent, [`Palette::from_base`], and stores an optional override per role. A role
/// without an override resolves to its base value for that mode or, when it
/// follows another role (see [`ColorRole::follows`]), to its source's current
/// color.
/// Defaults to the dark palette. No files, global state, fonts or backend handles
/// are owned. Copies are detached values; install one with [`ThemeManager::set_palette`](crate::ThemeManager::set_palette).
/// Explicit overrides are preserved exactly, including alpha. Following copies a
/// color and never computes one, so applications own contrast choices: an
/// override of a source should still read well on the fills its followers are
/// drawn on.
///
/// Equality compares the starting mode, the seeds or base colors and the overrides, not the
/// resolved colors: a palette with an override equal to the default compares
/// unequal to one without it, and so do palettes seeded from different colors
/// that resolve alike.
///
/// ```
/// # use pert_ui_runtime as pert_ui;
/// use pert_ui::{Color, ColorRole, Palette};
///
/// let brand = Color::from_linear(0.6, 0.1, 0.4, 1.0)?;
/// let palette = Palette::dark().with_color(ColorRole::Primary, brand);
/// // ButtonPressed follows Primary; FocusRing keeps its own value.
/// assert_eq!(palette.color(ColorRole::ButtonPressed), brand);
/// assert_eq!(palette.color(ColorRole::FocusRing), Palette::dark().color(ColorRole::FocusRing));
///
/// // An override of the follower itself is kept, and removing it resumes following.
/// let pressed = Color::from_linear(0.3, 0.05, 0.2, 1.0)?;
/// let palette = palette.with_color(ColorRole::ButtonPressed, pressed);
/// assert_eq!(palette.color(ColorRole::ButtonPressed), pressed);
/// let palette = palette.with_default_color(ColorRole::ButtonPressed);
/// assert_eq!(palette.color(ColorRole::ButtonPressed), brand);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
#[must_use]
pub struct Palette {
    mode: ThemeMode,
    generated: Option<Generated>,
    overrides: [Option<Color>; COLOR_ROLE_COUNT],
}
/// The colors a palette was generated from and the base values they gave.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Generated {
    origin: Origin,
    colors: [Color; COLOR_ROLE_COUNT],
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Origin {
    Seeds {
        primary: OpaqueColor,
        secondary: Option<OpaqueColor>,
    },
    Base {
        background: OpaqueColor,
        text: OpaqueColor,
        accent: OpaqueColor,
    },
}

/// Why [`Palette::from_base`] could not make a palette.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum PaletteError {
    /// The text and the background have less contrast than
    /// [`Palette::MINIMUM_BASE_CONTRAST`].
    #[error(
        "text and background need a contrast of at least {}:1",
        Palette::MINIMUM_BASE_CONTRAST
    )]
    LowContrast,
}

impl Default for Palette {
    fn default() -> Self {
        Self::dark()
    }
}
impl Palette {
    /// Built-in dark colors, retaining the original neutral control defaults.
    pub const fn dark() -> Self {
        Self::built_in(ThemeMode::Dark)
    }
    /// Built-in light colors with dark text and distinct neutral control fills.
    pub const fn light() -> Self {
        Self::built_in(ThemeMode::Light)
    }
    const fn built_in(mode: ThemeMode) -> Self {
        Self {
            mode,
            generated: None,
            overrides: [None; COLOR_ROLE_COUNT],
        }
    }
    /// The built-in palette of `mode` recolored from seed colors: an accent,
    /// `primary`, and optionally `secondary` for the `Secondary` roles.
    ///
    /// The accent roles (`Primary`, `FocusRing`, `PrimaryContainer`,
    /// `TextSelection`, `Link`, `TabSelected`, `Selection` and `SelectionFocused`) take the seed's hue and the
    /// seed's chroma relative to the built-in `Primary`. The `Secondary` roles
    /// do the same with `secondary`; without it they take the primary seed's
    /// change, keeping the built-in hue offset between the two. Neutral roles
    /// (backgrounds, surfaces, buttons, tabs, outlines, dividers, handles,
    /// scrollbar thumbs, `Muted` and `OnSurface`) take the seed hue at no more
    /// chroma than they have built in, so they are as tinted as the built-in
    /// neutrals are blue (clearly so in the dark palette), and a gray seed
    /// makes them gray. Status colors, their containers, `Highlight`, `Scrim`, the `On…`
    /// foregrounds with their own values and `FocusRingContrast` keep their
    /// built-in values, and followers follow as on a built-in palette.
    ///
    /// Every generated color keeps its built-in WCAG relative luminance, and
    /// translucent roles keep their alpha, so every contrast of the built-in
    /// palette between luminances holds for any seed. The seed's own lightness
    /// is therefore not used: a seed sets the hue and colorfulness of the
    /// accent, and the mode sets how light it is. A color that would leave the
    /// sRGB gamut at its luminance loses chroma, not hue. For the exact brand
    /// color, override `Primary` afterwards and choose its foreground. A seed
    /// close to a status hue makes the accent resemble that status, for
    /// example a red seed next to `Error` or a green one next to `Success`;
    /// the palette does not correct that.
    ///
    /// Generation runs once here, on the calling thread, in a bounded number
    /// of steps; resolving a color afterwards costs the same as on a built-in
    /// palette. The manager stores the two modes separately, so seed both.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{Color, ColorRole, OpaqueColor, Palette, Runtime, ThemeMode};
    ///
    /// let brand = OpaqueColor::try_from(Color::from_linear(0.55, 0.05, 0.40, 1.0)?)?;
    /// let ui = Runtime::with_fonts(pert_ui::FontSource::none());
    /// let theme = ui.theme();
    /// for mode in [ThemeMode::Dark, ThemeMode::Light] {
    ///     theme.set_palette(mode, Palette::from_seeds(mode, brand, None))?;
    /// }
    ///
    /// // The accent keeps the built-in luminance, so its foreground still reads.
    /// let palette = Palette::from_seeds(ThemeMode::Dark, brand, None);
    /// let fill = OpaqueColor::try_from(palette.color(ColorRole::Primary))?;
    /// let text = OpaqueColor::try_from(palette.color(ColorRole::OnPrimary))?;
    /// assert!(text.contrast_ratio(fill) >= 4.5);
    ///
    /// // Removing an override returns a role to its seeded value.
    /// let exact = palette.with_color(ColorRole::Primary, Color::from(brand));
    /// assert_eq!(exact.with_default_color(ColorRole::Primary), palette);
    ///
    /// // Seeds without hue give the same gray accent but compare unequal.
    /// let black = OpaqueColor::try_from(Color::from_linear(0.0, 0.0, 0.0, 1.0)?)?;
    /// let gray = OpaqueColor::try_from(Color::from_linear(0.2, 0.2, 0.2, 1.0)?)?;
    /// let (black, gray) = (
    ///     Palette::from_seeds(ThemeMode::Dark, black, None),
    ///     Palette::from_seeds(ThemeMode::Dark, gray, None),
    /// );
    /// assert_ne!(black, gray);
    /// let [r, g, b, _] = gray.color(ColorRole::Primary).channels();
    /// assert!((r - g).abs() < 1e-3 && (g - b).abs() < 1e-3);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn from_seeds(
        mode: ThemeMode,
        primary: OpaqueColor,
        secondary: Option<OpaqueColor>,
    ) -> Self {
        Self {
            generated: Some(Generated {
                origin: Origin::Seeds { primary, secondary },
                colors: seed::generate(mode, primary, secondary),
            }),
            ..Self::built_in(mode)
        }
    }
    /// The least contrast ratio of text against background that
    /// [`Self::from_base`] accepts.
    pub const MINIMUM_BASE_CONTRAST: f32 = base::MINIMUM_CONTRAST;

    /// A palette around an application's own background, text and accent.
    ///
    /// The palette is dark when `text` is the lighter of the two, and light
    /// otherwise; [`Self::mode`] tells which, for installing it. `Background` and `OnSurface`
    /// are exactly the given colors. `Primary` is exactly `accent` where that
    /// reaches 3:1 against `Surface`, and otherwise the nearest lightness of its hue
    /// that does.
    ///
    /// Surfaces, buttons and other neutral roles take the background's hue;
    /// selections, links, the focus ring and `Secondary` turn with the
    /// accent, keeping their small built-in hue distances from it; status colors and `Highlight`
    /// keep their built-in hues. The fills keep their built-in contrast steps
    /// as far as the text leaves room for them.
    ///
    /// These minimum contrasts hold for every accepted base:
    ///
    /// - 4.5:1 for every fill with its `On…` role, and 6:1 for selected text;
    /// - 4.5:1 for `Muted`, `Highlight`, `Error`, `Warning`, `Info` and `Success` on
    ///   `Background`, `Surface`, `SurfaceHover`, `SurfaceContainer`, `Tab`, `Selection` and
    ///   `SelectionFocused`, and for `Link` on `Background` and `Surface`;
    /// - 3:1 for `Outline` and `Primary` on `Surface`, and for `FocusRing` on
    ///   `Background`, `Surface` and `SurfaceContainer`.
    ///
    /// Fills also stay apart: selected text keeps 1.2:1 against `Surface` and
    /// `SurfaceHover`, and a focus ring 1.5:1 against `Primary`.
    ///
    /// Contrast does not measure hue: a text or accent close to a status hue
    /// resembles that status or `Highlight`. The result is an ordinary palette, as
    /// from [`Self::from_seeds`]: overrides apply on top without being checked, and
    /// [`Self::with_default_color`] returns to the generated value.
    ///
    /// Use [`Self::from_seeds`] to recolor the built-in look, and this to choose the
    /// background and text yourself.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{Color, ColorRole, OpaqueColor, Palette, PaletteError};
    ///
    /// let hex = |text| OpaqueColor::try_from(Color::from_hex(text).unwrap()).unwrap();
    /// let nord = Palette::from_base(hex("#2e3440"), hex("#eceff4"), hex("#88c0d0"))?;
    /// assert_eq!(nord.color(ColorRole::Background).to_hex(), "#2e3440");
    /// assert_eq!(nord.color(ColorRole::Primary).to_hex(), "#88c0d0");
    ///
    /// // Gray text on gray leaves no room for hover and selection.
    /// let faint = Palette::from_base(hex("#404040"), hex("#a0a0a0"), hex("#88c0d0"));
    /// assert_eq!(faint, Err(PaletteError::LowContrast));
    /// # Ok::<(), PaletteError>(())
    /// ```
    ///
    /// # Errors
    /// [`PaletteError::LowContrast`] when the text has less than
    /// [`Self::MINIMUM_BASE_CONTRAST`] against the background.
    pub fn from_base(
        background: OpaqueColor,
        text: OpaqueColor,
        accent: OpaqueColor,
    ) -> Result<Self, PaletteError> {
        let colors = base::generate(background, text, accent).ok_or(PaletteError::LowContrast)?;
        Ok(Self {
            generated: Some(Generated {
                origin: Origin::Base {
                    background,
                    text,
                    accent,
                },
                colors,
            }),
            ..Self::built_in(base::mode(background, text))
        })
    }
    /// The mode this palette was made for, whose defaults it starts from. A
    /// [`Self::from_base`] palette takes it from its two colors.
    pub const fn mode(&self) -> ThemeMode {
        self.mode
    }
    /// Returns one role's straight-alpha linear color without tracking a dependency:
    /// its override, otherwise its generated or built-in value for this palette's
    /// mode or the current color of the role it follows.
    pub const fn color(&self, role: ColorRole) -> Color {
        if let Some(color) = self.overrides[role as usize] {
            return color;
        }
        match COLOR_SOURCES[role as usize] {
            Source::Own { colors, .. } => match &self.generated {
                Some(generated) => generated.colors[role as usize],
                None => *colors.get(self.mode),
            },
            // A source has its own default, so this recursion is one level deep.
            Source::Follows(source) => self.color(source),
        }
    }
    /// Overrides one role, leaving every other override unchanged. The role keeps
    /// this color even when it follows another role whose color changes later,
    /// and roles that follow it take the new color.
    pub const fn with_color(mut self, role: ColorRole, color: Color) -> Self {
        self.overrides[role as usize] = Some(color);
        self
    }
    /// Removes one role's override: a role that follows another resumes
    /// following it, and any other role returns to its generated or built-in
    /// value for this palette's mode. A role without an override is unchanged.
    pub const fn with_default_color(mut self, role: ColorRole) -> Self {
        self.overrides[role as usize] = None;
        self
    }
}

// Only literal validated defaults enter this private const constructor.
const fn c(red: f32, green: f32, blue: f32) -> Color {
    crate::painting::const_linear_rgb(red, green, blue)
}
/// A translucent palette color, with straight alpha.
const fn ca(red: f32, green: f32, blue: f32, alpha: f32) -> Color {
    crate::painting::const_linear_rgba(red, green, blue, alpha)
}
