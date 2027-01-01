//! What a font face must be to join a family, and what the held faces weigh.
use super::fonts::{FontData, FontError, FontSource};
use parley::fontique::{
    Blob, Collection, CollectionOptions, FontInfoOverride, FontStyle, FontWeight, FontWidth,
};
use std::collections::HashSet;

/// What tells one face of a family from another.
#[derive(Clone, Copy, PartialEq)]
struct FaceAttributes {
    weight: FontWeight,
    width: FontWidth,
    style: FontStyle,
}

/// Registers one face under `family`. Returns its attributes, or `None` when
/// the collection does not take the data as exactly one face.
fn register_face(
    collection: &mut Collection,
    blob: Blob<u8>,
    family: &str,
) -> Option<FaceAttributes> {
    let name = FontInfoOverride {
        family_name: Some(family),
        ..Default::default()
    };
    let registered = collection.register_fonts(blob, Some(name));
    let [(_, faces)] = registered.as_slice() else {
        return None;
    };
    let [face] = faces.as_slice() else {
        return None;
    };
    Some(FaceAttributes {
        weight: face.weight(),
        width: face.width(),
        style: face.style(),
    })
}

/// Registers validated faces, in order, under a family name of their own.
pub(super) fn register_faces(
    collection: &mut Collection,
    blobs: impl DoubleEndedIterator<Item = Blob<u8>>,
    family: &str,
) {
    // Registration prepends new faces to a family that exists.
    for blob in blobs.rev() {
        let registered = register_face(collection, blob, family);
        debug_assert!(registered.is_some());
    }
}

/// Reads the attributes of faces in a collection of its own, so a refused face
/// leaves nothing behind.
struct Inspector {
    collection: Collection,
    inspected: usize,
}

impl Inspector {
    fn new() -> Self {
        Self {
            collection: Collection::new(CollectionOptions {
                shared: false,
                system_fonts: false,
            }),
            inspected: 0,
        }
    }
    fn attributes(&mut self, data: &FontData) -> Result<FaceAttributes, FontError> {
        let family = format!("pert-ui-validate-{}", self.inspected);
        self.inspected += 1;
        register_face(&mut self.collection, Blob::new(data.0.clone()), &family)
            .ok_or(FontError::InvalidData)
    }
}

/// Checks that `data` is a single-face outline font within `max_bytes` whose
/// outlines the rasterizer can open.
fn check_outline_face(data: &FontData, max_bytes: usize) -> Result<(), FontError> {
    let bytes = data.bytes();
    if bytes.len() > max_bytes {
        return Err(FontError::TooLarge);
    }
    // A collection needs an explicit face-selection API; never silently select one.
    if bytes.starts_with(b"ttcf") || !has_table(data, [b"glyf", b"CFF ", b"CFF2"]) {
        return Err(FontError::InvalidData);
    }
    let font = skrifa::Font::new(data.0.clone(), 0).ok_or(FontError::InvalidData)?;
    match font.outline_glyphs().source() {
        Some(_) => Ok(()),
        None => Err(FontError::InvalidData),
    }
}

/// Whether the face has one of `tables`. Unreadable data has none.
fn has_table(data: &FontData, tables: [&[u8; 4]; 3]) -> bool {
    use swash::TableProvider;
    swash::FontRef::from_index(data.bytes(), 0).is_some_and(|face| {
        tables
            .iter()
            .any(|tag| face.table_by_tag(u32::from_be_bytes(**tag)).is_some())
    })
}

/// The faces of a discovered family that can be drawn, with the first for each
/// distinct set of attributes. Color-only emoji fonts have none.
pub(super) fn drawable_faces(faces: &[FontData]) -> Vec<FontData> {
    let mut inspector = Inspector::new();
    let mut seen = Vec::new();
    let mut drawable = Vec::new();
    for data in faces {
        if check_outline_face(data, FontSource::MAX_DISCOVERED_FACE_BYTES).is_err()
            || has_table(data, [b"sbix", b"CBDT", b"CBLC"])
        {
            continue;
        }
        let Ok(attributes) = inspector.attributes(data) else {
            continue;
        };
        if !seen.contains(&attributes) {
            seen.push(attributes);
            drawable.push(data.clone());
        }
    }
    drawable
}

/// Checks that every face is a readable single-face outline font and that no
/// two of them have equal attributes.
pub(super) fn check_family_faces(faces: &[FontData]) -> Result<(), FontError> {
    let mut inspector = Inspector::new();
    let attributes = faces
        .iter()
        .map(|data| {
            check_outline_face(data, FontData::MAX_BYTES)?;
            inspector.attributes(data)
        })
        .collect::<Result<Vec<_>, _>>()?;
    for (second, face) in attributes.iter().enumerate() {
        if let Some(first) = attributes[..second].iter().position(|other| other == face) {
            return Err(FontError::DuplicateFace { first, second });
        }
    }
    Ok(())
}

/// The distinct font buffers held and their total size.
#[derive(Default)]
pub(super) struct HeldBuffers {
    keys: HashSet<(usize, usize)>,
    pub(super) bytes: usize,
}

/// The buffers that some faces add to those already held.
pub(super) struct AddedBuffers(HeldBuffers);

impl HeldBuffers {
    /// What holding `faces` too would add, or `None` when a face is larger than
    /// `max_face` or the total would be larger than `max_total`. A buffer that
    /// is shared counts once.
    pub(super) fn adding<'a>(
        &self,
        faces: impl IntoIterator<Item = &'a FontData>,
        max_face: usize,
        max_total: usize,
    ) -> Option<AddedBuffers> {
        let mut added = Self::default();
        for data in faces {
            let len = data.bytes().len();
            if len > max_face {
                return None;
            }
            let key = data.blob_key();
            if !self.keys.contains(&key) && added.keys.insert(key) {
                added.bytes = added.bytes.checked_add(len)?;
            }
        }
        let total = self.bytes.checked_add(added.bytes)?;
        (total <= max_total).then_some(AddedBuffers(added))
    }
    pub(super) fn add(&mut self, AddedBuffers(added): AddedBuffers) {
        self.keys.extend(added.keys);
        self.bytes += added.bytes;
    }
}
