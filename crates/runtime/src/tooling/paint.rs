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
    #[cfg_attr(feature = "serde", serde(with = "wire::stops"))]
    pub stops: Vec<(f32, [f32; 4])>,
    /// Interpolation space.
    pub space: GradientSpace,
    /// Behavior outside the unit interval.
    pub extend: GradientExtend,
    /// Frame-specific numeric fallback.
    pub range_policy: GradientRangePolicy,
}
#[cfg(debug_assertions)]
type Stop = (f32, [f32; 4]);
#[cfg(debug_assertions)]
fn valid_stops(stops: &[Stop]) -> bool {
    pert_ui_scene::validate_gradient_stops(stops).is_ok()
        && stops.iter().all(|(_, color)| valid_color(color))
}
/// Resolved paint as last recorded in component-local logical pixels. Apply
/// the view scale and committed border-box origin for window placement. A ramp
/// collapsed during local placement records a solid. A fallback during frame
/// replay retains its recorded gradient and policy here.
///
/// It records what a component reported, which can be a color outside 0..=1 or
/// a non-finite number; validation reports those in builds with debug
/// assertions. With the `serde` feature it implements `Serialize` and
/// `Deserialize`, and what was written reads back, as exactly as the format
/// keeps numbers: a text format names the kind in a `kind` field and spells a
/// non-finite number out, and a binary format carries the variant and the plain
/// numbers. Unknown kinds and fields are refused, and so is a number that only
/// rounding would bring into the range of a color or a fraction.
#[derive(Clone, Debug, PartialEq)]
pub enum PaintInspection {
    /// Uniform straight linear RGBA.
    Solid {
        /// Red, green, blue and alpha in 0..=1.
        color: [f32; 4],
    },
    /// A linear ramp starting at a point and extending along an axis.
    Linear {
        /// Local start point in logical pixels.
        start: [f64; 2],
        /// Displacement to the endpoint in logical pixels.
        axis: [f64; 2],
        /// Resolved ramp.
        ramp: InspectedRamp,
    },
    /// A concentric elliptical ramp.
    Radial {
        /// Local center in logical pixels.
        center: [f64; 2],
        /// Positive outer radii in logical pixels.
        radii: [f64; 2],
        /// Fraction of the radii where the ramp begins, in 0..1.
        inner: f32,
        /// Resolved ramp.
        ramp: InspectedRamp,
    },
    /// An angular sweep ramp measured clockwise from `+x` in y-down coordinates.
    Sweep {
        /// Local center in logical pixels.
        center: [f64; 2],
        /// Starting angle in degrees, normalized to `[0.0, 360.0)`.
        start_degrees: f32,
        /// Positive clockwise angular span in degrees, in `(0.0, 360.0]`.
        sweep_degrees: f32,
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
                match g.geometry() {
                    crate::GradientGeometry::Linear { start, axis } => {
                        Self::Linear { start, axis, ramp }
                    }
                    crate::GradientGeometry::Radial {
                        center,
                        radii,
                        inner,
                    } => Self::Radial {
                        center,
                        radii,
                        inner,
                        ramp,
                    },
                    crate::GradientGeometry::Sweep {
                        center,
                        start_degrees,
                        sweep_degrees,
                    } => Self::Sweep {
                        center,
                        start_degrees,
                        sweep_degrees,
                        ramp,
                    },
                    _ => Self::Solid { color: [0.0; 4] },
                }
            }
            _ => Self::Solid { color: [0.0; 4] },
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
            Self::Sweep {
                center,
                start_degrees,
                sweep_degrees,
                ramp,
            } if finite_pair(center)
                && valid_start_angle(*start_degrees)
                && (*sweep_degrees > 0.0 && *sweep_degrees <= 360.0) =>
            {
                ramp
            }
            _ => return false,
        };
        valid_stops(&ramp.stops)
    }
}

#[cfg(debug_assertions)]
fn valid_color(c: &[f32; 4]) -> bool {
    c.iter().all(|v| (0. ..=1.).contains(v))
}
#[cfg(debug_assertions)]
fn finite_pair(p: &[f64; 2]) -> bool {
    p.iter().all(|v| v.is_finite())
}
#[cfg(debug_assertions)]
fn valid_axis(p: &[f64; 2]) -> bool {
    finite_pair(p) && *p != [0.; 2]
}
#[cfg(debug_assertions)]
fn valid_radii(p: &[f64; 2]) -> bool {
    finite_pair(p) && p.iter().all(|v| *v > 0.)
}
#[cfg(debug_assertions)]
fn valid_inner(inner: f32) -> bool {
    (0. ..1.).contains(&inner)
}
#[cfg(debug_assertions)]
fn valid_start_angle(degrees: f32) -> bool {
    (0.0..360.0).contains(&degrees) && degrees.to_bits() != (-0.0f32).to_bits()
}

/// The encodings of the records. A kind beside the fields needs a format that
/// describes itself, so a binary one carries an ordinary enum instead.
#[cfg(feature = "serde")]
mod wire {
    use super::{InspectedRamp, PaintInspection};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    macro_rules! codec {
        ($name:ident, $(#[$format:meta])*) => {
            #[derive(Deserialize, Serialize)]
            #[serde(remote = "PaintInspection", rename_all = "snake_case", deny_unknown_fields)]
            $(#[$format])*
            enum $name {
                Solid {
                    #[serde(with = "color")]
                    color: [f32; 4],
                },
                Linear {
                    #[serde(with = "crate::serde_float")]
                    start: [f64; 2],
                    #[serde(with = "crate::serde_float")]
                    axis: [f64; 2],
                    ramp: InspectedRamp,
                },
                Radial {
                    #[serde(with = "crate::serde_float")]
                    center: [f64; 2],
                    #[serde(with = "crate::serde_float")]
                    radii: [f64; 2],
                    #[serde(with = "half_open_unit")]
                    inner: f32,
                    ramp: InspectedRamp,
                },
                Sweep {
                    #[serde(with = "crate::serde_float")]
                    center: [f64; 2],
                    #[serde(with = "start_angle")]
                    start_degrees: f32,
                    #[serde(with = "sweep_span")]
                    sweep_degrees: f32,
                    ramp: InspectedRamp,
                },
            }
        };
    }
    codec!(Text, #[serde(tag = "kind")]);
    codec!(Binary,);

    impl Serialize for PaintInspection {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            if serializer.is_human_readable() {
                Text::serialize(self, serializer)
            } else {
                Binary::serialize(self, serializer)
            }
        }
    }
    impl<'de> Deserialize<'de> for PaintInspection {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            if deserializer.is_human_readable() {
                Text::deserialize(deserializer)
            } else {
                Binary::deserialize(deserializer)
            }
        }
    }

    /// A field format for an `f32` that is valid in one range, which rounding
    /// must not move it into or out of.
    macro_rules! within {
        ($name:ident, |$value:ident| $valid:expr) => {
            mod $name {
                pub(super) use crate::serde_float::serialize;

                pub(super) fn deserialize<'de, D: serde::Deserializer<'de>>(
                    deserializer: D,
                ) -> Result<f32, D::Error> {
                    crate::serde_float::narrow(deserializer, |$value| $valid)
                }
            }
        };
    }
    within!(unit, |value| (0. ..=1.).contains(&value));
    within!(half_open_unit, |value| (0. ..1.).contains(&value));
    within!(start_angle, |value| (0.0..360.0).contains(&value));
    within!(sweep_span, |value| value > 0.0 && value <= 360.0);

    mod color {
        use super::*;
        type Channels = [f32; 4];
        #[derive(Deserialize, Serialize)]
        struct Channel(#[serde(with = "unit")] f32);

        pub(super) fn serialize<S: Serializer>(
            value: &Channels,
            serializer: S,
        ) -> Result<S::Ok, S::Error> {
            value.map(Channel).serialize(serializer)
        }
        pub(super) fn deserialize<'de, D: Deserializer<'de>>(
            deserializer: D,
        ) -> Result<Channels, D::Error> {
            Ok(<[Channel; 4]>::deserialize(deserializer)?.map(|channel| channel.0))
        }
    }

    pub(crate) mod stops {
        use super::*;
        type Stop = (f32, [f32; 4]);
        #[derive(Deserialize, Serialize)]
        struct Record(
            #[serde(with = "unit")] f32,
            #[serde(with = "color")] [f32; 4],
        );

        pub(in super::super) fn serialize<S: Serializer>(
            value: &[Stop],
            serializer: S,
        ) -> Result<S::Ok, S::Error> {
            serializer.collect_seq(value.iter().map(|&(at, color)| Record(at, color)))
        }
        pub(in super::super) fn deserialize<'de, D: Deserializer<'de>>(
            deserializer: D,
        ) -> Result<Vec<Stop>, D::Error> {
            let records = Vec::<Record>::deserialize(deserializer)?;
            Ok(records.into_iter().map(|stop| (stop.0, stop.1)).collect())
        }
    }
}
