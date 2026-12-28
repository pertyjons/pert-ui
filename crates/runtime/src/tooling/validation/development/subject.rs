//! One component as the checks see it.

use super::{NodeData, Validator};
use crate::{ValidationCode, ValidationIssue};
use std::{collections::BTreeMap, fmt};

/// How much two peers must share before it counts as an overlap, in logical
/// pixels.
///
/// Neighbours that tile a row or a column touch at a shared edge, and the two
/// sides of that edge are computed from different sums. When the coordinate has
/// no exact `f32` representation — a row at y = 208.8 under a fractional display
/// scale, say — one side can land a single step above the other, and the
/// rectangles then intersect by around 1.5e-5 logical pixels. That is not a
/// layout error, so the check ignores anything that cannot become a pixel: this
/// tolerance is roughly a thousand times the `f32` spacing at those coordinates
/// and at most an eighth of a physical pixel at the highest scale we support.
pub(super) const OVERLAP_TOLERANCE: f64 = 1.0 / 32.0;

/// How far a child may leave its parent before it is reported, in logical
/// pixels. The reasoning is the one for [`OVERLAP_TOLERANCE`]: sums of
/// fractional coordinates differ by amounts that can never become a pixel.
pub(super) const GEOMETRY_TOLERANCE: f64 = OVERLAP_TOLERANCE;

/// A well-formed rectangle, in `f64` so that sums of its values are exact
/// enough to compare.
#[derive(Clone, Copy)]
pub(super) struct Rect {
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) w: f64,
    pub(super) h: f64,
}
impl Rect {
    /// Refuses values that are not finite and negative extents.
    pub(super) fn new(value: [f32; 4]) -> Option<Self> {
        let [x, y, w, h] = value.map(f64::from);
        let valid = value.iter().all(|v| v.is_finite()) && w >= 0.0 && h >= 0.0;
        valid.then_some(Self { x, y, w, h })
    }
    pub(super) fn right(self) -> f64 {
        self.x + self.w
    }
    pub(super) fn bottom(self) -> f64 {
        self.y + self.h
    }
    pub(super) fn has_area(self) -> bool {
        self.w > 0.0 && self.h > 0.0
    }
    /// The shared part, when it has area.
    pub(super) fn intersect(self, other: Self) -> Option<Self> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let w = self.right().min(other.right()) - x;
        let h = self.bottom().min(other.bottom()) - y;
        Some(Self { x, y, w, h }).filter(|shared| shared.has_area())
    }
    pub(super) fn array(self) -> [f32; 4] {
        [self.x, self.y, self.w, self.h].map(|value| value as f32)
    }
}

/// One component. Its geometry is withheld while its window is not measured.
pub(super) struct Subject<'a> {
    pub(super) id: u64,
    pub(super) node: &'a NodeData,
    /// The border box and the clip as layout reported them.
    pub(super) border_box: Option<[f32; 4]>,
    pub(super) clip: Option<[f32; 4]>,
    /// The border box, when it is well formed.
    pub(super) bounds: Option<Rect>,
    /// The part of it a visible component shows inside its clip.
    pub(super) shown: Option<Rect>,
}
impl<'a> Subject<'a> {
    pub(super) fn new(id: u64, node: &'a NodeData, measured: bool) -> Self {
        let border_box = node.box_model.border_box.filter(|_| measured);
        let clip = node.hints.clip.filter(|_| measured);
        let bounds = border_box.and_then(Rect::new);
        let area = bounds.filter(|rect| node.visible && rect.has_area());
        let shown = area.and_then(|rect| match clip {
            Some(clip) => rect.intersect(Rect::new(clip)?),
            None => Some(rect),
        });
        Self {
            id,
            node,
            border_box,
            clip,
            bounds,
            shown,
        }
    }
    /// The content box inside the clip, where valid padding leaves it area.
    pub(super) fn shown_content(&self) -> Option<Rect> {
        let [top, right, bottom, left] = self.node.box_model.padding?.map(f64::from);
        let valid = [top, right, bottom, left]
            .iter()
            .all(|side| side.is_finite() && *side >= 0.0);
        let outer = self.bounds.filter(|_| valid)?;
        let inner = Rect {
            x: outer.x + left,
            y: outer.y + top,
            w: outer.w - left - right,
            h: outer.h - top - bottom,
        };
        inner.has_area().then_some(inner)?.intersect(self.shown?)
    }
    pub(super) fn issue(
        &self,
        code: ValidationCode,
        message: impl fmt::Display,
    ) -> ValidationIssue {
        ValidationIssue {
            code,
            components: vec![self.id],
            message: format!("Component {self}: {message}"),
        }
    }
}
/// The key and the incarnation, as messages name a component.
impl fmt::Display for Subject<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?} (#{})", self.node.key, self.id)
    }
}

/// Every component by incarnation.
pub(super) struct Subjects<'a>(pub(super) BTreeMap<u64, Subject<'a>>);
impl<'a> Subjects<'a> {
    /// Judges the geometry of components in the windows `measured` admits.
    pub(super) fn new(nodes: &'a BTreeMap<u64, NodeData>, measured: impl Fn(u64) -> bool) -> Self {
        let subjects = nodes.iter().map(|(&id, node)| {
            let subject = Subject::new(id, node, measured(node.window));
            (id, subject)
        });
        Self(subjects.collect())
    }
    pub(super) fn parent(&self, subject: &Subject<'_>) -> Option<&Subject<'a>> {
        self.0.get(&subject.node.parent?)
    }
}
impl Validator {
    pub(super) fn subjects(&self) -> Subjects<'_> {
        Subjects::new(&self.nodes, |window| self.measured.contains(&window))
    }
}
