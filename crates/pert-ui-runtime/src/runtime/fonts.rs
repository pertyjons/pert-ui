//! UI-local font mutation and layout/paint dependency notifications.
use super::*;
use crate::{FontData, FontFamilyId, FontId, FontRole, Icon, IconGlyph, TextError};

#[derive(Default)]
pub(super) struct FontSubscribers(pub BTreeMap<u64, Weak<Node>>);
impl FontSubscribers {
    pub(super) fn track(&mut self, node: &Rc<Node>) {
        self.0.insert(node.serial, Rc::downgrade(node));
    }
    fn notify(&mut self, changed: u64) {
        if changed == 0 {
            return;
        }
        // Every subscriber's reads are judged before any is invalidated: a
        // layout invalidation clears the measurement reads of the node and its
        // ancestors, which would otherwise hide an ancestor's own reads.
        let mut invalidated = Vec::new();
        self.0.retain(|_, weak| {
            let Some(node) = weak.upgrade() else {
                return false;
            };
            if node.font_layout.iter().any(|r| r.get() & changed != 0) {
                invalidated.push((node, Invalidation::Layout));
            } else if node.font_paint.get() & changed != 0 {
                invalidated.push((node, Invalidation::Paint));
            }
            true
        });
        for (node, kind) in invalidated {
            if kind == Invalidation::Layout && node.visible.get() {
                node.window().theme_geometry_change.set(true);
            }
            node.invalidate(kind);
        }
    }
}
/// UI-thread-only access to one runtime's font registry. Clones are weak handles.
/// Registration retains bytes until runtime shutdown (or longer through live text
/// layouts), without global state, disk I/O or system-font discovery. Mutations
/// are allowed at initialization and in event callbacks, never during update,
/// layout, paint or inspection. All operations return `Closed` after shutdown.
#[derive(Clone)]
#[must_use]
pub struct FontManager {
    shared: Weak<Shared>,
}

/// Shows no registered fonts: they are read through the manager, which fails
/// after shutdown.
impl std::fmt::Debug for FontManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FontManager").finish_non_exhaustive()
    }
}
impl FontManager {
    /// The most custom font families one runtime admits: 256. Initial source
    /// families and the built-in icon family do not count; registrations are
    /// never removed, so the budget lasts until shutdown.
    pub const MAX_CUSTOM_FAMILIES: usize = 256;
    /// The most custom font faces one runtime admits across all custom
    /// registrations: 1024. Initial source faces and the built-in icon face do
    /// not count; registrations are never removed, so the budget lasts until
    /// shutdown.
    pub const MAX_CUSTOM_FACES: usize = 1024;
    /// The most unique font bytes one runtime retains: 64 MiB, including initial
    /// source fonts and the built-in icon font. Shared [`FontData`] backing
    /// buffers (cloned [`FontData`] values or repeated [`FontData::from_static`]
    /// calls over the same slice) are counted once. Registrations are never
    /// removed, so the budget lasts until shutdown.
    pub const MAX_TOTAL_BYTES: usize = 64 * 1024 * 1024;
    /// Registers one single-face TTF/OTF outline font as an exact face (with its
    /// own single-face family). Variable fonts follow the requested
    /// [`FontWeight`](crate::FontWeight) on their `wght` axis (other variation
    /// axes remain at their defaults); exact-face selection never switches to a
    /// sibling face. Does not change defaults, fallback or schedule a frame.
    ///
    /// At most [`Self::MAX_CUSTOM_FAMILIES`] custom families and
    /// [`Self::MAX_CUSTOM_FACES`] custom faces of at most [`FontData::MAX_BYTES`]
    /// each are admitted, within the [`Self::MAX_TOTAL_BYTES`] unique-byte total
    /// that includes initial source fonts and the built-in icon font.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after the runtime is dropped or shut down, and
    /// `WriteDuringUpdate`, `WriteDuringLayout`, `WriteDuringPaint`,
    /// `WriteDuringInspection` or `WriteDuringDelivery` when called from inside that phase;
    /// [`RuntimeError::Font`] with
    /// [`FontError::InvalidData`](crate::FontError::InvalidData) for data that is not a
    /// readable single-face outline font, and
    /// [`FontError::TooLarge`](crate::FontError::TooLarge) beyond a family-count,
    /// face-count or byte limit.
    pub fn register(&self, data: FontData) -> Result<FontId, RuntimeError> {
        let shared = self.shared.upgrade().ok_or(RuntimeError::Closed)?;
        shared.writable()?;
        shared
            .text
            .with_service(|s| Ok(s.registry.register(&mut s.fonts, data)?))
    }
    /// Atomically registers an immutable font family of one or more single-face
    /// TTF/OTF outline fonts under one internal family name.
    ///
    /// Family membership is fixed at registration. Every face is validated up
    /// front before mutating the registry or shaping collection: a rejected face
    /// leaves the runtime completely unchanged. Faces in the same family must
    /// have distinct `(weight, width, style)` attributes. Registration changes
    /// neither defaults nor fallback and schedules no frame.
    ///
    /// Counts as one custom family and `faces.len()` custom faces against
    /// [`Self::MAX_CUSTOM_FAMILIES`] and [`Self::MAX_CUSTOM_FACES`], with each
    /// face bounded by [`FontData::MAX_BYTES`] and unique retained backing
    /// buffers bounded by [`Self::MAX_TOTAL_BYTES`].
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after the runtime is dropped or shut down, and
    /// `WriteDuringUpdate`, `WriteDuringLayout`, `WriteDuringPaint`,
    /// `WriteDuringInspection` or `WriteDuringDelivery` when called from inside that phase;
    /// [`RuntimeError::Font`] with
    /// [`FontError::EmptyFamily`](crate::FontError::EmptyFamily) when `faces` is empty,
    /// [`FontError::TooLarge`](crate::FontError::TooLarge) beyond a family-count,
    /// face-count or byte limit,
    /// [`FontError::InvalidData`](crate::FontError::InvalidData) if any face is not a
    /// readable single-face outline font, or
    /// [`FontError::DuplicateFace`](crate::FontError::DuplicateFace) if two faces share
    /// equal `(weight, width, style)` attributes.
    pub fn register_family(
        &self,
        faces: impl IntoIterator<Item = FontData>,
    ) -> Result<FontFamilyId, RuntimeError> {
        // Exhaust at most `MAX_CUSTOM_FACES + 1` items before borrowing the
        // registry or checking lifecycle: an iterator may itself call UI APIs
        // or drop the runtime, while a huge or unbounded iterator must not
        // allocate without limit.
        let faces: Vec<FontData> = faces.into_iter().take(Self::MAX_CUSTOM_FACES + 1).collect();
        let shared = self.shared.upgrade().ok_or(RuntimeError::Closed)?;
        shared.writable()?;
        shared
            .text
            .with_service(|s| Ok(s.registry.register_family(&mut s.fonts, faces)?))
    }
    /// Returns the currently resolved font family for a semantic role without subscribing.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after the runtime is dropped or shut down,
    /// and [`RuntimeError::Text`] with [`TextError::NoFont`] when no font is
    /// available for `role`.
    pub fn default_font(&self, role: FontRole) -> Result<FontFamilyId, RuntimeError> {
        let shared = self.shared.upgrade().ok_or(RuntimeError::Closed)?;
        shared.readable()?;
        shared.text.with_service(|s| {
            s.registry
                .default_family_id(role)
                .ok_or_else(|| TextError::NoFont.into())
        })
    }
    /// Returns a read-only binding that follows the resolved default font family
    /// for `role`, including [`FontRole::Heading`] inheriting changes to
    /// [`FontRole::Body`] while unoverridden.
    ///
    /// Yields `None` when `role` currently has no available font (for example
    /// under [`FontSource::none`](crate::FontSource::none) before defaults are
    /// assigned, or after [`Self::reset_default`] restores an unavailable source
    /// default). Reading the binding inside a component's update or deriving
    /// from it with [`ReadSignal::map`] subscribes to changes made through
    /// [`Self::set_default`] and [`Self::reset_default`] without rebuilding
    /// unrelated views.
    ///
    /// ```
    /// # use pert_ui_runtime as pert_ui;
    /// use pert_ui::{FontData, FontRole, FontSource, Runtime};
    /// let fonts = FontSource::fixed(
    ///     FontData::from_static(pert_ui_noto::SANS),
    ///     FontData::from_static(pert_ui_noto::SANS_MONO),
    /// )?;
    /// let ui = Runtime::with_fonts(fonts);
    /// let body = ui.fonts().default_font_binding(FontRole::Body)?;
    /// assert_eq!(body.get()?, Some(ui.fonts().default_font(FontRole::Body)?));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after the runtime is dropped or shut down.
    pub fn default_font_binding(
        &self,
        role: FontRole,
    ) -> Result<ReadSignal<Option<FontFamilyId>>, RuntimeError> {
        let shared = self.shared.upgrade().ok_or(RuntimeError::Closed)?;
        shared.readable()?;
        let current = shared
            .text
            .with_service(|s| Ok(s.registry.default_family_id(role)))?;
        Ok(shared
            .settings_signals
            .default_font(role)
            .read_cloned(&shared, &current))
    }
    /// Changes a role's font family. Accepts either a [`FontFamilyId`] or a
    /// single-face [`FontId`]. Only readers of changed roles are invalidated;
    /// explicit-font text is unaffected. Heading inherits Body until overridden.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after the runtime is dropped or shut down, and
    /// `WriteDuringUpdate`, `WriteDuringLayout`, `WriteDuringPaint`,
    /// `WriteDuringInspection` or `WriteDuringDelivery` when called from inside that phase;
    /// and [`RuntimeError::Font`] with
    /// [`FontError::ForeignFont`](crate::FontError::ForeignFont) for a font or family of
    /// another runtime; the previous default is kept.
    pub fn set_default(
        &self,
        role: FontRole,
        font: impl Into<FontFamilyId>,
    ) -> Result<(), RuntimeError> {
        self.change_default(role, Some(font.into()))
    }
    /// Restores the source's Body/Monospace default or Heading's inheritance from Body.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after the runtime is dropped or shut down, and
    /// `WriteDuringUpdate`, `WriteDuringLayout`, `WriteDuringPaint`,
    /// `WriteDuringInspection` or `WriteDuringDelivery` when called from inside that phase.
    pub fn reset_default(&self, role: FontRole) -> Result<(), RuntimeError> {
        self.change_default(role, None)
    }
    fn change_default(
        &self,
        role: FontRole,
        font: Option<FontFamilyId>,
    ) -> Result<(), RuntimeError> {
        let shared = self.shared.upgrade().ok_or(RuntimeError::Closed)?;
        shared.writable()?;
        for candidate in crate::text::FONT_ROLES {
            shared
                .settings_signals
                .default_font(candidate)
                .check_writable()?;
        }
        let (changed, resolved) = shared
            .text
            .with_service(|s| Ok(s.registry.set_default(role, font.as_ref())?))?;
        shared.font_subscribers.borrow_mut().notify(changed);
        for (affected, value) in crate::text::FONT_ROLES.into_iter().zip(resolved) {
            if changed & affected.mask() != 0 {
                shared
                    .settings_signals
                    .default_font(affected)
                    .publish_cloned(value)?;
            }
        }
        Ok(())
    }
    /// Resolves an upstream snake_case name from the complete bundled Material
    /// Icons Outlined catalog, such as `folder_open`.
    /// The result uses the bundled font exactly; use `Icon` roles for live overrides.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after the runtime is dropped or shut down, and
    /// [`RuntimeError::Font`] with
    /// [`FontError::UnknownIcon`](crate::FontError::UnknownIcon) for a name the catalog
    /// lacks.
    pub fn material_icon(&self, name: &str) -> Result<IconGlyph, RuntimeError> {
        let shared = self.shared.upgrade().ok_or(RuntimeError::Closed)?;
        shared.readable()?;
        let character = include_str!("../../assets/MaterialIconsOutlined-Regular.codepoints")
            .lines()
            .find_map(|line| {
                let (key, code) = line.split_once(' ')?;
                (key == name)
                    .then(|| u32::from_str_radix(code, 16).ok().and_then(char::from_u32))
                    .flatten()
            })
            .ok_or_else(|| crate::FontError::UnknownIcon(name.to_owned()))?;
        shared
            .text
            .with_service(|s| Ok(s.registry.material_glyph(character)?))
    }
    /// Validates one Unicode scalar in an exact registered font face.
    /// No fallback is attempted.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after the runtime is dropped or shut down, and
    /// [`RuntimeError::Font`] with
    /// [`FontError::ForeignFont`](crate::FontError::ForeignFont) for a font of another
    /// runtime, [`FontError::MissingGlyph`](crate::FontError::MissingGlyph) for a character
    /// the font lacks, whitespace or a control character, and
    /// [`FontError::InvalidData`](crate::FontError::InvalidData) when the font cannot be
    /// read.
    pub fn icon_glyph(&self, font: FontId, character: char) -> Result<IconGlyph, RuntimeError> {
        let shared = self.shared.upgrade().ok_or(RuntimeError::Closed)?;
        shared.readable()?;
        shared
            .text
            .with_service(|s| Ok(s.registry.glyph(&font, character)?))
    }
}
/// UI-thread-only overrides shared by built-in and custom icon users.
/// Unspecified roles use bundled Material Icons Outlined. Clones weakly reference
/// the runtime. Mutations have the same lifecycle restrictions as [`FontManager`].
#[derive(Clone)]
#[must_use]
pub struct IconManager {
    shared: Weak<Shared>,
}

/// Shows no glyph overrides.
impl std::fmt::Debug for IconManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IconManager").finish_non_exhaustive()
    }
}
impl IconManager {
    /// Replaces one role's glyph. Different icon fonts need explicit codepoint mappings.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after the runtime is dropped or shut down, and
    /// `WriteDuringUpdate`, `WriteDuringLayout`, `WriteDuringPaint`,
    /// `WriteDuringInspection` or `WriteDuringDelivery` when called from inside that phase;
    /// and [`RuntimeError::Font`] with
    /// [`FontError::ForeignFont`](crate::FontError::ForeignFont) for a glyph from another
    /// runtime; prior state is preserved.
    pub fn set(&self, role: Icon, glyph: IconGlyph) -> Result<(), RuntimeError> {
        self.change(role, Some(glyph))
    }
    /// Restores the bundled glyph for one role.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after the runtime is dropped or shut down, and
    /// `WriteDuringUpdate`, `WriteDuringLayout`, `WriteDuringPaint`,
    /// `WriteDuringInspection` or `WriteDuringDelivery` when called from inside that phase.
    pub fn reset(&self, role: Icon) -> Result<(), RuntimeError> {
        self.change(role, None)
    }
    fn change(&self, role: Icon, glyph: Option<IconGlyph>) -> Result<(), RuntimeError> {
        let shared = self.shared.upgrade().ok_or(RuntimeError::Closed)?;
        shared.writable()?;
        let changed = shared
            .text
            .with_service(|s| Ok(s.registry.set_icon(role, glyph)?))?;
        shared.font_subscribers.borrow_mut().notify(changed);
        Ok(())
    }
    /// Atomically replaces all overrides. Omitted roles use bundled glyphs.
    /// An empty iterator
    /// restores every default. Only components reading changed roles are invalidated.
    ///
    /// # Errors
    /// Returns [`RuntimeError::Closed`] after the runtime is dropped or shut down, and
    /// `WriteDuringUpdate`, `WriteDuringLayout`, `WriteDuringPaint`,
    /// `WriteDuringInspection` or `WriteDuringDelivery` when called from inside that phase;
    /// and [`RuntimeError::Font`] with
    /// [`FontError::ForeignFont`](crate::FontError::ForeignFont) for a glyph from another
    /// runtime or [`FontError::DuplicateIcon`](crate::FontError::DuplicateIcon) for a role
    /// listed twice. Either rejects the entire change.
    pub fn set_overrides(
        &self,
        icons: impl IntoIterator<Item = (Icon, IconGlyph)>,
    ) -> Result<(), RuntimeError> {
        // Exhaust user iteration before borrowing the registry or checking lifecycle:
        // an iterator may itself call UI APIs or drop the runtime.
        let icons = icons.into_iter().collect();
        let shared = self.shared.upgrade().ok_or(RuntimeError::Closed)?;
        shared.writable()?;
        let changed = shared
            .text
            .with_service(|s| Ok(s.registry.set_icons(icons)?))?;
        shared.font_subscribers.borrow_mut().notify(changed);
        Ok(())
    }
}
impl Runtime {
    /// Font registration and semantic defaults for this runtime; no work is scheduled.
    pub fn fonts(&self) -> FontManager {
        FontManager {
            shared: Rc::downgrade(&self.shared),
        }
    }
    /// Standard icon mappings for this runtime; no work is scheduled.
    pub fn icons(&self) -> IconManager {
        IconManager {
            shared: Rc::downgrade(&self.shared),
        }
    }
    pub(crate) fn default_font_family_id(
        &self,
        role: FontRole,
    ) -> Result<FontFamilyId, RuntimeError> {
        self.text.with_service(|s| {
            s.registry
                .default_family_id(role)
                .ok_or_else(|| TextError::NoFont.into())
        })
    }
    pub(crate) fn track_fonts(&self, node: &Rc<Node>) {
        self.shared.font_subscribers.borrow_mut().track(node);
    }
}
