//! Sparse measured deviations from an estimated line height. A split
//! shifts all later indices lazily, including on mid-document insertions.
type Link = Option<Box<Node>>;

#[derive(Default)]
pub(super) struct Heights {
    root: Link,
    serial: u64,
    pub(super) estimate: f64,
}

struct Node {
    index: usize,
    shift: isize,
    priority: u64,
    delta: f64,
    sum: f64,
    left: Link,
    right: Link,
}
fn sum(n: &Link) -> f64 {
    n.as_ref().map_or(0., |n| n.sum)
}
fn shift(n: &mut Link, by: isize) {
    if let Some(n) = n {
        n.index = n.index.wrapping_add_signed(by);
        n.shift += by
    }
}
impl Node {
    fn push(&mut self) {
        shift(&mut self.left, self.shift);
        shift(&mut self.right, self.shift);
        self.shift = 0;
    }
    fn finish(mut self: Box<Self>) -> Box<Self> {
        self.sum = self.delta + sum(&self.left) + sum(&self.right);
        self
    }
}
fn split(n: Link, index: usize) -> (Link, Link) {
    let Some(mut n) = n else { return (None, None) };
    n.push();
    if n.index < index {
        let (a, b) = split(n.right.take(), index);
        n.right = a;
        (Some(n.finish()), b)
    } else {
        let (a, b) = split(n.left.take(), index);
        n.left = b;
        (a, Some(n.finish()))
    }
}
fn join(a: Link, b: Link) -> Link {
    match (a, b) {
        (None, n) | (n, None) => n,
        (Some(mut a), Some(mut b)) => {
            if a.priority > b.priority {
                a.push();
                a.right = join(a.right.take(), Some(b));
                Some(a.finish())
            } else {
                b.push();
                b.left = join(Some(a), b.left.take());
                Some(b.finish())
            }
        }
    }
}
impl Heights {
    pub(super) fn splice(&mut self, first: usize, old: usize, new: usize) {
        let (a, b) = split(self.root.take(), first);
        let (_, mut b) = split(b, first + old);
        shift(&mut b, new as isize - old as isize);
        self.root = join(a, b)
    }
    pub(super) fn set(&mut self, index: usize, height: f64) {
        let delta = height - self.estimate;
        self.splice(index, 1, 1);
        if delta == 0. {
            return;
        }
        let (left, right) = split(self.root.take(), index);
        // Deterministic SplitMix64 priorities, independent of display order.
        self.serial = self.serial.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.serial;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        let n = Node {
            priority: z ^ (z >> 31),
            index,
            delta,
            sum: delta,
            left: None,
            right: None,
            shift: 0,
        };
        self.root = join(join(left, Some(Box::new(n))), right)
    }
    pub(super) fn top(&self, index: usize) -> f64 {
        let mut total = self.estimate * index as f64;
        let mut offset = 0;
        let mut node = &self.root;
        while let Some(n) = node {
            if n.index.wrapping_add_signed(offset) < index {
                total += sum(&n.left) + n.delta;
                node = &n.right;
            } else {
                node = &n.left
            }
            offset += n.shift;
        }
        total
    }
    pub(super) fn at(&self, y: f64, count: usize) -> usize {
        let (mut l, mut r) = (0, count);
        while l + 1 < r {
            let m = (l + r) / 2;
            if self.top(m) <= y { l = m } else { r = m }
        }
        l
    }
}

#[test]
fn sparse_offsets_survive_splices() {
    let mut heights = Heights {
        estimate: 10.,
        ..Default::default()
    };
    heights.set(5, 30.);
    heights.set(9, 20.);
    heights.splice(1, 1, 3);
    assert_eq!(heights.top(8), 100.);
    assert_eq!(heights.at(99., 20), 7);
    heights.splice(6, 3, 1);
    assert_eq!(heights.top(10), 110.);
}
