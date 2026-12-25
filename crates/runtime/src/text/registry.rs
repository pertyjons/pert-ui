//! Immutable registrations, lazy discovered families and mutable semantic
//! mappings owned by the text service.
use super::discovery::{
    DiscoveryFactory, FallbackDiscovery, FontDiscovery, FontDiscoveryError, FontDiscoveryRequest,
};
use super::fallback::{MAX_NEGATIVE_CACHE_BYTES, MAX_NEGATIVE_CACHE_ENTRIES};
use super::fonts::{
    FONT_ROLES, FontSourceKind, MATERIAL_ICONS, validate_discovered_family_faces,
    validate_family_faces,
};
use super::{cache::LruCache, error::TextError};
use crate::{
    DiscoveredFamily, FontData, FontError, FontFamilyId, FontId, FontRole, FontSource, FontStyle,
    FontWeight, Icon, IconGlyph, IconSource,
};
use std::collections::BTreeMap;
use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
};
use swash::text::Codepoint as _;

pub(crate) struct RegisteredFace {
    pub(super) data: FontData,
    pub(super) family: usize,
}
pub(crate) struct RegisteredFamily {
    pub(super) name: String,
    pub(super) provider_id: Option<u64>,
    #[cfg(test)]
    pub(super) faces: Vec<usize>,
}
/// Explicit default family overrides by role; `None` follows the source's defaults.
#[derive(Clone, Copy, Default)]
struct Defaults {
    body: Option<usize>,
    heading: Option<usize>,
    monospace: Option<usize>,
}
impl Defaults {
    fn slot(&mut self, role: FontRole) -> &mut Option<usize> {
        match role {
            FontRole::Body => &mut self.body,
            FontRole::Heading => &mut self.heading,
            FontRole::Monospace => &mut self.monospace,
        }
    }
    fn get(mut self, role: FontRole) -> Option<usize> {
        *self.slot(role)
    }
}

#[derive(Clone, Eq, PartialEq)]
enum SourceRoleState {
    Unresolved,
    Unavailable,
    Resolved(usize),
    Failed(FontDiscoveryError),
}

impl SourceRoleState {
    const fn resolved(&self) -> Option<usize> {
        match self {
            Self::Resolved(idx) => Some(*idx),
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
    icon_face: usize,
    icon_family: usize,
    source_body: SourceRoleState,
    source_monospace: SourceRoleState,
    defaults: Defaults,
    icons: BTreeMap<u64, IconGlyph>,
    retained_blobs: HashSet<(usize, usize)>,
    bytes: usize,
    /// Stable `Blob<u8>` cache keyed by `FontData::blob_key()` so identical
    /// retained buffers keep one immutable `Blob::id()`.
    cached_blobs: HashMap<(usize, usize), parley::fontique::Blob<u8>>,
    discovery: DiscoveryState,
    discovered_fallback_families: usize,
    discovered_faces: usize,
    discovered_blobs: HashSet<(usize, usize)>,
    discovered_bytes: usize,
    discovered_by_id: HashMap<u64, usize>,
    discovered_fallback_indices: Vec<usize>,
    discovered_blob_ids: HashSet<u64>,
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
        context: &mut parley::FontContext,
        source: &FontSource,
    ) -> Result<Self, TextError> {
        let mut registry = Self {
            owner,
            faces: Vec::new(),
            families: Vec::new(),
            custom_families: 0,
            custom_faces: 0,
            icon_face: 0,
            icon_family: 0,
            source_body: SourceRoleState::Unavailable,
            source_monospace: SourceRoleState::Unavailable,
            defaults: Defaults::default(),
            icons: BTreeMap::new(),
            retained_blobs: HashSet::new(),
            bytes: 0,
            cached_blobs: HashMap::new(),
            discovery: DiscoveryState::None,
            discovered_fallback_families: 0,
            discovered_faces: 0,
            discovered_blobs: HashSet::new(),
            discovered_bytes: 0,
            discovered_by_id: HashMap::new(),
            discovered_fallback_indices: Vec::new(),
            discovered_blob_ids: HashSet::new(),
            rejected_admission_ids: HashSet::new(),
            unreadable: Vec::new(),
            fallback_generation: 0,
            negative_cache: LruCache::new(MAX_NEGATIVE_CACHE_ENTRIES, MAX_NEGATIVE_CACHE_BYTES),
            override_repairs: LruCache::new(MAX_NEGATIVE_CACHE_ENTRIES, MAX_NEGATIVE_CACHE_BYTES),
        };
        let (icon_family, icon_face) = registry
            .register_family_inner(context, vec![FontData::from_static(MATERIAL_ICONS)], false)
            .map_err(|_| TextError::Font)?;
        registry.icon_family = icon_family;
        registry.icon_face = icon_face;
        match &source.0 {
            FontSourceKind::Fixed { body, monospace } => {
                registry.source_body = SourceRoleState::Resolved(
                    registry
                        .register_family_inner(context, body.clone(), false)
                        .map_err(|_| TextError::Font)?
                        .0,
                );
                registry.source_monospace = SourceRoleState::Resolved(
                    registry
                        .register_family_inner(context, monospace.clone(), false)
                        .map_err(|_| TextError::Font)?
                        .0,
                );
            }
            FontSourceKind::Empty => {}
            FontSourceKind::Discovery(factory) => {
                registry.source_body = SourceRoleState::Unresolved;
                registry.source_monospace = SourceRoleState::Unresolved;
                registry.discovery = DiscoveryState::Pending(factory.clone());
            }
        }
        Ok(registry)
    }

    fn cached_blob(&mut self, data: &FontData) -> parley::fontique::Blob<u8> {
        let key = data.blob_key();
        self.cached_blobs
            .entry(key)
            .or_insert_with(|| parley::fontique::Blob::new(data.0.clone()))
            .clone()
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

    pub(crate) fn has_unresolved_source_roles(&self) -> bool {
        (self.defaults.get(FontRole::Body).is_none()
            && matches!(self.source_body, SourceRoleState::Unresolved))
            || (self.defaults.get(FontRole::Monospace).is_none()
                && matches!(self.source_monospace, SourceRoleState::Unresolved))
    }

    pub(crate) fn rejected_admission_ids(&self) -> impl Iterator<Item = u64> + '_ {
        self.rejected_admission_ids.iter().copied()
    }

    pub(crate) fn override_repair(&mut self, key: &NegativeKey) -> Option<usize> {
        self.override_repairs.get(key)
    }

    pub(crate) fn record_override_repair(&mut self, key: NegativeKey, family: usize) {
        let bytes = size_of::<NegativeKey>() + key.text.capacity() + size_of::<usize>();
        self.override_repairs.insert(key, family, bytes);
    }

    fn ensure_discovery(&mut self) -> Result<Option<&mut dyn FontDiscovery>, FontDiscoveryError> {
        match &self.discovery {
            DiscoveryState::None => return Ok(None),
            DiscoveryState::Failed(err) => return Err(err.clone()),
            DiscoveryState::Active(_) => {}
            DiscoveryState::Pending(factory) => {
                let factory = factory.clone();
                match factory() {
                    Ok(session) => self.discovery = DiscoveryState::Active(session),
                    Err(err) => {
                        self.discovery = DiscoveryState::Failed(err.clone());
                        return Err(err);
                    }
                }
            }
        }
        match &mut self.discovery {
            DiscoveryState::Active(session) => Ok(Some(session.as_mut())),
            _ => Ok(None),
        }
    }

    /// Resolves a base source role (`Body` or `Monospace`) on demand, never
    /// resolving `Monospace` for `Heading`/`Body` or vice versa.
    fn resolve_source_role(
        &mut self,
        context: &mut parley::FontContext,
        role: FontRole,
    ) -> Result<Option<usize>, FontDiscoveryError> {
        let base = match role {
            FontRole::Body | FontRole::Heading => FontRole::Body,
            FontRole::Monospace => FontRole::Monospace,
        };
        let state = match base {
            FontRole::Body => &self.source_body,
            FontRole::Monospace => &self.source_monospace,
            FontRole::Heading => unreachable!(),
        };
        match state {
            SourceRoleState::Resolved(idx) => return Ok(Some(*idx)),
            SourceRoleState::Unavailable => return Ok(None),
            SourceRoleState::Failed(err) => return Err(err.clone()),
            SourceRoleState::Unresolved => {}
        }
        let discovered = {
            let Some(session) = self.ensure_discovery()? else {
                match base {
                    FontRole::Body => self.source_body = SourceRoleState::Unavailable,
                    FontRole::Monospace => self.source_monospace = SourceRoleState::Unavailable,
                    FontRole::Heading => unreachable!(),
                }
                return Ok(None);
            };
            match session.role(base) {
                Ok(found) => found,
                Err(err) => {
                    // Latch role failure so `FontDiscovery::role` is called at
                    // most once per distinct role, matching its contract.
                    match base {
                        FontRole::Body => self.source_body = SourceRoleState::Failed(err.clone()),
                        FontRole::Monospace => {
                            self.source_monospace = SourceRoleState::Failed(err.clone())
                        }
                        FontRole::Heading => unreachable!(),
                    }
                    return Err(err);
                }
            }
        };
        let resolved = discovered
            .and_then(|family| self.admit_discovered_family(context, family, false))
            .map(SourceRoleState::Resolved)
            .unwrap_or(SourceRoleState::Unavailable);
        let resolved_idx = resolved.resolved();
        match base {
            FontRole::Body => self.source_body = resolved,
            FontRole::Monospace => self.source_monospace = resolved,
            FontRole::Heading => unreachable!(),
        }
        if resolved_idx.is_some() {
            self.fallback_generation = self.fallback_generation.wrapping_add(1);
        }
        Ok(resolved_idx)
    }

    /// Resolves any still-unresolved unoverridden source roles (`Body`,
    /// `Monospace`) so they can participate in text fallback when a cluster
    /// hits `.notdef`. Returns `true` if at least one new source role family
    /// became available.
    pub(crate) fn resolve_source_fallbacks(
        &mut self,
        context: &mut parley::FontContext,
    ) -> Result<bool, FontDiscoveryError> {
        let mut added = false;
        if self.defaults.get(FontRole::Body).is_none()
            && matches!(self.source_body, SourceRoleState::Unresolved)
            && self.resolve_source_role(context, FontRole::Body)?.is_some()
        {
            added = true;
        }
        if self.defaults.get(FontRole::Monospace).is_none()
            && matches!(self.source_monospace, SourceRoleState::Unresolved)
            && self
                .resolve_source_role(context, FontRole::Monospace)?
                .is_some()
        {
            added = true;
        }
        Ok(added)
    }

    pub(crate) fn discover_fallback(
        &mut self,
        request: &FontDiscoveryRequest<'_>,
    ) -> Result<FallbackDiscovery, FontDiscoveryError> {
        let Some(session) = self.ensure_discovery()? else {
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
        context: &mut parley::FontContext,
        family: DiscoveredFamily,
        is_fallback: bool,
    ) -> Option<usize> {
        let (provider_id, raw_faces) = family.into_parts();
        if let Some(&existing) = self.discovered_by_id.get(&provider_id) {
            if is_fallback
                && !self.discovered_fallback_indices.contains(&existing)
                && self.source_body.resolved() != Some(existing)
                && self.source_monospace.resolved() != Some(existing)
            {
                self.discovered_fallback_indices.push(existing);
                self.fallback_generation = self.fallback_generation.wrapping_add(1);
            }
            return Some(existing);
        }
        let faces = validate_discovered_family_faces(&raw_faces);
        let Some((projected_bytes, batch_blobs)) = self.admissible(&faces, is_fallback) else {
            self.rejected_admission_ids.insert(provider_id);
            return None;
        };
        let family_index = self.families.len();
        let family_name = format!("pert-ui-sys-family-{family_index}");
        let mut blobs = Vec::with_capacity(faces.len());
        for data in &faces {
            blobs.push(self.cached_blob(data));
        }
        for blob in blobs.iter().rev() {
            let registered = context.collection.register_fonts(
                blob.clone(),
                Some(parley::fontique::FontInfoOverride {
                    family_name: Some(&family_name),
                    ..Default::default()
                }),
            );
            debug_assert!(registered.len() == 1 && registered[0].1.len() == 1);
            self.discovered_blob_ids.insert(blob.id());
        }
        #[cfg(test)]
        let mut face_indices = Vec::with_capacity(faces.len());
        let face_count = faces.len();
        for data in faces {
            #[cfg(test)]
            face_indices.push(self.faces.len());
            self.faces.push(RegisteredFace {
                data,
                family: family_index,
            });
        }
        self.families.push(RegisteredFamily {
            name: family_name,
            provider_id: Some(provider_id),
            #[cfg(test)]
            faces: face_indices,
        });
        if is_fallback {
            self.discovered_fallback_families += 1;
            self.discovered_fallback_indices.push(family_index);
            self.fallback_generation = self.fallback_generation.wrapping_add(1);
        }
        self.discovered_faces += face_count;
        self.discovered_blobs.extend(batch_blobs);
        self.discovered_bytes = projected_bytes;
        self.discovered_by_id.insert(provider_id, family_index);
        Some(family_index)
    }

    /// The discovered bytes after admitting `faces` and their new blobs, or
    /// `None` when there are none or a session budget would be exceeded.
    fn admissible(
        &self,
        faces: &[FontData],
        is_fallback: bool,
    ) -> Option<(usize, HashSet<(usize, usize)>)> {
        let count = self.discovered_faces.checked_add(faces.len())?;
        if faces.is_empty()
            || count > FontSource::MAX_DISCOVERED_FACES
            || (is_fallback
                && self.discovered_fallback_families >= FontSource::MAX_DISCOVERED_FAMILIES)
        {
            return None;
        }
        let mut bytes = self.discovered_bytes;
        let mut blobs = HashSet::new();
        for data in faces {
            let len = data.bytes().len();
            if len > FontSource::MAX_DISCOVERED_FACE_BYTES {
                return None;
            }
            let key = data.blob_key();
            if !self.discovered_blobs.contains(&key) && blobs.insert(key) {
                bytes = bytes.checked_add(len)?;
            }
        }
        (bytes <= FontSource::MAX_DISCOVERED_TOTAL_BYTES).then_some((bytes, blobs))
    }

    /// Whether no further fallback family can be admitted, whatever its size.
    pub(crate) fn discovery_full(&self) -> bool {
        self.discovered_fallback_families >= FontSource::MAX_DISCOVERED_FAMILIES
            || self.discovered_faces >= FontSource::MAX_DISCOVERED_FACES
            || self.discovered_bytes >= FontSource::MAX_DISCOVERED_TOTAL_BYTES
    }

    pub(crate) fn register(
        &mut self,
        context: &mut parley::FontContext,
        data: FontData,
    ) -> Result<FontId, FontError> {
        let (family, index) = self.register_family_inner(context, vec![data], true)?;
        Ok(FontId {
            owner: self.owner.clone(),
            index,
            family,
        })
    }
    pub(crate) fn register_family(
        &mut self,
        context: &mut parley::FontContext,
        faces: Vec<FontData>,
    ) -> Result<FontFamilyId, FontError> {
        let (index, _) = self.register_family_inner(context, faces, true)?;
        Ok(FontFamilyId {
            owner: self.owner.clone(),
            index,
        })
    }
    /// Atomically validates and registers all `faces` under one immutable
    /// `fontique` family. Returns `(family_index, first_face_index)`.
    fn register_family_inner(
        &mut self,
        context: &mut parley::FontContext,
        faces: Vec<FontData>,
        enforce_custom_limits: bool,
    ) -> Result<(usize, usize), FontError> {
        if faces.is_empty() {
            return Err(FontError::EmptyFamily);
        }
        if enforce_custom_limits {
            if self.custom_families >= crate::FontManager::MAX_CUSTOM_FAMILIES {
                return Err(FontError::TooLarge);
            }
            if self
                .custom_faces
                .checked_add(faces.len())
                .is_none_or(|total| total > crate::FontManager::MAX_CUSTOM_FACES)
            {
                return Err(FontError::TooLarge);
            }
        }
        let mut projected_bytes = self.bytes;
        let mut batch_blobs = HashSet::new();
        for data in &faces {
            let bytes = data.bytes();
            if bytes.len() > FontData::MAX_BYTES {
                return Err(FontError::TooLarge);
            }
            let key = data.blob_key();
            if !self.retained_blobs.contains(&key) && batch_blobs.insert(key) {
                projected_bytes = projected_bytes
                    .checked_add(bytes.len())
                    .ok_or(FontError::TooLarge)?;
                if projected_bytes > crate::FontManager::MAX_TOTAL_BYTES {
                    return Err(FontError::TooLarge);
                }
            }
        }
        // Validate every face (outline tables, fontique acceptance, duplicate
        // attributes) before mutating either `self` or `context.collection`.
        validate_family_faces(&faces)?;

        let family_index = self.families.len();
        let family_name = format!("pert-ui-family-{family_index}");
        // `fontique::Collection::register_fonts` prepends new faces into an
        // existing family; iterating in reverse preserves the caller's order.
        for data in faces.iter().rev() {
            let registered = context.collection.register_fonts(
                parley::fontique::Blob::new(data.0.clone()),
                Some(parley::fontique::FontInfoOverride {
                    family_name: Some(&family_name),
                    ..Default::default()
                }),
            );
            debug_assert!(registered.len() == 1 && registered[0].1.len() == 1);
        }
        let first_face = self.faces.len();
        #[cfg(test)]
        let mut face_indices = Vec::with_capacity(faces.len());
        let face_count = faces.len();
        for data in faces {
            #[cfg(test)]
            face_indices.push(self.faces.len());
            self.faces.push(RegisteredFace {
                data,
                family: family_index,
            });
        }
        self.families.push(RegisteredFamily {
            name: family_name,
            provider_id: None,
            #[cfg(test)]
            faces: face_indices,
        });
        if enforce_custom_limits {
            self.custom_families += 1;
            self.custom_faces += face_count;
        }
        self.retained_blobs.extend(batch_blobs);
        self.bytes = projected_bytes;
        Ok((family_index, first_face))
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
        self.defaults.get(role).or_else(|| match role {
            FontRole::Body => self.source_body.resolved(),
            FontRole::Heading => self.peek_default_family_index(FontRole::Body),
            FontRole::Monospace => self.source_monospace.resolved(),
        })
    }
    /// Resolves the effective default family for `role`, triggering lazy
    /// discovery only if `role` is unoverridden and its source default has not
    /// been resolved yet.
    pub(crate) fn default_family_index(
        &mut self,
        context: &mut parley::FontContext,
        role: FontRole,
    ) -> Result<Option<usize>, FontDiscoveryError> {
        if let Some(index) = self.defaults.get(role) {
            return Ok(Some(index));
        }
        match role {
            FontRole::Body => self.resolve_source_role(context, FontRole::Body),
            FontRole::Heading => self.default_family_index(context, FontRole::Body),
            FontRole::Monospace => self.resolve_source_role(context, FontRole::Monospace),
        }
    }
    /// Non-resolving list of already-available fallback family indices (resolved
    /// source roles followed by admitted discovered fallback families).
    pub(crate) fn fallback_family_indices(&self) -> Vec<usize> {
        let mut indices = Vec::with_capacity(2 + self.discovered_fallback_indices.len());
        if let Some(body) = self.source_body.resolved() {
            indices.push(body);
        }
        if let Some(mono) = self.source_monospace.resolved()
            && !indices.contains(&mono)
        {
            indices.push(mono);
        }
        for &idx in &self.discovered_fallback_indices {
            if !indices.contains(&idx) {
                indices.push(idx);
            }
        }
        indices
    }
    /// Whether one face of `family` has a glyph for every character of `text`
    /// that needs one.
    pub(crate) fn family_maps(&self, family: usize, text: &str) -> bool {
        self.faces
            .iter()
            .filter(|face| face.family == family)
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
        FontId {
            owner: self.owner.clone(),
            index: self.icon_face,
            family: self.icon_family,
        }
    }
    #[cfg(test)]
    pub(crate) fn retained_bytes(&self) -> usize {
        self.bytes
    }
    #[cfg(test)]
    pub(crate) fn discovered_bytes(&self) -> usize {
        self.discovered_bytes
    }
    fn family_id_from_index(&self, index: usize) -> FontFamilyId {
        FontFamilyId {
            owner: self.owner.clone(),
            index,
        }
    }
    pub(crate) fn default_family_id(
        &mut self,
        context: &mut parley::FontContext,
        role: FontRole,
    ) -> Result<Option<FontFamilyId>, FontDiscoveryError> {
        Ok(self
            .default_family_index(context, role)?
            .map(|index| self.family_id_from_index(index)))
    }
    pub(crate) fn set_default(
        &mut self,
        context: &mut parley::FontContext,
        role: FontRole,
        id: Option<&FontFamilyId>,
    ) -> Result<(u64, [Option<FontFamilyId>; FONT_ROLES.len()]), FontError> {
        let index = id.map(|id| self.validate_family(id)).transpose()?;
        // Preflight lazy resolution ONLY when resetting a role back to an
        // unresolved source default, before mutating `self.defaults`, so
        // setting overrides never triggers discovery and failures stay atomic.
        if index.is_none() {
            match role {
                FontRole::Body => {
                    let _ = self.resolve_source_role(context, FontRole::Body)?;
                }
                FontRole::Heading if self.defaults.get(FontRole::Body).is_none() => {
                    let _ = self.resolve_source_role(context, FontRole::Body)?;
                }
                FontRole::Monospace => {
                    let _ = self.resolve_source_role(context, FontRole::Monospace)?;
                }
                FontRole::Heading => {}
            }
        }
        let before = FONT_ROLES.map(|r| self.peek_default_family_index(r));
        *self.defaults.slot(role) = index;
        let changed = FONT_ROLES.iter().zip(before).fold(0, |mask, (r, before)| {
            mask | if before != self.peek_default_family_index(*r) {
                r.mask()
            } else {
                0
            }
        });
        let resolved = FONT_ROLES.map(|r| {
            self.peek_default_family_index(r)
                .map(|idx| self.family_id_from_index(idx))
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
                let (family, ch) = self
                    .icons
                    .get(&role.mask())
                    .map_or((self.icon_family, role.character()), |g| {
                        (g.font.family, g.character)
                    });
                Ok((family, ch, role.mask()))
            }
        }
    }
    pub(crate) fn set_icon(
        &mut self,
        role: Icon,
        glyph: Option<IconGlyph>,
    ) -> Result<u64, FontError> {
        if let Some(g) = &glyph {
            self.validate_face(&g.font)?;
        }
        let before = self.icon(&role.into())?;
        if let Some(g) = glyph {
            self.icons.insert(role.mask(), g);
        } else {
            self.icons.remove(&role.mask());
        }
        Ok(if self.icon(&role.into())? != before {
            role.mask()
        } else {
            0
        })
    }
    pub(crate) fn set_icons(&mut self, icons: Vec<(Icon, IconGlyph)>) -> Result<u64, FontError> {
        let mut next = BTreeMap::new();
        for (role, glyph) in icons {
            self.validate_face(&glyph.font)?;
            if next.insert(role.mask(), glyph).is_some() {
                return Err(FontError::DuplicateIcon);
            }
        }
        let mut changed = 0;
        for key in self.icons.keys().chain(next.keys()) {
            if self.icons.get(key) != next.get(key) {
                changed |= key;
            }
        }
        self.icons = next;
        Ok(changed)
    }
}
