Appearance is shared state the runtime tracks like any binding: palettes and
color roles, density metrics, the application zoom, fonts and icons. A change
repaints or remeasures only the components that read what changed. Drawing goes
through [`Painter`], whose paths, text, icons and images are cached
independently of the graphics adapter; shapes are retained as commands and
computed by the renderer, with no rasterized coverage cached for them.

# Themes and color roles

Each runtime starts in dark mode with built-in dark and light palettes. The shared
[`ThemeManager`] changes modes and overrides colors on the UI thread. Overrides are
stored independently per mode. `Primary`, `Secondary`, `Error`, `Warning`, `Info`
and `Success` have explicit `On…` foreground roles; backgrounds, panels, buttons,
tabs and muted text have their own tokens. Some roles follow another by default,
which [`ColorRole::follows`] reports: the foregrounds of buttons, tabs, selections
and the subdued `*Container` fills follow `OnSurface`, `PanelBorder` follows
`Divider`, and pressed action controls follow the accent pair through
`ButtonPressed` and `OnButtonPressed`. A follower takes its source's current
color until it is overridden itself, and [`Palette::with_default_color`] makes it
follow again. Following copies a color; overrides never generate other colors.
Keyboard focus has its own roles, so overriding `Primary` recolors the accent and
pressed controls without changing the focus ring. The focus ring is drawn
inward as one `FocusRing` stroke at `FocusWidth` on all fills. Choose a focus
color distinct from both the surrounding surface and pressed controls. A custom component draws the same ring with
`Painter::focus_ring` and the focused element's bounds and shape.

A modal `Dialog` or quick pick dims the content it blocks with `Scrim`, a
translucent black in both built-in modes. Override it per mode to tint or
strengthen the veil; its alpha is kept as given.

Disabled framed `Button`s share the neutral inactive field frame: `Surface`,
`Muted` and an inward `Outline` at `BorderWidth`; enabled buttons retain
`Button`/`ButtonHover`/`ButtonPressed`. These palette roles are shared with fields
and panels. To change the disabled button's fill alone, set the paint role
`PaintRole::ButtonFrameDisabled`; its text and outline keep the shared roles. Empty or all-fixed-disabled framed
Menu triggers inherit this treatment. Frameless disabled buttons, including
icon-menu triggers, retain text/icon-only presentation. A zero BorderWidth
omits the outline; a width reaching half the smaller extent fills the shape,
following the ordinary inward-stroke contract. Custom themes own the resulting
contrast. The button's size and permission behavior are unchanged.

```rust
use pert_ui::{Button, Color, ColorRole, Component, Constraints, DrawError, Element,
              MeasureContext, Painter, Palette, Rect, Row, Runtime, RuntimeError, Size,
              ThemeMode, UpdateContext};

// External components use the same tracked color lookup as built-in controls.
// A leaf measures its own extent; without `measure` it would be given no space.
struct Accent;
impl Component for Accent {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(24.0, 24.0)?)
    }
    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        painter.fill_rect(Rect::new(0.0, 0.0, 24.0, 24.0)?,
                          painter.color(ColorRole::Primary));
        Ok(())
    }
}
let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(
    pert_ui::FontData::from_static(pert_ui_noto::SANS),
    pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO),
)?);
let theme = ui.theme();
// Color::from_linear takes linear channels, not sRGB bytes.
let light = Palette::light()
    .with_color(ColorRole::Primary, Color::from_linear(0.30, 0.04, 0.40, 1.0)?)
    .with_color(ColorRole::OnPrimary, Color::from_linear(1.0, 1.0, 1.0, 1.0)?);
theme.set_palette(ThemeMode::Light, light)?;
theme.set_mode(ThemeMode::Light)?;
let content = ui.mount_tree(Element::new("content", Row::new([
    Element::new("accent", Accent),
    Element::new("toggle", Button::new("Toggle theme", move |_| {
        let next = match theme.mode()? {
            ThemeMode::Dark => ThemeMode::Light,
            ThemeMode::Light => ThemeMode::Dark,
        };
        theme.set_mode(next).map(|_| ())
    })),
])))?;
// Native App performs flush/paint and schedules presentation automatically.
ui.flush(std::time::Duration::ZERO)?;
assert_eq!(ui.paint()?.background(), light.color(ColorRole::Background));
let accent = ui.find(&content, &["accent"])?.ok_or("the accent is mounted")?;
let bounds = ui.bounds(&accent)?.ok_or("the accent is laid out")?;
assert_eq!((bounds.width(), bounds.height()), (24.0, 24.0));
# Ok::<(), Box<dyn std::error::Error>>(())
```

In [`App::new`], use the supplied runtime in the same way. A theme edit invalidates
only components that painted with a changed role; hidden components refresh when
shown. This does not rebuild the tree or invalidate layout/text masks. Reads via
[`ThemeManager::palette`] are untracked snapshots; use [`Painter::color`] for adaptive
drawing. [`Label::color_role`] and [`Container::background_role`] select roles, while
[`Label::color`] and [`Container::background`] provide fixed per-component overrides.
[`Container::background_role_signal`] follows a binding of a role instead, for a
fill that marks state, such as the selected strip of a mixer; a change of the
binding or of the theme repaints it without layout.
The last literal/role builder wins. Existing [`Color`] constants stay fixed.

## A complete theme

A [`Theme`] holds both palettes, the surface recipes and every density's
measurements in one value. [`ThemeManager::set_theme`] installs it in one step and
keeps the mode and density the person chose; [`ThemeManager::update_theme`]
changes several parts at once, and [`Theme::default`] is the built-in look.
[`ThemeManager::theme_binding`] follows every edit, also of the mode and
densities that are not shown.

```rust
use pert_ui::{Color, ColorRole, FontSource, Runtime, Theme, ThemeMode};

let ui = Runtime::with_fonts(FontSource::none());
let theme = ui.theme();
let contrast = Theme::default()
    .with_color(ThemeMode::Dark, ColorRole::Outline, Color::WHITE)
    .with_color(ThemeMode::Light, ColorRole::Outline, Color::from_srgb8(0, 0, 0, 255));
let previous = theme.theme()?;
theme.set_theme(contrast)?;
// Return to the earlier look, whatever it was.
theme.set_theme(previous)?;
# Ok::<(), pert_ui::RuntimeError>(())
```

## Seed palettes

[`Palette::from_seeds`] recolors a mode's built-in palette from a brand color,
and optionally a second one for the `Secondary` roles. The accent roles take the
seed's hue and colorfulness, neutral backgrounds, surfaces and controls take
its hue as strongly as the built-in neutrals are blue, which is clearly visible
in the dark palette, and status colors keep their built-in values. Every generated
color keeps its built-in luminance, so the contrasts of the built-in palettes
hold for any seed; the seed's own lightness is not used. The result is an
ordinary palette: overrides apply on top, followers follow, and
[`Palette::with_default_color`] returns a role to its seeded value. Seed both
modes, since the manager stores them separately.

```rust
use pert_ui::{Color, ColorRole, OpaqueColor, Palette, Runtime, ThemeMode};

let ui = Runtime::with_fonts(pert_ui::FontSource::none());
let theme = ui.theme();
let brand = OpaqueColor::try_from(Color::from_linear(0.05, 0.45, 0.30, 1.0)?)?;
for mode in [ThemeMode::Dark, ThemeMode::Light] {
    theme.set_palette(mode, Palette::from_seeds(mode, brand, None))?;
}
// The exact brand color is an explicit override with its own contrast choice:
// this one is too light for the seeded white text, so it gets dark text.
let light = theme.palette(ThemeMode::Light)?
    .with_color(ColorRole::Primary, Color::from(brand))
    .with_color(ColorRole::OnPrimary, Color::from_linear(0.0, 0.0, 0.0, 1.0)?);
let fill = OpaqueColor::try_from(light.color(ColorRole::Primary))?;
let text = OpaqueColor::try_from(light.color(ColorRole::OnPrimary))?;
assert!(text.contrast_ratio(fill) >= 4.5);
theme.set_palette(ThemeMode::Light, light)?;
# Ok::<(), Box<dyn std::error::Error>>(())
```

Luminance contrast does not measure hue. A seed close to a status hue makes the
accent resemble that status: a light red seed gives a light-mode `Primary` of
about (0.57, 0.05, 0.01) in linear RGB beside the built-in `Error` of
(0.55, 0.025, 0.035), so an action and an error look nearly alike, and a green
seed does the same beside `Success`. Choose a seed away from the status hues,
or override `Primary` or the status role. Without a secondary seed,
`Secondary` keeps the built-in hue distance from the accent, and a gray seed
makes both gray.

## Your own background and text

Seeds keep the built-in lightness of every color. When an application has its own
background and text colors, [`Palette::from_base`] makes the rest from those two
and an accent. The palette is dark or light by which of the two is lighter, and
the text contrasts its documentation lists hold for every base it accepts. Text
and background need [`Palette::MINIMUM_BASE_CONTRAST`]; below that it returns
[`PaletteError`].

```rust
use pert_ui::{Color, FontSource, OpaqueColor, Palette, Runtime, ThemeMode};

let color = |hex| -> Result<OpaqueColor, Box<dyn std::error::Error>> {
    Ok(OpaqueColor::try_from(Color::from_hex(hex)?)?)
};
let paper = Palette::from_base(color("#fbf1c7")?, color("#3c3836")?, color("#af3a03")?)?;
let ui = Runtime::with_fonts(FontSource::none());
assert_eq!(paper.mode(), ThemeMode::Light);
ui.theme().set_palette(paper.mode(), paper)?;
# Ok::<(), Box<dyn std::error::Error>>(())
```

Custom graphics adapters must clear to `DisplayList::background()` before drawing
its commands. Custom hosts check
[`HostIntegration::needs_paint`](crate::host::HostIntegration::needs_paint) after events/flushes;
a background-only edit can require presentation without component updates.
An unchanged runtime schedules no theme timer. `needs_paint` scans mounted entries
for visible drawing damage. Theme writes compare the fixed palette and visit
registered painters; this is ordinary UI work, not a callback-safe API.
System preference detection, subtree theme providers, persistence, typography and
spacing overrides are outside this color-theme API. Foreground contrast remains
an explicit application choice when overriding colors; measure it with
[`OpaqueColor::contrast_ratio`].

[`Color`] provides the arithmetic a custom component needs on resolved colors,
in linear light. [`Color::with_alpha`] replaces alpha, while
[`Color::scale_alpha`] fades a color and keeps the translucency a role already
has. [`Color::mix`] interpolates premultiplied channels, and [`Color::over`]
composites onto an [`OpaqueColor`]. Contrast is defined only for opaque colors,
so a translucent color is measured after compositing it over what lies behind
it. The measurements report; they never adjust or refuse a palette.

```rust
use pert_ui::{ColorRole, OpaqueColor, Palette};
let palette = Palette::light();
let surface = OpaqueColor::try_from(palette.color(ColorRole::Surface))?;
// A hover veil drawn at 40% of the role's own opacity, as it appears on screen.
let hover = palette.color(ColorRole::Primary).scale_alpha(0.4)?.over(surface);
let text = OpaqueColor::try_from(palette.color(ColorRole::OnSurface))?;
assert!(text.contrast_ratio(surface) >= 4.5);
assert!(hover.contrast_ratio(surface) > 1.0);
# Ok::<(), Box<dyn std::error::Error>>(())
```

Built-in `Muted` supports normal-size text on `Background`, `Surface` and
`SurfaceHover` at a minimum 4.5:1 contrast. Selected list, tree and table rows
use `Selection`, and `SelectionFocused` while their collection has keyboard
focus; a highlighted QuickPick row uses `SelectionFocused`, with `OnSelection` for the
quick pick's enabled names and details; `TabSelected` marks the chosen
segment or expanded tool window, a tab strip outlines its selected title in `Divider` with a
`Primary` accent, and `Primary` also marks the row a menu or choice popup acts on. Spinner animation multiplies
its dot opacity by the configured `Primary` alpha, including reduced motion.

# Density and measurements

Dark/light mode and density are independent. Standard density is the default.
Compact and Comfortable change spacing and control sizes while retaining text
sizes. Local fixed lengths ignore density; theme role overrides remain live.

```rust
use pert_ui::{Density, prelude::*};
let mut ui = Runtime::with_fonts(FontSource::fixed(
    FontData::from_static(pert_ui_noto::SANS),
    FontData::from_static(pert_ui_noto::SANS_MONO),
)?);
let theme = ui.theme();
theme.set_density(Density::Compact)?;
let metrics = theme.metrics(Density::Compact)?
    .with_metric(MetricRole::GroupPadding, Length::from(10))?;
theme.set_metrics(Density::Compact, metrics)?;
ui.mount_tree(Element::new("content",
    Container::new(Element::new("groups",
        Column::new([Element::new("group", Group::titled("Settings",
            Element::new("label", Label::new("Ready"))))])
            .gap(MetricRole::SectionGap)))
        .padding(MetricRole::ContentMargin)))?;
ui.flush(std::time::Duration::ZERO)?;
ui.paint()?;
# Ok::<(), Box<dyn std::error::Error>>(())
```

Each density stores every measurement, also those that do not vary with spacing.
[`Theme::with_metric_in_all_densities`] sets one in all three, so a corner radius,
a line width or a text size stays the same when the density changes:

```rust
use pert_ui::{FontSource, Length, MetricRole, Runtime};
let ui = Runtime::with_fonts(FontSource::none());
ui.theme().update_theme(|theme| {
    Ok(theme
        .with_metric_in_all_densities(MetricRole::CornerRadius, Length::from(8))?
        .with_metric_in_all_densities(MetricRole::BodySize, Length::from(15))?)
})?;
# Ok::<(), pert_ui::RuntimeError>(())
```

Custom components read [`MeasureContext::metric`] during layout or [`Painter::metric`]
for paint-only measurements. Changes invalidate just their readers and affected
layout dependents. Hidden components defer work until shown. No timer is added.

# Boundaries, shapes and application zoom

Groups have a rounded border even without a title or focus. [`Group::frameless`]
removes the outline explicitly. RegionLayout regions have a Surface background and
share their dividing line. Fixed boundaries keep that line; resizable boundaries
add a grip, hover feedback and a directional OS cursor. Locking preserves the
allocation. [`Divider`] is a noninteractive separator for ordinary content.
A tab strip paints no background: the selected title is joined to its content by an
outline with rounded upper corners that the baseline beneath the strip leaves open, with
an accent along its upper edge, and the focus ring follows that outline. Hit regions remain rectangular and do not overlap adjacent tabs.

Application zoom is independent of density and color mode, and defaults to 100%.
It accepts 75–200%. The desktop host combines it with native DPI automatically,
including pointer/pixel-scroll conversion and sharp text preparation. Physical
window size remains unchanged; content wraps or scrolls in the new logical space.
Zoom and geometry-affecting theme changes cancel active input before relayout.
Selection, stable widget IDs, physical key state and split preferences are retained.
The workspace document captures the zoom; hosts decide when to store it and own
any zoom keyboard shortcuts.

```rust
use pert_ui::{UiZoom, Viewport, prelude::*};
let mut ui = Runtime::with_fonts(FontSource::fixed(
    FontData::from_static(pert_ui_noto::SANS),
    FontData::from_static(pert_ui_noto::SANS_MONO),
)?);
ui.set_viewport(Viewport::new(800.0, 600.0, 1.5)?)?; // native size/DPI, before zoom
let settings = ui.ui_settings();
settings.set_zoom(UiZoom::new(1.25)?)?;
ui.mount_tree(Element::new("group", Group::titled("Appearance",
    Element::new("content", Column::new([
        Element::new("label", Label::new("Readable at any density")),
        Element::new("divider", Divider::new()),
        Element::new("reset", Button::new("Reset zoom", move |_| {
            settings.set_zoom(UiZoom::default()).map(|_| ())
        })),
    ])))))?;
ui.flush(std::time::Duration::ZERO)?;
assert_eq!(ui.paint()?.viewport().scale(), 1.875);
# Ok::<(), Box<dyn std::error::Error>>(())
```

# Shadows, glows and outlines

For a fade or hover effect, retain a [`Transition`] and call
[`Transition::update`] with the desired value each update. This follows the
motion preference and stops requesting frames at the target. For a continuous
animation, use [`UpdateContext::animate`] directly.

One [`Shadow`] value (offset, blur radius and spread, in logical pixels)
describes every shadow. [`Container::shadow`] casts it from the container's
box; [`Label::shadow`] and [`Label::shadow_role`] from the label's text, which
gives a drop shadow with an offset and a blur, a glow with a blur and a
spread, and an outline with a spread alone. A custom component casts it from
a shape with [`Painter::shadow_shape`], from text with
[`TextLayout::paint_shadow`], from a path with [`Painter::shadow_path`] and
from a coverage mask with [`Painter::shadow_mask`], recording the shadow
before what casts it. For a recessed edge call [`Painter::inner_shadow_shape`]
after the fill. Its rim stays inside the shape. Shadows never change layout.
An outer shadow reaches past its
component's bounds up to the enclosing clip. Text, path and mask shadows are
derived from their coverage once and reused while nothing they depend on
changes.

```rust
use pert_ui::prelude::*;
let outline = Shadow::new(Length::new(0.0)?).with_spread(1.5)?;
let glow = Shadow::new(Length::new(8.0)?).with_spread(1.0)?;
let mut ui = Runtime::with_fonts(FontSource::fixed(
    FontData::from_static(pert_ui_noto::SANS),
    FontData::from_static(pert_ui_noto::SANS_MONO),
)?);
ui.mount_tree(Element::new("titles", Column::new([
    Element::new("outlined", Label::new("Outlined")
        .style(TextStyle::Heading)
        .shadow_role(outline, ColorRole::Surface)),
    Element::new("glowing", Label::new("Armed")
        .style(TextStyle::Heading)
        .shadow_role(glow, ColorRole::Primary)),
])))?;
ui.flush(std::time::Duration::ZERO)?;
# Ok::<(), Box<dyn std::error::Error>>(())
```

# Text coverage modes

[`UiSettings::set_text_rendering`] chooses between the default quarter-pixel
horizontal phase run mask (`PhaseLine`, snapped vertically to whole physical
pixels) and the single retained line mask (`LineMask`). The setting applies to
ordinary widget text on both CPU and GPU, belongs to one runtime, and is not
persisted by the library. Switching repaints text while retaining its layout
and caret geometry.

```rust
use pert_ui::{TextRenderingMode, Viewport, prelude::*};
let mut ui = Runtime::with_fonts(FontSource::fixed(
    FontData::from_static(pert_ui_noto::SANS),
    FontData::from_static(pert_ui_noto::SANS_MONO),
)?);
ui.set_viewport(Viewport::new(480.0, 120.0, 1.0)?)?;
ui.mount_tree(Element::new("sample", Label::new("Compare text rendering")))?;
let settings = ui.ui_settings();
assert_eq!(settings.text_rendering()?, TextRenderingMode::PhaseLine);
settings.set_text_rendering(TextRenderingMode::LineMask)?;
ui.flush(std::time::Duration::ZERO)?;
let _frame = ui.paint()?;
# Ok::<(), Box<dyn std::error::Error>>(())
```

Custom widgets use the same shape, focus and cursor contracts. This complete
example uses a theme size in layout and a focus-sensitive rounded frame. Each
shape is one drawing command whose coverage the renderer computes per pixel,
so painting one rasterizes and caches nothing on the UI thread.

```rust
use pert_ui::{component::*, prelude::*};
struct CustomPanel;
impl Component for CustomPanel {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    fn measure(&self, cx: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
        Ok(Size::new(180.0, cx.metric(MetricRole::ControlHeight))?)
    }
    fn focusable(&self) -> bool { true }
    fn cursor(&self, _: Point) -> Option<CursorIcon> { Some(CursorIcon::Default) }
    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        let rect = Rect::from_size(painter.size());
        let radius = Length::new(painter.metric(MetricRole::CornerRadius))?;
        let width = Length::new(painter.metric(MetricRole::BorderWidth))?;
        let role = if painter.focus_within() { ColorRole::Primary } else { ColorRole::PanelBorder };
        painter.fill_shape(rect, Shape::rounded(radius), painter.color(ColorRole::Surface))?;
        painter.fill_triangle(
            [Point::new(4.0, 4.0)?,
             Point::new(16.0, 10.0)?,
             Point::new(4.0, 16.0)?],
            painter.color(ColorRole::Primary),
        )?;
        painter.stroke_shape(rect, Shape::rounded(radius), width, painter.color(role))?;
        Ok(())
    }
}
let mut ui = Runtime::with_fonts(FontSource::fixed(
    FontData::from_static(pert_ui_noto::SANS),
    FontData::from_static(pert_ui_noto::SANS_MONO),
)?);
ui.set_viewport(Viewport::new(300.0, 100.0, 1.0)?)?;
ui.mount_tree(Element::new("custom", CustomPanel))?;
ui.flush(std::time::Duration::ZERO)?;
ui.paint()?;
# Ok::<(), Box<dyn std::error::Error>>(())
```

# Library strings and number formats

The words the library itself shows, such as the editors' clipboard menu,
placeholders, accessibility names and refusal messages, come from a
replaceable [`UiStrings`] table keyed by [`StringRole`]. Install a
translated table with [`UiSettings::set_strings`]; the components that show
those words follow it without being described again, and text the
application gives a component itself is never replaced. [`NumberLocale`]
with [`NumberFormat::localized_decimal`] or
[`NumberFormat::localized_integer`] writes and parses numbers with an
application-chosen decimal separator and digit grouping.

[`Color`] holds linear channels. [`Color::from_srgb8`], [`Color::from_srgb`]
and [`Color::from_hex`] convert the gamma-encoded sRGB values and `#rrggbb`
text that design tools and users write, and [`Color::to_srgb8`],
[`Color::to_srgb`] and [`Color::to_hex`] convert back.

# Monospaced values

[`TextStyle::Monospace`] uses the runtime's [`FontRole::Monospace`] font at a
default 14 logical pixels, with the same 1.4 line spacing as body text. Ordinary
labels use [`FontRole::Body`]. Use this preset for aligned values, table cells
or code; it is a typography choice, not a table widget. A label wraps at its
allocated width, so use separate grid cells for structured tables.

```rust
use pert_ui::{Element, Label, Runtime, TextStyle, Viewport};
use std::time::Duration;
let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(
    pert_ui::FontData::from_static(pert_ui_noto::SANS),
    pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO),
)?);
ui.set_viewport(Viewport::new(320.0, 100.0, 1.0)?)?;
ui.mount_tree(Element::new("value", Label::new("0012   -1.50")
    .style(TextStyle::Monospace)))?;
ui.flush(Duration::ZERO)?;
let _scene = ui.paint()?;
# Ok::<(), Box<dyn std::error::Error>>(())
```

# Fonts, rich labels and icons

Native `App::new` defaults to operating-system font discovery through
`pert_ui::system_fonts()` (resolving [`FontRole::Body`] and
[`FontRole::Monospace`] lazily from installed desktop fonts with per-cluster
fallback for additional scripts). Built-in icons always use the minimal
built-in Material Icons Outlined subset shipped with `pert-ui-runtime` (Apache
2.0). Optional fixed fonts (such as `pert-ui-noto`, SIL OFL 1.1) and optional
full icon packs (`pert-ui-material-icons`, `pert-ui-material-symbols`) are
separate crates that applications opt into directly; distributing applications
must retain applicable font notices.

A runtime's [`FontSource`] is chosen once when it starts via
[`Runtime::with_fonts`] or `App::fonts` (where `App::new` defaults to
`pert_ui::system_fonts()`, while [`Runtime::with_fonts`] takes the source
explicitly so `pert-ui-runtime` stays OS-service-free). [`FontSource::fixed`]
and [`FontSource::fixed_families`] validate explicit body and monospace fonts
or multi-face families up front with system discovery disabled, while
[`FontSource::none`] starts with only the built-in icon font so an application
can register and assign its own fonts during initialization (both
[`FontRole::Body`] and [`FontRole::Monospace`] must be available after an `App`
initializer returns).

A runtime owns registrations. [`FontData::from_static`] borrows embedded bytes;
[`FontData::from_owned`] takes bytes loaded by the application. Single-face TTF/OTF
outline fonts are supported, including variable fonts (their `wght` axis follows
[`FontWeight`]; other variation axes remain at their defaults). Collections,
web fonts and color-only glyphs are unsupported. [`FontManager::register`]
registers one exact face and returns a stable UI-local [`FontId`] (for exact-face
[`TextSpan::font`] spans and [`FontManager::icon_glyph`]);
[`FontManager::register_family`] atomically registers an immutable multi-face
family of faces with distinct `(weight, width, style)` attributes and returns a
[`FontFamilyId`] (for [`FontRole`] defaults and [`TextSpan::font_family`]).
Equal internal font names do not overwrite earlier registrations, and a failed
registration leaves the registry unchanged. Up to
[`FontManager::MAX_CUSTOM_FAMILIES`] custom families and
[`FontManager::MAX_CUSTOM_FACES`] custom faces of at most
[`FontData::MAX_BYTES`] each are admitted, within the
[`FontManager::MAX_TOTAL_BYTES`] unique-byte total that includes initial source
fonts and the built-in icon font (counting shared [`FontData`] backing buffers
once).

This complete example registers a separate copy of the bundled monospace font;
an application can substitute its own [`FontData`] without changing the other calls:

```rust
use pert_ui::{FontData, FontFamilyId, FontRole, FontSource, Runtime};

let source = FontSource::fixed(
    FontData::from_static(pert_ui_noto::SANS),
    FontData::from_static(pert_ui_noto::SANS_MONO),
)?;
let ui = Runtime::with_fonts(source);
let fonts = ui.fonts();
let alternate = fonts.register(FontData::from_static(pert_ui_noto::SANS_MONO))?;
fonts.set_default(FontRole::Body, alternate.clone())?;
assert_eq!(
    fonts.default_font(FontRole::Heading)?,
    FontFamilyId::from(alternate)
);
fonts.reset_default(FontRole::Body)?;
# Ok::<(), Box<dyn std::error::Error>>(())
```

Heading inherits Body until separately overridden. Explicit segment fonts take
precedence over roles. Ordinary text then falls back to the runtime's initial
font source families (its body and monospace families, or an empty fallback list
under [`FontSource::none`]); registering custom fonts or assigning role defaults
does not append them to the fallback list. Remaining missing characters use the
missing-glyph mark. Literal tabs
are non-printing with their shaped advance and original Unicode analysis, not
aligned tab stops. A registered font's mixed tab/printable ligature keeps its
inseparable ink; [`TextLayout`] documents that exception and extent behavior. Registration alone
does not schedule work. Changed defaults remeasure only affected layout readers;
fixed-geometry [`Painter`] readers repaint. Hidden readers defer work. Handles are
weak, mutations obey the runtime's phase restrictions, and shutdown returns `Closed`.
Registrations remain immutable until shutdown; no unregister API is provided.

One [`RichText`] is a Unicode paragraph with styled segments, shared baseline,
bidirectional shaping and wrapping. Icons use IconSize, and `gap`/icon helpers use
IconGap. Span sizes are logical pixels before DPI and zoom. Preparation limits
include [`TextEditError::MAX_TEXT_BYTES`] of UTF-8, [`RichText::MAX_SEGMENTS`]
segments and the shared raster limits of [`TextLimit`]. Zero-area rasters
contribute no placement or bounds after cache admission. This checks dimensions,
not alpha pixels; transparent positive-area phase rasters can remain. Removing
an old blank edge may change fractional-edge sampling as mask extents change;
raw [`TextLayout`] coordinates and the wrapped [`TextArea`] presentation policy
are documented separately. Palette
changes recolor semantic spans without reshaping their coverage. Existing plain
and rich captions share one [`TextSource`], which also accepts a binding to
reactive rich content. Text fields continue to edit plain strings.

Use `TextStyle::Micro` for compact labels or `TextStyle::MonospaceMicro`
for compact numeric text. Both follow `MetricRole::MicroSize`, initially 10
logical pixels across densities. A rich span's `style` sets its live font role
and size together while preserving tint and weight. A subsequent `font_role`,
`size` or `weight` replaces that property.

Use [`FontWeight`] (validated finite weights in `1.0..=1000.0`, with named
constants such as `FontWeight::NORMAL`, `FontWeight::SEMIBOLD` and
`FontWeight::BOLD`), [`FontStyle`] (`Normal`, `Italic`, `Oblique`), and
[`TextFormat`] to set whole-text weight, slant, underline and strikethrough
across [`Label`], [`SelectableText`] and every custom text preparation entry
point (`MeasureContext::{text, rich_text, fitted_text, paragraph}`,
`Painter::{text, rich_text}` and `EventContext::{text, paragraph}`).
`TextFormat::with_style` (and `Label::style` / `SelectableText::style`) replaces
the base [`TextStyle`] while preserving explicit overrides. Inline [`TextSpan`]
settings override the surrounding format: `TextSpan::underline(false)` and
`TextSpan::strikethrough(false)` explicitly disable an inherited decoration on
a sub-span, while an inherited decoration color follows the span's resolved
foreground color. Variable fonts interpolate along their `wght`, `ital` and
`slnt` axes (clamping valid weights outside the font's axis extent, such as
`1000` on Noto Sans's `100..=900` axis), multi-face static families select an
available face using CSS-style font matching, upright fonts without a matching
italic face or slant axis apply a 14° clockwise synthetic oblique shear, and
single-face static fonts without a `wght` axis render at their native weight
(no synthetic faux bold). Inline and slot icons and gaps are unaffected by text
weight, slant or decorations. Underline and strikethrough decorations follow
font metrics, paint via thin lines (recoloring on theme palette changes without
reshaping when using a [`ColorRole`]), exclude trailing hanging whitespace on
wrapped lines, and do not cast shadows in `TextLayout::paint_shadow` /
`Label::shadow`. [`Link`] keeps its own paint-only interaction underline; pass
non-underlined content to avoid doubling it. Because weight, slant and
decoration changes can alter glyph advances, overhangs and line wrapping,
reserve column widths or row heights in layout where adjacent controls must not
shift.

```rust
use pert_ui::{Button, ColorRole, Column, Element, FontData, FontRole, FontSource, Icon, Label,
              RichText, Runtime, TextSpan, Viewport};
use std::time::Duration;

let source = FontSource::fixed(
    FontData::from_static(pert_ui_noto::SANS),
    FontData::from_static(pert_ui_noto::SANS_MONO),
)?;
let mut ui = Runtime::with_fonts(source);
ui.set_viewport(Viewport::new(400.0, 160.0, 1.25)?)?;
let mono = ui.fonts().default_font(FontRole::Monospace)?;
let title = RichText::new().icon(Icon::Settings).gap().text("Settings ")
    .span(TextSpan::new("42.00").style(pert_ui::TextStyle::Micro).font_family(mono).color_role(ColorRole::Warning));
ui.mount_tree(Element::new("content", Column::new([
    Element::new("title", Label::new(title)),
    Element::new("save", Button::new("Save", |_| Ok(())).leading_icon(Icon::Save)),
])))?;
ui.flush(Duration::ZERO)?;
assert!(!ui.paint()?.masks().is_empty());
# Ok::<(), Box<dyn std::error::Error>>(())
```

Standard icons are semantic roles. Every built-in select/submenu arrow, tab overflow
arrow, checkbox and radio indicator uses the same public font-icon path. Slider
tracks, switch geometry and resize grips remain geometric controls.
[`TextSource`] arguments, [`Choice::rich_label`], [`MenuItem::label`],
[`Tab::rich_title`] and boolean-control `label` accept the same content. Icon-only buttons require an
inspection name; compose [`Tooltip`] to show that name on hover/focus:

```rust
use pert_ui::{Button, Element, Icon, Runtime, Tooltip};

let mut ui = Runtime::with_fonts(pert_ui::FontSource::none());
ui.mount_tree(Element::new("close", Tooltip::new(
    Element::new("button", Button::icon(Icon::Close, "Close panel", |_| Ok(()))),
    "Close panel",
)))?;
# Ok::<(), pert_ui::RuntimeError>(())
```

An icon font swap needs a codepoint mapping because different fonts use different
characters for the same symbol. `icon_glyph` validates a character in one exact
registered font; no icon fallback occurs. For the complete Material Icons Outlined
or Material Symbols Outlined catalogs, register the optional
`pert-ui-material-icons` or `pert-ui-material-symbols` icon pack once during
startup and keep the handle for read-only lookups. `set_overrides` atomically
replaces all role overrides; omitted roles use the built-in subset for standard
`Icon` roles. Duplicate roles and foreign fonts reject the entire change.

```rust
use pert_ui::{Icon, Runtime};
use pert_ui_material_icons::MaterialIcons;

let ui = Runtime::with_fonts(pert_ui::FontSource::none());
let pack = MaterialIcons::register(&ui.fonts())?;
let alternate = pack.icon("expand_circle_down")?;
ui.icons().set(Icon::ChevronDown, alternate)?;
// Existing selects and custom uses of ChevronDown follow this mapping.
ui.icons().set_overrides([])?;
# Ok::<(), pert_ui::RuntimeError>(())
```

Custom widgets use [`MeasureContext::rich_text`] when content affects layout,
[`Painter::rich_text`] inside fixed geometry, and [`Painter::icon`] to fit icon ink
uniformly into reserved bounds. All produce ordinary public [`TextLayout`]/mask
commands; no shaping or renderer dependency appears in their signatures.

This custom label uses only the public extension points and retains its measured
layout, just like the built-in label:

```rust
use pert_ui::{ArrangeContext, Component, Constraints, DrawError, Element, Icon,
    MeasureContext, Painter, RichText, Runtime, RuntimeError, Size, TextLayout,
    TextStyle, UpdateContext, Viewport, ColorRole, Point};
use std::{cell::RefCell, time::Duration};

struct Caption {
    content: RichText,
    layout: RefCell<Option<TextLayout>>,
}
impl Component for Caption {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> { Ok(()) }
    fn measure(&self, cx: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        Ok(cx.rich_text(&self.content, space.width(), TextStyle::Body)?.size())
    }
    fn arrange(&self, cx: &mut ArrangeContext<'_>, size: Size) -> Result<(), RuntimeError> {
        *self.layout.borrow_mut() = Some(cx.measurement().rich_text(
            &self.content, Some(size.width()), TextStyle::Body,
        )?);
        Ok(())
    }
    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        if let Some(layout) = self.layout.borrow().as_ref() {
            layout.paint(painter, Point::ZERO, painter.color(ColorRole::OnSurface))?;
        }
        Ok(())
    }
}
let mut ui = Runtime::with_fonts(pert_ui::FontSource::fixed(
    pert_ui::FontData::from_static(pert_ui_noto::SANS),
    pert_ui::FontData::from_static(pert_ui_noto::SANS_MONO),
)?);
ui.set_viewport(Viewport::new(240.0, 80.0, 1.0)?)?;
ui.mount_tree(Element::new("caption", Caption {
    content: RichText::from("Details").leading_icon(Icon::Info),
    layout: RefCell::new(None),
}))?;
ui.flush(Duration::ZERO)?;
assert!(!ui.paint()?.masks().is_empty());
# Ok::<(), Box<dyn std::error::Error>>(())
```

# Images and image formats

[`Image`] places a decoded [`RasterImage`] in the layout with a fit (`Contain`,
`Cover` or `Fill`) and a sampling mode, and [`Painter::draw_image`] draws one from a
custom component. Neither needs a feature: an application that builds pixels in
code or brings its own decoder uses [`RasterImage::from_srgba8`] directly.

Decoding files is opt-in, one Cargo feature per format, so a build carries only
the decoders it asked for; the [feature table](crate#cargo-features) lists them.
None is enabled by default.

Every format feature enables the [`images`] module, whose `decode` takes bytes and
`load` reads a file. The format is recognized from the content, and a recognized
format whose feature is off is reported as [`ImageError::FormatDisabled`] with the
feature to enable. Decoding happens on the calling thread and never in `paint`;
decode large images before they are needed or on a worker, since `RasterImage` is
[`Send`]. Size is checked from the header against the 64 MiB image limit before any
pixel is decoded.

```no_run
# #[cfg(all(feature = "native", feature = "png"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use pert_ui::images;
    use pert_ui::{App, Element, Image, ImageFit};
    // Decoded once, before the window opens.
    let logo = images::load("assets/logo.png")?;
    App::new("Images", move |ui| {
        ui.mount_tree(Element::new(
            "logo",
            Image::new(logo)
                .fit(ImageFit::Contain)
                .description("Product logo"),
        ))?;
        Ok(())
    })
    .run()?;
    Ok(())
}
# #[cfg(not(all(feature = "native", feature = "png")))]
# fn main() {}
```

Enable the feature in the application's manifest, for example
`pert-ui = { version = "0.3", features = ["png", "jpeg"] }`.

# SVG graphics

The `svg` feature adds the [`svg_images`] module, which rasterizes SVG icons and
similar graphics with resvg. Its [`Svg`] component rasterizes for the physical size of its
allocation during layout, never in `paint`, and keeps that result until the size
or the display scale changes. [`Svg::tinted`] turns a monochrome drawing into a
coverage mask colored by a theme role, so it follows theme changes like the
built-in icons; [`Svg::new`] keeps the drawing's own colors. SVG `<text>` is not
rendered: convert text to paths, or place a [`Label`] beside the graphic.

Features follow one placement rule: every widget, including a feature-gated one
such as `App` or [`Svg`], is at the crate root beside the others, while a feature
module such as `images` or [`svg_images`] holds its loaders, rasterizers and
their errors.
