//! Immutable registrations, lazy discovered families and mutable semantic
//! mappings owned by the text service.
use super::discovery::{
    DiscoveryFactory, FallbackDiscovery, FontDiscovery, FontDiscoveryError, FontDiscoveryRequest,
};
use super::faces::{HeldBuffers, check_family_faces, drawable_faces, register_faces};
use super::fallback::{MAX_NEGATIVE_CACHE_BYTES, MAX_NEGATIVE_CACHE_ENTRIES};
use super::fonts::{FONT_ROLES, FontSourceKind, MATERIAL_ICONS};
use super::{cache::LruCache, error::TextError};
use crate::{
    DiscoveredFamily, FontData, FontError, FontFamilyId, FontId, FontRole, FontSource, FontStyle,
    FontWeight, Icon, IconGlyph, IconSource,
};
use parley::{FontContext, fontique::Blob};
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    rc::Rc,
};
use swash::text::Codepoint as _;

pub(crate) struct RegisteredFace {
    pub(super) data: FontData,
    pub(super) family: usize,
}
pub(crate) struct RegisteredFamily {
    pub(super) name: String,
    /// The discovery session's identity of a family it found.
    provider_id: Option<u64>,
    pub(super) faces: Range<usize>,
}

/// Explicit default families by role; `None` follows the source's defaults.
#[derive(Clone, Copy, Default)]
struct Defaults {
    body: Option<usize>,
    heading: Option<usize>,
    monospace: Option<usize>,
}
impl Defaults {
    const fn set(&mut self, role: FontRole, family: Option<usize>) {
        match role {
            FontRole::Body => self.body = family,
            FontRole::Heading => self.heading = family,
            FontRole::Monospace => self.monospace = family,
        }
    }
    /// The family that replaces the source's default. Headings inherit Body's.
    fn get(self, role: FontRole) -> Option<usize> {
        match role {
            FontRole::Body => self.body,
            FontRole::Heading => self.heading.or(self.body),
            FontRole::Monospace => self.monospace,
        }
    }
}

/// The roles a font source supplies. It supplies headings with Body.
const SOURCE_ROLES: [FontRole; 2] = [FontRole::Body, FontRole::Monospace];

/// The family a font source has for one of [`SOURCE_ROLES`].
#[derive(Clone)]
enum SourceFamily {
    Unresolved,
    Unavailable,
    Resolved(usize),
    Failed(FontDiscoveryError),
}

impl SourceFamily {
    const fn resolved(&self) -> Option<usize> {
        match self {
            Self::Resolved(family) => Some(*family),
            Self::Unresolved | Self::Unavailable | Self::Failed(_) => None,
        }
    }
}

enum DiscoveryState {
    None,
    Pending(DiscoveryFactory),
    Active(Box<dyn FontDiscovery>),
    Failed(FontDiscoveryError),
}

/// Key for definitively absent fallback clusters in one discovery session.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(crate) struct NegativeKey {
    pub(crate) text: String,
    pub(crate) weight: FontWeight,
    pub(crate) style: FontStyle,
    pub(crate) primary_family: usize,
}

impl NegativeKey {
    /// Its approximate size in a cache.
    pub(super) fn bytes(&self) -> usize {
        size_of::<Self>() + self.text.capacity()
    }
}

/// The most distinct unreadable fallback fonts a runtime remembers.
const MAX_UNREADABLE: usize = 64;

pub(crate) struct Registry {
    pub(super) owner: Rc<()>,
    pub(super) faces: Vec<RegisteredFace>,
    pub(super) families: Vec<RegisteredFamily>,
    custom_families: usize,
    custom_faces: usize,
    /// Buffers of the source's fixed fonts and the application's own.
    held: HeldBuffers,
    icon_font: FontId,
    icons: HashMap<Icon, IconGlyph>,
    source_body: SourceFamily,
    source_monospace: SourceFamily,
    defaults: Defaults,
    discovery: DiscoveryState,
    discovered_faces: usize,
    discovered: HeldBuffers,
    /// One blob for each discovered buffer, by [`FontData::blob_key`], so
    /// families that share a buffer share its [`Blob::id`].
    discovered_blobs: HashMap<(usize, usize), Blob<u8>>,
    discovered_blob_ids: HashSet<u64>,
    discovered_by_id: HashMap<u64, usize>,
    /// The families found for fallback, in order.
    fallback_families: Vec<usize>,
    rejected_admission_ids: HashSet<u64>,
    /// Distinct failures of fallback fonts that were skipped, in order.
    unreadable: Vec<FontDiscoveryError>,
    fallback_generation: u64,
    negative_cache: LruCache<NegativeKey, ()>,
    override_repairs: LruCache<NegativeKey, usize>,
}

impl Registry {
    pub(crate) fn new(
        owner: Rc<()>,
        context: &mut FontContext,
        source: &FontSource,
    ) -> Result<Self, TextError> {
        let mut registry = Self {
            faces: Vec::new(),
            families: Vec::new(),
            custom_families: 0,
            custom_faces: 0,
            held: HeldBuffers::default(),
            // The first family, which is registered below.
            icon_font: FontId {
                owner: owner.clone(),
                index: 0,
                family: 0,
            },
            owner,
            icons: HashMap::new(),
            source_body: SourceFamily::Unavailable,
            source_monospace: SourceFamily::Unavailable,
            defaults: Defaults::default(),
            discovery: DiscoveryState::None,
            discovered_faces: 0,
            discovered: HeldBuffers::default(),
            discovered_blobs: HashMap::new(),
            discovered_blob_ids: HashSet::new(),
            discovered_by_id: HashMap::new(),
            fallback_families: Vec::new(),
            rejected_admission_ids: HashSet::new(),
            unreadable: Vec::new(),
            fallback_generation: 0,
            negative_cache: LruCache::new(MAX_NEGATIVE_CACHE_ENTRIES, MAX_NEGATIVE_CACHE_BYTES),
            override_repairs: LruCache::new(MAX_NEGATIVE_CACHE_ENTRIES, MAX_NEGATIVE_CACHE_BYTES),
        };
        let mut fixed = |faces| {
            registry
                .add_fixed_family(context, faces)
                .map_err(|_| TextError::Font)
        };
        fixed(vec![FontData::from_static(MATERIAL_ICONS)])?;
        match &source.0 {
            FontSourceKind::Fixed { body, monospace } => {
                let body = fixed(body.clone())?;
                let monospace = fixed(monospace.clone())?;
                registry.source_body = SourceFamily::Resolved(body);
                registry.source_monospace = SourceFamily::Resolved(monospace);
            }
            FontSourceKind::Empty => {}
            FontSourceKind::Discovery(factory) => {
                registry.source_body = SourceFamily::Unresolved;
                registry.source_monospace = SourceFamily::Unresolved;
                registry.discovery = DiscoveryState::Pending(factory.clone());
            }
        }
        Ok(registry)
    }

    pub(crate) fn has_discovery(&self) -> bool {
        !matches!(self.discovery, DiscoveryState::None)
    }

    pub(crate) fn fallback_generation(&self) -> u64 {
        self.fallback_generation
    }

    pub(crate) fn is_discovered_blob(&self, blob_id: u64) -> bool {
        self.discovered_blob_ids.contains(&blob_id)
    }

    pub(crate) fn family_provider_id(&self, family_index: usize) -> Option<u64> {
        self.families.get(family_index).and_then(|f| f.provider_id)
    }

    pub(crate) fn rejected_admission_ids(&self) -> impl Iterator<Item = u64> + '_ {
        self.rejected_admission_ids.iter().copied()
    }

    pub(crate) fn override_repair(&mut self, key: &NegativeKey) -> Option<usize> {
        self.override_repairs.get(key).copied()
    }

    pub(crate) fn record_override_repair(&mut self, key: NegativeKey, family: usize) {
        let bytes = key.bytes() + size_of::<usize>();
        self.override_repairs.insert(key, family, bytes);
    }

    /// The discovery session, which the first call starts, or `None` when the
    /// source has none.
    fn session(&mut self) -> Result<Option<&mut dyn FontDiscovery>, FontDiscoveryError> {
        if let DiscoveryState::Pending(factory) = &self.discovery {
            let factory = factory.clone();
            self.discovery = match factory() {
                Ok(session) => DiscoveryState::Active(session),
                Err(error) => DiscoveryState::Failed(error),
            };
        }
        match &mut self.discovery {
            DiscoveryState::None | DiscoveryState::Pending(_) => Ok(None),
            DiscoveryState::Active(session) => Ok(Some(session.as_mut())),
            DiscoveryState::Failed(error) => Err(error.clone()),
        }
    }

    /// The source's family for `role`.
    const fn source(&self, role: FontRole) -> &SourceFamily {
        match role {
            FontRole::Body | FontRole::Heading => &self.source_body,
            FontRole::Monospace => &self.source_monospace,
        }
    }

    /// Resolves the source's family for `role` on demand, and no other role's.
    /// The session is asked at most once for each role, whatever it answers.
    fn resolve_source(
        &mut self,
        context: &mut FontContext,
        role: FontRole,
    ) -> Result<Option<usize>, FontDiscoveryError> {
        if let SourceFamily::Unresolved = self.source(role) {
            let asked = match role {
                FontRole::Body | FontRole::Heading => FontRole::Body,
                FontRole::Monospace => FontRole::Monospace,
            };
            let found = match self.session()? {
                Some(session) => session.role(asked),
                None => Ok(None),
            };
            let family = match found {
                Ok(family) => family
                    .and_then(|family| self.admit_discovered_family(context, family, false))
                    .map_or(SourceFamily::Unavailable, SourceFamily::Resolved),
                Err(error) => SourceFamily::Failed(error),
            };
            if family.resolved().is_some() {
                self.advance_generation();
            }
            match role {
                FontRole::Body | FontRole::Heading => self.source_body = family,
                FontRole::Monospace => self.source_monospace = family,
            }
        }
        match self.source(role) {
            SourceFamily::Failed(error) => Err(error.clone()),
            family => Ok(family.resolved()),
        }
    }

    /// Text that lacked a font before may have one now.
    const fn advance_generation(&mut self) {
        self.fallback_generation = self.fallback_generation.wrapping_add(1);
    }

    /// Resolves the source's families that no override replaces and that are
    /// still unresolved, so they can take part in text fallback when a cluster
    /// hits `.notdef`. Returns `true` if at least one became available.
    pub(crate) fn resolve_source_fallbacks(
        &mut self,
        context: &mut FontContext,
    ) -> Result<bool, FontDiscoveryError> {
        let mut added = false;
        for role in SOURCE_ROLES {
            if self.defaults.get(role).is_none()
                && matches!(self.source(role), SourceFamily::Unresolved)
            {
                added |= self.resolve_source(context, role)?.is_some();
            }
        }
        Ok(added)
    }

    pub(crate) fn discover_fallback(
        &mut self,
        request: &FontDiscoveryRequest<'_>,
    ) -> Result<FallbackDiscovery, FontDiscoveryError> {
        let Some(session) = self.session()? else {
            return Ok(FallbackDiscovery::not_found(0));
        };
        let mut outcome = session.fallback(request)?;
        for error in outcome.take_unreadable() {
            if self.unreadable.len() < MAX_UNREADABLE && !self.unreadable.contains(&error) {
                #[cfg(debug_assertions)]
                eprintln!("[pert-ui fonts] Skipped an unreadable fallback font: {error}");
                self.unreadable.push(error);
            }
        }
        Ok(outcome)
    }

    pub(crate) fn unreadable_fonts(&self) -> &[FontDiscoveryError] {
        &self.unreadable
    }

    pub(crate) fn is_negative_cached(&mut self, key: &NegativeKey) -> bool {
        self.negative_cache.get(key).is_some()
    }

    pub(crate) fn insert_negative_cache(&mut self, key: NegativeKey) {
        let bytes = key.bytes();
        self.negative_cache.insert(key, (), bytes);
    }

    /// Atomically validates and admits a discovered family under one immutable
    /// synthetic family name. Returns `None` if no valid drawable faces remain
    /// or if a discovered session budget would be exceeded. A refused family
    /// is not asked for again: faces stay invalid and the budgets only shrink.
    pub(crate) fn admit_discovered_family(
        &mut self,
        context: &mut FontContext,
        family: DiscoveredFamily,
        is_fallback: bool,
    ) -> Option<usize> {
        let (provider_id, raw_faces) = family.into_parts();
        if let Some(&existing) = self.discovered_by_id.get(&provider_id) {
            return Some(existing);
        }
        let faces = drawable_faces(&raw_faces);
        let count = self.discovered_faces + faces.len();
        let admissible = !faces.is_empty()
            && count <= FontSource::MAX_DISCOVERED_FACES
            && !(is_fallback && self.fallback_families_full());
        let added = admissible.then(|| {
            self.discovered.adding(
                &faces,
                FontSource::MAX_DISCOVERED_FACE_BYTES,
                FontSource::MAX_DISCOVERED_TOTAL_BYTES,
            )
        });
        let Some(added) = added.flatten() else {
            self.rejected_admission_ids.insert(provider_id);
            return None;
        };
        self.discovered.add(added);
        self.discovered_faces = count;
        let family = self.add_family(context, faces, Some(provider_id));
        self.discovered_by_id.insert(provider_id, family);
        if is_fallback {
            self.fallback_families.push(family);
            self.advance_generation();
        }
        Some(family)
    }

    fn fallback_families_full(&self) -> bool {
        self.fallback_families.len() >= FontSource::MAX_DISCOVERED_FAMILIES
    }

    /// Whether no further fallback family can be admitted, whatever its size.
    pub(crate) fn discovery_full(&self) -> bool {
        self.fallback_families_full()
            || self.discovered_faces >= FontSource::MAX_DISCOVERED_FACES
            || self.discovered.bytes >= FontSource::MAX_DISCOVERED_TOTAL_BYTES
    }

    /// Adds validated faces under one immutable family name.
    fn add_family(
        &mut self,
        context: &mut FontContext,
        faces: Vec<FontData>,
        provider_id: Option<u64>,
    ) -> usize {
        let family = self.families.len();
        let kind = if provider_id.is_some() { "sys-" } else { "" };
        let name = format!("pert-ui-{kind}family-{family}");
        let blobs = faces.iter().map(|data| {
            let blob = || Blob::new(data.0.clone());
            if provider_id.is_none() {
                return blob();
            }
            let shared = self.discovered_blobs.entry(data.blob_key());
            let shared = shared.or_insert_with(blob).clone();
            self.discovered_blob_ids.insert(shared.id());
            shared
        });
        register_faces(&mut context.collection, blobs, &name);
        let first = self.faces.len();
        self.faces.extend(
            faces
                .into_iter()
                .map(|data| RegisteredFace { data, family }),
        );
        self.families.push(RegisteredFamily {
            name,
            provider_id,
            faces: first..self.faces.len(),
        });
        family
    }

    pub(crate) fn register(
        &mut self,
        context: &mut FontContext,
        data: FontData,
    ) -> Result<FontId, FontError> {
        let family = self.add_custom_family(context, vec![data])?;
        Ok(FontId {
            owner: self.owner.clone(),
            index: self.families[family].faces.start,
            family,
        })
    }
    pub(crate) fn register_family(
        &mut self,
        context: &mut FontContext,
        faces: Vec<FontData>,
    ) -> Result<FontFamilyId, FontError> {
        let family = self.add_custom_family(context, faces)?;
        Ok(self.family_id(family))
    }
    /// Adds a family within the limits on an application's own fonts.
    fn add_custom_family(
        &mut self,
        context: &mut FontContext,
        faces: Vec<FontData>,
    ) -> Result<usize, FontError> {
        if faces.is_empty() {
            return Err(FontError::EmptyFamily);
        }
        let count = self.custom_faces + faces.len();
        if self.custom_families >= crate::FontManager::MAX_CUSTOM_FAMILIES
            || count > crate::FontManager::MAX_CUSTOM_FACES
        {
            return Err(FontError::TooLarge);
        }
        let family = self.add_fixed_family(context, faces)?;
        self.custom_families += 1;
        self.custom_faces = count;
        Ok(family)
    }
    /// Checks every face before it adds any of them.
    fn add_fixed_family(
        &mut self,
        context: &mut FontContext,
        faces: Vec<FontData>,
    ) -> Result<usize, FontError> {
        let max_total = crate::FontManager::MAX_TOTAL_BYTES;
        let added = self
            .held
            .adding(&faces, FontData::MAX_BYTES, max_total)
            .ok_or(FontError::TooLarge)?;
        check_family_faces(&faces)?;
        self.held.add(added);
        Ok(self.add_family(context, faces, None))
    }
    pub(crate) fn validate_face(&self, id: &FontId) -> Result<usize, FontError> {
        if !Rc::ptr_eq(&id.owner, &self.owner)
            || id.index >= self.faces.len()
            || self.faces[id.index].family != id.family
        {
            Err(FontError::ForeignFont)
        } else {
            Ok(id.index)
        }
    }
    pub(crate) fn validate_face_family(&self, id: &FontId) -> Result<usize, FontError> {
        let face = self.validate_face(id)?;
        Ok(self.faces[face].family)
    }
    pub(crate) fn validate_family(&self, id: &FontFamilyId) -> Result<usize, FontError> {
        if !Rc::ptr_eq(&id.owner, &self.owner) || id.index >= self.families.len() {
            Err(FontError::ForeignFont)
        } else {
            Ok(id.index)
        }
    }
    /// Non-resolving inspection of the currently active default family for
    /// `role`. Does not trigger lazy font discovery.
    pub(crate) fn peek_default_family_index(&self, role: FontRole) -> Option<usize> {
        self.defaults
            .get(role)
            .or_else(|| self.source(role).resolved())
    }
    /// Resolves the effective default family for `role`, triggering lazy
    /// discovery only if `role` is unoverridden and its source default has not
    /// been resolved yet.
    pub(crate) fn default_family_index(
        &mut self,
        context: &mut FontContext,
        role: FontRole,
    ) -> Result<Option<usize>, FontDiscoveryError> {
        match self.defaults.get(role) {
            Some(family) => Ok(Some(family)),
            None => self.resolve_source(context, role),
        }
    }
    /// Non-resolving list of already-available fallback family indices (resolved
    /// source roles followed by admitted discovered fallback families).
    pub(crate) fn fallback_family_indices(&self) -> Vec<usize> {
        let sources = SOURCE_ROLES.map(|role| self.source(role).resolved());
        let mut families = Vec::with_capacity(sources.len() + self.fallback_families.len());
        for family in sources
            .into_iter()
            .flatten()
            .chain(self.fallback_families.iter().copied())
        {
            if !families.contains(&family) {
                families.push(family);
            }
        }
        families
    }
    /// Whether one face of `family` has a glyph for every character of `text`
    /// that needs one.
    pub(crate) fn family_maps(&self, family: usize, text: &str) -> bool {
        self.faces[self.families[family].faces.clone()]
            .iter()
            .filter_map(|face| swash::FontRef::from_index(face.data.bytes(), 0))
            .any(|face| {
                let map = face.charmap();
                // Shaping also takes a character apart when that is what the
                // font has, such as a letter and its accent.
                text.chars().all(|ch| {
                    super::fallback::is_ignorable_for_ink(ch)
                        || map.map(ch) != 0
                        || ch.decompose().all(|part| map.map(part) != 0)
                })
            })
    }
    #[cfg(test)]
    pub(crate) fn fallback_families(&self) -> Vec<&str> {
        self.fallback_family_indices()
            .into_iter()
            .map(|idx| self.families[idx].name.as_str())
            .collect()
    }
    #[cfg(test)]
    pub(crate) fn icon_face_id(&self) -> FontId {
        self.icon_font.clone()
    }
    #[cfg(test)]
    pub(crate) fn retained_bytes(&self) -> usize {
        self.held.bytes
    }
    #[cfg(test)]
    pub(crate) fn discovered_bytes(&self) -> usize {
        self.discovered.bytes
    }
    fn family_id(&self, index: usize) -> FontFamilyId {
        FontFamilyId {
            owner: self.owner.clone(),
            index,
        }
    }
    pub(crate) fn default_family_id(
        &mut self,
        context: &mut FontContext,
        role: FontRole,
    ) -> Result<Option<FontFamilyId>, FontDiscoveryError> {
        Ok(self
            .default_family_index(context, role)?
            .map(|index| self.family_id(index)))
    }
    pub(crate) fn set_default(
        &mut self,
        context: &mut FontContext,
        role: FontRole,
        id: Option<&FontFamilyId>,
    ) -> Result<(u64, [Option<FontFamilyId>; FONT_ROLES.len()]), FontError> {
        let index = id.map(|id| self.validate_family(id)).transpose()?;
        let mut defaults = self.defaults;
        defaults.set(role, index);
        // A role that follows the source again needs its family. Find it before
        // anything changes, so a failure leaves the defaults as they were, and
        // never for an override.
        if defaults.get(role).is_none() {
            let _available = self.resolve_source(context, role)?;
        }
        let before = FONT_ROLES.map(|role| self.peek_default_family_index(role));
        self.defaults = defaults;
        let changed = FONT_ROLES
            .into_iter()
            .zip(before)
            .filter(|&(role, before)| self.peek_default_family_index(role) != before)
            .fold(0, |mask, (role, _)| mask | role.mask());
        let resolved = FONT_ROLES.map(|r| {
            self.peek_default_family_index(r)
                .map(|idx| self.family_id(idx))
        });
        Ok((changed, resolved))
    }
    pub(crate) fn glyph(&self, font: &FontId, character: char) -> Result<IconGlyph, FontError> {
        let index = self.validate_face(font)?;
        let face = swash::FontRef::from_index(self.faces[index].data.bytes(), 0)
            .ok_or(FontError::InvalidData)?;
        if character.is_control() || character.is_whitespace() || face.charmap().map(character) == 0
        {
            return Err(FontError::MissingGlyph(character));
        }
        Ok(IconGlyph {
            font: font.clone(),
            character,
        })
    }
    pub(crate) fn icon(&self, source: &IconSource) -> Result<(usize, char, u64), FontError> {
        match source {
            IconSource::Custom(glyph) => {
                Ok((self.validate_face_family(&glyph.font)?, glyph.character, 0))
            }
            IconSource::Standard(role) => {
                let (family, character) = self.standard_icon(&self.icons, *role);
                Ok((family, character, role.mask()))
            }
        }
    }
    /// The family and character that `icons` give `role`.
    fn standard_icon(&self, icons: &HashMap<Icon, IconGlyph>, role: Icon) -> (usize, char) {
        icons
            .get(&role)
            .map_or((self.icon_font.family, role.character()), |glyph| {
                (glyph.font.family, glyph.character)
            })
    }
    /// Replaces the glyphs of all roles and returns the roles that changed.
    fn replace_icons(&mut self, icons: HashMap<Icon, IconGlyph>) -> u64 {
        let before = std::mem::replace(&mut self.icons, icons);
        before
            .keys()
            .chain(self.icons.keys())
            .filter(|&&role| {
                self.standard_icon(&before, role) != self.standard_icon(&self.icons, role)
            })
            .fold(0, |mask, role| mask | role.mask())
    }
    pub(crate) fn set_icon(
        &mut self,
        role: Icon,
        glyph: Option<IconGlyph>,
    ) -> Result<u64, FontError> {
        let mut icons = self.icons.clone();
        if let Some(glyph) = glyph {
            self.validate_face(&glyph.font)?;
            icons.insert(role, glyph);
        } else {
            icons.remove(&role);
        }
        Ok(self.replace_icons(icons))
    }
    pub(crate) fn set_icons(&mut self, icons: Vec<(Icon, IconGlyph)>) -> Result<u64, FontError> {
        let mut next = HashMap::new();
        for (role, glyph) in icons {
            self.validate_face(&glyph.font)?;
            if next.insert(role, glyph).is_some() {
                return Err(FontError::DuplicateIcon);
            }
        }
        Ok(self.replace_icons(next))
    }
}
