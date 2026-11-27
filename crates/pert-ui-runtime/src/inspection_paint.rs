//! Owned inspection records for component-local shape paint.
use crate::{Color, GradientExtend, GradientRangePolicy, GradientSpace, Paint};

/// Resolved stop data and sampling policy of a recorded gradient. Every color
/// is straight linear RGBA. Stop order preserves coincident hard stops.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct InspectedRamp {
    /// Ordered offsets in 0..=1 and their resolved RGBA values.
    #[cfg_attr(feature = "serde", serde(deserialize_with = "checked_stops"))]
    pub stops: Vec<(f32, [f32; 4])>,
    /// Interpolation space.
    pub space: GradientSpace,
    /// Behavior outside the unit interval.
    pub extend: GradientExtend,
    /// Frame-specific numeric fallback.
    pub range_policy: GradientRangePolicy,
}
#[cfg(any(debug_assertions, feature = "serde"))]
type Stop = (f32, [f32; 4]);
#[cfg(any(debug_assertions, feature = "serde"))]
fn valid_stops(stops: &[Stop]) -> bool {
    crate::gradient::validate_stops(stops).is_ok()
        && stops.iter().all(|(_, color)| valid_color(color))
}
#[cfg(feature = "serde")]
fn checked_stops<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Stop>, D::Error> {
    let stops = <Vec<Stop> as serde::Deserialize>::deserialize(d)?;
    if valid_stops(&stops) {
        Ok(stops)
    } else {
        Err(serde::de::Error::custom("invalid inspected gradient stops"))
    }
}
/// Resolved paint as last recorded in component-local logical pixels. Apply
/// the view scale and committed border-box origin for window placement. A ramp
/// collapsed during local placement records a solid. A fallback during frame
/// replay retains its recorded gradient and policy here.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)
)]
pub enum PaintInspection {
    /// Uniform straight linear RGBA.
    Solid {
        /// Red, green, blue and alpha in 0..=1.
        #[cfg_attr(feature = "serde", serde(deserialize_with = "read_valid_color"))]
        color: [f32; 4],
    },
    /// A linear ramp starting at a point and extending along an axis.
    Linear {
        /// Local start point in logical pixels.
        #[cfg_attr(feature = "serde", serde(deserialize_with = "read_finite_pair"))]
        start: [f64; 2],
        /// Displacement to the endpoint in logical pixels.
        #[cfg_attr(feature = "serde", serde(deserialize_with = "read_valid_axis"))]
        axis: [f64; 2],
        /// Resolved ramp.
        ramp: InspectedRamp,
    },
    /// A concentric elliptical ramp.
    Radial {
        /// Local center in logical pixels.
        #[cfg_attr(feature = "serde", serde(deserialize_with = "read_finite_pair"))]
        center: [f64; 2],
        /// Positive outer radii in logical pixels.
        #[cfg_attr(feature = "serde", serde(deserialize_with = "read_valid_radii"))]
        radii: [f64; 2],
        /// Fraction of the radii where the ramp begins, in 0..1.
        #[cfg_attr(feature = "serde", serde(deserialize_with = "read_valid_inner"))]
        inner: f32,
        /// Resolved ramp.
        ramp: InspectedRamp,
    },
}
impl From<Color> for PaintInspection {
    fn from(c: Color) -> Self {
        Self::Solid {
            color: c.channels(),
        }
    }
}
impl From<&Paint> for PaintInspection {
    fn from(p: &Paint) -> Self {
        match p {
            Paint::Solid(c) => (*c).into(),
            Paint::Gradient(g) => {
                let ramp = InspectedRamp {
                    stops: g.stops().iter().map(|(t, c)| (*t, c.channels())).collect(),
                    space: g.space(),
                    extend: g.extend(),
                    range_policy: g.range_policy(),
                };
                let [x, y, dx, dy] = g.geometry();
                match g.inner() {
                    None => Self::Linear {
                        start: [x, y],
                        axis: [dx, dy],
                        ramp,
                    },
                    Some(inner) => Self::Radial {
                        center: [x, y],
                        radii: [dx, dy],
                        inner,
                        ramp,
                    },
                }
            }
        }
    }
}
impl PaintInspection {
    /// Uniform channels when this record describes a solid.
    #[must_use]
    pub fn solid_color(&self) -> Option<[f32; 4]> {
        match self {
            Self::Solid { color } => Some(*color),
            _ => None,
        }
    }
    #[cfg(debug_assertions)]
    pub(crate) fn valid(&self) -> bool {
        let ramp = match self {
            Self::Solid { color: c } => return valid_color(c),
            Self::Linear { start, axis, ramp } if finite_pair(start) && valid_axis(axis) => ramp,
            Self::Radial {
                center,
                radii,
                inner,
                ramp,
            } if finite_pair(center) && valid_radii(radii) && valid_inner(*inner) => ramp,
            _ => return false,
        };
        valid_stops(&ramp.stops)
    }
}

#[cfg(any(debug_assertions, feature = "serde"))]
fn valid_color(c: &[f32; 4]) -> bool {
    c.iter().all(|v| (0. ..=1.).contains(v))
}
#[cfg(any(debug_assertions, feature = "serde"))]
fn finite_pair(p: &[f64; 2]) -> bool {
    p.iter().all(|v| v.is_finite())
}
#[cfg(any(debug_assertions, feature = "serde"))]
fn valid_axis(p: &[f64; 2]) -> bool {
    finite_pair(p) && *p != [0.; 2]
}
#[cfg(any(debug_assertions, feature = "serde"))]
fn valid_radii(p: &[f64; 2]) -> bool {
    finite_pair(p) && p.iter().all(|v| *v > 0.)
}
#[cfg(any(debug_assertions, feature = "serde"))]
fn valid_inner(inner: f32) -> bool {
    (0. ..1.).contains(&inner)
}

#[cfg(feature = "serde")]
macro_rules! checked_field {
    ($name:ident,$ty:ty,$check:expr,$message:literal) => {
        pub(super) fn $name<'de, D: serde::Deserializer<'de>>(d: D) -> Result<$ty, D::Error> {
            let value = <$ty as serde::Deserialize>::deserialize(d)?;
            if ($check)(&value) {
                Ok(value)
            } else {
                Err(serde::de::Error::custom($message))
            }
        }
    };
}
#[cfg(feature = "serde")]
mod checked {
    use super::*;
    checked_field!(
        read_valid_color,
        [f32; 4],
        valid_color,
        "invalid linear RGBA"
    );
    checked_field!(
        read_finite_pair,
        [f64; 2],
        finite_pair,
        "invalid gradient origin"
    );
    checked_field!(
        read_valid_axis,
        [f64; 2],
        valid_axis,
        "invalid linear gradient axis"
    );
    checked_field!(
        read_valid_radii,
        [f64; 2],
        valid_radii,
        "invalid gradient radii"
    );
    checked_field!(
        read_valid_inner,
        f32,
        |value: &f32| valid_inner(*value),
        "invalid inner fraction"
    );
}
#[cfg(feature = "serde")]
use checked::*;
