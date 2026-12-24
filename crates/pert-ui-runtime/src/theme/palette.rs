//! Color roles and the built-in palettes.

use crate::{
    Color, OpaqueColor,
    theme::{base, metrics::ThemeMode, seed},
};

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
    Primary,
    /// Text and icons on Primary.
    OnPrimary,
    /// Supporting accent.
    Secondary,
    /// Text and icons on Secondary.
    OnSecondary,
    /// Error indication. Built-in controls also paint error messages in this
    /// role directly on neutral backgrounds, so the built-in palettes keep it
    /// at 4.5:1 against Background, Surface and SurfaceContainer.
    Error,
    /// Text and icons on Error.
    OnError,
    /// Warning indication. Built-in controls also paint warning messages in
    /// this role directly on neutral backgrounds, so the built-in palettes
    /// keep it at 4.5:1 against Background, Surface and SurfaceContainer.
    Warning,
    /// Text and icons on Warning.
    OnWarning,
    /// Neutral informational accent.
    Info,
    /// Text and icons on Info.
    OnInfo,
    /// Successful outcome indication.
    Success,
    /// Text and icons on Success.
    OnSuccess,
    /// Window background. Text on it uses `OnSurface`.
    Background,
    /// Group and panel background.
    Surface,
    /// Ordinary text on the window background, neutral panels and labels. The
    /// foregrounds of buttons, tabs, selections and the subdued `*Container`
    /// fills follow it by default, so changing it changes ordinary text
    /// everywhere.
    OnSurface,
    /// Hovered neutral surface or divider. Built-in palettes keep it visibly
    /// apart from `Surface`, `Background` and `SurfaceContainer`, since a
    /// hover is painted over each of them.
    SurfaceHover,
    /// Supporting and disabled text. Built-in palettes provide normal-text
    /// contrast against Background, Surface, SurfaceHover and SurfaceContainer.
    /// Custom palettes choose their own contrast; this role is also used by
    /// text-field placeholders.
    Muted,
    /// Neutral separator or border.
    Outline,
    /// Keyboard focus indicator, independent of the `Primary` accent.
    ///
    /// Built-in controls draw a single inward outline with this color and
    /// [`MetricRole::FocusWidth`](crate::MetricRole::FocusWidth). Custom components use
    /// [`Painter::focus_ring`](crate::Painter::focus_ring). Thin dividers also
    /// use this color during dragging. Built-in palettes distinguish the
    /// outline from the pressed fill, even when both use the same accent hue.
    FocusRing,
    /// Optional inner stroke color for custom artwork drawn with
    /// [`Painter::focus_contrast`](crate::Painter::focus_contrast). Built-in
    /// focus outlines do not read this role.
    FocusRingContrast,
    /// Resting enabled action-control fill. Disabled framed `Button`s
    /// and dropdowns use `Surface` with an `Outline` border instead.
    Button,
    /// Hovered action control fill.
    ButtonHover,
    /// Text on resting or hovered enabled buttons. Follows `OnSurface` by default.
    /// Disabled `Button` content uses `Muted`.
    OnButton,
    /// Fill of an action control while it is pressed: buttons, inline toggles,
    /// stepper buttons, a chip's remove button and an activatable swatch's
    /// outline. Follows `Primary` by default, so a pressed control takes the
    /// accent; an inline toggle that is on already has it and shows a step away
    /// from it while the two are equal. Override it when the accent is too close to `Button` for a press
    /// to show.
    ButtonPressed,
    /// Text and icons on `ButtonPressed`. Follows `OnPrimary` by default,
    /// keeping the pressed pair readable wherever `Primary` and `OnPrimary` are.
    OnButtonPressed,
    /// Fill of the segments of a segmented choice that are not chosen.
    Tab,
    /// Fill of the chosen segment of a segmented choice, of a read-only inline
    /// toggle that is on and of an expanded tool window's stripe button. A tab strip
    /// uses neither fill: its selected title is outlined in `Divider` with a
    /// `Primary` accent.
    TabSelected,
    /// Text of tab titles, segments and stripe buttons. Follows `OnSurface`
    /// by default.
    OnTab,
    /// Fill behind the selected rows of a list, a tree, a table or a file
    /// browser. Selection
    /// stays while the pointer and the keyboard move elsewhere, so it is
    /// quieter than `Primary`, which marks the row a menu or a choice popup
    /// would act on, and separate from `TabSelected`, which marks the chosen
    /// segment or expanded tool window. A list, tree, table or file browser uses
    /// it while keyboard focus is elsewhere.
    Selection,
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
    SelectionFocused,
    /// Text and icons on `Selection` and `SelectionFocused`. Follows
    /// `OnSurface` by default, so a selected row keeps the color of the rows
    /// around it. Also the band around the active row or cell of a selection.
    OnSelection,
    /// Resting border of panels and floating surfaces, visible without
    /// selection or focus. Follows `Divider` by default; override it to frame
    /// floating surfaces more strongly than separators.
    PanelBorder,
    /// Fixed panel and noninteractive content separators.
    Divider,
    /// Fill of tooltip help, the base of `PaintRole::TooltipBackground`.
    /// Follows `Surface` by default.
    Tooltip,
    /// Text on tooltip help. Follows `OnSurface` by default.
    OnTooltip,
    /// Outline of tooltip help. Follows `Divider` by default, as
    /// `PanelBorder` does, so help is framed like the other floating panels
    /// until either role is overridden.
    TooltipBorder,
    /// Resting resize grip, distinct from a fixed separator.
    ResizeHandle,
    /// Hovered resize grip and track.
    ResizeHandleHover,
    /// Static neutral fill for noninteractive content such as table cells, tiles
    /// and region panels. Visually distinct from `Button`, so it does not read as
    /// an action.
    SurfaceContainer,
    /// Text and icons on SurfaceContainer. Follows `OnSurface` by default.
    OnSurfaceContainer,
    /// Static, subdued Primary-tinted fill for highlighted noninteractive content.
    PrimaryContainer,
    /// Text and icons on PrimaryContainer. Follows `OnSurface` by default.
    OnPrimaryContainer,
    /// Static, subdued Secondary-tinted fill.
    SecondaryContainer,
    /// Text and icons on SecondaryContainer. Follows `OnSurface` by default.
    OnSecondaryContainer,
    /// Static, subdued fill for error banners and callouts.
    ErrorContainer,
    /// Text and icons on ErrorContainer. Follows `OnSurface` by default.
    OnErrorContainer,
    /// Static, subdued fill for warning banners and callouts.
    WarningContainer,
    /// Text and icons on WarningContainer. Follows `OnSurface` by default.
    OnWarningContainer,
    /// Static, subdued fill for informational banners and callouts.
    InfoContainer,
    /// Text and icons on InfoContainer. Follows `OnSurface` by default.
    OnInfoContainer,
    /// Static, subdued fill for success banners and callouts.
    SuccessContainer,
    /// Text and icons on SuccessContainer. Follows `OnSurface` by default.
    OnSuccessContainer,
    /// Fill behind selected text in editors and labels.
    ///
    /// Selected text keeps the surrounding foreground weight instead of inverting
    /// to an accent fill, so a selection inside a paragraph stays as readable as
    /// the text around it. Distinct from `Primary`, which marks an active control.
    TextSelection,
    /// Text and icons on TextSelection. Follows `OnSurface` by default, so
    /// selected text keeps the color of the text around it.
    OnTextSelection,
    /// Resting scrollbar thumb. Translucent in the built-in palettes, so the bar
    /// stays in view without covering the content beneath it.
    ScrollbarThumb,
    /// Scrollbar thumb while the pointer is over its bar or dragging it. More
    /// opaque than `ScrollbarThumb` in the built-in palettes, which is how the
    /// bar shows that it can be dragged.
    ScrollbarThumbHover,
    /// Link text on the surrounding `Surface` or `Background`. Distinct from
    /// `OnSurface` so a link reads as navigation, and kept at a WCAG contrast
    /// ratio of at least 4.5:1 on both in the built-in palettes.
    Link,
    /// Matched text inside ordinary text, such as what a search or filter
    /// found, from [`RichText::highlighted`](crate::RichText::highlighted).
    /// Differs from `OnSurface` in hue, and is kept at a WCAG contrast ratio of
    /// at least 4.5:1 on `Surface`, `SurfaceHover` and `Background` in the
    /// built-in palettes.
    Highlight,
    /// Veil a modal surface draws over the content it blocks: a modal
    /// `Dialog` and a modal quick pick fill the region
    /// they are laid out over with it, beneath their own panel, which is
    /// the window for an application-modal surface. Translucent black in both
    /// built-in modes and unchanged by seed colors; an override's alpha is
    /// kept, so a transparent color removes the dimming without changing what
    /// the surface blocks.
    Scrim,
    /// Outer drop-shadow color used by built-in elevated surfaces (popovers,
    /// menus, selects, dialogs, toasts, decorated floating windows and floating
    /// tool-window frames). Translucent black in both built-in modes (stronger
    /// in dark mode, softer in light mode) and unchanged by seed colors; an
    /// override's alpha is kept, so a transparent color disables built-in
    /// surface shadows cleanly.
    Shadow,
}

crate::tables::variant_list! {
    pub(crate) const COLOR_ROLES: ColorRole = [
        Primary,
        OnPrimary,
        Secondary,
        OnSecondary,
        Error,
        OnError,
        Warning,
        OnWarning,
        Info,
        OnInfo,
        Success,
        OnSuccess,
        Background,
        Surface,
        OnSurface,
        SurfaceHover,
        Muted,
        Outline,
        FocusRing,
        FocusRingContrast,
        Button,
        ButtonHover,
        OnButton,
        ButtonPressed,
        OnButtonPressed,
        Tab,
        TabSelected,
        OnTab,
        Selection,
        SelectionFocused,
        OnSelection,
        PanelBorder,
        Divider,
        Tooltip,
        OnTooltip,
        TooltipBorder,
        ResizeHandle,
        ResizeHandleHover,
        SurfaceContainer,
        OnSurfaceContainer,
        PrimaryContainer,
        OnPrimaryContainer,
        SecondaryContainer,
        OnSecondaryContainer,
        ErrorContainer,
        OnErrorContainer,
        WarningContainer,
        OnWarningContainer,
        InfoContainer,
        OnInfoContainer,
        SuccessContainer,
        OnSuccessContainer,
        TextSelection,
        OnTextSelection,
        ScrollbarThumb,
        ScrollbarThumbHover,
        Link,
        Highlight,
        Scrim,
        Shadow,
    ];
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
    Own { dark: Color, light: Color },
    Follows(ColorRole),
}
const fn own(dark: Color, light: Color) -> Source {
    Source::Own { dark, light }
}
const fn follows(source: ColorRole) -> Source {
    Source::Follows(source)
}

/// Built-in defaults by role. Rows may appear in any order; [`COLOR_SOURCES`]
/// places each at its role's index, and its const evaluation rejects missing or
/// duplicated roles and a follower whose source follows another role.
#[rustfmt::skip]
const COLOR_DEFAULTS: [(ColorRole, Source); COLOR_ROLE_COUNT] = [
//   role                              dark                    light
    (ColorRole::Primary,              own(Color::ACCENT,          c(0.025, 0.16, 0.55))),
    (ColorRole::OnPrimary,            own(Color::BACKGROUND,      c(1.0, 1.0, 1.0))),
    (ColorRole::Secondary,            own(c(0.45, 0.20, 0.75),    c(0.30, 0.055, 0.46))),
    (ColorRole::OnSecondary,          own(Color::BACKGROUND,      c(1.0, 1.0, 1.0))),
    (ColorRole::Error,                own(c(0.95, 0.30, 0.26),    c(0.55, 0.025, 0.035))),
    (ColorRole::OnError,              own(Color::BACKGROUND,      c(1.0, 1.0, 1.0))),
    (ColorRole::Warning,              own(c(0.95, 0.48, 0.06),    c(0.34, 0.09, 0.0))),
    (ColorRole::OnWarning,            own(Color::BACKGROUND,      c(1.0, 1.0, 1.0))),
    (ColorRole::Info,                 own(c(0.08, 0.48, 0.65),    c(0.02, 0.20, 0.34))),
    (ColorRole::OnInfo,               own(Color::BACKGROUND,      c(1.0, 1.0, 1.0))),
    (ColorRole::Success,              own(c(0.08, 0.55, 0.22),    c(0.02, 0.22, 0.065))),
    (ColorRole::OnSuccess,            own(Color::BACKGROUND,      c(1.0, 1.0, 1.0))),
    (ColorRole::Background,           own(Color::BACKGROUND,      c(0.92, 0.94, 0.97))),
    (ColorRole::Surface,              own(Color::SURFACE,         c(1.0, 1.0, 1.0))),
    (ColorRole::OnSurface,            own(Color::TEXT,            c(0.015, 0.02, 0.03))),
    (ColorRole::SurfaceHover,         own(Color::SURFACE_HOVER,   c(0.71, 0.76, 0.84))),
    (ColorRole::Muted,                own(c(0.57, 0.61, 0.68),    c(0.10, 0.13, 0.17))),
    (ColorRole::Outline,              own(Color::MUTED,           c(0.24, 0.28, 0.34))),
    (ColorRole::FocusRing,            own(c(0.20, 0.54, 1.0),     c(0.01, 0.075, 0.36))),
    (ColorRole::FocusRingContrast,    own(Color::BACKGROUND,      c(1.0, 1.0, 1.0))),
    (ColorRole::Button,               own(Color::BUTTON,          c(0.46, 0.58, 0.77))),
    (ColorRole::ButtonHover,          own(Color::BUTTON_HOVER,    c(0.36, 0.48, 0.68))),
    (ColorRole::OnButton,             follows(ColorRole::OnSurface)),
    (ColorRole::ButtonPressed,        follows(ColorRole::Primary)),
    (ColorRole::OnButtonPressed,      follows(ColorRole::OnPrimary)),
    (ColorRole::Tab,                  own(Color::TAB,             c(0.84, 0.87, 0.92))),
    (ColorRole::TabSelected,          own(Color::TAB_SELECTED,    c(0.64, 0.77, 0.95))),
    (ColorRole::OnTab,                follows(ColorRole::OnSurface)),
    (ColorRole::Selection,            own(c(0.045, 0.095, 0.17),  c(0.64, 0.77, 0.95))),
    (ColorRole::SelectionFocused,     own(c(0.024, 0.096, 0.255), c(0.55, 0.79, 1.0))),
    (ColorRole::OnSelection,          follows(ColorRole::OnSurface)),
    (ColorRole::PanelBorder,          follows(ColorRole::Divider)),
    (ColorRole::Divider,              own(c(0.20, 0.24, 0.30),    c(0.30, 0.35, 0.43))),
    (ColorRole::Tooltip,              follows(ColorRole::Surface)),
    (ColorRole::OnTooltip,            follows(ColorRole::OnSurface)),
    (ColorRole::TooltipBorder,        follows(ColorRole::Divider)),
    (ColorRole::ResizeHandle,         own(c(0.40, 0.46, 0.55),    c(0.16, 0.21, 0.28))),
    (ColorRole::ResizeHandleHover,    own(c(0.60, 0.68, 0.78),    c(0.055, 0.11, 0.20))),
    (ColorRole::SurfaceContainer,     own(c(0.028, 0.034, 0.047), c(0.78, 0.82, 0.88))),
    (ColorRole::OnSurfaceContainer,   follows(ColorRole::OnSurface)),
    (ColorRole::PrimaryContainer,     own(c(0.03, 0.07, 0.16),    c(0.70, 0.80, 1.0))),
    (ColorRole::OnPrimaryContainer,   follows(ColorRole::OnSurface)),
    (ColorRole::SecondaryContainer,   own(c(0.08, 0.035, 0.13),   c(0.85, 0.72, 0.95))),
    (ColorRole::OnSecondaryContainer, follows(ColorRole::OnSurface)),
    (ColorRole::ErrorContainer,       own(c(0.14, 0.02, 0.025),   c(1.0, 0.72, 0.70))),
    (ColorRole::OnErrorContainer,     follows(ColorRole::OnSurface)),
    (ColorRole::WarningContainer,     own(c(0.13, 0.07, 0.01),    c(1.0, 0.85, 0.55))),
    (ColorRole::OnWarningContainer,   follows(ColorRole::OnSurface)),
    (ColorRole::InfoContainer,        own(c(0.02, 0.08, 0.11),    c(0.70, 0.90, 1.0))),
    (ColorRole::OnInfoContainer,      follows(ColorRole::OnSurface)),
    (ColorRole::SuccessContainer,     own(c(0.02, 0.09, 0.04),    c(0.72, 0.95, 0.75))),
    (ColorRole::OnSuccessContainer,   follows(ColorRole::OnSurface)),
    (ColorRole::TextSelection,        own(c(0.03, 0.10, 0.34),    c(0.55, 0.72, 0.98))),
    (ColorRole::OnTextSelection,      follows(ColorRole::OnSurface)),
    (ColorRole::ScrollbarThumb,       own(ca(0.60, 0.68, 0.78, 0.35), ca(0.05, 0.08, 0.13, 0.45))),
    (ColorRole::ScrollbarThumbHover,  own(ca(0.60, 0.68, 0.78, 0.8),  ca(0.05, 0.08, 0.13, 0.80))),
    (ColorRole::Link,                 own(c(0.30, 0.55, 1.0),     c(0.02, 0.12, 0.55))),
    (ColorRole::Highlight,            own(c(0.95, 0.55, 0.08),    c(0.25, 0.08, 0.0))),
    (ColorRole::Scrim,                own(ca(0.0, 0.0, 0.0, 0.35), ca(0.0, 0.0, 0.0, 0.35))),
    (ColorRole::Shadow,               own(ca(0.0, 0.0, 0.0, 0.55), ca(0.0, 0.0, 0.0, 0.25))),
];

/// [`COLOR_DEFAULTS`] indexed by role.
pub(crate) const COLOR_SOURCES: [Source; COLOR_ROLE_COUNT] = {
    let mut sources = [None; COLOR_ROLE_COUNT];
    let mut index = 0;
    while index < COLOR_DEFAULTS.len() {
        let (role, source) = COLOR_DEFAULTS[index];
        assert!(
            sources[role as usize].is_none(),
            "color role has two defaults"
        );
        sources[role as usize] = Some(source);
        index += 1;
    }
    let mut resolved = [Source::Follows(ColorRole::Primary); COLOR_ROLE_COUNT];
    index = 0;
    while index < COLOR_ROLE_COUNT {
        resolved[index] = match sources[index] {
            Some(source) => source,
            None => panic!("color role has no default"),
        };
        index += 1;
    }
    index = 0;
    while index < COLOR_ROLE_COUNT {
        if let Source::Follows(source) = resolved[index] {
            assert!(
                matches!(resolved[source as usize], Source::Own { .. }),
                "a followed color role must have its own default"
            );
        }
        index += 1;
    }
    resolved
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
            mode,
            generated: Some(Generated {
                origin: Origin::Seeds { primary, secondary },
                colors: seed::generate(mode, primary, secondary),
            }),
            overrides: [None; COLOR_ROLE_COUNT],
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
            mode: base::mode(background, text),
            generated: Some(Generated {
                origin: Origin::Base {
                    background,
                    text,
                    accent,
                },
                colors,
            }),
            overrides: [None; COLOR_ROLE_COUNT],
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
            Source::Own { dark, light } => match &self.generated {
                Some(generated) => generated.colors[role as usize],
                None => match self.mode {
                    ThemeMode::Dark => dark,
                    ThemeMode::Light => light,
                },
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
    crate::painting::painter::const_linear_rgb(red, green, blue)
}
/// A translucent palette color, with straight alpha.
const fn ca(red: f32, green: f32, blue: f32, alpha: f32) -> Color {
    crate::painting::painter::const_linear_rgba(red, green, blue, alpha)
}
