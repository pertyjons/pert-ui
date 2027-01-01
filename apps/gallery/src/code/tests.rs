use super::*;

#[test]
fn tokens_cover_the_source_and_keep_text_whole() {
    let source = "let a = r#\"x \" y\"#; // it's\nlet b = ('\\'', 'ö', \"\\\"{\"); fn f<'a>() {}";
    let tokens = tokens(source);
    assert_eq!(
        tokens
            .iter()
            .map(|(_, range)| &source[range.clone()])
            .collect::<String>(),
        source
    );
    let of = |kind| {
        tokens
            .iter()
            .filter(|token| token.0 == kind)
            .map(|(_, range)| &source[range.clone()])
            .collect::<Vec<_>>()
    };
    assert_eq!(
        of(Kind::Text),
        ["r#\"x \" y\"#", "'\\''", "'ö'", "\"\\\"{\""]
    );
    assert_eq!(of(Kind::Comment), ["// it's"]);
    assert_eq!(of(Kind::Lifetime), ["'a"]);
}

#[test]
fn a_raw_name_is_no_text_and_a_comment_holds_no_braces() {
    let source = "fn card() { let r#type = 1; /* } /* } */ \" */ section(\"a\", r\"}\", cr#\"}\"#) } fn x() {}";
    let syntax = Syntax::new(source);
    let call = (0..syntax.tokens.len())
        .find(|&index| syntax.text(index) == "section")
        .unwrap();
    let body = syntax.function_around(call).unwrap();
    assert!(source[..syntax.tokens[body.end].1.start].ends_with("cr#\"}\"#) "));
    assert!((0..syntax.tokens.len()).any(|index| syntax.word(index) == Some("r#type")));
    let whole: String = tokens(source)
        .iter()
        .map(|token| &source[token.1.clone()])
        .collect();
    assert_eq!(whole, source);
    // An unfinished comment ends with the source, also inside a character.
    for source in ["/* ö", "/* /*", "/", "r#", "'"] {
        let end = tokens(source).last().map(|(_, range)| range.end);
        assert_eq!(end, Some(source.len()), "{source}");
    }
}

#[test]
fn an_implementation_belongs_to_its_type_and_not_to_its_traits() {
    let source = "impl<R: Clone, S> Component for Readout<R, S> { }
impl Clone for Other where Other: Copy { }
impl<F: Fn(u8) -> Vec<Other>> path::To<F> { }
impl Other { }";
    let syntax = Syntax::new(source);
    let count = |name| syntax.items(name).len();
    assert_eq!(count("Readout"), 1);
    assert_eq!(count("Other"), 2);
    assert_eq!(count("To"), 1);
    for name in ["Clone", "Component", "Copy", "R", "Vec", "path"] {
        assert_eq!(count(name), 0, "{name}");
    }
}

#[test]
fn a_place_counts_characters_and_lines_of_either_kind() {
    let source = "let a = 1;\r\n/* åäö */ section(\r\n";
    let at = source.find("section").unwrap();
    assert_eq!(offset(source, 2, 11), Some(at));
    assert_eq!(offset(source, 1, 1), Some(0));
    assert_eq!(offset(source, 9, 1), None);
}

#[test]
fn a_listing_is_the_same_whichever_line_endings_the_checkout_has() {
    let (_, source) = FILES
        .iter()
        .find(|(end, _)| *end == "pages/chips.rs")
        .unwrap();
    let unix = newlines(source);
    let windows = unix.replace('\n', "\r\n");
    let mut cards = 0;
    for (index, text) in unix.lines().enumerate() {
        let Some(at) = text.find("section(") else {
            continue;
        };
        let line = u32::try_from(index + 1).unwrap();
        let column = u32::try_from(text[..at].chars().count() + 1).unwrap();
        let Some(expected) = listing_at(&unix, line, column) else {
            continue;
        };
        cards += 1;
        assert_eq!(
            listing_at(&windows, line, column),
            Some(expected),
            "line {line}"
        );
    }
    assert!(cards > 0, "no card call found");
    let shown = items(&windows, &["tag_editor"]);
    assert!(
        shown.contains("fn tag_editor(") && !shown.contains('\r'),
        "{shown}"
    );
}

#[test]
fn the_canvas_listing_has_the_function_that_fits_its_sheet() {
    // A listing follows helpers two calls deep, and `view` is the last one.
    let (_, source) = FILES
        .iter()
        .find(|(end, _)| end.ends_with("composition.rs"))
        .unwrap();
    let source = newlines(source);
    let call = "Ok(section(";
    let line = source.lines().position(|text| text.contains(call)).unwrap();
    let column = source.lines().nth(line).unwrap().find("section(").unwrap();
    let (line, column) = (line as u32 + 1, column as u32 + 1);
    let shown = listing_at(&source, line, column).unwrap();
    assert!(shown.contains("fn view("), "{shown}");
}

#[test]
fn a_listing_keeps_the_statements_that_connect_its_values() {
    let source = "fn card(ui: &Ui) -> Element {
    let slot = Slot::default();
    let shown = slot.clone();
    let other = ui.signal(1);
    slot.set(shown.clone());
    let _ = ui.keep_alive(slot);
    other.set(2);
    cards.push(section(\"b\", \"B\", [label(shown)]));
    section(\"a\", \"A\", [label(shown)])
}";
    let syntax = Syntax::new(source);
    let call = (0..syntax.tokens.len())
        .rfind(|&index| syntax.text(index) == "section")
        .unwrap();
    let body = syntax.function_around(call).unwrap();
    let mut names = BTreeSet::from(["shown".to_owned()]);
    let cut: Vec<_> = syntax
        .slice(body, call, &mut names)
        .into_iter()
        .map(|statement| syntax.cut(statement))
        .collect();
    assert_eq!(
        cut,
        [
            "let slot = Slot::default();",
            "let shown = slot.clone();",
            "slot.set(shown.clone());",
            "let _ = ui.keep_alive(slot);",
        ]
    );
}

#[test]
fn every_color_of_a_listing_reads_well_in_both_themes() {
    use pert_ui::{OpaqueColor, Palette};
    let sample = "let A = call(1, \"hello\"); // comment";
    for palette in [Palette::dark(), Palette::light()] {
        for background in [ColorRole::Surface, ColorRole::SurfaceContainer] {
            let fill = OpaqueColor::try_from(palette.color(background)).unwrap();
            for mark in marks(sample, None) {
                if let DocumentDecoration::Foreground(_, role) = mark {
                    let color = OpaqueColor::try_from(palette.color(role)).unwrap();
                    let ratio = color.contrast_ratio(fill);
                    assert!(ratio >= 4.5, "{role:?} on {background:?} has {ratio}");
                }
            }
        }
    }
}

#[test]
fn lesson_marks_use_document_bytes_and_only_flag_changed_statements() {
    use DocumentDecoration::{Foreground, Gutter};
    let code = "fn next() {\n    let x = \"ö⭐\";\n    show(x);\n}";
    let marks = marks(code, Some("fn first() {\nlet x = \"ö⭐\";\n}"));
    let doc = TextDocument::new(code).unwrap();
    assert!(
        marks
            .iter()
            .any(|mark| matches!(mark, Foreground(range, _) if &code[range.clone()] == "\"ö⭐\""))
    );
    let rows: Vec<_> = marks
        .iter()
        .filter_map(|mark| match mark {
            Gutter(row, _) => Some(*row),
            _ => None,
        })
        .collect();
    assert_eq!(rows, [2]);
    assert!(marks.contains(&DocumentDecoration::LineBackground(
        2,
        ColorRole::SurfaceContainer
    )));
    assert_eq!(
        DocumentDecorations::new(&doc, marks).unwrap().revision(),
        doc.revision()
    );
}

#[test]
fn source_document_accepts_windows_line_endings() {
    let (doc, decorations) = source_document(
        "fn main() {\r\n    let x = 1;\r\n}\r\n",
        Some("fn main() {}\r\n"),
    )
    .unwrap();
    assert_eq!(decorations.revision(), doc.revision());
    assert!(!doc.to_string().contains('\r'));
}

#[test]
fn a_slice_keeps_what_the_example_depends_on_and_nothing_else() {
    let source = "fn f() {\n    let a = 1;\n    let unrelated = 2;\n    // Doubled.\n    let b = a * 2;\n    let mut list = Vec::new();\n    for x in 0..b {\n        list.push(x);\n    }\n    done(list)\n}";
    let syntax = Syntax::new(source);
    let call = (0..syntax.tokens.len())
        .find(|&index| syntax.text(index) == "done")
        .unwrap();
    let body = syntax.function_around(call).unwrap();
    let mut names = BTreeSet::from(["list".to_owned()]);
    let slice: Vec<_> = syntax
        .slice(body, call, &mut names)
        .into_iter()
        .map(|statement| syntax.cut(statement))
        .collect();
    assert_eq!(
        slice,
        [
            "let a = 1;",
            "// Doubled.\nlet b = a * 2;",
            "let mut list = Vec::new();",
            "for x in 0..b {\n    list.push(x);\n}",
        ]
    );
}

#[test]
fn items_find_functions_constants_and_types_with_their_impls() {
    let source = "const N: u8 = 1;\npub(crate) struct Dial { on: bool }\nimpl Component for Dial {\n    fn paint(&self) {}\n}\nfn other() -> Dial { Dial { on: true } }\n";
    assert_eq!(items(source, &["N"]), "const N: u8 = 1;");
    assert_eq!(
        items(source, &["Dial"]),
        "struct Dial { on: bool }\n\nimpl Component for Dial {\n    fn paint(&self) {}\n}"
    );
    assert_eq!(items(source, &["missing"]), "");
}

#[test]
fn a_constant_ends_at_its_semicolon_whatever_its_value_is() {
    for source in [
        "const ROWS: &[u8] = {\n    use Key::*;\n    &[A, B]\n};",
        "const ORIGIN: Point = Point { x: 0, y: 0 };",
        "static NAMES: [u8; 2] = [1, 2];",
        "const PICK: u8 = if WIDE { 1 } else { 2 };",
    ] {
        let name = source.split([' ', ':']).nth(1).unwrap();
        let file = format!("{source}\nfn next() {{}}\n");
        assert_eq!(items(&file, &[name]), source);
        assert_eq!(items(&file, &["next"]), "fn next() {}");
    }
    let function = "const fn twice(n: u8) -> u8 { n * 2 }";
    let file = format!("{function}\nconst N: u8 = 1;\n");
    assert_eq!(items(&file, &["twice"]), function);
    assert_eq!(items(&file, &["N"]), "const N: u8 = 1;");
}
