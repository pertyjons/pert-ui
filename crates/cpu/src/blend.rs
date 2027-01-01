//! Source-over blending of linear premultiplied color into sRGB-encoded bytes.

use crate::srgb;
use pert_ui_scene::Color;

/// A straight linear color premultiplied by its alpha.
pub(crate) fn premultiplied(color: Color) -> [f32; 4] {
    let [red, green, blue, alpha] = color.channels();
    [red * alpha, green * alpha, blue * alpha, alpha]
}

/// Linear premultiplied color stored as sRGB-encoded premultiplied bytes.
pub(crate) fn encoded([red, green, blue, alpha]: [f32; 4]) -> [u8; 4] {
    [
        srgb::encode(red),
        srgb::encode(green),
        srgb::encode(blue),
        srgb::alpha(alpha),
    ]
}

/// Whether blending `source` changes no stored pixel.
pub(crate) fn adds_nothing(source: [f32; 4]) -> bool {
    source.iter().all(|channel| *channel <= 0.0)
}

/// The last blend's stored bytes, source and result.
#[derive(Clone, Copy)]
pub(crate) struct Blend {
    stored: [u8; 4],
    source: [f32; 4],
    result: [u8; 4],
}

/// [`blended`], reusing `memo`'s result while the stored bytes and the source
/// repeat, as they do across a uniform background.
pub(crate) fn blended_repeatedly(
    stored: [u8; 4],
    source: [f32; 4],
    memo: &mut Option<Blend>,
) -> [u8; 4] {
    if let Some(last) = *memo
        && last.stored == stored
        && last.source == source
    {
        return last.result;
    }
    let result = blended(stored, source);
    *memo = Some(Blend {
        stored,
        source,
        result,
    });
    result
}

/// Source-over of linear premultiplied `source` onto stored sRGB-encoded
/// premultiplied bytes, stored again.
pub(crate) fn blended(stored: [u8; 4], source: [f32; 4]) -> [u8; 4] {
    let keep = 1.0 - source[3];
    let destination = [
        srgb::decode(stored[0]),
        srgb::decode(stored[1]),
        srgb::decode(stored[2]),
        f32::from(stored[3]) / 255.0,
    ];
    encoded([
        source[0] + destination[0] * keep,
        source[1] + destination[1] * keep,
        source[2] + destination[2] * keep,
        source[3] + destination[3] * keep,
    ])
}
