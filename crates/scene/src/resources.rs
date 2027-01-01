//! Scene-local immutable resources: content identity, the deduplicating arena a
//! [`DisplayList`](crate::DisplayList) keeps them in, and the coverage mask and
//! color raster images.
//!
//! Pixels are shared through `Arc`, so a resource is never copied between
//! components, scenes or windows. What this module adds is identity: every
//! resource computes a content key once, when it is constructed, and a scene
//! stores equal content once, whichever allocation it came from. A renderer can
//! then keep a GPU copy under that content identity instead of an allocation
//! address. See `docs/rendering-platform.md` for the decisions.
use crate::SceneError;
use std::{
    collections::HashMap,
    hash::{Hash, Hasher},
    num::NonZeroU64,
    sync::Arc,
};

/// Largest accepted raster image, in bytes of RGBA8 pixel data (64 MiB, for
/// example 4096 by 4096 pixels).
const MAX_RASTER_BYTES: u64 = 64 * 1024 * 1024;

// A fast, non-cryptographic 64-bit digest of a resource's dimensions and pixels.
// It only chooses a bucket: equality is always confirmed on the pixels, so a
// collision costs a comparison and never merges different content.
pub(crate) fn content_key(width: u32, height: u32, pixels: &[u8]) -> u64 {
    const K: u64 = 0x517c_c1b7_2722_0a95;
    let step = |hash: u64, word: u64| (hash.rotate_left(5) ^ word).wrapping_mul(K);
    let mut hash = step(step(0, u64::from(width)), u64::from(height));
    let (words, rest) = pixels.as_chunks::<8>();
    for word in words {
        hash = step(hash, u64::from_le_bytes(*word));
    }
    let mut tail = [0u8; 8];
    tail[..rest.len()].copy_from_slice(rest);
    step(step(hash, u64::from_le_bytes(tail)), pixels.len() as u64)
}

// Hashes a value so that the equal positive and negative zeros hash equally.
pub(crate) fn hash_f32(value: f32, state: &mut impl Hasher) {
    (if value == 0. { 0 } else { value.to_bits() }).hash(state);
}

// Implemented by the immutable pixel resources a scene can reference.
pub(crate) trait SceneResource: Clone + PartialEq {
    fn content_key(&self) -> u64;
}

// Deduplicating resource table: equal content receives one index. The lookup
// index is derived from the items, so equality and cloning consider the items.
#[derive(Clone, Debug)]
pub(crate) struct Arena<T> {
    items: Vec<T>,
    index: HashMap<u64, Vec<usize>>,
}
impl<T> Default for Arena<T> {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            index: HashMap::new(),
        }
    }
}
impl<T: PartialEq> PartialEq for Arena<T> {
    fn eq(&self, other: &Self) -> bool {
        self.items == other.items
    }
}
impl<T: SceneResource> Arena<T> {
    // Returns the index of equal content, adding the resource if it is new.
    pub(crate) fn intern(&mut self, item: &T) -> usize {
        let bucket = self.index.entry(item.content_key()).or_default();
        if let Some(&found) = bucket.iter().find(|&&i| self.items[i] == *item) {
            return found;
        }
        let index = self.items.len();
        bucket.push(index);
        self.items.push(item.clone());
        index
    }
    pub(crate) fn items(&self) -> &[T] {
        &self.items
    }
    pub(crate) fn into_items(self) -> Vec<T> {
        self.items
    }
}

/// Opaque index into one owned display list's color images.
///
/// Resolve through [`DisplayList::image`](crate::DisplayList::image). Equal image
/// content drawn several times in one scene shares one ID, whichever allocation
/// each use came from. An ID is a scene identity: never persist it or use it with
/// another display list, where it may resolve to a different image or to nothing.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ImageId(pub(crate) usize);
impl ImageId {
    /// Position of the image in [`DisplayList::images`](crate::DisplayList::images)
    /// of the scene that issued this ID, for an adapter keeping per-resource data
    /// in a parallel table.
    #[must_use]
    pub const fn index(self) -> usize {
        self.0
    }
}

/// Opaque, non-zero identifier for a host-owned external texture drawn via
/// [`DrawCommand::DrawExternalTexture`](crate::DrawCommand::DrawExternalTexture).
///
/// Unlike [`ImageId`], which indexes a scene's own [`DisplayList::images`](crate::DisplayList::images)
/// table, an `ExternalTextureId` names a host-managed GPU texture or correlated
/// CPU snapshot registered directly with the renderer (for example a live 3D
/// render target or media surface).
///
/// # Identity and generation discipline
///
/// Hosts should allocate IDs monotonically (or include a non-zero generation)
/// and **never reuse** an ID for an unrelated resource while any retained
/// [`DisplayList`](crate::DisplayList) could still reference it, so stale
/// scenes fail cleanly with
/// [`SceneError::UnresolvedExternalTexture`](crate::SceneError::UnresolvedExternalTexture)
/// instead of silently sampling a recreated texture. Updating the backing view
/// for the *same* logical texture under its existing ID (for example after
/// resizing a 3D viewport) takes effect on the next renderer encode without
/// rebuilding an unchanged `DisplayList`.
///
/// With the `serde` feature it serializes transparently as a non-zero `u64`
/// and rejects `0` on deserialization.
///
/// ```
/// # use pert_ui_scene as pert_ui;
/// use pert_ui::ExternalTextureId;
/// use std::num::NonZeroU64;
///
/// assert_eq!(ExternalTextureId::from_raw(0), None);
/// let id = ExternalTextureId::new(NonZeroU64::MIN);
/// assert_eq!(id.raw(), 1);
/// assert_eq!(ExternalTextureId::from_raw(1), Some(id));
/// ```
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Deserialize, serde::Serialize),
    serde(transparent)
)]
pub struct ExternalTextureId(NonZeroU64);

impl ExternalTextureId {
    /// Creates an external texture handle from a validated non-zero value.
    #[must_use]
    pub const fn new(id: NonZeroU64) -> Self {
        Self(id)
    }

    /// Creates an external texture handle from a raw `u64`, returning `None`
    /// for `0`.
    #[must_use]
    pub const fn from_raw(raw: u64) -> Option<Self> {
        match NonZeroU64::new(raw) {
            Some(id) => Some(Self(id)),
            None => None,
        }
    }

    /// Returns the underlying non-zero identifier.
    #[must_use]
    pub const fn get(self) -> NonZeroU64 {
        self.0
    }

    /// Returns the raw non-zero `u64` value.
    #[must_use]
    pub const fn raw(self) -> u64 {
        self.0.get()
    }
}

impl From<NonZeroU64> for ExternalTextureId {
    fn from(id: NonZeroU64) -> Self {
        Self(id)
    }
}

impl From<ExternalTextureId> for NonZeroU64 {
    fn from(id: ExternalTextureId) -> Self {
        id.0
    }
}

impl From<ExternalTextureId> for u64 {
    fn from(id: ExternalTextureId) -> Self {
        id.0.get()
    }
}

/// How a renderer interprets the alpha channel of a host-owned texture drawn
/// via [`DrawCommand::DrawExternalTexture`](crate::DrawCommand::DrawExternalTexture).
///
/// Both modes sample RGB in linear light (decoded from sRGB by sRGB views, or
/// already linear for linear color formats), apply the straight-alpha linear
/// `tint`, and composite source-over in linear light.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum ExternalTextureAlpha {
    /// Linear-premultiplied RGB with linear alpha, matching [`RasterImage`]
    /// filtering and blending semantics. This is the default.
    #[default]
    Premultiplied,
    /// Ignores the source texture's alpha channel, treating sampled alpha as
    /// `1.0` before tint multiplication and source-over blending. Suited to
    /// 3D render targets whose alpha channel is undefined or non-compositing.
    Opaque,
}

/// How a backend samples an image whose pixels do not map one to one onto the
/// physical pixels it covers.
///
/// Both modes clamp at the image's edges rather than repeating it, so the border
/// pixels extend to the destination's edge instead of blending with the opposite
/// side. Neither promises smooth minification: an image drawn at a small
/// fraction of its pixel size can alias, so prepare a smaller image for a
/// thumbnail rather than relying on the sampler.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum ImageSampling {
    /// Bilinear filtering of premultiplied linear-light values. The default,
    /// suited to photographs and to any image drawn at a size other than its own.
    #[default]
    Linear,
    /// The nearest source pixel, with hard edges between pixels. Suited to pixel
    /// art and to images deliberately magnified by whole multiples.
    Nearest,
}

/// Owned, immutable, decoded color image, shared cheaply between scenes.
///
/// Pixels are row-major RGBA8 without padding, in the sRGB color space with the
/// sRGB transfer function, and stored with **premultiplied** alpha: each color
/// channel holds the sRGB encoding of its linear-light value multiplied by alpha,
/// and the alpha byte is linear coverage. Premultiplication happens once, here,
/// because filtered sampling of straight-alpha pixels darkens the edges of
/// transparent regions. Construct from the straight alpha that decoders and
/// most image files provide with [`RasterImage::from_srgba8`].
///
/// Construction admits at most 64 MiB of pixel data and computes a content key
/// once, in time linear in the pixel count, so equal images from different
/// allocations are stored once per scene and uploaded once by a caching backend.
/// Construct images outside `paint`: decoding, conversion and file I/O never
/// belong in a paint callback. Clones share storage, and the type is `Send` and
/// `Sync`, so a worker thread may prepare an image and hand it to the UI thread.
/// This is not a callback-safe endpoint; allocation and final deallocation
/// belong outside time-critical callbacks.
///
/// ```
/// # use pert_ui_scene as pert_ui;
/// # use pert_ui::RasterImage;
/// // A 2x1 image: opaque red, then half-transparent white.
/// let image = RasterImage::from_srgba8(2, 1, vec![255, 0, 0, 255, 255, 255, 255, 128])?;
/// assert_eq!((image.width(), image.height()), (2, 1));
/// // Opaque pixels are unchanged; the translucent one is premultiplied.
/// assert_eq!(&image.pixels()[..4], &[255, 0, 0, 255]);
/// assert!(image.pixels()[4] < 255);
/// assert_eq!(image.pixels()[7], 128);
/// # Ok::<(), pert_ui::SceneError>(())
/// ```
#[derive(Clone, Debug)]
pub struct RasterImage {
    width: u32,
    height: u32,
    key: u64,
    pixels: Arc<[u8]>,
}
impl RasterImage {
    /// Largest accepted pixel data in bytes: 64 MiB of RGBA8.
    pub const MAX_BYTES: usize = MAX_RASTER_BYTES as usize;

    /// Creates an image from straight-alpha sRGB-encoded RGBA8 pixels, row-major
    /// without padding, as image decoders produce them, and premultiplies them.
    ///
    /// The conversion happens in place. Opaque pixels are left unchanged and
    /// fully transparent ones become zero, discarding their color; only
    /// partially transparent pixels are converted to linear light, multiplied
    /// and encoded again.
    ///
    /// # Errors
    /// Returns [`SceneError::InvalidImage`], holding the dimensions and byte
    /// count, for a zero dimension, a byte count
    /// other than `width * height * 4`, or more than [`RasterImage::MAX_BYTES`].
    pub fn from_srgba8(width: u32, height: u32, mut pixels: Vec<u8>) -> Result<Self, SceneError> {
        let count = u64::from(width) * u64::from(height);
        if count == 0 || count > MAX_RASTER_BYTES / 4 || count * 4 != pixels.len() as u64 {
            return Err(SceneError::InvalidImage {
                width,
                height,
                bytes: pixels.len(),
            });
        }
        for pixel in pixels.as_chunks_mut::<4>().0 {
            premultiply(pixel);
        }
        Ok(Self {
            width,
            height,
            key: content_key(width, height, &pixels),
            pixels: pixels.into(),
        })
    }
    /// Width in image pixels.
    #[must_use]
    pub const fn width(&self) -> u32 {
        self.width
    }
    /// Height in image pixels.
    #[must_use]
    pub const fn height(&self) -> u32 {
        self.height
    }
    /// The image's own size in logical pixels: one logical pixel per image pixel,
    /// which is how `Image` sizes itself by default. At a
    /// viewport scale above one the image is therefore magnified; supply an
    /// image with more pixels, drawn into the same logical rectangle, for a
    /// sharper result.
    #[must_use]
    pub fn logical_size(&self) -> crate::Size {
        crate::Size::new(self.width as f32, self.height as f32).unwrap_or_default()
    }
    /// Borrowed premultiplied sRGB-encoded RGBA8 bytes, row-major without padding.
    #[must_use]
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }
    /// A 64-bit digest of the dimensions and pixels, computed at construction.
    ///
    /// Equal images always have equal keys, so an adapter can cache an upload
    /// under this key and find it again for equal content from another
    /// allocation, scene or window. Different images can share a key, rarely, so
    /// confirm a cache hit with `==`, which compares the pixels only when the
    /// allocations differ. The value is stable within one process and not across
    /// versions; never persist it.
    #[must_use]
    pub const fn content_key(&self) -> u64 {
        self.key
    }
}
impl PartialEq for RasterImage {
    fn eq(&self, other: &Self) -> bool {
        self.width == other.width
            && self.height == other.height
            && self.key == other.key
            && (Arc::ptr_eq(&self.pixels, &other.pixels) || self.pixels == other.pixels)
    }
}
impl Eq for RasterImage {}
impl Hash for RasterImage {
    /// Hashes the [`content key`](Self::content_key), in constant time. Equal
    /// images have equal keys, so the hash agrees with `==`.
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.key.hash(state);
    }
}
impl SceneResource for RasterImage {
    fn content_key(&self) -> u64 {
        self.key
    }
}

/// Opaque index into one owned display list's coverage resources.
///
/// Resolve through [`DisplayList::mask`](crate::DisplayList::mask). Equal coverage recorded several times in
/// one scene shares one ID, whichever allocation each use came from. Never persist
/// an ID or reuse it in another scene.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct MaskId(pub(crate) usize);
impl MaskId {
    /// Position of the mask in [`DisplayList::masks`](crate::DisplayList::masks) of the scene that issued
    /// this ID, for an adapter keeping per-resource data in a parallel table.
    #[must_use]
    pub const fn index(self) -> usize {
        self.0
    }
}

/// Owned immutable row-major 8-bit mask, shared cheaply between scenes.
///
/// Each byte is linear coverage from 0 to 255 by default. A draw command's
/// [`MaskBlend`](crate::MaskBlend) determines how the filtered sample becomes alpha coverage.
/// No padding or color channels exist.
/// Construction admits at most [`MaskImage::MAX_PIXELS`] pixels, computes a content key once in time linear
/// in the pixel count, and clones share storage. Two masks are equal when their
/// dimensions and coverage are, whether or not they share an allocation, and a
/// scene stores equal masks once. This is not a callback-safe endpoint;
/// allocations and final deallocation belong outside time-critical callbacks.
#[derive(Clone, Debug)]
pub struct MaskImage {
    width: u32,
    height: u32,
    key: u64,
    pixels: Arc<[u8]>,
}
impl PartialEq for MaskImage {
    fn eq(&self, other: &Self) -> bool {
        self.width == other.width
            && self.height == other.height
            && self.key == other.key
            && (Arc::ptr_eq(&self.pixels, &other.pixels) || self.pixels == other.pixels)
    }
}
impl Eq for MaskImage {}
impl Hash for MaskImage {
    /// Hashes the content key computed at construction, in constant time.
    /// Equal masks have equal keys, so the hash agrees with `==`.
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.key.hash(state);
    }
}
impl SceneResource for MaskImage {
    fn content_key(&self) -> u64 {
        self.key
    }
}
impl MaskImage {
    /// The largest mask, in pixels (one byte each): 16 MiB. Code that builds a
    /// mask checks against this before allocating one.
    pub const MAX_PIXELS: usize = 16 * 1024 * 1024;
    /// Validates nonzero dimensions, byte count and the [`Self::MAX_PIXELS`]
    /// image limit.
    ///
    /// # Errors
    /// Returns [`SceneError::InvalidImage`], holding the dimensions and byte
    /// count, for a zero dimension, a byte count other than `width * height`,
    /// or more than [`MaskImage::MAX_PIXELS`].
    pub fn new(width: u32, height: u32, pixels: Vec<u8>) -> Result<Self, SceneError> {
        let count = u64::from(width) * u64::from(height);
        if count == 0 || count > Self::MAX_PIXELS as u64 || count != pixels.len() as u64 {
            return Err(SceneError::InvalidImage {
                width,
                height,
                bytes: pixels.len(),
            });
        }
        Ok(Self {
            width,
            height,
            key: content_key(width, height, &pixels),
            pixels: pixels.into(),
        })
    }
    /// Source width in physical raster pixels.
    #[must_use]
    pub const fn width(&self) -> u32 {
        self.width
    }
    /// Source height in physical raster pixels.
    #[must_use]
    pub const fn height(&self) -> u32 {
        self.height
    }
    /// Borrowed immutable coverage bytes, row-major without padding.
    #[must_use]
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }
    /// A 64-bit digest of the dimensions and coverage, computed at construction.
    ///
    /// Equal masks always have equal keys, so an adapter can cache an upload
    /// under this key instead of an allocation address and find it again for
    /// equal content from another allocation, scene or window. Different masks
    /// can share a key, rarely, so confirm a cache hit with `==`, which compares
    /// the pixels only when the allocations differ. The value is stable within
    /// one process and not across versions; never persist it.
    #[must_use]
    pub const fn content_key(&self) -> u64 {
        self.key
    }
}

fn premultiply(pixel: &mut [u8; 4]) {
    let alpha = pixel[3];
    if alpha == 255 {
        return;
    }
    if alpha == 0 {
        *pixel = [0; 4];
        return;
    }
    let coverage = f32::from(alpha) / 255.0;
    for channel in &mut pixel[..3] {
        *channel = srgb_encode(srgb_decode(*channel) * coverage);
    }
}

/// The linear-light value, `0..=1`, of an sRGB-encoded byte.
#[must_use]
pub fn srgb_decode(byte: u8) -> f32 {
    let encoded = f32::from(byte) / 255.0;
    if encoded <= 0.04045 {
        encoded / 12.92
    } else {
        ((encoded + 0.055) / 1.055).powf(2.4)
    }
}

/// The nearest sRGB-encoded byte of a linear-light value, clamped to `0..=1`.
#[must_use]
pub fn srgb_encode(linear: f32) -> u8 {
    let linear = linear.clamp(0.0, 1.0);
    let encoded = if linear <= 0.003_130_8 {
        linear * 12.92
    } else {
        1.055 * linear.powf(1.0 / 2.4) - 0.055
    };
    (encoded * 255.0).round().clamp(0.0, 255.0) as u8
}

#[cfg(test)]
mod tests;
