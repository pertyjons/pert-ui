//! Linear colors, opaque colors for contrast, and their sRGB notation.

use crate::SceneError;

/// Straight-alpha linear RGBA color; the renderer blends into an sRGB surface.
///
/// Named constants are fixed dark-palette values, unaffected by theme changes.
/// Use `Painter::color` with a semantic role for adaptive component styling.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color([f32; 4]);
impl Color {
    /// Default high-contrast light foreground on dark surfaces.
    pub const TEXT: Self = Self([0.86, 0.89, 0.94, 1.0]);
    /// Muted neutral literal and the dark palette's default outline.
    /// Supporting text uses the independently configured `ColorRole::Muted`.
    pub const MUTED: Self = Self([0.32, 0.36, 0.43, 1.0]);
    /// Default neutral control/panel surface.
    pub const SURFACE: Self = Self([0.045, 0.055, 0.075, 1.0]);
    /// Default hovered control surface.
    pub const SURFACE_HOVER: Self = Self([0.062, 0.079, 0.108, 1.0]);
    /// Filled action-control surface, distinct from group panels and tab navigation.
    pub const BUTTON: Self = Self([0.09, 0.125, 0.175, 1.0]);
    /// Hovered action-control surface.
    pub const BUTTON_HOVER: Self = Self([0.11, 0.16, 0.225, 1.0]);
    /// Filled inactive navigation tab surface.
    pub const TAB: Self = Self([0.075, 0.085, 0.105, 1.0]);
    /// Filled selected navigation tab surface.
    pub const TAB_SELECTED: Self = Self([0.08, 0.16, 0.25, 1.0]);
    /// Default opaque neutral window background.
    pub const BACKGROUND: Self = Self([0.018, 0.022, 0.032, 1.0]);
    /// Default opaque blue accent.
    pub const ACCENT: Self = Self([0.08, 0.32, 0.85, 1.0]);
    /// Opaque white. As the tint of `Painter::draw_image_tinted` it leaves the
    /// image's pixels unchanged, which is what `Painter::draw_image` uses.
    pub const WHITE: Self = Self([1.0, 1.0, 1.0, 1.0]);
    /// Creates a color from linear channels and straight alpha, the values
    /// [`Color::channels`] returns. The channels are not sRGB: use
    /// [`Color::from_srgb`] for normalized sRGB fractions, such as a design
    /// tool's, and [`Color::from_srgb8`] for sRGB bytes.
    ///
    /// # Errors
    /// Returns [`SceneError::InvalidColor`] for a non-finite channel or one
    /// outside `0..=1`.
    pub const fn from_linear(
        red: f32,
        green: f32,
        blue: f32,
        alpha: f32,
    ) -> Result<Self, SceneError> {
        if !(red >= 0.0
            && red <= 1.0
            && green >= 0.0
            && green <= 1.0
            && blue >= 0.0
            && blue <= 1.0
            && alpha >= 0.0
            && alpha <= 1.0)
        {
            return Err(SceneError::InvalidColor);
        }
        Ok(Self([red, green, blue, alpha]))
    }
    /// Linear red channel within `0..=1`.
    ///
    /// ```
    /// # use pert_ui_scene as pert_ui;
    /// # use pert_ui::Color;
    /// let color = Color::from_linear(0.25, 0.5, 0.75, 1.0)?;
    /// assert_eq!((color.red(), color.green(), color.blue()), (0.25, 0.5, 0.75));
    /// assert_eq!(color.alpha(), 1.0);
    /// # Ok::<(), pert_ui::SceneError>(())
    /// ```
    #[must_use]
    pub const fn red(self) -> f32 {
        self.0[0]
    }
    /// Linear green channel within `0..=1`.
    #[must_use]
    pub const fn green(self) -> f32 {
        self.0[1]
    }
    /// Linear blue channel within `0..=1`.
    #[must_use]
    pub const fn blue(self) -> f32 {
        self.0[2]
    }
    /// Straight (not premultiplied) alpha within `0..=1`; zero is fully transparent.
    #[must_use]
    pub const fn alpha(self) -> f32 {
        self.0[3]
    }
    /// Returns straight-alpha linear `[red, green, blue, alpha]` channels, the
    /// values [`Color::from_linear`] takes, for destructuring all four at once
    /// or uploading them to a backend.
    ///
    /// Read a single channel through [`Color::red`], [`Color::green`],
    /// [`Color::blue`] or [`Color::alpha`] instead of indexing this array.
    #[must_use]
    pub const fn channels(self) -> [f32; 4] {
        self.0
    }

    /// Creates a color from gamma-encoded sRGB channels within `0..=1`, such as
    /// a design tool's or a color picker's values divided by their maximum.
    ///
    /// Red, green and blue are decoded with the exact IEC 61966-2-1 transfer
    /// function, the encoding the renderer's sRGB surface applies on output, so
    /// the color appears with the channel values it was given. Alpha is a
    /// straight coverage fraction and is stored as given; it is never
    /// gamma-encoded.
    ///
    /// ```
    /// # use pert_ui_scene as pert_ui;
    /// # use pert_ui::Color;
    /// let gray = Color::from_srgb(0.5, 0.5, 0.5, 1.0)?;
    /// // Mid-gray in sRGB is about 21% linear light.
    /// assert!((gray.red() - 0.214).abs() < 0.001);
    /// assert_eq!(gray.to_srgb()[3], 1.0);
    /// # Ok::<(), pert_ui::SceneError>(())
    /// ```
    ///
    /// # Errors
    /// [`SceneError::InvalidColor`] for a non-finite channel or one outside
    /// `0..=1`.
    pub fn from_srgb(red: f32, green: f32, blue: f32, alpha: f32) -> Result<Self, SceneError> {
        let values = [red, green, blue, alpha];
        if values
            .iter()
            .any(|v| !v.is_finite() || !(0.0..=1.0).contains(v))
        {
            return Err(SceneError::InvalidColor);
        }
        Ok(Self([
            srgb_decode(f64::from(red)),
            srgb_decode(f64::from(green)),
            srgb_decode(f64::from(blue)),
            alpha,
        ]))
    }

    /// Creates a color from 8-bit sRGB channels, as in `#rrggbbaa` notation or
    /// 0–255 values.
    ///
    /// Each color byte is divided by 255 and decoded as by
    /// [`Color::from_srgb`]; the alpha byte divided by 255 is the straight
    /// alpha. Every byte quadruple is valid, and
    /// [`Color::to_srgb8`] returns the same bytes.
    ///
    /// ```
    /// # use pert_ui_scene as pert_ui;
    /// # use pert_ui::Color;
    /// let teal = Color::from_srgb8(0x20, 0x90, 0xa0, 0xff);
    /// assert_eq!(teal.to_srgb8(), [0x20, 0x90, 0xa0, 0xff]);
    /// assert_eq!(teal.alpha(), 1.0);
    /// ```
    #[must_use]
    pub fn from_srgb8(red: u8, green: u8, blue: u8, alpha: u8) -> Self {
        let channel = |byte: u8| srgb_decode(f64::from(byte) / 255.0);
        Self([
            channel(red),
            channel(green),
            channel(blue),
            // The quotient of two exact integers is within 0..=1 and f32
            // rounding cannot leave that range.
            (f64::from(alpha) / 255.0) as f32,
        ])
    }

    /// Returns gamma-encoded sRGB `[red, green, blue, alpha]` within `0..=1`.
    ///
    /// The color channels use the exact IEC 61966-2-1 encoding, the inverse of
    /// [`Color::from_srgb`]; alpha is returned unchanged. Converting back with
    /// [`Color::from_srgb`] reproduces the color to within `f32` rounding.
    #[must_use]
    pub fn to_srgb(self) -> [f32; 4] {
        let [red, green, blue, alpha] = self.0;
        [
            srgb_encode(f64::from(red)) as f32,
            srgb_encode(f64::from(green)) as f32,
            srgb_encode(f64::from(blue)) as f32,
            alpha,
        ]
    }

    /// Returns 8-bit sRGB `[red, green, blue, alpha]`.
    ///
    /// Each channel of [`Color::to_srgb`] is multiplied by 255 and rounded to
    /// the nearest byte, ties away from zero. Distinct linear colors can share
    /// bytes, so this is lossy except for colors made by
    /// [`Color::from_srgb8`] or [`Color::from_hex`], which round-trip exactly.
    #[must_use]
    pub fn to_srgb8(self) -> [u8; 4] {
        let [red, green, blue, alpha] = self.0;
        let byte = |value: f64| {
            // Valid channels keep `value` within 0..=1, so the rounded product
            // is an integer within 0..=255; the clamp only guards rounding.
            (value * 255.0).round().clamp(0.0, 255.0) as u8
        };
        [
            byte(srgb_encode(f64::from(red))),
            byte(srgb_encode(f64::from(green))),
            byte(srgb_encode(f64::from(blue))),
            byte(f64::from(alpha)),
        ]
    }

    /// Parses CSS-style hexadecimal sRGB notation.
    ///
    /// Accepted forms are `rgb`, `rgba`, `rrggbb` and `rrggbbaa`, each with or
    /// without one leading `#`. Digits are case-insensitive. A short form
    /// repeats each digit (`#f80` is `#ff8800`), and a form without alpha is
    /// opaque. The bytes are decoded as by [`Color::from_srgb8`]. Surrounding
    /// whitespace, signs and other prefixes such as `0x` are rejected rather
    /// than skipped. [`Color`] also implements [`FromStr`](std::str::FromStr)
    /// with this grammar.
    ///
    /// ```
    /// # use pert_ui_scene as pert_ui;
    /// # use pert_ui::{Color, HexColorError};
    /// let orange = Color::from_hex("#FF8800")?;
    /// assert_eq!(orange, Color::from_hex("f80")?);
    /// assert_eq!(orange.to_srgb8(), [0xff, 0x88, 0x00, 0xff]);
    /// assert_eq!(Color::from_hex("#12345"), Err(HexColorError::Length(5)));
    /// assert_eq!(
    ///     Color::from_hex("#12g456"),
    ///     Err(HexColorError::Digit { index: 3, character: 'g' })
    /// );
    /// # Ok::<(), HexColorError>(())
    /// ```
    ///
    /// # Errors
    /// [`HexColorError::Length`] when the digits after an optional `#` are not
    /// 3, 4, 6 or 8 characters long, and [`HexColorError::Digit`] for the first
    /// character that is not a hexadecimal digit.
    pub fn from_hex(text: &str) -> Result<Self, HexColorError> {
        let digits = text.strip_prefix('#').unwrap_or(text);
        let offset = text.len() - digits.len();
        let mut values = Vec::with_capacity(8);
        for (index, character) in digits.char_indices() {
            let Some(value) = character.to_digit(16) else {
                return Err(HexColorError::Digit {
                    index: offset + index,
                    character,
                });
            };
            // Text longer than any accepted form is still checked for digits
            // and then reported by its length, without retaining its values.
            if values.len() < 8 {
                // `to_digit(16)` returns a value below 16.
                values.push(value as u8);
            }
        }
        let length = digits.chars().count();
        let bytes: [u8; 4] = match (length, values.as_slice()) {
            (3, &[r, g, b]) => [r * 17, g * 17, b * 17, 255],
            (4, &[r, g, b, a]) => [r * 17, g * 17, b * 17, a * 17],
            (6, &[r1, r0, g1, g0, b1, b0]) => [r1 << 4 | r0, g1 << 4 | g0, b1 << 4 | b0, 255],
            (8, &[r1, r0, g1, g0, b1, b0, a1, a0]) => {
                [r1 << 4 | r0, g1 << 4 | g0, b1 << 4 | b0, a1 << 4 | a0]
            }
            _ => return Err(HexColorError::Length(length)),
        };
        let [red, green, blue, alpha] = bytes;
        Ok(Self::from_srgb8(red, green, blue, alpha))
    }

    /// Formats the color as lowercase hexadecimal sRGB with a leading `#`:
    /// `#rrggbb` when the alpha byte is 255 and `#rrggbbaa` otherwise.
    ///
    /// The digits are [`Color::to_srgb8`]'s bytes, so the text is lossy in the
    /// same way, and [`Color::from_hex`] reads it back to the same bytes. The
    /// [`Display`](std::fmt::Display) implementation writes the same text.
    ///
    /// ```
    /// # use pert_ui_scene as pert_ui;
    /// # use pert_ui::Color;
    /// assert_eq!(Color::from_srgb8(255, 136, 0, 255).to_hex(), "#ff8800");
    /// assert_eq!(Color::from_srgb8(255, 136, 0, 128).to_hex(), "#ff880080");
    /// ```
    #[must_use]
    pub fn to_hex(self) -> String {
        self.to_string()
    }

    /// Returns this color with its straight alpha replaced and its linear RGB
    /// unchanged.
    ///
    /// Use [`Color::scale_alpha`] instead to fade a color while keeping the
    /// translucency it already has, such as a theme role's.
    ///
    /// ```
    /// # use pert_ui_scene as pert_ui;
    /// # use pert_ui::Color;
    /// let veil = Color::WHITE.with_alpha(0.25)?;
    /// assert_eq!(veil.channels(), [1.0, 1.0, 1.0, 0.25]);
    /// # Ok::<(), pert_ui::SceneError>(())
    /// ```
    ///
    /// # Errors
    /// [`SceneError::InvalidColor`] for a non-finite `alpha` or one outside
    /// `0..=1`.
    pub fn with_alpha(self, alpha: f32) -> Result<Self, SceneError> {
        Self::from_linear(self.red(), self.green(), self.blue(), alpha)
    }

    /// Returns this color with its straight alpha multiplied by `factor`, a
    /// value within `0..=1`; linear RGB is unchanged.
    ///
    /// Unlike [`Color::with_alpha`], a color that is already translucent stays
    /// at most as opaque as it was: an animation fading a role to half opacity
    /// keeps the role's own alpha as the upper limit. A factor above one is
    /// rejected rather than clamped, because it would raise an alpha the
    /// application chose.
    ///
    /// ```
    /// # use pert_ui_scene as pert_ui;
    /// # use pert_ui::Color;
    /// let thumb = Color::from_linear(0.6, 0.7, 0.8, 0.5)?;
    /// assert_eq!(thumb.scale_alpha(0.5)?.alpha(), 0.25);
    /// assert!(thumb.scale_alpha(2.0).is_err());
    /// # Ok::<(), pert_ui::SceneError>(())
    /// ```
    ///
    /// # Errors
    /// [`SceneError::InvalidColor`] for a non-finite `factor` or one outside
    /// `0..=1`.
    pub fn scale_alpha(self, factor: f32) -> Result<Self, SceneError> {
        if !factor.is_finite() || !(0.0..=1.0).contains(&factor) {
            return Err(SceneError::InvalidColor);
        }
        // Both values are within 0..=1, so the product is too.
        Ok(Self([
            self.red(),
            self.green(),
            self.blue(),
            self.alpha() * factor,
        ]))
    }

    /// Interpolates from this color (`t = 0`) to `other` (`t = 1`) in
    /// premultiplied linear light, with `t` within `0..=1`.
    ///
    /// Premultiplied interpolation matches how the renderer blends and keeps
    /// the RGB of a nearly transparent endpoint from bleeding into the result:
    /// mixing toward [`Color::from_linear`]`(0, 0, 0, 0)` fades a color without
    /// darkening it. A result whose alpha is zero has no meaningful RGB and is
    /// returned as transparent black, including when a tiny alpha rounds to
    /// zero. At `t = 0` and `t = 1` the endpoint is returned unchanged, bit for
    /// bit, unless it is fully transparent.
    ///
    /// ```
    /// # use pert_ui_scene as pert_ui;
    /// # use pert_ui::Color;
    /// let red = Color::from_linear(1.0, 0.0, 0.0, 1.0)?;
    /// let clear = Color::from_linear(0.0, 0.0, 0.0, 0.0)?;
    /// // Fading keeps the hue: no black is mixed into the red.
    /// assert_eq!(red.mix(clear, 0.5)?.channels(), [1.0, 0.0, 0.0, 0.5]);
    /// assert_eq!(red.mix(clear, 0.0)?, red);
    /// # Ok::<(), pert_ui::SceneError>(())
    /// ```
    ///
    /// # Errors
    /// [`SceneError::InvalidColor`] for a non-finite `t` or one outside `0..=1`.
    pub fn mix(self, other: Self, t: f32) -> Result<Self, SceneError> {
        if !t.is_finite() || !(0.0..=1.0).contains(&t) {
            return Err(SceneError::InvalidColor);
        }
        const TRANSPARENT: Color = Color([0.0; 4]);
        let endpoint = match t {
            0.0 => Some(self),
            1.0 => Some(other),
            _ => None,
        };
        if let Some(color) = endpoint {
            return Ok(if color.alpha() == 0.0 {
                TRANSPARENT
            } else {
                color
            });
        }
        let t = f64::from(t);
        let near = f64::from(self.alpha()) * (1.0 - t);
        let far = f64::from(other.alpha()) * t;
        let alpha = near + far;
        // A weighted mean of values within 0..=1; the clamp only guards rounding.
        let stored = alpha.clamp(0.0, 1.0) as f32;
        // Checked after narrowing: a positive f64 alpha can round to zero.
        if stored == 0.0 {
            return Ok(TRANSPARENT);
        }
        let [left, right] = [self.0, other.0];
        let channel = |index: usize| {
            let value = (f64::from(left[index]) * near + f64::from(right[index]) * far) / alpha;
            value.clamp(0.0, 1.0) as f32
        };
        Ok(Self([channel(0), channel(1), channel(2), stored]))
    }

    /// Composites this color over an opaque `background` with source-over
    /// blending in linear light, as the renderer draws it.
    ///
    /// The result is opaque, so it can be measured with
    /// [`OpaqueColor::contrast_ratio`]: a translucent fill or foreground is
    /// measured as it appears over the color actually behind it. A fully
    /// transparent color returns `background` and an opaque one returns
    /// itself, both unchanged.
    ///
    /// ```
    /// # use pert_ui_scene as pert_ui;
    /// # use pert_ui::{Color, OpaqueColor};
    /// let black = OpaqueColor::try_from(Color::from_linear(0.0, 0.0, 0.0, 1.0)?)?;
    /// let veil = Color::WHITE.with_alpha(0.5)?;
    /// assert_eq!(Color::from(veil.over(black)).channels(), [0.5, 0.5, 0.5, 1.0]);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn over(self, background: OpaqueColor) -> OpaqueColor {
        match self.alpha() {
            0.0 => return background,
            1.0 => return OpaqueColor(self),
            _ => {}
        }
        let alpha = f64::from(self.alpha());
        let back = background.0.0;
        let channel = |index: usize| {
            let value = f64::from(self.0[index]) * alpha + f64::from(back[index]) * (1.0 - alpha);
            // A weighted mean of values within 0..=1; the clamp only guards rounding.
            value.clamp(0.0, 1.0) as f32
        };
        OpaqueColor(Self([channel(0), channel(1), channel(2), 1.0]))
    }
}

/// A [`Color`] whose alpha is exactly one, the input WCAG 2.x contrast
/// measurement requires.
///
/// A contrast ratio is undefined for a translucent color until it is
/// composited over what lies behind it, so the measurements take this type
/// rather than [`Color`]. Obtain one with `OpaqueColor::try_from(color)`, which
/// refuses a translucent color, or by compositing with [`Color::over`].
/// `Color::from(opaque)` returns the underlying color.
///
/// The measurements report; they never adjust a color. The library does not
/// refuse or correct a palette that falls below a contrast minimum.
///
/// ```
/// # use pert_ui_scene as pert_ui;
/// # use pert_ui::{Color, OpaqueColor};
/// let text = OpaqueColor::try_from(Color::TEXT)?;
/// let surface = OpaqueColor::try_from(Color::SURFACE)?;
/// // WCAG 2.x asks 4.5:1 for ordinary text.
/// assert!(text.contrast_ratio(surface) >= 4.5);
///
/// // A translucent color must be composited first.
/// let veil = Color::WHITE.with_alpha(0.3)?;
/// assert!(OpaqueColor::try_from(veil).is_err());
/// assert!(veil.over(surface).contrast_ratio(surface) > 1.0);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// Contrast is not defined on [`Color`] itself:
///
/// ```compile_fail
/// # use pert_ui_scene as pert_ui;
/// # use pert_ui::Color;
/// let _ = Color::WHITE.contrast_ratio(Color::TEXT);
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OpaqueColor(Color);

impl OpaqueColor {
    /// WCAG 2.x relative luminance, within `0..=1`: black is zero and white
    /// is one.
    ///
    /// Computed directly from the stored linear channels with the WCAG
    /// weights. Calculators that decode 8-bit sRGB with WCAG 2.x's rounded
    /// 0.03928 threshold can differ in the last digits for very dark channels.
    ///
    /// ```
    /// # use pert_ui_scene as pert_ui;
    /// # use pert_ui::{Color, OpaqueColor};
    /// let gray = OpaqueColor::try_from(Color::from_linear(0.5, 0.5, 0.5, 1.0)?)?;
    /// assert!((gray.relative_luminance() - 0.5).abs() < 1e-6);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn relative_luminance(self) -> f32 {
        let [red, green, blue, _] = self.0.0;
        let luminance =
            0.2126 * f64::from(red) + 0.7152 * f64::from(green) + 0.0722 * f64::from(blue);
        // The weights sum to one; the clamp only guards rounding.
        luminance.clamp(0.0, 1.0) as f32
    }

    /// WCAG 2.x contrast ratio between two opaque colors, within `1..=21`.
    ///
    /// The ratio is symmetric. WCAG 2.x asks at least 4.5 for ordinary text,
    /// 3 for large text, and 3 for user-interface boundaries, graphics and
    /// focus indicators against their adjacent colors.
    ///
    /// ```
    /// # use pert_ui_scene as pert_ui;
    /// # use pert_ui::{Color, OpaqueColor};
    /// let white = OpaqueColor::try_from(Color::WHITE)?;
    /// let black = OpaqueColor::try_from(Color::from_hex("#000")?)?;
    /// assert_eq!(white.contrast_ratio(black), 21.0);
    /// assert_eq!(black.contrast_ratio(white), 21.0);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn contrast_ratio(self, other: Self) -> f32 {
        let (a, b) = (
            f64::from(self.relative_luminance()),
            f64::from(other.relative_luminance()),
        );
        ((a.max(b) + 0.05) / (a.min(b) + 0.05)) as f32
    }
}

impl TryFrom<Color> for OpaqueColor {
    type Error = TranslucentColorError;
    /// Accepts a color whose alpha is exactly one.
    ///
    /// # Errors
    /// [`TranslucentColorError`] for any lower alpha; composite such a color
    /// over its background with [`Color::over`] instead.
    fn try_from(color: Color) -> Result<Self, Self::Error> {
        if color.alpha() == 1.0 {
            Ok(Self(color))
        } else {
            Err(TranslucentColorError)
        }
    }
}

impl From<OpaqueColor> for Color {
    fn from(color: OpaqueColor) -> Self {
        color.0
    }
}

/// A translucent [`Color`] was offered where an [`OpaqueColor`] is required.
/// Composite it over the color behind it with [`Color::over`] first.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[error("contrast needs an opaque color; composite a translucent one over its background first")]
pub struct TranslucentColorError;

impl std::str::FromStr for Color {
    type Err = HexColorError;
    /// Parses hexadecimal sRGB notation as [`Color::from_hex`] does.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::from_hex(text)
    }
}

impl std::fmt::Display for Color {
    /// Writes the text of [`Color::to_hex`]: lowercase hexadecimal sRGB with a
    /// leading `#`, quantized to [`Color::to_srgb8`]'s bytes, so the text
    /// rounds the linear channels and parsing it back gives the quantized
    /// color, not necessarily this one.
    ///
    /// ```
    /// # use pert_ui_scene as pert_ui;
    /// use pert_ui::Color;
    /// let orange = Color::from_srgb8(255, 136, 0, 255);
    /// assert_eq!(orange.to_string(), "#ff8800");
    /// assert_eq!(format!("{orange}").parse::<Color>(), Ok(orange));
    /// ```
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let [red, green, blue, alpha] = self.to_srgb8();
        if alpha == u8::MAX {
            write!(f, "#{red:02x}{green:02x}{blue:02x}")
        } else {
            write!(f, "#{red:02x}{green:02x}{blue:02x}{alpha:02x}")
        }
    }
}

/// Rejected hexadecimal color text, the error of [`Color::from_hex`].
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum HexColorError {
    /// The digits after an optional leading `#` are not 3, 4, 6 or 8
    /// characters long; the value is the number of characters found.
    #[error("hex color must have 3, 4, 6 or 8 digits, found {0}")]
    Length(usize),
    /// A character that is not a hexadecimal digit.
    #[error("invalid hex digit {character:?} at byte {index}")]
    Digit {
        /// Byte offset of the character in the parsed text, counting a
        /// leading `#`.
        index: usize,
        /// The rejected character.
        character: char,
    },
}

// IEC 61966-2-1 sRGB decoding of one color channel within 0..=1, computed in
// f64 so 8-bit values round-trip exactly through the f32 result.
pub(crate) fn srgb_decode(encoded: f64) -> f32 {
    let linear = if encoded <= 0.040_45 {
        encoded / 12.92
    } else {
        ((encoded + 0.055) / 1.055).powf(2.4)
    };
    // The function maps 0..=1 onto 0..=1; the clamp only absorbs rounding.
    linear.clamp(0.0, 1.0) as f32
}

// IEC 61966-2-1 sRGB encoding of one linear channel within 0..=1.
pub(crate) fn srgb_encode(linear: f64) -> f64 {
    let encoded = if linear <= 0.003_130_8 {
        linear * 12.92
    } else {
        1.055 * linear.powf(1.0 / 2.4) - 0.055
    };
    encoded.clamp(0.0, 1.0)
}
