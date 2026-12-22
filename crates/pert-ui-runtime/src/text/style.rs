//! The text styles of the type scale.

/// Semantic typography choices; ordinary labels use `Body`. ThemeMetrics owns
/// their logical font sizes. All three densities share the same default sizes;
/// DPI and UI zoom scale them together. Line spacing remains 1.4.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum TextStyle {
    /// BodySize theme role, default 14 logical pixels.
    #[default]
    Body,
    /// HeadingSize theme role, default 18 logical pixels.
    Heading,
    /// CaptionSize theme role, default 12 logical pixels.
    Caption,
    /// MonospaceSize theme role, default 14 logical pixels, using
    /// [`FontRole::Monospace`](crate::FontRole::Monospace) from the runtime's [`FontSource`](crate::FontSource) (discovered
    /// monospace family by default under `App::new`, or an explicit fixed font
    /// such as `pert-ui-noto`), for aligned values, tables and code.
    /// `FontRole::Monospace` can override the source default; fixed and empty
    /// sources perform no system discovery. With a monospace font, supported
    /// ordinary letters, digits and spaces have equal advances; combining marks
    /// and complex scripts are shaped normally, not forced into character cells.
    /// A literal tab draws no ink and uses the font's shaped advance for it
    /// (one cell wide in Noto Sans Mono); there are no aligned tab stops, so
    /// tabs do not line up columns of unequal text. A registered font that
    /// ligates a tab with printable text keeps that glyph, as [`TextLayout`](crate::TextLayout)
    /// describes.
    Monospace,
    /// Small body text for dense panels, using MicroSize (10 logical pixels by default).
    Micro,
    /// Small numeric text using the monospace font role and MicroSize.
    MonospaceMicro,
    /// Secondary monospaced text: [`FontRole::Monospace`](crate::FontRole::Monospace) at CaptionSize
    /// (12 logical pixels by default). Digits, signs, decimal points and spaces
    /// have equal advances in monospace fonts; ordinary shaping and bounded
    /// coverage still apply.
    MonospaceCaption,
}
impl TextStyle {
    /// The theme metric that sets this style's default font size in logical
    /// pixels. Resolve it during measurement or painting to follow theme changes.
    ///
    /// ```
    /// use pert_ui_runtime::{MetricRole, TextStyle};
    /// const SIZE: MetricRole = TextStyle::MonospaceCaption.metric();
    /// assert_eq!(SIZE, MetricRole::CaptionSize);
    /// ```
    #[must_use]
    pub const fn metric(self) -> crate::MetricRole {
        match self {
            Self::Micro | Self::MonospaceMicro => crate::MetricRole::MicroSize,
            Self::Body => crate::MetricRole::BodySize,
            Self::Heading => crate::MetricRole::HeadingSize,
            Self::Caption | Self::MonospaceCaption => crate::MetricRole::CaptionSize,
            Self::Monospace => crate::MetricRole::MonospaceSize,
        }
    }

    #[cfg(test)]
    pub(super) fn pixels(self) -> f32 {
        match self {
            Self::Micro | Self::MonospaceMicro => 10.0,
            Self::Body | Self::Monospace => 14.0,
            Self::Heading => 18.0,
            Self::Caption | Self::MonospaceCaption => 12.0,
        }
    }
    pub(crate) fn font_role(self) -> crate::FontRole {
        match self {
            Self::Heading => crate::FontRole::Heading,
            Self::Monospace | Self::MonospaceCaption | Self::MonospaceMicro => {
                crate::FontRole::Monospace
            }
            _ => crate::FontRole::Body,
        }
    }
}
