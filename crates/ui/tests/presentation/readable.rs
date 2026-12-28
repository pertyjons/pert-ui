//! The readability rules every palette the project ships keeps. The gallery's
//! tests include this file for its ready-made themes.
use pert_ui::{Color, ColorRole, OpaqueColor, Palette, SceneError, TranslucentColorError};
type Result = std::result::Result<(), Box<dyn std::error::Error>>;

/// The public WCAG measurement; every role these rules compare is opaque in
/// both built-in palettes, so a translucent one fails the test.
pub(crate) fn contrast(a: Color, b: Color) -> std::result::Result<f32, TranslucentColorError> {
    Ok(OpaqueColor::try_from(a)?.contrast_ratio(OpaqueColor::try_from(b)?))
}

/// The readability every built-in, seeded and ready-made palette keeps: text and
/// supporting contrast pairs, container and selection separation.
pub(crate) fn assert_readable(mode: &str, palette: &Palette) -> Result {
    use ColorRole::*;
    let text = [
        (Primary, OnPrimary),
        (Secondary, OnSecondary),
        (Error, OnError),
        (Warning, OnWarning),
        (Info, OnInfo),
        (Success, OnSuccess),
        (Background, OnSurface),
        (Surface, OnSurface),
        (SurfaceHover, OnSurface),
        (Button, OnButton),
        (ButtonHover, OnButton),
        (ButtonPressed, OnButtonPressed),
        (Tab, OnTab),
        (TabSelected, OnTab),
        (Selection, OnSelection),
        (SelectionFocused, OnSelection),
        (SurfaceContainer, OnSurfaceContainer),
        (PrimaryContainer, OnPrimaryContainer),
        (SecondaryContainer, OnSecondaryContainer),
        (ErrorContainer, OnErrorContainer),
        (WarningContainer, OnWarningContainer),
        (InfoContainer, OnInfoContainer),
        (SuccessContainer, OnSuccessContainer),
        (TextSelection, OnTextSelection),
        (Surface, Link),
        (Background, Link),
        (Surface, Highlight),
        (SurfaceHover, Highlight),
        (Background, Highlight),
        // A quick pick marks matches on its highlighted row.
        (Selection, Highlight),
        (SelectionFocused, Highlight),
        (Surface, Muted),
        (Background, Muted),
        (SurfaceHover, Muted),
        (SurfaceContainer, Muted),
        (Tab, Muted),
        (SecondaryContainer, Muted),
        (Selection, Muted),
        (SelectionFocused, Muted),
        (Background, Error),
        (Surface, Error),
        (SurfaceContainer, Error),
        // A file browser names the error of a row, hovered or selected.
        (SurfaceHover, Error),
        (Selection, Error),
        (SelectionFocused, Error),
        // A Field paints its warning message in Warning on these.
        (Background, Warning),
        (Surface, Warning),
        (SurfaceContainer, Warning),
    ];
    // Only non-text component boundaries and focus indicators use the 3:1
    // minimum. The focus ring's outer band borders the surroundings.
    let supporting = [
        (Surface, Outline),
        (Surface, Primary),
        (Surface, Error),
        (Background, FocusRing),
        (Surface, FocusRing),
        (SurfaceContainer, FocusRing),
    ];
    for (minimum, pairs) in [(4.5, &text[..]), (3.0, &supporting[..])] {
        for (fill, foreground) in pairs {
            let ratio = contrast(palette.color(*fill), palette.color(*foreground))?;
            assert!(
                ratio >= minimum,
                "{mode} {foreground:?} on {fill:?}: {ratio:.2} < {minimum}"
            );
        }
    }
    assert!(
        contrast(palette.color(SurfaceContainer), palette.color(Button))? > 1.2,
        "{mode} static containers must not read as buttons"
    );
    assert!(
        contrast(palette.color(SurfaceContainer), palette.color(Surface))? > 1.2,
        "{mode} static containers must stand out from their panel"
    );
    // Whatever fill lies under the focus ring, one of its two bands differs
    // from it, since the bands differ this much from each other.
    let bands = contrast(palette.color(FocusRing), palette.color(FocusRingContrast))?;
    assert!(bands >= 4.5, "{mode} focus ring bands: {bands:.2}");
    // A hover is painted over panels, the window background and static
    // containers, such as a floating title, and must show on each.
    for under in [Surface, Background, SurfaceContainer] {
        let ratio = contrast(palette.color(SurfaceHover), palette.color(under))?;
        assert!(
            ratio > 1.07,
            "{mode} SurfaceHover must show on {under:?}: {ratio:.3}"
        );
    }
    // A selection sits inside ordinary body text, so its foreground must stay
    // close to the unselected text rather than merely clearing the text minimum.
    assert!(
        contrast(palette.color(TextSelection), palette.color(OnTextSelection))? >= 6.0,
        "{mode} selected text must stay as readable as the text around it"
    );
    // The field may be hovered.
    for field in [Surface, SurfaceHover] {
        let ratio = contrast(palette.color(TextSelection), palette.color(field))?;
        assert!(
            ratio >= 1.2,
            "{mode} a selection must be visible in a field on {field:?}: {ratio:.3}"
        );
    }
    // A link stands beside ordinary text and must not read as it.
    assert!(
        contrast(palette.color(Link), palette.color(OnSurface))? > 1.5,
        "{mode} link text must differ from body text"
    );
    // Scrollbar thumbs are translucent over Surface and Background; resting
    // thumbs must remain visible and hovered thumbs clear 3:1 UI contrast.
    let composite = |fg: Color, bg: Color| -> std::result::Result<Color, SceneError> {
        let [fr, fg_, fb, fa] = fg.channels();
        let [br, bg_, bb, _] = bg.channels();
        Color::from_linear(
            fr * fa + br * (1.0 - fa),
            fg_ * fa + bg_ * (1.0 - fa),
            fb * fa + bb * (1.0 - fa),
            1.0,
        )
    };
    for under in [Surface, Background] {
        let bg = palette.color(under);
        let rest = composite(palette.color(ScrollbarThumb), bg)?;
        let hover = composite(palette.color(ScrollbarThumbHover), bg)?;
        let rest_ratio = contrast(bg, rest)?;
        let hover_ratio = contrast(bg, hover)?;
        assert!(
            rest_ratio >= 1.5,
            "{mode} ScrollbarThumb over {under:?}: {rest_ratio:.2} < 1.5"
        );
        assert!(
            hover_ratio >= 3.0,
            "{mode} ScrollbarThumbHover over {under:?}: {hover_ratio:.2} < 3.0"
        );
    }
    Ok(())
}

/// A highlight that differs from body text in hue. A palette from an
/// application's own text cannot promise it, since that text may have the hue.
pub(crate) fn assert_highlight_differs(mode: &str, palette: &Palette) {
    use ColorRole::*;
    // A highlight sits inside body text and differs from it in hue, which
    // luminance contrast alone does not measure.
    let [hr, hg, hb, _] = palette.color(Highlight).channels();
    let [tr, tg, tb, _] = palette.color(OnSurface).channels();
    assert!(
        (hr - tr).abs().max((hg - tg).abs()).max((hb - tb).abs()) > 0.2,
        "{mode} highlighted text must differ from body text"
    );
}
