#![doc = include_str!("../README.md")]
#![doc(test(attr(deny(unused_imports))))]

mod sfnt;

use fontique::{
    Collection, CollectionOptions, FallbackKey, FamilyId, FontInfo, GenericFamily, Script,
    SourceKind,
};
use pert_ui_runtime::host::{
    DiscoveredFamily, FallbackDiscovery, FontData, FontDiscovery, FontDiscoveryError,
    FontDiscoveryRequest, FontRole, FontSource, FontStyle, FontWeight,
};
use std::{
    collections::{HashMap, HashSet},
    fmt,
    fs::File,
    io::{self, Cursor},
    path::{Path, PathBuf},
};

/// Environment variable checked immediately before constructing the real OS
/// font catalog. When set to a non-empty value other than `"0"`, session
/// creation fails with [`FontDiscoveryError::Unavailable`] without touching
/// operating-system font APIs. Used by reference-test subprocesses to catch
/// accidental system discovery under Cargo feature unification.
const FORBID_ENV: &str = "PERT_UI_FORBID_SYSTEM_FONTS";

/// Maximum number of per-cluster resumable search cursors kept in one session.
const MAX_CURSORS: usize = 4096;

/// Returns a [`FontSource`] that lazily discovers installed operating-system
/// fonts per runtime.
///
/// Constructing this source or passing it to
/// [`Runtime::with_fonts`](pert_ui_runtime::Runtime::with_fonts) or `App::fonts`
/// performs no operating-system font scan. Each runtime created from the source
/// (including clones) opens its own discovery session on first demand for an
/// unoverridden default text role (`Body` or `Monospace`) or non-icon text
/// fallback. Icon-only content, custom font registrations and roles overridden
/// via `FontManager::set_default` never trigger system font discovery.
///
/// Admitted faces are read through bounded file I/O (with `.ttc`/`.otc` faces
/// extracted into standalone SFNT blobs) and pinned in memory by the runtime,
/// so shaping and rasterization retain no path-backed mappings and never reload
/// from disk mid-session. Transient mappings performed by `fontique` during
/// catalog enumeration and lazy family metadata lookup remain an upstream
/// backend limitation.
///
/// ```
/// use pert_ui_runtime::{FontRole, Runtime};
///
/// let ui = Runtime::with_fonts(pert_ui_system_fonts::system_fonts());
/// let _body = ui.fonts().default_font(FontRole::Body);
/// ```
pub fn system_fonts() -> FontSource {
    FontSource::with_discovery(create_session)
}

fn create_session() -> Result<Box<dyn FontDiscovery>, FontDiscoveryError> {
    if std::env::var_os(FORBID_ENV).is_some_and(|v| !v.is_empty() && v != "0") {
        return Err(FontDiscoveryError::Unavailable(format!(
            "system font discovery is disabled by {FORBID_ENV}"
        )));
    }
    let collection = Collection::new(CollectionOptions {
        shared: false,
        system_fonts: true,
    });
    Ok(Box::new(session(collection)))
}

fn session(collection: Collection) -> SystemDiscovery {
    SystemDiscovery {
        collection,
        skipped_faces: HashSet::new(),
        unreadable_faces: HashSet::new(),
        family_ids: HashMap::new(),
        next_provider_id: 1,
        sorted_catalog: None,
        candidates_by_scripts: HashMap::new(),
        cursors: HashMap::new(),
    }
}

#[derive(Clone, Eq, Hash, PartialEq)]
enum CacheKey {
    Path(PathBuf, u32),
    Memory(u64, u32),
}

impl CacheKey {
    fn of(info: &FontInfo) -> Self {
        let (index, _) = sfnt::split_face_index(info.index());
        match info.source().kind() {
            SourceKind::Path(path) => Self::Path(path.to_path_buf(), index),
            SourceKind::Memory(blob) => Self::Memory(blob.id(), index),
        }
    }
}

struct SystemDiscovery {
    collection: Collection,
    /// Faces already known to be skipped (bitmap-only, corrupt, missing file
    /// or oversized). Holds no font byte payloads so rejected candidates never
    /// retain memory outside the runtime's discovered-font byte budget.
    skipped_faces: HashSet<CacheKey>,
    family_ids: HashMap<FamilyId, u64>,
    next_provider_id: u64,
    /// Faces whose files gave an error in a fallback search. A default font
    /// among them is still read, so that its error is returned.
    unreadable_faces: HashSet<CacheKey>,
    /// Every installed family, in the order of their names.
    sorted_catalog: Option<Vec<FamilyId>>,
    candidates_by_scripts: HashMap<Vec<[u8; 4]>, Vec<FamilyId>>,
    /// Resumable catalog scan positions per search so those interrupted by the
    /// per-operation candidate budget continue cleanly on subsequent operations
    /// and eventually reach `not_found`.
    cursors: HashMap<SearchKey, Position>,
}

/// The visible characters, weight and style searched for: the last two order
/// a family's faces, which a position counts.
type SearchKey = (String, u32, bool);

/// The next candidate family and the next of its ordered faces.
type Position = (usize, usize);

impl fmt::Debug for SystemDiscovery {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SystemDiscovery")
            .field("skipped_faces", &self.skipped_faces.len())
            .field("assigned_families", &self.family_ids.len())
            .field("active_cursors", &self.cursors.len())
            .finish_non_exhaustive()
    }
}

impl SystemDiscovery {
    fn provider_id(&mut self, id: FamilyId) -> u64 {
        *self.family_ids.entry(id).or_insert_with(|| {
            let assigned = self.next_provider_id;
            self.next_provider_id += 1;
            assigned
        })
    }

    /// Transiently loads or extracts one face without retaining rejected byte
    /// payloads in the adapter. Returns `Ok(None)` when the face is skipped
    /// (bitmap-only, corrupt, oversized, or `NotFound`) and propagates real
    /// filesystem errors as `Err(FontDiscoveryError::Io { .. })`.
    fn load_face(&mut self, info: &FontInfo) -> Result<Option<FontData>, FontDiscoveryError> {
        self.read_face(info, &CacheKey::of(info))
    }

    fn read_face(
        &mut self,
        info: &FontInfo,
        key: &CacheKey,
    ) -> Result<Option<FontData>, FontDiscoveryError> {
        if self.skipped_faces.contains(key) {
            return Ok(None);
        }
        let (index, _) = sfnt::split_face_index(info.index());
        let limit = FontSource::MAX_DISCOVERED_FACE_BYTES;
        let result = match info.source().kind() {
            SourceKind::Path(path) => load_face_from_path(path, index, limit)?,
            SourceKind::Memory(blob) => {
                let bytes = blob.as_ref();
                sfnt::load_face_from_reader(
                    &mut Cursor::new(bytes),
                    bytes.len() as u64,
                    index,
                    limit,
                )
                .unwrap_or(sfnt::FaceLoad::Skipped)
            }
        };
        match result {
            sfnt::FaceLoad::Loaded(data) => Ok(Some(data)),
            sfnt::FaceLoad::Skipped => {
                self.skipped_faces.insert(key.clone());
                Ok(None)
            }
        }
    }

    /// [`Self::load_face`] for a fallback, where a face that cannot be read is
    /// added to `unreadable` and skipped from then on: another font can cover
    /// the character, and failing would fail every flush that shows it.
    fn load_fallback_face(
        &mut self,
        info: &FontInfo,
        unreadable: &mut Vec<FontDiscoveryError>,
    ) -> Option<FontData> {
        let key = CacheKey::of(info);
        if self.unreadable_faces.contains(&key) {
            return None;
        }
        match self.read_face(info, &key) {
            Ok(data) => data,
            Err(error) => {
                self.unreadable_faces.insert(key);
                unreadable.push(error);
                None
            }
        }
    }

    fn set_cursor(&mut self, key: SearchKey, position: Position) {
        if self.cursors.len() >= MAX_CURSORS {
            self.cursors.clear();
        }
        self.cursors.insert(key, position);
    }

    /// Loads all distinct drawable faces of `id` with `load` while
    /// incrementally enforcing [`FontSource::MAX_DISCOVERED_FACES`] and
    /// [`FontSource::MAX_DISCOVERED_TOTAL_BYTES`] before allocating further
    /// payloads.
    fn load_complete_family(
        &mut self,
        id: FamilyId,
        mut load: impl FnMut(&mut Self, &FontInfo) -> Result<Option<FontData>, FontDiscoveryError>,
    ) -> Result<Option<DiscoveredFamily>, FontDiscoveryError> {
        let Some(family) = self.collection.family(id) else {
            return Ok(None);
        };
        let mut faces = Vec::new();
        let mut seen_keys = HashSet::new();
        let mut loaded_bytes = 0usize;
        for info in family.fonts() {
            if faces.len() >= FontSource::MAX_DISCOVERED_FACES {
                break;
            }
            if !seen_keys.insert(CacheKey::of(info)) {
                continue;
            }
            if let Some(data) = load(self, info)? {
                let len = data.as_bytes().len();
                if loaded_bytes
                    .checked_add(len)
                    .is_none_or(|total| total > FontSource::MAX_DISCOVERED_TOTAL_BYTES)
                {
                    break;
                }
                loaded_bytes += len;
                faces.push(data);
            }
        }
        if faces.is_empty() {
            return Ok(None);
        }
        let pid = self.provider_id(id);
        Ok(DiscoveredFamily::new(pid, faces).ok())
    }

    fn sorted_catalog(&mut self) -> &[FamilyId] {
        let collection = &mut self.collection;
        self.sorted_catalog.get_or_insert_with(|| {
            let ids: Vec<FamilyId> = collection.family_ids().collect();
            let mut named: Vec<(String, FamilyId)> = ids
                .into_iter()
                .filter_map(|id| Some((collection.family_name(id)?.to_owned(), id)))
                .collect();
            named.sort();
            named.into_iter().map(|(_, id)| id).collect()
        })
    }

    fn candidate_families_for_fallback(&mut self, text: &str) -> Vec<FamilyId> {
        let mut script_tags = Vec::new();
        for tag in text.chars().filter_map(script_tag) {
            if !script_tags.contains(&tag) {
                script_tags.push(tag);
            }
        }
        if let Some(cached) = self.candidates_by_scripts.get(&script_tags) {
            return cached.clone();
        }

        let mut out = Vec::new();

        // 1. Platform script fallbacks for every real script present in `text`.
        for &tag in &script_tags {
            let key = FallbackKey::new(Script::from_bytes(tag), None);
            out.extend(self.collection.fallback_families(key));
        }

        // 2. Generic families in deterministic order.
        for generic in [
            GenericFamily::SansSerif,
            GenericFamily::Serif,
            GenericFamily::Monospace,
            GenericFamily::Emoji,
            GenericFamily::Math,
        ] {
            out.extend(self.collection.generic_families(generic));
        }

        // 3. Sorted system catalog as a deterministic tie-break (traversed
        //    resumably under `request.candidate_budget()`).
        out.extend_from_slice(self.sorted_catalog());
        keep_first_of_each(&mut out);
        if self.candidates_by_scripts.len() < 128 {
            self.candidates_by_scripts.insert(script_tags, out.clone());
        }
        out
    }
}

impl FontDiscovery for SystemDiscovery {
    fn role(&mut self, role: FontRole) -> Result<Option<DiscoveredFamily>, FontDiscoveryError> {
        let mut candidates = Vec::new();
        match role {
            FontRole::Body | FontRole::Heading => {
                for generic in [
                    GenericFamily::SystemUi,
                    GenericFamily::SansSerif,
                    GenericFamily::Serif,
                ] {
                    candidates.extend(self.collection.generic_families(generic));
                }
            }
            FontRole::Monospace => {
                #[cfg(target_os = "macos")]
                candidates.extend(self.collection.family_id("Menlo"));
                candidates.extend(self.collection.generic_families(GenericFamily::Monospace));
            }
        }
        keep_first_of_each(&mut candidates);
        for id in candidates {
            if let Some(family) = self.load_complete_family(id, Self::load_face)? {
                return Ok(Some(family));
            }
        }
        Ok(None)
    }

    fn fallback(
        &mut self,
        request: &FontDiscoveryRequest<'_>,
    ) -> Result<FallbackDiscovery, FontDiscoveryError> {
        let budget = request.candidate_budget();
        if budget == 0 {
            return Ok(FallbackDiscovery::budget_exhausted(0));
        }
        let visible_chars: Vec<char> = request.required_chars().collect();
        if visible_chars.is_empty() {
            return Ok(FallbackDiscovery::not_found(0));
        }

        let cursor_key: SearchKey = (
            visible_chars.iter().collect(),
            request.weight().get().to_bits(),
            !matches!(request.style(), FontStyle::Normal),
        );
        let candidates = self.candidate_families_for_fallback(&cursor_key.0);
        let (mut idx, mut next_face) = self.cursors.get(&cursor_key).copied().unwrap_or((0, 0));
        let mut checked = 0usize;
        let mut unreadable = Vec::new();

        while let Some(&id) = candidates.get(idx) {
            let pid = self.provider_id(id);
            if request.rejected_families().contains(&pid) {
                (idx, next_face) = (idx + 1, 0);
                continue;
            }
            // Enforce budget BEFORE calling `self.collection.family(id)` so
            // lazy OS family metadata resolution stays bounded per operation.
            if checked >= budget {
                self.set_cursor(cursor_key, (idx, next_face));
                return Ok(FallbackDiscovery::budget_exhausted(checked).with_unreadable(unreadable));
            }
            let faces = self.collection.family(id).map_or_else(Vec::new, |family| {
                order_faces_by_closeness(family.fonts(), request.weight(), request.style())
            });
            // A large family can take several operations, so the budget is
            // checked again before each of its faces.
            let mut matched = false;
            let mut inspected = 0usize;
            for face_info in faces.iter().skip(next_face).take(budget - checked) {
                inspected += 1;
                if let Some(face_data) = self.load_fallback_face(face_info, &mut unreadable)
                    && face_covers_with_outline(&face_data, &visible_chars)
                {
                    matched = true;
                    break;
                }
            }
            next_face += inspected;
            checked += inspected.max(1);
            if !matched && next_face < faces.len() {
                continue;
            }
            (idx, next_face) = (idx + 1, 0);
            if matched {
                // Admit the complete deduplicated family so regular, bold and
                // italic weights/styles stay available regardless of discovery order.
                let family = self.load_complete_family(id, |session, info| {
                    Ok(session.load_fallback_face(info, &mut unreadable))
                })?;
                if let Some(discovered) = family {
                    // Keep the cursor after this family so if the runtime
                    // rejects it after shaping, the next query resumes there.
                    self.set_cursor(cursor_key, (idx, next_face));
                    return Ok(
                        FallbackDiscovery::found(discovered, checked).with_unreadable(unreadable)
                    );
                }
            }
        }
        self.cursors.remove(&cursor_key);
        Ok(FallbackDiscovery::not_found(checked).with_unreadable(unreadable))
    }
}

fn load_face_from_path(
    path: &Path,
    face_index: u32,
    max_bytes: usize,
) -> Result<sfnt::FaceLoad, FontDiscoveryError> {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            // On Windows, `File::open` on a directory path ending with a
            // separator (such as `std::env::temp_dir()`) reports
            // `ErrorKind::NotFound` (`ERROR_PATH_NOT_FOUND`). Distinguish a
            // genuinely missing file from an existing non-regular path.
            return match std::fs::metadata(path) {
                Ok(meta) if !meta.is_file() => Err(not_a_regular_file(path)),
                Err(meta_err) if meta_err.kind() != io::ErrorKind::NotFound => {
                    Err(FontDiscoveryError::io(path, &meta_err))
                }
                _ => Ok(sfnt::FaceLoad::Skipped),
            };
        }
        Err(err) => return Err(FontDiscoveryError::io(path, &err)),
    };
    let metadata = file
        .metadata()
        .map_err(|err| FontDiscoveryError::io(path, &err))?;
    if !metadata.is_file() {
        return Err(not_a_regular_file(path));
    }
    sfnt::load_face_from_reader(&mut file, metadata.len(), face_index, max_bytes)
        .map_err(|err| FontDiscoveryError::io(path, &err))
}

/// Drops repeated families; the first of each keeps its place.
fn keep_first_of_each(families: &mut Vec<FamilyId>) {
    let mut seen = HashSet::new();
    families.retain(|id| seen.insert(*id));
}

fn not_a_regular_file(path: &Path) -> FontDiscoveryError {
    FontDiscoveryError::io(
        path,
        &io::Error::new(
            io::ErrorKind::InvalidInput,
            "font path is not a regular file",
        ),
    )
}

fn order_faces_by_closeness(
    faces: &[FontInfo],
    weight: FontWeight,
    style: FontStyle,
) -> Vec<FontInfo> {
    let want_weight = weight.get();
    let want_slant = !matches!(style, FontStyle::Normal);
    let mut ordered = faces.to_vec();
    ordered.sort_by_key(|info| {
        let is_slanted = !matches!(info.style(), fontique::FontStyle::Normal);
        let weight_dist = if info.has_weight_axis() {
            0u32
        } else {
            (info.weight().value() - want_weight).abs().round() as u32
        };
        (is_slanted != want_slant, weight_dist, info.index())
    });
    ordered
}

struct NonEmptyPen(bool);

impl skrifa::PathSink for NonEmptyPen {
    fn move_to(&mut self, _: f32, _: f32) {
        self.0 = true;
    }
    fn line_to(&mut self, _: f32, _: f32) {
        self.0 = true;
    }
    fn quad_to(&mut self, _: f32, _: f32, _: f32, _: f32) {
        self.0 = true;
    }
    fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {
        self.0 = true;
    }
    fn close(&mut self) {}
}

/// Preliminary candidate filter: verifies that `data` maps every visible scalar
/// in `chars` (or its canonically composed base+mark form when a font only
/// maps precomposed glyphs) to a non-zero glyph, and that every non-combining
/// base scalar produces a non-empty outline in `skrifa`. Final cluster shaping
/// and drawability are still verified by `pert-ui-runtime` after HarfBuzz
/// shaping.
fn face_covers_with_outline(data: &FontData, chars: &[char]) -> bool {
    use skrifa::{MetadataProvider, OutlineGlyphCollection, outline::DrawSettings};
    use swash::text::Codepoint;
    let Ok(font) = skrifa::FontRef::from_index(data.as_bytes(), 0) else {
        return false;
    };
    let charmap = font.charmap();
    let outlines = OutlineGlyphCollection::new(&font);
    let glyph_has_outline = |ch: char| -> Option<bool> {
        let gid = charmap.map(ch)?;
        if gid.to_u32() == 0 {
            return None;
        }
        let has_outline = outlines.get(gid).is_some_and(|outline| {
            let mut pen = NonEmptyPen(false);
            outline
                .draw(
                    DrawSettings::unhinted(
                        skrifa::instance::Size::unscaled(),
                        skrifa::instance::LocationRef::default(),
                    ),
                    &mut pen,
                )
                .is_ok()
                && pen.0
        });
        Some(has_outline)
    };

    // Fold canonical base + combining mark pairs when the font maps the
    // precomposed character directly (as HarfBuzz does during shaping).
    let mut folded: Vec<char> = Vec::with_capacity(chars.len());
    for &ch in chars {
        if ch.combining_class() != 0
            && let Some(prev) = folded.last_mut()
            && let Some(composed) = char::compose(*prev, ch)
            && glyph_has_outline(composed) == Some(true)
        {
            *prev = composed;
            continue;
        }
        folded.push(ch);
    }

    let mut drew_any = false;
    for &ch in &folded {
        let Some(has_outline) = glyph_has_outline(ch) else {
            return false;
        };
        if has_outline {
            drew_any = true;
        } else if ch.combining_class() == 0 {
            return false;
        }
    }
    drew_any
}

/// The tag that names a character's script to `fontique`, or `None` for characters that
/// any script uses, such as punctuation.
fn script_tag(ch: char) -> Option<[u8; 4]> {
    use swash::text::{Codepoint, Script as SwashScript};
    let s = ch.script();
    if !s.is_real() {
        return None;
    }
    let tag = match s {
        SwashScript::Latin => *b"Latn",
        SwashScript::Greek => *b"Grek",
        SwashScript::Cyrillic => *b"Cyrl",
        SwashScript::Arabic => *b"Arab",
        SwashScript::Hebrew => *b"Hebr",
        SwashScript::Han => *b"Hani",
        SwashScript::Hiragana => *b"Hira",
        SwashScript::Katakana => *b"Kana",
        SwashScript::Hangul => *b"Hang",
        SwashScript::Devanagari => *b"Deva",
        SwashScript::Bengali => *b"Beng",
        SwashScript::Gurmukhi => *b"Guru",
        SwashScript::Gujarati => *b"Gujr",
        SwashScript::Oriya => *b"Orya",
        SwashScript::Tamil => *b"Taml",
        SwashScript::Telugu => *b"Telu",
        SwashScript::Kannada => *b"Knda",
        SwashScript::Malayalam => *b"Mlym",
        SwashScript::Sinhala => *b"Sinh",
        SwashScript::Thai => *b"Thai",
        SwashScript::Lao => *b"Laoo",
        SwashScript::Tibetan => *b"Tibt",
        SwashScript::Myanmar => *b"Mymr",
        SwashScript::Georgian => *b"Geor",
        SwashScript::Armenian => *b"Armn",
        SwashScript::Ethiopic => *b"Ethi",
        SwashScript::Khmer => *b"Khmr",
        SwashScript::Mongolian => *b"Mong",
        SwashScript::Syriac => *b"Syrc",
        SwashScript::Yi => *b"Yiii",
        SwashScript::Nko => *b"Nkoo",
        SwashScript::Vai => *b"Vaii",
        other => {
            let raw = other.to_opentype().to_be_bytes();
            if raw == *b"DFLT" || raw == *b"dflt" {
                return None;
            }
            [raw[0].to_ascii_uppercase(), raw[1], raw[2], raw[3]]
        }
    };
    Some(tag)
}

#[cfg(test)]
mod tests;
