# Plan: optional fonts and icon packs

Status: Draft (2026-12-17, revised after an independent review; nothing here is
implemented; the code blocks are sketches, not available API).

## Goal

- An application runs on the operating system's fonts by default, and no text
  font is included in it unless it asks for one.
- **Noto is the reference.** Tests, captures, screenshots and visual tuning use
  it, and an application can include it to use the same fonts on every computer.
- An application can choose its own text fonts and icon fonts, and combine
  icons from several packs.
- Built-in controls always have their icons, whatever the application chooses.

## Starting point

`pert-ui-runtime` always embeds about 4.1 MB: Noto Sans (2.05 MB), Noto Sans
Mono (1.71 MB), Material Icons Outlined (0.34 MB) and its name catalog (39 KB).

Already possible: registering text and icon fonts (`FontManager::register`),
changing the default per `FontRole`, and mapping `Icon` roles to glyphs of any
registered font. Not possible: leaving the built-in fonts out, or using an
installed font without reading its file.

## Result for an application

| Choice | Text font | Added to the program |
|---|---|---|
| Nothing (default) | The operating system's | No font |
| Include `pert-ui-noto` | Noto on every computer | 3.8 MB |
| Give its own files | Its own on every computer | Its own files |

```rust
App::new("Editor", build)                       // the system's fonts
App::new("Editor", build).fonts(FontSource::fixed(
    FontData::from_static(pert_ui_noto::SANS),
    FontData::from_static(pert_ui_noto::SANS_MONO),
)?)                                             // Noto, or any other files
```

A fixed source gives the same font files, selection and fallback everywhere. It
does not promise identical pixels: scale, renderer and platform still matter.

## Findings

Trials on 2026-12-16, on Fedora 45 only. Windows and macOS were read in the
source of fontique, Parley's font library, and not run.

**The library does not depend much on Noto.** With Noto replaced by Adwaita
Sans and Adwaita Mono in a scratch copy, 4 of 4,273 tests and doctests in the
runtime, widgets, CPU, extras and facade packages failed. Every doctest passed.
The four concern rasterizing details:

- `bundled_noto_fonts_use_skrifa_autohinter`, about Noto itself.
- `a_tab_and_a_missing_character_never_share_phase_coverage`, whose setup needs a
  font where a tab and a missing character give the same glyph.
- `hinted_curves_have_no_tile_seams`, off by one level of 255.
- `turned_label_shadow_follows_the_turned_text`, one pixel differs.

The last two may be assumptions in the tests or real defects with other fonts.
Find out which before system fonts become the default. The wgpu package,
gallery and examples were not part of the trial. It swapped files behind the
existing registration, so it says nothing about system fonts as such.

**System fonts work with the text engine in use.** Parley's `system` feature
found and shaped them, including Chinese, Arabic and emoji characters through
the system's fallback. Shaping was tried, not drawing. Finding 622 font faces
took about 26 ms at startup, first use of a font 1–6 ms, and memory grew by
about 10 MB. The program grew by 0.2 MB.

**Fontconfig can be optional on Linux.** With `fontconfig-dlopen` it is loaded
at run time. Without the library no fonts are found, and nothing crashes.

**Points the design must handle:**

| Finding | Consequence |
|---|---|
| With no fonts, text gets zero width and no error | Needs a typed error, decided by whether a font exists, not by the width |
| Emoji fonts on macOS and Windows can be chosen although they have color glyphs only. The rasterizer then returns an error for the whole text, not a missing-glyph mark | Must be solved before system fonts can be offered: one pasted emoji must not stop a paragraph from drawing |
| Fallback also adds emoji and script fonts by itself | Naming one font does not turn fallback off |
| Parley does not expose `fontconfig-dlopen` | Needs `fontique` as a direct dependency |
| Turning on `system` makes `FontContext::new()` search system fonts for everyone | A fixed source must turn the search off explicitly |
| Fontconfig answered Cantarell for `system-ui`; this GNOME desktop uses Adwaita Sans | "System default" is fontconfig's answer, not always the desktop's setting |
| The system monospace is Courier on macOS in fontique | Ask for Menlo first |
| `ui-monospace` was empty on Linux | Use `monospace` |
| Chinese text got a Korean font variant | Language is not passed on; a known limit in the first version |
| fontique unwraps the result when opening Windows' font collection | It could panic; check on Windows, report upstream |
| A system font file was 31 MB and a collection of several faces | System fonts must not go through `register`, which allows 16 MB and single faces. A `FontId` must remember the exact face |

## Design

### Text fonts

**The source is fixed for the life of a runtime.** `FontSource` is chosen with
`App::fonts` or `Runtime::with_fonts`. There is no later switch: the text caches
rely on the fallback fonts never changing.

- `FontSource::system()` is the default, also for `Runtime::new()`, which stays
  infallible and looks for fonts when text is first needed.
- `FontSource::fixed(body, monospace)` validates both files at once and returns
  the specific error. It never looks at the system, also when system support is
  compiled in.
- `App::fonts` applies before the initializer runs. The last call wins.

**Roles.** `set_default` changes one role, as today. `reset_default` returns to
the source's own font; Heading follows Body again. Registering a font changes
neither the defaults nor the fallback.

**Missing characters.** The chosen font, then the source's original body and
monospace fonts. Only a system source then asks the operating system. A
character that still has no drawable glyph shows the missing-glyph mark and
never makes the whole text fail.

**No text font at all.**

- Text preparation returns a new `TextError::NoFont`. Icons still draw.
- `default_font` and `default_font_binding` return an error for a role without a
  font.
- Registering a font and making it the default repairs the runtime.
- `App::run` and `App::headless` check after the initializer, so that it can do
  that, and otherwise return the error. Left to the ordinary error handling, an
  application would retry forever.

**Identity and limits.** A `FontId` still means one exact face in one runtime.
System faces are kept apart from registered files and do not count toward their
limits. Installing or removing fonts takes effect in the next runtime.

**Noto.** `pert-ui-noto` contains the font files, licenses and their origin, as
documented constants. With no dependency on the runtime, the runtime's own tests
can use it. `FontData::bundled` goes away; the replacement is
`FontData::from_static(pert_ui_noto::SANS)`.

**No Cargo feature selects the default.** Cargo combines features across a whole
program, so one dependency could silently change an application's font.

Consequence to accept: with system fonts, text is wider or narrower on
different computers, and digits line up only if the system's monospace font
makes them.

### Icons

**An icon pack is a separate crate with a font and a name lookup, built on the
existing public API.**

```rust
let symbols = MaterialSymbols::register(&ui.fonts())?;
let whole_words = symbols.icon("match_word")?; // IconGlyph
```

- The core keeps a font with only the glyphs the `Icon` roles need, about 5 KB
  in a trial. This is the one font always included: the operating system has no
  equivalent, and controls need their arrows and check marks.
- `IconManager` replaces one or all of those icons, as today.
- `register` runs once, when the application starts, because each call adds a
  copy that stays until shutdown. The returned handle can be cloned and only
  reads, so looking up a name is allowed where registration is not.
- Packs depend on `pert-ui-runtime`, not the facade, whose users see the same
  types.
- Icon packs work the same with system fonts, Noto or the application's own.

Vector icons (`VectorIcon`, one constant per icon) were considered and set
aside. All icons, also a single one in a button, are drawn through rich text, so
vectors would change text layout and its caches to save about 0.8 MB in
applications that use a pack. Reconsider them if that size, or the lack of SVG
artwork in widget icon slots, becomes a problem in a real application.

## Slices

Each slice is one branch with rustdoc, manual, CHANGELOG, API listings and the
gate in [AGENTS.md](../AGENTS.md), and an independent review. A new crate is also
added to the workspace, CI, `api/generate.sh` and the architecture document with
its package diagram, and its extracted package is checked.

The icon track and the font track do not depend on each other.

### Icon track

#### I1. `pert-ui-material-symbols`

1. Create a static font from a pinned upstream commit: Outlined, `opsz` 24,
   `wght` 400, `GRAD` 0, `FILL` 0, reduced to the named icons. The trial file
   was 0.78 MB against 10.7 MB upstream.
2. Check in the font, catalog, Apache 2.0 license, generating script and an
   asset README with source commit, hashes, tool versions and a notice that the
   font is modified. No build runs the script.
3. Test that every name resolves, that an unknown name, another runtime and a
   closed runtime are refused, that repeated lookups register nothing, and that
   the pack works beside the built-in icons and a small test font.
4. Use it in the text editor's find bar: `match_word` replaces the letters "ab".
   Look the icon up when the editor starts and keep it.

Done when the icons have been looked at beside the built-in ones at 100, 125,
150 and 200 % scale in a light and a dark theme, with the captures kept. If they
look poor, try another `opsz` or weight first. Removing the crate undoes the
slice.

#### I2. A smaller built-in icon font

1. Reduce the built-in font to the glyphs of the `Icon` roles. Advance, bounds
   and drawn result must be unchanged for every role.
2. Move the full Material Icons font and `FontManager::material_icon` to
   `pert-ui-material-icons`, shaped like I1. `material_icon(name)` only reads,
   while registering writes: callers register once at start and keep the handle.
   They are the interval editor, the gallery, the native font check and tests.
3. Test both packs in one runtime.

### Font track

#### F1. Noto in its own crate

Move the files and licenses to `pert-ui-noto`. The runtime depends on it, and
nothing changes for applications. Captures must be unchanged.

#### F2. Choosing fixed fonts

1. Add `FontSource::fixed`, `Runtime::with_fonts` and `App::fonts`. Noto remains
   the default.
2. Replace the fixed indices of the built-in fonts in the registry, the limits
   and the fallback order.
3. Test invalid files, role changes and reset, several windows, two runtimes
   with different sources, shortened text, and text fields.
4. Fix the assumptions about text measurements that [TODO](../TODO.md) lists for
   `Document` and the text field's counter.

#### F3. Noto chosen explicitly where it is the reference

Done before the default changes, so that nothing silently starts to use the
fonts of the computer it runs on.

1. Choose Noto in tests, captures, screenshots, gallery sessions, native checks
   and the headless sessions of the examples. Each package has a small helper.
   Documentation examples that only show API use may follow the default.
2. Add a separate test run with another pinned font, for behavior that must hold
   with any font. Settle the two unexplained failures there.

#### F4. System fonts as a choice

Start with a small trial of drawing, not only shaping: emoji, color-only fonts,
font collections and mixed scripts, in labels and in editable text. Agree on how
undrawable fonts are skipped before building the rest.

1. Turn on Parley's `system` feature, with `fontique`'s `fontconfig-dlopen` on
   Linux. A fixed source creates its font collection with system fonts off.
2. Add `FontSource::system` and the behavior without fonts.
3. Add a check that fails when a reference test starts a system font search.
4. Let the gallery choose its source when it starts, with Noto as default, and
   correct its font menu, which calls the default Noto.

Done when the gallery has been looked at with system fonts on Linux, Windows
and macOS, and these are measured on each: start, first text, and a second
runtime. The possible panic on Windows is solved or explicitly accepted.
**Stop here and decide** whether the result is good enough as the default.

#### F5. System fonts as the default

1. Change the default, remove `FontData::bundled`, and make Noto a dependency of
   tests only.
2. Update the docs that promise bundled fonts:
   [architecture](../docs/architecture.md),
   [rendering](../docs/rendering-platform.md), the guide and the package READMEs.
3. Check that a minimal application outside the repository contains no Noto, and
   record its size before and after. Repeat after I2 for the icon font.

Update "Script coverage beyond the bundled fonts" in
[follow-ups](follow-ups.md): system fallback solves part of it.

#### Later, if needed: an installed font by name

`system_font("Inter")` would let an application or its users choose an installed
font. It needs its own rules for names, missing fonts and variable fonts, and
the goals above do not depend on it.

## Open decisions

| Question | Suggestion |
|---|---|
| System fonts also for `Runtime::new()` without a window? | Yes, the same rule everywhere. Sessions that compare measurements or images choose Noto. |
| Should an application without any text font start? | No, with a clear error, unless its initializer adds a font. |
| Which fonts do the gallery and examples use? | The gallery Noto, with a switch. The examples the default, as a real application would. |
| Icon names as strings or typed constants? | Strings, as in `material_icon`. Typed names catch misspellings at compile time but add about 4,300 public items. |
| Filled icons? | Not in I1. They need a second font. |
| Should built-in controls move to Material Symbols? | Not now. An application can override the roles it wants. |
