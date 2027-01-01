//! Which side of its anchor tooltip help takes.

use crate::{Point, Rect, RuntimeError, Size, layout::rect};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
};

/// The compass direction of help from its anchor.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct HelpSide {
    /// -1 west, 0 centered, 1 east. Never 0 together with `down`.
    across: i8,
    /// -1 north, 0 centered, 1 south.
    down: i8,
}
impl HelpSide {
    const fn new(across: i8, down: i8) -> Self {
        Self { across, down }
    }
    pub(crate) const NORTH: Self = Self::new(0, -1);
    pub(crate) const SOUTH: Self = Self::new(0, 1);
    pub(crate) const EAST: Self = Self::new(1, 0);
    pub(crate) const WEST: Self = Self::new(-1, 0);
    pub(crate) const NORTH_EAST: Self = Self::new(1, -1);
    pub(crate) const NORTH_WEST: Self = Self::new(-1, -1);
    pub(crate) const SOUTH_EAST: Self = Self::new(1, 1);
    pub(crate) const SOUTH_WEST: Self = Self::new(-1, 1);
    /// Fallbacks after the preferred side and its opposite.
    const ORDER: [Self; 8] = [
        Self::NORTH,
        Self::SOUTH,
        Self::EAST,
        Self::WEST,
        Self::NORTH_EAST,
        Self::NORTH_WEST,
        Self::SOUTH_EAST,
        Self::SOUTH_WEST,
    ];
    fn opposite(self) -> Self {
        Self::new(-self.across, -self.down)
    }
    /// Room for an outer shadow on the chosen side, up to the anchor.
    /// A diagonal can use the entire horizontal strip above or below it.
    pub(in crate::runtime) fn shadow_clip(
        self,
        anchor: Rect,
        window: Rect,
    ) -> Result<Rect, RuntimeError> {
        let [x, y, w, h] = anchor.values();
        let [_, _, width, height] = window.values();
        let bottom = (y + h).clamp(0.0, height);
        let right = (x + w).clamp(0.0, width);
        match (self.down, self.across) {
            (-1, _) => rect(0.0, 0.0, width, y.clamp(0.0, height)),
            (1, _) => rect(0.0, bottom, width, height - bottom),
            (_, 1) => rect(right, 0.0, width - right, height),
            _ => rect(0.0, 0.0, x.clamp(0.0, width), height),
        }
    }
    /// The side the pointer prefers: thirds of the anchor on each axis, with
    /// the middle and a pointer outside the anchor preferring north.
    pub(crate) fn preferred(anchor: Rect, pointer: Option<Point>) -> Self {
        let Some(pointer) = pointer.filter(|point| anchor.contains(*point)) else {
            return Self::NORTH;
        };
        let [x, y, w, h] = anchor.values();
        let third = |at: f32, start: f32, extent: f32| -> i8 {
            if at < start + extent / 3.0 {
                -1
            } else if at > start + extent * 2.0 / 3.0 {
                1
            } else {
                0
            }
        };
        let side = Self {
            across: third(pointer.x(), x, w),
            down: third(pointer.y(), y, h),
        };
        if side.across == 0 && side.down == 0 {
            Self::NORTH
        } else {
            side
        }
    }
    /// Where help's top left corner goes on this side, slid along a cardinal
    /// side into the window, or `None` when the help does not fit whole.
    fn fit(self, anchor: Rect, size: Size, window: Size, gap: f32) -> Option<[f32; 2]> {
        let [ax, ay, aw, ah] = anchor.values();
        let (w, h) = (size.width(), size.height());
        let along = |start: f32, extent: f32, own: f32, limit: f32| {
            (start + (extent - own) / 2.0).clamp(0.0, (limit - own).max(0.0))
        };
        let x = match self.across {
            -1 => ax - gap - w,
            1 => ax + aw + gap,
            _ => along(ax, aw, w, window.width()),
        };
        let y = match self.down {
            -1 => ay - gap - h,
            1 => ay + ah + gap,
            _ => along(ay, ah, h, window.height()),
        };
        let inside = x >= 0.0 && y >= 0.0 && x + w <= window.width() && y + h <= window.height();
        inside.then_some([x, y])
    }
}

/// Places help of `size` beside `anchor` in a window of `window`, `gap` away
/// and never over the anchor, as the tooltip help contract describes: the
/// preferred side, its opposite, then the fixed order; with no side fitting
/// whole, north or south with more room, slid into the window and cut at its
/// edge. Returns the rectangle and the side taken.
pub(crate) fn place_help(
    anchor: Rect,
    size: Size,
    window: Size,
    gap: f32,
    preferred: HelpSide,
) -> Result<(Rect, HelpSide), RuntimeError> {
    let sides = [preferred, preferred.opposite()]
        .into_iter()
        .chain(HelpSide::ORDER);
    for side in sides {
        if let Some([x, y]) = side.fit(anchor, size, window, gap) {
            return Ok((rect(x, y, size.width(), size.height())?, side));
        }
    }
    let [ax, ay, aw, ah] = anchor.values();
    let above = (ay - gap).max(0.0);
    let below = (window.height() - (ay + ah + gap)).max(0.0);
    let width = size.width().min(window.width());
    let x = (ax + (aw - width) / 2.0).clamp(0.0, (window.width() - width).max(0.0));
    Ok(if above >= below {
        let height = size.height().min(above);
        (rect(x, above - height, width, height)?, HelpSide::NORTH)
    } else {
        (
            rect(x, ay + ah + gap, width, size.height().min(below))?,
            HelpSide::SOUTH,
        )
    })
}

/// A side chosen in the layout pass that is running, for an anchor at `bounds`.
pub(in crate::runtime) struct ChosenSide {
    pub(in crate::runtime) help: u64,
    pub(in crate::runtime) owner: u64,
    pub(in crate::runtime) bounds: Rect,
    pub(in crate::runtime) side: HelpSide,
}

/// The sides that a window's shown help took, by the root of the help.
#[derive(Default)]
pub(in crate::runtime) struct HelpSides {
    /// Kept while the help is shown, so that it does not jump.
    taken: RefCell<BTreeMap<u64, HelpSide>>,
    /// The choices of the layout pass that is running, checked against the
    /// geometry it commits.
    chosen: RefCell<Vec<ChosenSide>>,
    /// Help whose check failed. It chooses again once, without another check.
    rechosen: RefCell<BTreeSet<u64>>,
}
impl HelpSides {
    /// Forgets the choices of a pass that failed before its check.
    pub(in crate::runtime) fn start_layout(&self) {
        self.chosen.borrow_mut().clear();
    }
    /// The side `help` prefers: the one it took, else what `choose` answers.
    pub(in crate::runtime) fn preferred(
        &self,
        help: u64,
        choose: impl FnOnce() -> ChosenSide,
    ) -> HelpSide {
        if let Some(side) = self.taken.borrow().get(&help) {
            return *side;
        }
        let chosen = choose();
        let side = chosen.side;
        if !self.rechosen.borrow_mut().remove(&help) {
            self.chosen.borrow_mut().push(chosen);
        }
        side
    }
    pub(in crate::runtime) fn take(&self, help: u64, side: HelpSide) {
        self.taken.borrow_mut().insert(help, side);
    }
    pub(in crate::runtime) fn unchecked(&self) -> Vec<ChosenSide> {
        self.chosen.take()
    }
    pub(in crate::runtime) fn choose_again(&self, help: u64) {
        self.taken.borrow_mut().remove(&help);
        self.rechosen.borrow_mut().insert(help);
    }
    pub(in crate::runtime) fn forget(&self, help: u64) {
        self.taken.borrow_mut().remove(&help);
        self.rechosen.borrow_mut().remove(&help);
    }
    /// Forgets the sides of other help than `keep` admits.
    pub(in crate::runtime) fn retain(&self, keep: impl Fn(u64) -> bool) {
        self.taken.borrow_mut().retain(|help, _| keep(*help));
        self.rechosen.borrow_mut().retain(|help| keep(*help));
    }
}
