//! Optional-feature contracts: native startup/errors/close, image decoding,
//! SVG rasterization, serde round-trips and CPU shape joins.
//!
//! Keeping feature-gated tests in their own binary lets feature-matrix checks
//! compile all targets with Clippy and run only this binary plus `--lib`,
//! instead of repeating the thousands of feature-independent tests for every
//! feature combination.

#[path = "../support/mod.rs"]
mod support;

#[cfg(feature = "native")]
mod app_error_conversions;
#[cfg(feature = "serde")]
mod binary_codec;
#[cfg(any(feature = "png", feature = "serde"))]
mod capture_features;
#[cfg(feature = "images")]
mod image_decoding;
#[cfg(feature = "png")]
mod images_bomb;
#[cfg(all(
    feature = "cpu",
    feature = "png",
    target_os = "linux",
    target_arch = "x86_64"
))]
mod layout_reference;
#[cfg(feature = "serde")]
mod serialization;
#[cfg(feature = "cpu")]
mod shape_joins;
#[cfg(feature = "svg")]
mod svg;
#[cfg(feature = "system-fonts")]
mod system_fonts;
#[cfg(feature = "native")]
mod window_close;
