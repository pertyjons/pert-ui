//! What the checks know of one component, and when it changed.

use crate::{
    BorderInspection, BoxModelInspection, Orientation, OverlapPolicy, PaintInspection,
    ShortcutBinding, ValidationHints, tooling::validation::CollectionExtent,
};

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct NodeData {
    /// A virtualized collection's extent, for `UnboundedCollection`.
    pub(crate) collection: Option<CollectionExtent>,
    /// The width and height the component was last measured at, by the parent
    /// that laid it out, in window pixels; for `ExceedsFixedWidth` and
    /// `ExceedsFixedHeight`.
    pub(crate) measured: Option<[f64; 2]>,
    /// The fixed slot its parent placed it into with
    /// `ArrangeContext::place_fixed_slot`: the fixed axis's extent, in window
    /// pixels; for `ExceedsFixedHeight` and `ExceedsFixedWidth`.
    pub(crate) slot: Option<(Orientation, f64)>,
    pub(crate) window: u64,
    pub(crate) parent: Option<u64>,
    pub(crate) key: String,
    pub(crate) visible: bool,
    pub(crate) focused: bool,
    pub(crate) has_semantics: bool,
    pub(crate) box_model: BoxModelInspection,
    pub(crate) hints: ValidationHints,
}
impl NodeData {
    /// Withholds the geometry of a layout that is not current. Whether there
    /// was any.
    pub(super) fn forget_geometry(&mut self) -> bool {
        set(&mut self.box_model.border_box, None)
            | set(&mut self.hints.clip, None)
            | set(&mut self.measured, None)
    }
}

/// Stores `value` and answers whether it changed anything.
pub(super) fn set<T: Same>(slot: &mut T, value: T) -> bool {
    let changed = !slot.same(&value);
    if changed {
        *slot = value;
    }
    changed
}

/// Equality that compares numbers bit by bit, so that a persistent NaN does not
/// force a validation pass on every live tick. The numeric checks still reject
/// it.
pub(super) trait Same {
    fn same(&self, other: &Self) -> bool;
}
impl Same for f32 {
    fn same(&self, other: &Self) -> bool {
        self.to_bits() == other.to_bits()
    }
}
impl Same for f64 {
    fn same(&self, other: &Self) -> bool {
        self.to_bits() == other.to_bits()
    }
}
impl<T: Same, const N: usize> Same for [T; N] {
    fn same(&self, other: &Self) -> bool {
        self.iter().zip(other).all(|(a, b)| a.same(b))
    }
}
impl<T: Same> Same for Option<T> {
    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Some(a), Some(b)) => a.same(b),
            (None, None) => true,
            _ => false,
        }
    }
}
impl<A: Same, B: Same> Same for (A, B) {
    fn same(&self, other: &Self) -> bool {
        self.0.same(&other.0) && self.1.same(&other.1)
    }
}
macro_rules! equal {
    ($($type:ty),* $(,)?) => {
        $(impl Same for $type {
            fn same(&self, other: &Self) -> bool {
                self == other
            }
        })*
    };
}
equal!(
    bool,
    u64,
    usize,
    String,
    Orientation,
    OverlapPolicy,
    Vec<ShortcutBinding>
);

/// Takes both values apart, so that a new field cannot be left out.
macro_rules! fieldwise {
    ($($type:ident { $($field:ident),* $(,)? })*) => {
        $(impl Same for $type {
            fn same(&self, other: &Self) -> bool {
                let Self { $($field),* } = self;
                $($field.same(&other.$field))&&*
            }
        })*
    };
}
fieldwise! {
    NodeData {
        collection, measured, slot, window, parent, key, visible, focused, has_semantics,
        box_model, hints,
    }
    CollectionExtent { rows, content, allocated, horizontal }
    BoxModelInspection { border_box, margin, padding, foreground, background, border, opacity }
    BorderInspection { width, paint }
    ValidationHints { overlap, clip, interactive, shortcuts, fixed_height }
}
/// The checks only ask whether a paint is valid.
impl Same for PaintInspection {
    fn same(&self, other: &Self) -> bool {
        self == other || (!self.valid() && !other.valid())
    }
}
