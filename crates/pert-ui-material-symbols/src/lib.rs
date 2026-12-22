#![doc = include_str!("../README.md")]

use std::{cmp::Ordering, fmt};

use pert_ui_runtime::{FontData, FontError, FontId, FontManager, IconGlyph, RuntimeError};

static FONT_BYTES: &[u8] = include_bytes!("../assets/MaterialSymbolsOutlined-Regular.ttf");
static CODEPOINTS: &str = include_str!("../assets/MaterialSymbolsOutlined-Regular.codepoints");
/// First catalog scalar (`10k`, U+E951), used to validate runtime liveness on
/// unknown-name lookups without mutating registry state.
const LIVENESS_PROBE: char = '\u{e951}';

/// Registered Material Symbols Outlined icon pack handle for one runtime.
///
/// Register once during startup (or an event callback) with
/// [`Self::register`], then clone and keep the handle to perform cheap
/// read-only lookups via [`Self::icon`] without re-registering the font bytes.
/// The underlying static font bytes remain borrowed by the runtime until
/// shutdown.
///
/// Handles are UI-thread-only and tied to the runtime they were registered
/// with. Lookups return [`RuntimeError::Closed`] after shutdown, and using a
/// returned [`IconGlyph`] in another runtime fails with
/// [`FontError::ForeignFont`].
///
/// ```compile_fail
/// use pert_ui_material_symbols::MaterialSymbols;
/// fn needs_send<T: Send>() {}
/// needs_send::<MaterialSymbols>();
/// ```
#[derive(Clone)]
#[must_use]
pub struct MaterialSymbols {
    fonts: FontManager,
    font: FontId,
}

impl fmt::Debug for MaterialSymbols {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MaterialSymbols").finish_non_exhaustive()
    }
}

impl MaterialSymbols {
    /// Registers the bundled Material Symbols Outlined font face once with
    /// `fonts` and returns a handle for read-only icon lookups.
    ///
    /// This performs a font-manager write: call it at initialization or inside
    /// an event callback, never during update, layout, paint, inspection or
    /// delivery. Registration consumes one custom family and one custom face
    /// slot within [`FontManager`]'s budgets, counts the static font bytes
    /// once toward [`FontManager::MAX_TOTAL_BYTES`], and changes neither text
    /// defaults nor fallback.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after the runtime is dropped or shut
    /// down; `WriteDuringUpdate`, `WriteDuringLayout`, `WriteDuringPaint`,
    /// `WriteDuringInspection` or `WriteDuringDelivery` when called from
    /// inside that phase; or [`RuntimeError::Font`] with
    /// [`FontError::TooLarge`] if the runtime's custom-family, custom-face or
    /// total retained-byte budget is full.
    pub fn register(fonts: &FontManager) -> Result<Self, RuntimeError> {
        let font = fonts.register(FontData::from_static(FONT_BYTES))?;
        Ok(Self {
            fonts: fonts.clone(),
            font,
        })
    }

    /// Resolves a snake_case icon name from the bundled Material Symbols
    /// Outlined catalog, such as `"match_word"` or `"settings"`.
    ///
    /// Performs a read-only binary search over the checked-in catalog and
    /// validates the scalar against the registered exact face without
    /// re-registering font bytes or falling back to any other font.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after the runtime is dropped or shut
    /// down, and [`RuntimeError::Font`] with [`FontError::UnknownIcon`] when
    /// `name` is not in the bundled catalog.
    pub fn icon(&self, name: &str) -> Result<IconGlyph, RuntimeError> {
        let Some(character) = Self::codepoint(name) else {
            // Check liveness/readability first so closed runtimes consistently
            // report `RuntimeError::Closed` even for unknown names.
            let _ = self.fonts.icon_glyph(self.font.clone(), LIVENESS_PROBE)?;
            return Err(FontError::UnknownIcon(name.to_owned()).into());
        };
        self.fonts.icon_glyph(self.font.clone(), character)
    }

    /// Returns the registered exact-face [`FontId`] for this icon pack in its
    /// owning runtime.
    pub fn font(&self) -> FontId {
        self.font.clone()
    }

    /// Iterates over every snake_case icon name in the bundled catalog in
    /// sorted order.
    pub fn names() -> impl Iterator<Item = &'static str> {
        CODEPOINTS
            .lines()
            .filter_map(|line| line.split_once(' ').map(|(name, _)| name))
    }

    /// Looks up the Unicode scalar assigned to `name` in the bundled catalog
    /// without needing a runtime.
    ///
    /// Returns `None` when `name` is not present in the catalog.
    pub fn codepoint(name: &str) -> Option<char> {
        lookup_codepoint(CODEPOINTS, name)
    }
}

fn lookup_codepoint(catalog: &str, name: &str) -> Option<char> {
    if name.is_empty() || name.contains([' ', '\n', '\r']) {
        return None;
    }
    let bytes = catalog.as_bytes();
    let mut lo = 0;
    let mut hi = bytes.len();
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        let line_start = bytes[..mid]
            .iter()
            .rposition(|&b| b == b'\n')
            .map_or(0, |pos| pos + 1);
        let line_end = bytes[mid..]
            .iter()
            .position(|&b| b == b'\n')
            .map_or(bytes.len(), |off| mid + off);
        let line = catalog[line_start..line_end].trim_end_matches('\r');
        if let Some((key, hex)) = line.split_once(' ') {
            match key.cmp(name) {
                Ordering::Equal => {
                    return u32::from_str_radix(hex, 16).ok().and_then(char::from_u32);
                }
                Ordering::Less => {
                    lo = (line_end + 1).min(bytes.len());
                }
                Ordering::Greater => {
                    hi = line_start;
                }
            }
        } else {
            hi = line_start;
        }
    }
    None
}

#[cfg(test)]
mod tests;
