/// A finite, dimensionless control position in the inclusive range `0.0..=1.0`.
///
/// This is a position, not a value in application units such as distance or angle.
/// Conversion rejects invalid input instead of clamping it. Negative zero is
/// accepted and stored as positive zero. There is no implicit default position.
///
/// Values are owned, immutable, `Copy`, `Send` and `Sync`. Construction and reads
/// do not allocate or interact with UI state or a scheduler.
///
/// ```
/// # use pert_ui_core as pert_ui;
/// use pert_ui::{NormalizedValue, NormalizedValueError};
///
/// let midpoint = NormalizedValue::try_from(0.5)?;
/// assert!(midpoint > NormalizedValue::MIN);
/// assert!(midpoint < NormalizedValue::MAX);
/// # Ok::<(), NormalizedValueError>(())
/// ```
///
/// # Ordering and hashing
///
/// Because a position is always finite and never negative zero, its equality
/// and order are total: it implements `Eq`, `Ord` and `Hash`, so positions can
/// be sorted, deduplicated and used as map keys directly. The order is the
/// numeric order of [`Self::get`], and two positions are equal exactly when
/// their `f32` values are.
///
/// ```
/// # use pert_ui_core as pert_ui;
/// use pert_ui::{NormalizedValue, NormalizedValueError};
///
/// let mut positions = [0.75, 0.25, 1.0, 0.25]
///     .into_iter()
///     .map(NormalizedValue::try_from)
///     .collect::<Result<Vec<_>, _>>()?;
/// positions.sort();
/// positions.dedup();
/// let raw: Vec<f32> = positions.iter().map(|value| value.get()).collect();
/// assert_eq!(raw, [0.25, 0.75, 1.0]);
/// # Ok::<(), NormalizedValueError>(())
/// ```
///
/// # Serialization
///
/// With the `serde` feature a position is its `f32`, validated exactly as
/// `NormalizedValue::try_from` does when read.
#[derive(Clone, Copy, Debug, PartialEq)]
#[must_use]
pub struct NormalizedValue(f32);

// The invariant (finite, no negative zero) makes `f32` equality reflexive.
impl Eq for NormalizedValue {}

impl PartialOrd for NormalizedValue {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for NormalizedValue {
    /// Numeric order. `f32::total_cmp` agrees with `<` and `==` here, because
    /// a position is never NaN and never negative zero.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.0.total_cmp(&other.0)
    }
}

impl std::hash::Hash for NormalizedValue {
    /// Hashes the bit pattern, which is unique per value because negative
    /// zero is stored as positive zero.
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.0.to_bits().hash(state);
    }
}

impl NormalizedValue {
    /// The minimum position, exactly `0.0`.
    pub const MIN: Self = Self(0.0);

    /// The maximum position, exactly `1.0`.
    pub const MAX: Self = Self(1.0);

    /// Returns the finite position in `0.0..=1.0`, without conversion to host units.
    #[must_use]
    pub const fn get(self) -> f32 {
        self.0
    }
}

impl TryFrom<f32> for NormalizedValue {
    type Error = NormalizedValueError;

    /// Validates a dimensionless control position without clamping.
    ///
    /// # Errors
    ///
    /// Returns [`NormalizedValueError::NonFinite`] for NaN or infinity, or
    /// [`NormalizedValueError::OutOfRange`] for finite input outside `0.0..=1.0`.
    fn try_from(value: f32) -> Result<Self, Self::Error> {
        if !value.is_finite() {
            return Err(NormalizedValueError::NonFinite);
        }
        if !(0.0..=1.0).contains(&value) {
            return Err(NormalizedValueError::OutOfRange);
        }
        Ok(Self(if value == 0.0 { 0.0 } else { value }))
    }
}

impl From<NormalizedValue> for f32 {
    /// The position, as [`NormalizedValue::get`] returns it.
    fn from(value: NormalizedValue) -> Self {
        value.0
    }
}

/// Why a floating-point input could not become a [`NormalizedValue`].
///
/// Validation checks finiteness before range. The error contains no host or
/// backend state and can be copied or sent between threads.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum NormalizedValueError {
    /// The input was NaN, positive infinity or negative infinity.
    #[error("normalized position must be finite")]
    NonFinite,
    /// The input was finite but below `0.0` or above `1.0`.
    #[error("normalized position must be within 0.0..=1.0")]
    OutOfRange,
}

#[cfg(test)]
mod tests;

// The serde representation; the public type documents it.
#[cfg(feature = "serde")]
mod serde_impls {
    use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as _};

    use super::NormalizedValue;

    impl Serialize for NormalizedValue {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            serializer.serialize_f32(self.0)
        }
    }

    impl<'de> Deserialize<'de> for NormalizedValue {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            Self::try_from(f32::deserialize(deserializer)?).map_err(D::Error::custom)
        }
    }
}
