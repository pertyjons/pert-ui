//! The logical viewport and the physical extent it is presented at.

use crate::{GeometryError, Size};

/// Logical window extent and physical pixels per logical pixel.
///
/// Default is an unavailable zero-sized viewport at scale one for headless use.
///
/// Hosts pass `Runtime::set_viewport` the *native*
/// viewport: the window's size in operating-system logical pixels and the native
/// DPI scale. [`UiZoom`](crate::UiZoom) derives the *effective* viewport that
/// layout, painting and `Painter::viewport` see, dividing the logical size by the
/// zoom factor and multiplying the scale by it. The physical extent is therefore
/// unchanged by zoom: zooming shrinks the logical space inside a window of the same
/// physical size, which is why content appears larger.
///
/// Zero width or height is a valid suspended viewport, as reported by a minimized
/// or zero-sized window, and the default before a host supplies one. Layout
/// still runs against it if the runtime is flushed, giving components empty
/// boxes that inspection reports, but presentation suspends and development
/// validation does not check that geometry (see
/// `Runtime::validation_report`).
/// A nonpositive or non-finite scale is invalid input instead.
///
/// Fractional scales are ordinary and never round logical coordinates. The full
/// rules are the [coordinate contract](https://github.com/pertyjons/pert-ui/blob/main/docs/rendering-platform.md).
///
/// A viewport built with [`Viewport::from_physical`] also carries the operating
/// system's integer physical extent, which [`Viewport::physical`] returns
/// unchanged by zoom. The logical size is the result of a division and may be
/// fractional, so `width * scale` need not reproduce that extent; a host sizes
/// its surface from [`Viewport::physical`], never from that product.
///
/// # Serialization
///
/// With the `serde` feature a viewport is `{ width, height, scale, physical }`,
/// `physical` being `null` or `{ width, height }`. Reading one validates the
/// logical size and scale as [`Viewport::new`] does and rejects a physical
/// extent that is zero on an axis where the logical size is not, or the
/// reverse, which no viewport this library builds can have.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    width: f32,
    height: f32,
    scale: f64,
    physical: Option<PhysicalExtent>,
}
impl Default for Viewport {
    fn default() -> Self {
        Self {
            width: 0.0,
            height: 0.0,
            scale: 1.0,
            physical: None,
        }
    }
}

/// Integer extent of a native window's drawable area in physical pixels, as the
/// operating system reports it.
///
/// This is the size a presentation surface is configured with. It is not drawing
/// geometry: every [`Rect`](crate::Rect), [`Point`](crate::Point) and [`Size`]
/// stays in logical pixels. Every pair of values is valid; a zero width or height
/// is what a minimized or zero-sized window reports, and suspends presentation.
///
/// With the `serde` feature it implements `Serialize` and `Deserialize`.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Deserialize, serde::Serialize),
    serde(deny_unknown_fields)
)]
pub struct PhysicalExtent {
    width: u32,
    height: u32,
}
impl PhysicalExtent {
    /// Creates an extent from the operating system's physical pixel counts.
    #[must_use]
    pub const fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }
    /// Width in physical pixels.
    #[must_use]
    pub const fn width(self) -> u32 {
        self.width
    }
    /// Height in physical pixels.
    #[must_use]
    pub const fn height(self) -> u32 {
        self.height
    }
    /// Whether either dimension is zero, so no surface can be presented.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.width == 0 || self.height == 0
    }
}
impl Viewport {
    /// Creates a logical viewport with no physical extent, for headless use and
    /// tests. Zero size suspends native presentation.
    ///
    /// A host presenting to a native surface uses [`Viewport::from_physical`]
    /// instead, so the extent its surface needs stays available.
    ///
    /// # Errors
    /// [`GeometryError::NonFinite`] for a
    /// non-finite dimension or scale,
    /// [`GeometryError::Negative`] for a negative
    /// dimension and
    /// [`GeometryError::NonPositiveScale`]
    /// for a zero or negative scale.
    pub fn new(width: f32, height: f32, scale: f64) -> Result<Self, GeometryError> {
        Size::new(width, height)?;
        Self {
            width,
            height,
            ..Self::default()
        }
        .with_scale(scale)
    }
    /// Creates the native viewport of a window from the operating system's
    /// physical extent and scale factor, and retains that extent.
    ///
    /// The logical size is the extent divided by `scale`, which is the conversion
    /// the [coordinate contract](https://github.com/pertyjons/pert-ui/blob/main/docs/rendering-platform.md)
    /// requires of a host. A zero extent is a valid suspended viewport.
    ///
    /// ```
    /// # use pert_ui_scene as pert_ui;
    /// # use pert_ui::{PhysicalExtent, Viewport};
    /// let viewport = Viewport::from_physical(PhysicalExtent::new(1001, 601), 1.5)?;
    /// assert_eq!(viewport.width(), (1001.0_f64 / 1.5) as f32);
    /// assert_eq!(viewport.physical(), Some(PhysicalExtent::new(1001, 601)));
    /// # Ok::<(), pert_ui::GeometryError>(())
    /// ```
    ///
    /// # Errors
    /// Rejects a non-finite or nonpositive scale, as [`Self::new`] does, and
    /// [`GeometryError::Empty`] when a nonzero
    /// physical dimension underflows to zero logical pixels at an extreme
    /// scale.
    pub fn from_physical(extent: PhysicalExtent, scale: f64) -> Result<Self, GeometryError> {
        let logical = Self::new(
            (f64::from(extent.width()) / scale) as f32,
            (f64::from(extent.height()) / scale) as f32,
            scale,
        )?;
        logical.with_physical(Some(extent))
    }
    /// Maximum raster density cap applied when magnifying a view above 1×.
    pub const MAX_VIEW_RASTER_SCALE: f64 = 8.0;

    /// Effective physical raster scale for a view magnified by `view_scale`
    /// under a window at `window_scale`, capped at
    /// `window_scale.max(Self::MAX_VIEW_RASTER_SCALE)` when `view_scale > 1.0`.
    #[must_use]
    pub fn raster_scale(window_scale: f64, view_scale: f32) -> f64 {
        let wanted = window_scale * f64::from(view_scale);
        if view_scale <= 1.0 {
            wanted
        } else {
            wanted.min(window_scale.max(Self::MAX_VIEW_RASTER_SCALE))
        }
    }

    /// The physical frame size is the explicit [`Self::physical`] extent when
    /// present. Otherwise the renderer and capture use the
    /// logical size times the scale, rounded to the nearest pixel. Every
    /// renderer and capture uses this one rule, so a frame and the regions
    /// cropped from it agree.
    ///
    /// ```
    /// # use pert_ui_scene as pert_ui;
    /// # use pert_ui::{PhysicalExtent, Viewport};
    /// assert_eq!(Viewport::new(100.0, 50.0, 1.5)?.frame_extent(), PhysicalExtent::new(150, 75));
    /// let native = Viewport::from_physical(PhysicalExtent::new(1001, 601), 1.5)?;
    /// assert_eq!(native.frame_extent(), PhysicalExtent::new(1001, 601));
    /// # Ok::<(), pert_ui::GeometryError>(())
    /// ```
    #[must_use]
    pub fn frame_extent(self) -> PhysicalExtent {
        self.physical.unwrap_or_else(|| {
            PhysicalExtent::new(
                (f64::from(self.width) * self.scale).round() as u32,
                (f64::from(self.height) * self.scale).round() as u32,
            )
        })
    }
    /// Returns a copy of this viewport using `scale` for rasterization while
    /// preserving its logical size and any explicit physical extent.
    ///
    /// # Errors
    /// Returns [`GeometryError::NonFinite`] for a non-finite scale and
    /// [`GeometryError::NonPositiveScale`] for a zero or negative scale.
    pub const fn with_scale(mut self, scale: f64) -> Result<Self, GeometryError> {
        if !scale.is_finite() {
            return Err(GeometryError::NonFinite);
        }
        if scale <= 0.0 {
            return Err(GeometryError::NonPositiveScale);
        }
        self.scale = scale;
        Ok(self)
    }
    /// Attaches a host-supplied physical extent or clears it with `None`.
    /// A positive dimension can differ from the rounded logical size times
    /// scale, for example when rendering at a different density.
    ///
    /// ```
    /// # use pert_ui_scene as pert_ui;
    /// use pert_ui::{PhysicalExtent, Viewport};
    /// let size = PhysicalExtent::new(1200, 800);
    /// let native = Viewport::from_physical(size, 2.0)?;
    /// let preview = native.with_scale(1.0)?.with_physical(None)?;
    /// assert_eq!(preview.frame_extent(), PhysicalExtent::new(600, 400));
    /// # Ok::<(), pert_ui::GeometryError>(())
    /// ```
    ///
    /// # Errors
    /// Returns [`GeometryError::Empty`] if either axis is zero in only one
    /// of the physical and logical sizes.
    pub const fn with_physical(
        mut self,
        physical: Option<PhysicalExtent>,
    ) -> Result<Self, GeometryError> {
        if let Some(extent) = physical
            && ((extent.width() == 0) != (self.width == 0.0)
                || (extent.height() == 0) != (self.height == 0.0))
        {
            return Err(GeometryError::Empty);
        }
        self.physical = physical;
        Ok(self)
    }
    /// The explicit extent from [`Self::from_physical`] or [`Self::with_physical`],
    /// or `None` if absent or cleared. [`UiZoom`](crate::UiZoom) preserves it.
    /// Use [`Self::frame_extent`] when a logical viewport needs a pixel size.
    #[must_use]
    pub const fn physical(self) -> Option<PhysicalExtent> {
        self.physical
    }
    /// Logical width in pixels.
    #[must_use]
    pub const fn width(self) -> f32 {
        self.width
    }
    /// Logical height in pixels.
    #[must_use]
    pub const fn height(self) -> f32 {
        self.height
    }
    /// Physical pixels per logical pixel, including native DPI scaling.
    #[must_use]
    pub const fn scale(self) -> f64 {
        self.scale
    }
    /// Converts an operating-system position in physical pixels into this
    /// viewport's logical coordinates, for a custom host translating native input.
    ///
    /// Use the viewport from `Runtime::viewport`, which
    /// is the effective one. Dividing by the operating system's own scale factor
    /// instead yields positions that are correct only while the user's zoom is
    /// 100%, because zoom multiplies the scale.
    ///
    /// # Errors
    /// [`GeometryError::NonFinite`] for
    /// non-finite input.
    pub fn to_logical(self, x: f64, y: f64) -> Result<crate::Point, GeometryError> {
        crate::Point::new((x / self.scale) as f32, (y / self.scale) as f32)
    }
}

// The serde representation of a viewport; the type documents it.
#[cfg(feature = "serde")]
mod serde_impls {
    use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as _};

    use super::{PhysicalExtent, Viewport};

    #[derive(Deserialize, Serialize)]
    #[serde(deny_unknown_fields)]
    struct Repr {
        width: f32,
        height: f32,
        scale: f64,
        physical: Option<PhysicalExtent>,
    }

    impl Serialize for Viewport {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            Repr {
                width: self.width,
                height: self.height,
                scale: self.scale,
                physical: self.physical,
            }
            .serialize(serializer)
        }
    }

    impl<'de> Deserialize<'de> for Viewport {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            let repr = Repr::deserialize(deserializer)?;
            let viewport =
                Self::new(repr.width, repr.height, repr.scale).map_err(D::Error::custom)?;
            viewport
                .with_physical(repr.physical)
                .map_err(|_| D::Error::custom("physical extent disagrees with the logical size"))
        }
    }
}

#[cfg(test)]
mod tests;
