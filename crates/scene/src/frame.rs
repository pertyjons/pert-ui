//! Rendered frame pixels and deterministic pure-Rust PNG encoding.

use crate::LimitError;
use crate::resources::{srgb_decode, srgb_encode};

/// Why the pixels a host supplied cannot form the requested image.
///
/// Each variant names the dimensions involved, in physical pixels, so a host
/// can tell its own read-back mistake apart without parsing text.
///
/// With the `serde` feature it implements `Serialize` and `Deserialize`.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Deserialize, serde::Serialize),
    serde(deny_unknown_fields)
)]
#[non_exhaustive]
pub enum FrameError {
    /// The byte count is not `width * height * 4`, or a dimension is zero.
    #[error("{width}×{height} pixels need {expected} bytes, {actual} given")]
    PixelCount {
        /// Declared width.
        width: u32,
        /// Declared height.
        height: u32,
        /// The bytes those dimensions need.
        expected: u64,
        /// The bytes supplied.
        actual: u64,
    },
    /// A crop region reaches outside the frame, or its far edge overflows.
    #[error("crop {x},{y} {width}×{height} leaves the {frame_width}×{frame_height} frame")]
    CropOutside {
        /// Region left edge.
        x: u32,
        /// Region top edge.
        y: u32,
        /// Region width.
        width: u32,
        /// Region height.
        height: u32,
        /// Frame width.
        frame_width: u32,
        /// Frame height.
        frame_height: u32,
    },
    /// A completed frame does not have the window's physical extent, so its
    /// crop would show other pixels than the region claims.
    #[error(
        "the frame is {frame_width}×{frame_height} but the window is {window_width}×{window_height}"
    )]
    ExtentMismatch {
        /// Supplied frame width.
        frame_width: u32,
        /// Supplied frame height.
        frame_height: u32,
        /// The window's physical width.
        window_width: u32,
        /// The window's physical height.
        window_height: u32,
    },
    /// The frame dimensions exceed [`FrameImage::MAX_BYTES`].
    #[error(transparent)]
    Limit(#[from] LimitError),
    /// A crop region has zero width or height.
    #[error("the cropped region has no visible pixels")]
    EmptyRegion,
}

/// Pixels of one rendered frame or a region of one: 8-bit sRGB RGBA, rows
/// top to bottom, with scene alpha preserved independently of an opaque native
/// presentation surface. RGB is premultiplied in linear light before sRGB
/// encoding.
/// The default palettes paint an opaque background, so every pixel is then
/// opaque and the distinction does not arise; a palette with a translucent
/// background yields premultiplied color, not straight.
///
/// Built by a host from its renderer's read-back and cropped by the runtime.
/// [`FrameImage::encode_png`] encodes it as a compressed PNG, converting to
/// the straight alpha PNG stores.
///
/// # Serialization
///
/// With the `serde` feature an image is `{ width, height, rgba }`, `rgba`
/// being the list of bytes [`FrameImage::pixels`] returns. Reading one rejects
/// an unknown field and validates as [`FrameImage::new`] does: a zero
/// dimension, a byte count other than `width * height * 4` and an image
/// beyond [`FrameImage::MAX_BYTES`] are errors.
#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Deserialize, serde::Serialize),
    serde(try_from = "FrameImageRepr", into = "FrameImageRepr")
)]
pub struct FrameImage {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

#[cfg(feature = "serde")]
#[derive(serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct FrameImageRepr {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

#[cfg(feature = "serde")]
impl TryFrom<FrameImageRepr> for FrameImage {
    type Error = FrameError;
    fn try_from(repr: FrameImageRepr) -> Result<Self, Self::Error> {
        Self::new(repr.width, repr.height, repr.rgba)
    }
}

#[cfg(feature = "serde")]
impl From<FrameImage> for FrameImageRepr {
    fn from(image: FrameImage) -> Self {
        Self {
            width: image.width,
            height: image.height,
            rgba: image.rgba,
        }
    }
}

impl FrameImage {
    /// The most bytes an image holds, 64 MiB: a 4096×4096 frame.
    pub const MAX_BYTES: usize = 64 << 20;

    /// Checks the frame budget before allocating an unpadded RGBA8 buffer.
    ///
    /// The dimensions are in physical pixels. A suspended extent with either
    /// dimension zero needs zero bytes, but cannot form a [`FrameImage`].
    /// This does not reserve memory or check a device's texture limits.
    ///
    /// # Errors
    /// Returns [`LimitError::FrameSize`] above [`Self::MAX_BYTES`], including
    /// dimensions whose byte count would overflow.
    ///
    /// ```
    /// # use pert_ui_scene as pert_ui;
    /// use pert_ui::FrameImage;
    /// assert_eq!(FrameImage::required_bytes(800, 600)?, 1_920_000);
    /// # Ok::<(), pert_ui::LimitError>(())
    /// ```
    pub fn required_bytes(width: u32, height: u32) -> Result<usize, LimitError> {
        let pixels = u64::from(width) * u64::from(height);
        if pixels > (Self::MAX_BYTES / 4) as u64 {
            return Err(LimitError::FrameSize { width, height });
        }
        Ok(pixels as usize * 4)
    }

    /// Wraps read-back pixels: `width * height * 4` bytes, nonzero dimensions.
    ///
    /// # Errors
    /// [`FrameError::Limit`] with [`LimitError::FrameSize`] beyond
    /// [`Self::MAX_BYTES`] and [`FrameError::PixelCount`] for a zero
    /// dimension or a byte count that does not match, which is a renderer's
    /// mistake rather than a size.
    pub fn new(width: u32, height: u32, rgba: Vec<u8>) -> Result<Self, FrameError> {
        let bytes = Self::required_bytes(width, height)? as u64;
        if bytes == 0 || bytes != rgba.len() as u64 {
            return Err(FrameError::PixelCount {
                width,
                height,
                expected: bytes,
                actual: rgba.len() as u64,
            });
        }
        Ok(Self {
            width,
            height,
            rgba,
        })
    }
    /// Width in physical pixels.
    #[must_use]
    pub const fn width(&self) -> u32 {
        self.width
    }
    /// Height in physical pixels.
    #[must_use]
    pub const fn height(&self) -> u32 {
        self.height
    }
    /// Borrowed premultiplied sRGB-encoded RGBA8 bytes, row-major from the top
    /// without padding: `width * height * 4` bytes, like
    /// [`RasterImage::pixels`](crate::RasterImage::pixels).
    #[must_use]
    pub fn pixels(&self) -> &[u8] {
        &self.rgba
    }
    /// The `x, y, width, height` region in physical pixels, which must lie
    /// inside the image and be nonempty.
    ///
    /// # Errors
    /// [`FrameError::EmptyRegion`] for an empty region and
    /// [`FrameError::CropOutside`] for one outside the image, including one
    /// whose far edge overflows `u32`.
    pub fn crop(&self, x: u32, y: u32, width: u32, height: u32) -> Result<Self, FrameError> {
        if width == 0 || height == 0 {
            return Err(FrameError::EmptyRegion);
        }
        let outside = || FrameError::CropOutside {
            x,
            y,
            width,
            height,
            frame_width: self.width,
            frame_height: self.height,
        };
        let (Some(right), Some(bottom)) = (x.checked_add(width), y.checked_add(height)) else {
            return Err(outside());
        };
        if right > self.width || bottom > self.height {
            return Err(outside());
        }
        let stride = self.width as usize * 4;
        let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
        for row in y..bottom {
            let start = row as usize * stride + x as usize * 4;
            rgba.extend_from_slice(&self.rgba[start..start + width as usize * 4]);
        }
        Self::new(width, height, rgba)
    }
    /// Encodes the image as a PNG: 8-bit RGBA, compressed. Each row is
    /// filtered with the PNG filter whose output has the smallest sum of
    /// absolute signed bytes (ties go to the lower filter), and the rows are
    /// compressed at zlib level 6 with the pure-Rust `miniz_oxide`. A window
    /// of mostly flat interface encodes to a small fraction of its pixel
    /// bytes. The MIME type is `image/png`.
    ///
    /// The output is deterministic for a given pert-ui version: the same
    /// pixels give the same bytes. A dependency update may change the bytes,
    /// never the decoded pixels.
    ///
    /// Encoding allocates temporarily: the filtered scanlines (the pixel
    /// bytes plus one per row), the compressor's output and state, and, for
    /// a translucent image, the straight-alpha copy described below.
    ///
    /// PNG stores straight alpha, so translucent pixels are un-premultiplied
    /// on the way out, in linear light as [`RasterImage`](crate::RasterImage)
    /// premultiplies them: each color channel is decoded, divided by the
    /// alpha's coverage, clamped to full intensity and encoded to the nearest
    /// sRGB byte. A fully transparent pixel is written as all zeros, and
    /// opaque pixels are written unchanged. A translucent image is converted
    /// into a copy first, so encoding it briefly holds its pixels twice.
    /// Low alpha leaves little color precision, as premultiplied storage
    /// already did; decoding the file and premultiplying it again reproduces
    /// a pixel whose color does not exceed its alpha to within one step per
    /// channel.
    #[must_use]
    pub fn encode_png(&self) -> Vec<u8> {
        if self
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| pixel[3] == u8::MAX)
        {
            return png::encode(self.width, self.height, &self.rgba);
        }
        let mut straight = self.rgba.clone();
        let decode: [f32; 256] = std::array::from_fn(|byte| srgb_decode(byte as u8));
        for pixel in straight.as_chunks_mut::<4>().0 {
            match pixel[3] {
                u8::MAX => {}
                0 => pixel.fill(0),
                alpha => {
                    let coverage = f32::from(alpha) / 255.0;
                    for channel in &mut pixel[..3] {
                        *channel = srgb_encode(decode[usize::from(*channel)] / coverage);
                    }
                }
            }
        }
        png::encode(self.width, self.height, &straight)
    }
}

/// A PNG writer: per-row filters chosen by a fixed rule, zlib compression
/// through `miniz_oxide`, CRC-32 chunks.
mod png {
    const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n'];
    /// The zlib level: miniz's default, a deterministic balance of size and
    /// time.
    const LEVEL: u8 = 6;
    /// Bytes per pixel of 8-bit RGBA.
    const BPP: usize = 4;

    fn crc_table() -> [u32; 256] {
        let mut table = [0u32; 256];
        let mut n = 0;
        while n < 256 {
            let mut c = n as u32;
            let mut k = 0;
            while k < 8 {
                c = if c & 1 != 0 {
                    0xEDB8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
                k += 1;
            }
            table[n] = c;
            n += 1;
        }
        table
    }

    fn crc(table: &[u32; 256], bytes: &[u8]) -> u32 {
        let mut c = 0xFFFF_FFFFu32;
        for byte in bytes {
            c = table[((c ^ u32::from(*byte)) & 0xFF) as usize] ^ (c >> 8);
        }
        c ^ 0xFFFF_FFFF
    }

    fn chunk(out: &mut Vec<u8>, table: &[u32; 256], kind: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let sum = crc(table, &out[start..]);
        out.extend_from_slice(&sum.to_be_bytes());
    }

    /// The PNG Paeth predictor.
    fn paeth(a: u8, b: u8, c: u8) -> u8 {
        let p = i16::from(a) + i16::from(b) - i16::from(c);
        let (pa, pb, pc) = (
            (p - i16::from(a)).abs(),
            (p - i16::from(b)).abs(),
            (p - i16::from(c)).abs(),
        );
        if pa <= pb && pa <= pc {
            a
        } else if pb <= pc {
            b
        } else {
            c
        }
    }

    /// Writes `row` filtered with PNG filter `kind` (0 none, 1 sub, 2 up,
    /// 3 average, 4 Paeth) against the row above, `prior`, into `out`.
    fn filter(kind: u8, row: &[u8], prior: &[u8], out: &mut Vec<u8>) {
        out.push(kind);
        for (i, &x) in row.iter().enumerate() {
            let a = if i >= BPP { row[i - BPP] } else { 0 };
            let b = prior[i];
            let c = if i >= BPP { prior[i - BPP] } else { 0 };
            let predicted = match kind {
                1 => a,
                2 => b,
                3 => ((u16::from(a) + u16::from(b)) / 2) as u8,
                4 => paeth(a, b, c),
                _ => 0,
            };
            out.push(x.wrapping_sub(predicted));
        }
    }

    /// The scanlines, each filtered with the filter whose output has the
    /// smallest sum of absolute signed bytes, the usual PNG heuristic, with
    /// ties going to the lower filter number. The rule is fixed, so the same
    /// pixels always give the same bytes.
    fn filtered(width: u32, rgba: &[u8]) -> Vec<u8> {
        let stride = width as usize * BPP;
        let rows = rgba.len().checked_div(stride).unwrap_or(0);
        let mut raw = Vec::with_capacity((stride + 1) * rows);
        let zero = vec![0u8; stride];
        let mut candidate = Vec::with_capacity(stride + 1);
        let mut best = Vec::with_capacity(stride + 1);
        for (index, row) in rgba.chunks_exact(stride.max(1)).enumerate() {
            let prior = if index == 0 {
                &zero[..]
            } else {
                &rgba[(index - 1) * stride..index * stride]
            };
            let mut best_cost = u64::MAX;
            for kind in 0..5 {
                candidate.clear();
                filter(kind, row, prior, &mut candidate);
                let cost: u64 = candidate[1..]
                    .iter()
                    .map(|&byte| u64::from((byte as i8).unsigned_abs()))
                    .sum();
                if cost < best_cost {
                    best_cost = cost;
                    std::mem::swap(&mut best, &mut candidate);
                }
            }
            raw.extend_from_slice(&best);
        }
        raw
    }

    pub(super) fn encode(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
        let table = crc_table();
        let raw = filtered(width, rgba);
        let zlib = miniz_oxide::deflate::compress_to_vec_zlib(&raw, LEVEL);

        let mut out = Vec::with_capacity(zlib.len() + 64);
        out.extend_from_slice(&SIGNATURE);
        let mut header = Vec::with_capacity(13);
        header.extend_from_slice(&width.to_be_bytes());
        header.extend_from_slice(&height.to_be_bytes());
        // Bit depth 8, color type 6 (RGBA), deflate, adaptive filtering, no
        // interlace.
        header.extend_from_slice(&[8, 6, 0, 0, 0]);
        chunk(&mut out, &table, b"IHDR", &header);
        chunk(&mut out, &table, b"IDAT", &zlib);
        chunk(&mut out, &table, b"IEND", &[]);
        out
    }

    #[cfg(test)]
    mod tests;
}

#[cfg(test)]
mod tests;
