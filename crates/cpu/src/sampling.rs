//! Filtered samples of masks and images.

use crate::{ExternalTextureSnapshot, srgb};
use pert_ui_scene::{ExternalTextureAlpha, ImageSampling, MaskImage};

/// The texel coordinates and weights of bilinear filtering at `(u, v)` with
/// clamp-to-edge addressing: two columns, two rows and their fractions.
fn bilinear(width: u32, height: u32, u: f32, v: f32) -> ([usize; 2], [usize; 2], f32, f32) {
    let axis = |position: f32, size: u32| {
        let texel = position * size as f32 - 0.5;
        let floor = texel.floor();
        let fraction = texel - floor;
        let last = size as f32 - 1.0;
        let first = floor.clamp(0.0, last) as usize;
        let second = (floor + 1.0).clamp(0.0, last) as usize;
        ([first, second], fraction)
    };
    let (columns, fx) = axis(u, width);
    let (rows, fy) = axis(v, height);
    (columns, rows, fx, fy)
}

/// Linear coverage of `mask` at `(u, v)`, filtered bilinearly.
pub(crate) fn sample_mask(mask: &MaskImage, u: f32, v: f32) -> f32 {
    let (width, height) = (mask.width(), mask.height());
    let pixels = mask.pixels();
    let (columns, rows, fx, fy) = bilinear(width, height, u, v);
    let at = |column: usize, row: usize| f32::from(pixels[row * width as usize + column]) / 255.0;
    let top = at(columns[0], rows[0]) * (1.0 - fx) + at(columns[1], rows[0]) * fx;
    let bottom = at(columns[0], rows[1]) * (1.0 - fx) + at(columns[1], rows[1]) * fx;
    top * (1.0 - fy) + bottom * fy
}

/// Linear premultiplied color of `image` at `(u, v)`, its alpha taken as one
/// when `alpha` is opaque.
///
/// Matches `shaders/images.wgsl` (`fragment` for `Premultiplied`,
/// `fragment_opaque` for `Opaque`).
pub(crate) fn sample_image(
    image: &ExternalTextureSnapshot<'_>,
    sampling: ImageSampling,
    alpha: ExternalTextureAlpha,
    u: f32,
    v: f32,
) -> [f32; 4] {
    let mut texel = filtered(image, sampling, u, v);
    if alpha == ExternalTextureAlpha::Opaque {
        texel[3] = 1.0;
    }
    texel
}

/// Linear color of the sRGB-encoded `image` at `(u, v)`.
fn filtered(
    image: &ExternalTextureSnapshot<'_>,
    sampling: ImageSampling,
    u: f32,
    v: f32,
) -> [f32; 4] {
    let (width, height) = (image.width(), image.height());
    let pixels = image.pixels();
    let texel = |column: usize, row: usize| {
        let start = (row * width as usize + column) * 4;
        let bytes = &pixels[start..start + 4];
        [
            srgb::decode(bytes[0]),
            srgb::decode(bytes[1]),
            srgb::decode(bytes[2]),
            f32::from(bytes[3]) / 255.0,
        ]
    };
    if sampling == ImageSampling::Nearest {
        let index = |position: f32, size: u32| {
            (position * size as f32)
                .floor()
                .clamp(0.0, size as f32 - 1.0) as usize
        };
        return texel(index(u, width), index(v, height));
    }
    let (columns, rows, fx, fy) = bilinear(width, height, u, v);
    let [a, b, c, d] = [
        texel(columns[0], rows[0]),
        texel(columns[1], rows[0]),
        texel(columns[0], rows[1]),
        texel(columns[1], rows[1]),
    ];
    std::array::from_fn(|channel| {
        let top = a[channel] * (1.0 - fx) + b[channel] * fx;
        let bottom = c[channel] * (1.0 - fx) + d[channel] * fx;
        top * (1.0 - fy) + bottom * fy
    })
}
