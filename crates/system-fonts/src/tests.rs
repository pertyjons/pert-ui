use super::*;
use pert_ui_runtime::{
    Component, DrawError, Element, FontStyle, FontWeight, MeasureContext, Painter,
    ParagraphDirection, Runtime, RuntimeError, Size, TextError, TextFormat, TextStyle,
    UpdateContext, Viewport,
};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

struct Probe {
    text: &'static str,
    format: TextFormat,
}

impl Component for Probe {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn measure(
        &self,
        cx: &MeasureContext<'_>,
        _: pert_ui_runtime::Constraints,
    ) -> Result<Size, RuntimeError> {
        let layout = cx.text(self.text, None, self.format)?;
        let _para = cx.paragraph(self.text, None, self.format, ParagraphDirection::Auto)?;
        Ok(layout.size())
    }
    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        let layout = painter.text(self.text, None, self.format)?;
        layout.paint(
            painter,
            pert_ui_runtime::Point::ZERO,
            pert_ui_runtime::Color::WHITE,
        )
    }
}

#[test]
fn load_face_from_path_skips_missing_files_and_surfaces_real_io_errors() {
    let missing = std::env::temp_dir().join("pert-ui-nonexistent-font-file-42.ttf");
    assert!(matches!(
        load_face_from_path(&missing, 0, FontSource::MAX_DISCOVERED_FACE_BYTES).unwrap(),
        sfnt::FaceLoad::Skipped
    ));
    // Passing a directory (with or without a trailing separator, such as
    // `std::env::temp_dir()` on Windows) surfaces a typed
    // `FontDiscoveryError::Io` rather than silently skipping.
    for dir in [
        std::env::temp_dir(),
        PathBuf::from(env!("CARGO_MANIFEST_DIR")),
    ] {
        let err = load_face_from_path(&dir, 0, FontSource::MAX_DISCOVERED_FACE_BYTES).unwrap_err();
        assert!(
            matches!(err, FontDiscoveryError::Io { ref path, .. } if path == &dir),
            "expected FontDiscoveryError::Io for directory path {dir:?}, got {err:?}"
        );
    }
}

#[test]
fn face_covers_with_outline_handles_decomposed_accents_and_rejects_blank_base() {
    let noto = FontData::from_static(pert_ui_noto::SANS);
    assert!(face_covers_with_outline(&noto, &['A']));
    // Decomposed `e` + combining acute accent folds to precomposed `é`.
    assert!(face_covers_with_outline(&noto, &['e', '\u{0301}']));
    // Space has no outline and is non-combining -> rejected.
    assert!(!face_covers_with_outline(&noto, &[' ']));
}

#[test]
fn system_fonts_smoke_discovers_roles_and_renders_mixed_scripts_with_ink() {
    let mut ui = Runtime::with_fonts(system_fonts());
    match (
        ui.fonts().default_font(FontRole::Body),
        ui.fonts().default_font(FontRole::Monospace),
    ) {
        (Ok(_), Ok(_)) => {}
        (Err(RuntimeError::Text(TextError::NoFont)), _)
        | (_, Err(RuntimeError::Text(TextError::NoFont))) => return,
        (body, mono) => panic!("unexpected discovery error: body={body:?} mono={mono:?}"),
    }
    ui.set_viewport(Viewport::new(400.0, 200.0, 1.0).unwrap())
        .unwrap();
    let format = TextFormat::new(TextStyle::Body)
        .with_weight(FontWeight::BOLD)
        .with_font_style(FontStyle::Italic);
    ui.mount_tree(Element::new(
        "probe",
        Probe {
            text: "Hello 世界 مرحبا ❤️ 😀",
            format,
        },
    ))
    .unwrap();
    ui.flush(Duration::ZERO).unwrap();
    let display_list = ui.paint().unwrap();
    assert!(
        !display_list.is_empty(),
        "system font rendering must emit visible draw commands"
    );
}

/// A system session over a collection the test filled, which records each
/// query's budget and the faces it inspected.
#[derive(Debug)]
struct Recorded(SystemDiscovery, Arc<Mutex<Vec<(usize, usize)>>>);
impl FontDiscovery for Recorded {
    fn role(&mut self, role: FontRole) -> Result<Option<DiscoveredFamily>, FontDiscoveryError> {
        self.0.role(role)
    }
    fn fallback(
        &mut self,
        request: &FontDiscoveryRequest<'_>,
    ) -> Result<FallbackDiscovery, FontDiscoveryError> {
        let outcome = self.0.fallback(request)?;
        let entry = (request.candidate_budget(), outcome.candidates_checked());
        self.1.lock().unwrap().push(entry);
        Ok(outcome)
    }
}

/// A character of the bundled monospace font the sans-serif one lacks.
const MONO_ONLY: &str = "\u{2500}";

/// A runtime showing [`MONO_ONLY`] whose default font lacks it, over the
/// families `fill` adds, run until it can sleep. Returns its queries too.
fn searched(
    fill: impl Fn(&mut Collection) + Send + Sync + 'static,
) -> (Runtime, Vec<(usize, usize)>) {
    let queries = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&queries);
    let mut ui = Runtime::with_fonts(FontSource::with_discovery(move || {
        let mut collection = Collection::new(CollectionOptions {
            shared: false,
            system_fonts: false,
        });
        let sans = register(&mut collection, pert_ui_noto::SANS, "body", 400.0);
        collection.set_generic_families(GenericFamily::SystemUi, [sans].into_iter());
        fill(&mut collection);
        Ok(Box::new(Recorded(session(collection), Arc::clone(&log))))
    }));
    ui.set_viewport(Viewport::new(400.0, 200.0, 1.0).unwrap())
        .unwrap();
    let format = TextFormat::new(TextStyle::Body);
    let probe = Probe {
        text: MONO_ONLY,
        format,
    };
    ui.mount_tree(Element::new("probe", probe)).unwrap();
    let mut next = ui.flush(Duration::ZERO).unwrap().next_deadline;
    while let Some(due) = next {
        assert!(due < Duration::from_secs(60), "the search ends");
        next = ui.flush(due).unwrap().next_deadline;
    }
    let queries = queries.lock().unwrap().clone();
    (ui, queries)
}

fn register(collection: &mut Collection, font: &'static [u8], name: &str, weight: f32) -> FamilyId {
    let info = fontique::FontInfoOverride {
        family_name: Some(name),
        weight: Some(fontique::FontWeight::new(weight)),
        ..Default::default()
    };
    let blob = fontique::Blob::new(Arc::new(font));
    collection.register_fonts(blob, Some(info))[0].0
}

#[test]
fn one_large_family_is_searched_within_the_budget_of_each_query() {
    const FACES: usize = 70;
    let (ui, queries) = searched(|collection| {
        for face in 0..FACES {
            register(collection, pert_ui_noto::SANS, "large", 100.0 + face as f32);
        }
        register(collection, pert_ui_noto::SANS_MONO, "last", 400.0);
    });
    assert!(queries.iter().all(|(budget, checked)| checked <= budget));
    let checked: usize = queries.iter().map(|(_, checked)| checked).sum();
    // Every face once, then the family that has the character.
    assert_eq!(checked, FACES + 1, "{queries:?}");
    assert_eq!(ui.fonts().unreadable_fallback_fonts(), Ok(Vec::new()));
}

#[test]
fn an_unreadable_fallback_font_is_skipped_for_the_next_and_reported() {
    let folder = BrokenFonts::new();
    let fallback = folder.0.join("broken.ttf");
    let (ui, queries) = searched(move |collection| {
        broken(collection, &fallback);
        register(collection, pert_ui_noto::SANS_MONO, "zz last", 400.0);
    });
    let failures = ui.fonts().unreadable_fallback_fonts().unwrap();
    assert!(
        matches!(&failures[..], [FontDiscoveryError::Io { path, .. }] if path.ends_with("broken.ttf")),
        "{failures:?}"
    );
    // One query found the next font, and nothing was asked again.
    assert_eq!(queries.len(), 1, "{queries:?}");
    // A default font is still an error, also after a search skipped it.
    let mut collection = Collection::new(CollectionOptions {
        shared: false,
        system_fonts: false,
    });
    broken(&mut collection, &folder.0.join("default.ttf"));
    let id = collection.family_ids().next().unwrap();
    collection.set_generic_families(GenericFamily::Monospace, [id].into_iter());
    let mut session = session(collection);
    let info = session.collection.family(id).unwrap().fonts()[0].clone();
    let mut unreadable = Vec::new();
    for _ in 0..2 {
        assert!(session.load_fallback_face(&info, &mut unreadable).is_none());
    }
    assert_eq!(unreadable.len(), 1);
    assert!(matches!(
        session.role(FontRole::Monospace),
        Err(FontDiscoveryError::Io { .. })
    ));
}

/// Owns only a directory this test created, including when an assertion fails.
struct BrokenFonts(PathBuf);

impl BrokenFonts {
    fn new() -> Self {
        let root = std::env::temp_dir();
        let pid = std::process::id();
        for index in 0..1024 {
            let path = root.join(format!("pert-ui-fonts-{pid}-{index}"));
            match std::fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("Could not create {}: {error}", path.display()),
            }
        }
        panic!("No free test directory for process {pid}")
    }
}

impl Drop for BrokenFonts {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.0) {
            eprintln!("Could not remove {}: {error}", self.0.display());
        }
    }
}

/// Adds a font whose file can no longer be read as one.
fn broken(collection: &mut Collection, path: &Path) {
    std::fs::write(path, pert_ui_noto::SANS_MONO).unwrap();
    collection.load_fonts_from_paths([path]);
    std::fs::remove_file(path).unwrap();
    std::fs::create_dir(path).unwrap();
}

#[test]
fn family_budget_counts_each_memory_face_once() {
    let mut collection = Collection::new(CollectionOptions {
        shared: false,
        system_fonts: false,
    });
    let blob = fontique::Blob::new(Arc::new(pert_ui_noto::SANS));
    for weight in [400.0, 600.0] {
        collection.register_fonts(
            blob.clone(),
            Some(fontique::FontInfoOverride {
                family_name: Some("shared"),
                weight: Some(fontique::FontWeight::new(weight)),
                ..Default::default()
            }),
        );
    }
    let id = register(&mut collection, pert_ui_noto::SANS, "shared", 700.0);
    assert_eq!(collection.family(id).unwrap().fonts().len(), 3);
    let mut loads = 0;
    session(collection)
        .load_complete_family(id, |_, _| {
            loads += 1;
            Ok(None)
        })
        .unwrap();
    assert_eq!(loads, 2);
}
