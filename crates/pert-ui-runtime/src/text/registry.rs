//! Immutable registrations and mutable semantic mappings owned by the text service.
use super::fonts::{FONT_ROLES, FontSourceKind, MATERIAL_ICONS, validate_family_faces};
use super::*;
use crate::{
    FontData, FontError, FontFamilyId, FontId, FontRole, FontSource, Icon, IconGlyph, IconSource,
};
use std::{collections::HashSet, rc::Rc};

pub(crate) struct RegisteredFace {
    pub(super) data: FontData,
    pub(super) family: usize,
}
pub(crate) struct RegisteredFamily {
    pub(super) name: String,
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
pub(crate) struct Registry {
    pub(super) owner: Rc<()>,
    pub(super) faces: Vec<RegisteredFace>,
    pub(super) families: Vec<RegisteredFamily>,
    /// Number of initial families (built-in icon family plus any source text
    /// families), excluded from [`crate::FontManager::MAX_CUSTOM_FAMILIES`].
    initial_families: usize,
    /// Number of initial faces (built-in icon face plus any source text faces),
    /// excluded from [`crate::FontManager::MAX_CUSTOM_FACES`].
    initial_faces: usize,
    icon_face: usize,
    icon_family: usize,
    source_body: Option<usize>,
    source_monospace: Option<usize>,
    defaults: Defaults,
    icons: BTreeMap<u64, IconGlyph>,
    retained_blobs: HashSet<(usize, usize)>,
    bytes: usize,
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
            initial_families: 0,
            initial_faces: 0,
            icon_face: 0,
            icon_family: 0,
            source_body: None,
            source_monospace: None,
            defaults: Defaults::default(),
            icons: BTreeMap::new(),
            retained_blobs: HashSet::new(),
            bytes: 0,
        };
        let (icon_family, icon_face) = registry
            .register_family_inner(context, vec![FontData::from_static(MATERIAL_ICONS)], false)
            .map_err(|_| TextError::Font)?;
        registry.icon_family = icon_family;
        registry.icon_face = icon_face;
        match &source.0 {
            FontSourceKind::Fixed { body, monospace } => {
                registry.source_body = Some(
                    registry
                        .register_family_inner(context, body.clone(), false)
                        .map_err(|_| TextError::Font)?
                        .0,
                );
                registry.source_monospace = Some(
                    registry
                        .register_family_inner(context, monospace.clone(), false)
                        .map_err(|_| TextError::Font)?
                        .0,
                );
            }
            FontSourceKind::Empty => {}
        }
        registry.initial_families = registry.families.len();
        registry.initial_faces = registry.faces.len();
        Ok(registry)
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
            if self.families.len().saturating_sub(self.initial_families)
                >= crate::FontManager::MAX_CUSTOM_FAMILIES
            {
                return Err(FontError::TooLarge);
            }
            if self
                .faces
                .len()
                .saturating_sub(self.initial_faces)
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
            #[cfg(test)]
            faces: face_indices,
        });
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
    pub(crate) fn default_family_index(&self, role: FontRole) -> Option<usize> {
        self.defaults.get(role).or_else(|| match role {
            FontRole::Body => self.source_body,
            FontRole::Heading => self.default_family_index(FontRole::Body),
            FontRole::Monospace => self.source_monospace,
        })
    }
    pub(crate) fn fallback_families(&self) -> Vec<&str> {
        let mut families = Vec::with_capacity(2);
        if let Some(body) = self.source_body {
            families.push(self.families[body].name.as_str());
        }
        if let Some(mono) = self.source_monospace {
            let family = self.families[mono].name.as_str();
            if !families.contains(&family) {
                families.push(family);
            }
        }
        families
    }
    pub(crate) fn material_glyph(&self, character: char) -> Result<IconGlyph, FontError> {
        self.glyph(
            &FontId {
                owner: self.owner.clone(),
                index: self.icon_face,
                family: self.icon_family,
            },
            character,
        )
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
    pub(crate) fn default_family_id(&self, role: FontRole) -> Option<FontFamilyId> {
        self.default_family_index(role).map(|index| FontFamilyId {
            owner: self.owner.clone(),
            index,
        })
    }
    pub(crate) fn set_default(
        &mut self,
        role: FontRole,
        id: Option<&FontFamilyId>,
    ) -> Result<(u64, [Option<FontFamilyId>; FONT_ROLES.len()]), FontError> {
        let index = id.map(|id| self.validate_family(id)).transpose()?;
        let before = FONT_ROLES.map(|r| self.default_family_index(r));
        *self.defaults.slot(role) = index;
        let changed = FONT_ROLES.iter().zip(before).fold(0, |mask, (r, before)| {
            mask | if before != self.default_family_index(*r) {
                r.mask()
            } else {
                0
            }
        });
        let resolved = FONT_ROLES.map(|r| self.default_family_id(r));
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
