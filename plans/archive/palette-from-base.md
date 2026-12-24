# Palette from base colors

Status: Done (0.3.212)

`Palette::from_seeds` recolors the built-in look and keeps its lightness, so an
application with its own background and text had to set about twenty roles by
hand, and the gallery's hand-made themes had unreadable pairs.

## Specification

- Input: background, text and accent, opaque. The mode follows from which of the
  first two is lighter.
- Background and text are kept exactly. The accent is kept exactly at 3:1 or more
  against `Surface`; otherwise its lightness moves until it is.
- Guaranteed pairs: the rules in
  `crates/pert-ui/tests/presentation/readable.rs`, plus status text, `Highlight` and
  `Muted` on hovered and selected rows. The rustdoc lists them.
- One error, `PaletteError::LowContrast`, below 10.2:1 between text and background.
- The status hues stay built in. An override applies on top, unchecked, and
  `with_default_color` returns to the generated value. `from_seeds` is unchanged.

## How the review changed it

Codex and agy advised against a first draft that kept every built-in contrast to
the background and the exact accent:

- Pure white left no step up to `Surface`, and Gruvbox and Nord had no room for the
  button hover: steps are now measured from `Surface`, and only the strongest
  fills are compressed.
- Solarized's and Tailwind's blue miss 3:1: the accent may move.
- Roles that follow `OnSurface` fix the text of most fills, so fills are placed
  first and inks last.
- A contrast error per pair would have broken `Eq` and exposed the order of the
  checks: the base has one condition, checked first.

Highlight and status hues can resemble a text or accent of the same hue. That is
documented, since contrast does not measure it.

The review of the finished code moved the limit from 9.5:1 to 10.2:1: near the old
one, the ring on a middling accent and the hover on black and white came too
close to their surroundings.
