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
mod tests {
    use std::{cell::RefCell, rc::Rc, time::Duration};

    use pert_ui_runtime::{
        Color, Component, Constraints, DrawCommand, DrawError, Element, FontData, FontError,
        FontManager, FontRole, FontSource, Icon, MeasureContext, Painter, Point, Rect, RichText,
        Runtime, RuntimeError, Size, TextStyle, UpdateContext, Viewport,
    };

    use super::*;

    fn icon_only_runtime() -> Runtime {
        let ui = Runtime::with_fonts(FontSource::none());
        ui.set_viewport(Viewport::new(320.0, 120.0, 1.0).unwrap())
            .unwrap();
        ui
    }

    #[test]
    fn bundled_font_header_and_catalog_ordering() {
        assert!(FONT_BYTES.starts_with(b"\x00\x01\x00\x00"));
        assert_eq!(FONT_BYTES.len(), 778_292);
        let mut prev: Option<&str> = None;
        let mut count = 0usize;
        for name in MaterialSymbols::names() {
            if let Some(p) = prev {
                assert!(p < name, "catalog not strictly sorted: {p} >= {name}");
            }
            prev = Some(name);
            count += 1;
        }
        assert!(count > 4_000);
        assert_eq!(MaterialSymbols::codepoint("10k"), Some(LIVENESS_PROBE));
        assert_eq!(MaterialSymbols::codepoint("match_word"), Some('\u{f6f0}'));
        assert_eq!(MaterialSymbols::codepoint("match_case"), Some('\u{f6f1}'));
        assert_eq!(MaterialSymbols::codepoint(""), None);
        assert_eq!(MaterialSymbols::codepoint("not a valid name"), None);
        assert_eq!(MaterialSymbols::codepoint("settings\n"), None);
    }

    #[test]
    fn full_catalog_resolves_and_unknown_names_fail() {
        let ui = icon_only_runtime();
        let symbols = MaterialSymbols::register(&ui.fonts()).unwrap();
        let mut seen = 0usize;
        for name in MaterialSymbols::names() {
            let glyph = symbols
                .icon(name)
                .unwrap_or_else(|e| panic!("failed to resolve `{name}`: {e}"));
            assert_eq!(glyph, symbols.icon(name).unwrap());
            seen += 1;
        }
        assert!(seen > 4_000);
        assert_eq!(
            symbols.icon("definitely_not_an_icon"),
            Err(RuntimeError::Font(FontError::UnknownIcon(
                "definitely_not_an_icon".into()
            )))
        );
        assert_eq!(
            symbols.icon(""),
            Err(RuntimeError::Font(FontError::UnknownIcon(String::new())))
        );
    }

    #[test]
    fn closed_runtime_refuses_registration_and_lookup() {
        let ui = icon_only_runtime();
        let fonts = ui.fonts();
        let symbols = MaterialSymbols::register(&fonts).unwrap();
        let cloned = symbols.clone();
        assert_eq!(symbols.font(), cloned.font());
        drop(ui);

        assert_eq!(
            MaterialSymbols::register(&fonts).unwrap_err(),
            RuntimeError::Closed
        );
        assert_eq!(
            symbols.icon("match_word").unwrap_err(),
            RuntimeError::Closed
        );
        assert_eq!(
            cloned.icon("nonexistent_icon").unwrap_err(),
            RuntimeError::Closed
        );
    }

    #[test]
    fn foreign_runtime_rejects_symbol_glyphs() {
        let ui_a = icon_only_runtime();
        let ui_b = icon_only_runtime();
        let symbols_a = MaterialSymbols::register(&ui_a.fonts()).unwrap();
        let glyph_a = symbols_a.icon("match_word").unwrap();

        assert_eq!(
            ui_b.icons().set(Icon::WholeWord, glyph_a.clone()),
            Err(RuntimeError::Font(FontError::ForeignFont))
        );

        struct UseGlyph(IconGlyph);
        impl Component for UseGlyph {
            fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
                Ok(())
            }
            fn measure(
                &self,
                cx: &MeasureContext<'_>,
                _: Constraints,
            ) -> Result<Size, RuntimeError> {
                let text = RichText::new().icon(self.0.clone());
                Ok(cx.rich_text(&text, None, TextStyle::Body)?.size())
            }
            fn paint(&self, _: &mut Painter) -> Result<(), DrawError> {
                Ok(())
            }
        }
        let mut ui_b = ui_b;
        ui_b.mount_tree(Element::new("foreign", UseGlyph(glyph_a)))
            .unwrap();
        assert_eq!(
            ui_b.flush(Duration::ZERO),
            Err(RuntimeError::Font(FontError::ForeignFont))
        );
    }

    #[test]
    fn lookup_never_registers_duplicates_even_when_family_budget_is_full() {
        let ui = icon_only_runtime();
        let fonts = ui.fonts();
        let symbols = MaterialSymbols::register(&fonts).unwrap();
        let id = symbols.font();

        // Fill the remaining custom-family slots with static font data so the
        // unique retained-byte budget is not exceeded.
        for _ in 1..FontManager::MAX_CUSTOM_FAMILIES {
            let _ = fonts
                .register(FontData::from_static(pert_ui_noto::SANS))
                .unwrap();
        }
        assert_eq!(
            fonts.register(FontData::from_static(pert_ui_noto::SANS)),
            Err(RuntimeError::Font(FontError::TooLarge))
        );

        // Repeated lookups on the handle must succeed without registering again.
        for name in ["match_word", "match_case", "settings", "zoom_out_map"] {
            let _ = symbols.icon(name).unwrap();
        }
        assert_eq!(symbols.font(), id);
    }

    #[test]
    fn register_enforces_write_lifecycle_while_lookup_is_read_only() {
        struct LifecycleProbe {
            fonts: FontManager,
            symbols: MaterialSymbols,
            update_err: Rc<RefCell<Option<RuntimeError>>>,
            measure_err: Rc<RefCell<Option<RuntimeError>>>,
            paint_err: Rc<RefCell<Option<RuntimeError>>>,
            lookup_ok_in_paint: Rc<RefCell<bool>>,
        }
        impl Component for LifecycleProbe {
            fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
                *self.update_err.borrow_mut() = MaterialSymbols::register(&self.fonts).err();
                let _ = self.symbols.icon("match_word")?;
                Ok(())
            }
            fn measure(
                &self,
                _: &MeasureContext<'_>,
                _: Constraints,
            ) -> Result<Size, RuntimeError> {
                *self.measure_err.borrow_mut() = MaterialSymbols::register(&self.fonts).err();
                let _ = self.symbols.icon("match_case")?;
                Ok(Size::new(64.0, 32.0).unwrap())
            }
            fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
                *self.paint_err.borrow_mut() = MaterialSymbols::register(&self.fonts).err();
                let glyph = self.symbols.icon("settings").unwrap();
                *self.lookup_ok_in_paint.borrow_mut() = true;
                painter.icon(
                    glyph,
                    Rect::new(4.0, 4.0, 24.0, 24.0).unwrap(),
                    Color::WHITE,
                )
            }
        }

        let mut ui = icon_only_runtime();
        let fonts = ui.fonts();
        let symbols = MaterialSymbols::register(&fonts).unwrap();
        let update_err = Rc::new(RefCell::new(None));
        let measure_err = Rc::new(RefCell::new(None));
        let paint_err = Rc::new(RefCell::new(None));
        let lookup_ok_in_paint = Rc::new(RefCell::new(false));

        ui.mount_tree(Element::new(
            "probe",
            LifecycleProbe {
                fonts,
                symbols,
                update_err: update_err.clone(),
                measure_err: measure_err.clone(),
                paint_err: paint_err.clone(),
                lookup_ok_in_paint: lookup_ok_in_paint.clone(),
            },
        ))
        .unwrap();
        ui.flush(Duration::ZERO).unwrap();
        let scene = ui.paint().unwrap();

        assert_eq!(*update_err.borrow(), Some(RuntimeError::WriteDuringUpdate));
        assert_eq!(*measure_err.borrow(), Some(RuntimeError::WriteDuringLayout));
        assert_eq!(*paint_err.borrow(), Some(RuntimeError::WriteDuringPaint));
        assert!(*lookup_ok_in_paint.borrow());
        assert!(
            scene
                .commands()
                .iter()
                .any(|c| matches!(c, DrawCommand::DrawMask { .. }))
        );
    }

    #[test]
    fn coexists_with_builtin_icons_overrides_and_custom_fonts() {
        let source = FontSource::fixed(
            FontData::from_static(pert_ui_noto::SANS),
            FontData::from_static(pert_ui_noto::SANS_MONO),
        )
        .unwrap();
        let mut ui = Runtime::with_fonts(source);
        ui.set_viewport(Viewport::new(400.0, 120.0, 1.5).unwrap())
            .unwrap();
        let fonts = ui.fonts();
        let body_before = fonts.default_font(FontRole::Body).unwrap();
        let mono_before = fonts.default_font(FontRole::Monospace).unwrap();

        let symbols = MaterialSymbols::register(&fonts).unwrap();
        // Registering an icon pack never alters text role defaults.
        assert_eq!(fonts.default_font(FontRole::Body).unwrap(), body_before);
        assert_eq!(
            fonts.default_font(FontRole::Monospace).unwrap(),
            mono_before
        );

        let match_word = symbols.icon("match_word").unwrap();
        let custom_font = fonts
            .register(FontData::from_static(pert_ui_noto::SANS_MONO))
            .unwrap();
        ui.icons().set(Icon::WholeWord, match_word.clone()).unwrap();

        struct MixedIconAndText {
            symbol: IconGlyph,
            custom: FontId,
        }
        impl Component for MixedIconAndText {
            fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
                Ok(())
            }
            fn measure(
                &self,
                _: &MeasureContext<'_>,
                _: Constraints,
            ) -> Result<Size, RuntimeError> {
                Ok(Size::new(360.0, 80.0).unwrap())
            }
            fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
                let text = RichText::new()
                    .icon(Icon::Settings)
                    .gap()
                    .icon(Icon::WholeWord)
                    .gap()
                    .icon(self.symbol.clone())
                    .gap()
                    .span(pert_ui_runtime::TextSpan::new("Match").font(self.custom.clone()));
                let layout = painter.rich_text(&text, None, TextStyle::Body)?;
                layout.paint(painter, Point::new(8.0, 8.0).unwrap(), Color::WHITE)?;
                painter.icon(
                    self.symbol.clone(),
                    Rect::new(8.0, 40.0, 24.0, 24.0).unwrap(),
                    Color::ACCENT,
                )
            }
        }

        ui.mount_tree(Element::new(
            "mixed",
            MixedIconAndText {
                symbol: match_word,
                custom: custom_font,
            },
        ))
        .unwrap();
        ui.flush(Duration::ZERO).unwrap();
        let scene = ui.paint().unwrap();
        assert!(
            scene
                .commands()
                .iter()
                .filter(|c| matches!(c, DrawCommand::DrawMask { .. }))
                .count()
                >= 2
        );
        assert!(
            scene
                .masks()
                .iter()
                .all(|m| m.pixels().iter().any(|&p| p != 0))
        );
    }
}
