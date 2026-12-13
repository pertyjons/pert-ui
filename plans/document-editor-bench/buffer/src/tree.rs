//! Persistent AVL tree of paragraphs. Each branch accounts for one implicit LF.
use std::sync::Arc;

#[derive(Clone)]
pub(super) struct Tree {
    bytes: usize,
    lines: usize,
    height: usize,
    node: Arc<Node>,
}

enum Node {
    Leaf(Arc<str>),
    Branch(Tree, Tree),
}

impl Tree {
    pub(super) fn new(text: &str) -> Self {
        fn build(lines: &[&str]) -> Tree {
            if let [s] = lines {
                return Tree {
                    bytes: s.len(),
                    lines: 1,
                    height: 1,
                    node: Arc::new(Node::Leaf(Arc::from(*s))),
                };
            }
            let (a, b) = lines.split_at(lines.len() / 2);
            Tree::branch(build(a), build(b))
        }
        build(&text.split('\n').collect::<Vec<_>>())
    }

    fn branch(a: Self, b: Self) -> Self {
        debug_assert!(a.height.abs_diff(b.height) <= 1);
        Self {
            bytes: a.bytes + 1 + b.bytes,
            lines: a.lines + b.lines,
            height: 1 + a.height.max(b.height),
            node: Arc::new(Node::Branch(a, b)),
        }
    }

    fn children(&self) -> (&Self, &Self) {
        let Node::Branch(a, b) = self.node.as_ref() else {
            unreachable!("rotation requires a branch")
        };
        (a, b)
    }

    // Join along the taller tree's inner spine, rotating on the way back.
    fn join(a: Self, b: Self) -> Self {
        if a.height > b.height + 1 {
            let (l, r) = a.children();
            let inner = Self::join(r.clone(), b);
            if inner.height > l.height + 1 {
                let (x, y) = inner.children();
                if x.height > y.height {
                    let (u, v) = x.children();
                    return Self::branch(
                        Self::branch(l.clone(), u.clone()),
                        Self::branch(v.clone(), y.clone()),
                    );
                }
                return Self::branch(Self::branch(l.clone(), x.clone()), y.clone());
            }
            return Self::branch(l.clone(), inner);
        }
        if b.height > a.height + 1 {
            let (l, r) = b.children();
            let inner = Self::join(a, l.clone());
            if inner.height > r.height + 1 {
                let (x, y) = inner.children();
                if y.height > x.height {
                    let (u, v) = y.children();
                    return Self::branch(
                        Self::branch(x.clone(), u.clone()),
                        Self::branch(v.clone(), r.clone()),
                    );
                }
                return Self::branch(x.clone(), Self::branch(y.clone(), r.clone()));
            }
            return Self::branch(inner, r.clone());
        }
        Self::branch(a, b)
    }

    pub(super) fn line(&self, i: usize) -> &str {
        match self.node.as_ref() {
            Node::Leaf(s) => {
                assert_eq!(i, 0);
                s
            }
            Node::Branch(a, _) if i < a.lines => a.line(i),
            Node::Branch(a, b) => b.line(i - a.lines),
        }
    }

    // Inputs are validated by the caller. Rebuild only the two boundary
    // paragraphs and inserted text, retaining whole unaffected subtrees.
    pub(super) fn edit(&self, start: usize, end: usize, text: &str) -> Self {
        if let Node::Branch(a, b) = self.node.as_ref() {
            let next = a.bytes + 1;
            if end < next {
                return Self::join(a.edit(start, end, text), b.clone());
            }
            if start >= next {
                return Self::join(a.clone(), b.edit(start - next, end - next, text));
            }
        }
        let (left, prefix) = self.edge(start, true);
        let (right, suffix) = self.edge(end, false);
        let mut result = Self::new(&[prefix, text, suffix].concat());
        if let Some(l) = left {
            result = Self::join(l, result);
        }
        if let Some(r) = right {
            result = Self::join(result, r);
        }
        result
    }

    fn edge(&self, at: usize, left: bool) -> (Option<Self>, &str) {
        match self.node.as_ref() {
            Node::Leaf(s) => (None, if left { &s[..at] } else { &s[at..] }),
            Node::Branch(a, b) if at <= a.bytes => {
                let (sub, s) = a.edge(at, left);
                if left {
                    (sub, s)
                } else {
                    (
                        Some(match sub {
                            None => b.clone(),
                            Some(t) => Self::join(t, b.clone()),
                        }),
                        s,
                    )
                }
            }
            Node::Branch(a, b) => {
                let (sub, s) = b.edge(at - a.bytes - 1, left);
                if left {
                    (
                        Some(match sub {
                            None => a.clone(),
                            Some(t) => Self::join(a.clone(), t),
                        }),
                        s,
                    )
                } else {
                    (sub, s)
                }
            }
        }
    }
}

impl PartialEq for Tree {
    fn eq(&self, other: &Self) -> bool {
        if Arc::ptr_eq(&self.node, &other.node) {
            return true;
        }
        if self.bytes != other.bytes || self.lines != other.lines {
            return false;
        }
        match (self.node.as_ref(), other.node.as_ref()) {
            (Node::Leaf(a), Node::Leaf(b)) => a == b,
            (Node::Branch(a, b), Node::Branch(c, d)) if a.lines == c.lines => a == c && b == d,
            _ => (0..self.lines).all(|i| self.line(i) == other.line(i)),
        }
    }
}
