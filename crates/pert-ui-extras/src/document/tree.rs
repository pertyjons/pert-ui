//! Persistent AVL tree of paragraphs. Each branch accounts for one implicit LF.
use icu_properties::{CodePointMapData, props::BidiClass};
use pert_ui::ParagraphDirection;
use std::sync::Arc;

fn strong(text: &str) -> Option<ParagraphDirection> {
    let bidi = CodePointMapData::<BidiClass>::new();
    let mut isolates = 0usize;
    for c in text.chars() {
        match c {
            '\u{2066}'..='\u{2068}' => isolates += 1,
            '\u{2069}' => isolates = isolates.saturating_sub(1),
            _ if isolates == 0 => match bidi.get(c) {
                BidiClass::LeftToRight => return Some(ParagraphDirection::LeftToRight),
                BidiClass::RightToLeft | BidiClass::ArabicLetter => {
                    return Some(ParagraphDirection::RightToLeft);
                }
                _ => {}
            },
            _ => {}
        }
    }
    None
}

#[derive(Clone)]
pub(super) struct Tree {
    pub(super) bytes: usize,
    pub(super) last: Option<ParagraphDirection>,
    pub(super) lines: usize,
    height: u32,
    blocks: u32,
    node: Arc<Node>,
}

// Group whole paragraphs so shaping always borrows contiguous UTF-8.
// An oversized paragraph gets a leaf of its own.
const PACK: usize = 2048;
struct Block {
    text: Box<str>,
    // Byte start and last strong direction through this paragraph.
    index: Box<[(u16, Option<ParagraphDirection>)]>,
}
enum Node {
    Leaf(Block),
    Branch(Tree, Tree),
}

impl Tree {
    pub(super) fn new(text: &str) -> Self {
        fn build(blocks: &[&str]) -> Tree {
            if let [s] = blocks {
                let mut last = None;
                let mut offset = 0;
                let index: Box<[_]> = s
                    .split('\n')
                    .map(|line| {
                        last = strong(line).or(last);
                        let entry = (offset as u16, last);
                        offset += line.len() + 1;
                        entry
                    })
                    .collect();
                return Tree {
                    bytes: s.len(),
                    last,
                    lines: index.len(),
                    height: 1,
                    blocks: 1,
                    node: Arc::new(Node::Leaf(Block {
                        text: Box::from(*s),
                        index,
                    })),
                };
            }
            let (a, b) = blocks.split_at(blocks.len() / 2);
            Tree::branch(build(a), build(b))
        }
        let mut blocks = Vec::new();
        let mut start = 0;
        let mut next = 0;
        for line in text.split('\n') {
            if next > start && next + line.len() - start > PACK {
                blocks.push(&text[start..next - 1]);
                start = next;
            }
            next += line.len() + 1;
        }
        blocks.push(&text[start..]);
        build(&blocks)
    }

    fn branch(a: Self, b: Self) -> Self {
        debug_assert!(a.height.abs_diff(b.height) <= 1);
        Self {
            bytes: a.bytes + 1 + b.bytes,
            last: b.last.or(a.last),
            lines: a.lines + b.lines,
            height: 1 + a.height.max(b.height),
            blocks: a.blocks + b.blocks,
            node: Arc::new(Node::Branch(a, b)),
        }
    }

    pub(super) fn locate(&self, at: usize) -> (usize, usize) {
        match self.node.as_ref() {
            Node::Leaf(block) => {
                let i = block
                    .index
                    .partition_point(|entry| usize::from(entry.0) <= at)
                    - 1;
                (i, at - usize::from(block.index[i].0))
            }
            Node::Branch(a, _) if at <= a.bytes => a.locate(at),
            Node::Branch(a, b) => {
                let (i, n) = b.locate(at - a.bytes - 1);
                (i + a.lines, n)
            }
        }
    }

    pub(super) fn start(&self, i: usize) -> usize {
        match self.node.as_ref() {
            Node::Leaf(block) => usize::from(block.index[i].0),
            Node::Branch(a, _) if i < a.lines => a.start(i),
            Node::Branch(a, b) => a.bytes + 1 + b.start(i - a.lines),
        }
    }

    pub(super) fn direction(&self, i: usize) -> Option<ParagraphDirection> {
        match self.node.as_ref() {
            Node::Leaf(block) => block.index[i].1,
            Node::Branch(a, _) if i < a.lines => a.direction(i),
            Node::Branch(a, b) => b.direction(i - a.lines).or(a.last),
        }
    }

    // Count packed leaves without walking all the text in a large selection.
    fn block_at(&self, line: usize) -> usize {
        match self.node.as_ref() {
            Node::Leaf(_) => 0,
            Node::Branch(a, _) if line < a.lines => a.block_at(line),
            Node::Branch(a, b) => a.blocks as usize + b.block_at(line - a.lines),
        }
    }

    // Only the two split paths, their rotation siblings and the removed
    // paragraphs can remain live exclusively through a snapshot.
    pub(super) fn charge(&self, first: usize, last: usize) -> usize {
        let lines = last - first + 1;
        let end = if last + 1 == self.lines {
            self.bytes
        } else {
            self.start(last + 1)
        };
        let bytes = end - self.start(first);
        let header = 2 * size_of::<usize>();
        let blocks = self.block_at(last) - self.block_at(first) + 1;
        let nodes = 2 * blocks + 16 * self.height as usize + 1;
        // Two partially retained boundary blocks can also hold unrelated lines.
        let boundary = 2 * PACK;
        nodes * (size_of::<Node>() + header)
            + bytes
            + boundary
            + (lines + boundary) * size_of::<(u16, Option<ParagraphDirection>)>()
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
            Node::Leaf(block) => {
                let start = usize::from(block.index[i].0);
                let end = block
                    .index
                    .get(i + 1)
                    .map_or(self.bytes, |entry| usize::from(entry.0) - 1);
                &block.text[start..end]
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
            Node::Leaf(block) => (
                None,
                if left {
                    &block.text[..at]
                } else {
                    &block.text[at..]
                },
            ),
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
            (Node::Leaf(a), Node::Leaf(b)) => a.text == b.text,
            (Node::Branch(a, b), Node::Branch(c, d)) if a.lines == c.lines => a == c && b == d,
            _ => (0..self.lines).all(|i| self.line(i) == other.line(i)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn packed_edits_match_flat_text_at_boundaries() {
        let mut text = format!("א\n{}\n{}\nend", "\n".repeat(4096), "x".repeat(16384));
        let mut tree = Tree::new(&text);
        assert_eq!(tree.direction(4000), Some(ParagraphDirection::RightToLeft));
        let mut seed = 41_u32;
        let mut random = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed as usize
        };
        for _ in 0..500 {
            let at = text.floor_char_boundary(random() % (text.len() + 1));
            let end = text.ceil_char_boundary((at + random() % 120).min(text.len()));
            let insert = ["", "abc", "\n\n", "🦀\n", "אבג", "\nhello\nworld\n"][random() % 6];
            text.replace_range(at..end, insert);
            tree = tree.edit(at, end, insert);
            assert!(tree == Tree::new(&text));
            let (i, k) = tree.locate(at);
            assert_eq!(tree.start(i) + k, at);
            assert_eq!(tree.lines, text.split('\n').count());
        }
    }
}
