//! Storage-only comparison on valid UTF-8 byte ranges. See document-editor.md.
mod tree;
use ropey::{LineType::LF, Rope};
use std::borrow::Cow;
use tree::Tree;

trait Buffer: PartialEq + Clone {
    fn new(text: &str) -> Self;
    fn edit(&self, start: usize, end: usize, text: &str) -> Self;
    fn paragraph(&self, i: usize) -> Cow<'_, str>;
}

impl Buffer for Tree {
    fn new(text: &str) -> Self {
        Self::new(text)
    }
    fn edit(&self, start: usize, end: usize, text: &str) -> Self {
        self.edit(start, end, text)
    }
    fn paragraph(&self, i: usize) -> Cow<'_, str> {
        Cow::Borrowed(self.line(i))
    }
}

impl Buffer for Rope {
    fn new(text: &str) -> Self {
        Self::from_str(text)
    }
    fn edit(&self, start: usize, end: usize, text: &str) -> Self {
        let mut next = self.clone();
        if start != end {
            next.remove(start..end)
        }
        if !text.is_empty() {
            next.insert(start, text)
        }
        next
    }
    fn paragraph(&self, i: usize) -> Cow<'_, str> {
        let line = self.line(i, LF);
        match line.as_str() {
            Some(s) => Cow::Borrowed(s.strip_suffix('\n').unwrap_or(s)),
            None => {
                let mut s = line.to_string();
                if s.ends_with('\n') {
                    s.pop();
                }
                Cow::Owned(s)
            }
        }
    }
}

#[cfg(not(feature = "heap"))]
fn run<B: Buffer>(text: &str, n: usize, width: usize) {
    use std::{hint::black_box, time::Instant};
    let base = B::new(text);
    let independent = B::new(text);
    let mut samples = [const { Vec::new() }; 8];
    for j in 0..1100 {
        let i = j * 7919 % (n - 1);
        let at = i * width + 6;
        let lf = (i + 1) * width - 1;
        macro_rules! time {
            ($slot:expr,$expr:expr) => {{
                let start = Instant::now();
                let result = black_box($expr);
                let elapsed = start.elapsed().as_nanos();
                if j >= 100 {
                    samples[$slot].push(elapsed);
                }
                result
            }};
        }
        time!(0, base.clone());
        time!(1, base.edit(at, at, "x"));
        time!(2, base.edit(at, at, "\n"));
        time!(3, base.edit(lf, lf + 1, ""));
        let changed = time!(4, base.edit(at, at + 2, "XY"));
        assert!(!time!(5, base == changed));
        time!(6, base.paragraph(i));
        assert!(time!(7, base == *black_box(&independent)));
    }
    for (name, mut values) in [
        "clone",
        "insert",
        "split",
        "merge",
        "replace",
        "equal_check",
        "paragraph",
        "independent_equal",
    ]
    .into_iter()
    .zip(samples)
    {
        values.sort_unstable();
        println!("{name} {} {} {}", values[499], values[949], values[999]);
    }
}

#[cfg(feature = "heap")]
fn run<B: Buffer>(text: &str, _n: usize, width: usize) {
    let mut store = None;
    let build = allocation_counter::measure(|| store = Some(B::new(text)));
    let Some(base) = store else { unreachable!() };
    let at = width * 3 + 6;
    let mut next = None;
    let edit = allocation_counter::measure(|| next = Some(base.edit(at, at, "x")));
    let read = allocation_counter::measure(|| {
        std::hint::black_box(base.paragraph(3));
    });
    println!("paragraph_peak {}", read.bytes_max);
    println!(
        "build {} {}\ninsert {} {}",
        build.bytes_current, build.bytes_max, edit.bytes_current, edit.bytes_max
    );
    std::hint::black_box((&base, &next));
}

fn main() {
    for (n, width) in [(4096, 256), (50000, 120), (64, 16384)] {
        let line = "åäö".repeat((width - 1) / 6) + &"a".repeat((width - 1) % 6) + "\n";
        let text = line.repeat(n);
        println!("{n} x {width} tree");
        run::<Tree>(&text, n, width);
        println!("{n} x {width} ropey");
        run::<Rope>(&text, n, width);
    }
}

#[test]
fn edits_match_string_and_keep_snapshots() {
    let mut text = "\nשלום\n👩‍💻\na\u{301}\n".repeat(12);
    let mut tree = Tree::new(&text);
    let mut rope = Rope::new();
    rope.insert(0, &text);
    for j in 0..1500 {
        let points: Vec<_> = text
            .char_indices()
            .map(|(i, _)| i)
            .chain([text.len()])
            .collect();
        let k = j * 7919 % points.len();
        let start = points[k];
        let end = points[(k + j % 9).min(points.len() - 1)];
        let s = ["\n", "XY", "å", "\n\n", "", "א\na\nb\nc\nd\n", "🦀"][j % 7];
        let t = tree.edit(start, end, s);
        let r = rope.edit(start, end, s);
        assert!(tree == Tree::new(&text));
        assert_eq!(rope.to_string(), text);
        text.replace_range(start..end, s);
        assert_eq!(tree == t, rope == r);
        assert!(t == Tree::new(&text));
        assert_eq!(r.to_string(), text);
        for (i, line) in text.split('\n').enumerate() {
            assert_eq!(t.paragraph(i), line);
            assert_eq!(r.paragraph(i), line);
        }
        tree = t;
        rope = r;
    }
}

#[test]
fn repeated_splits_and_merges_restore_content() {
    for front in [true, false] {
        let initial = Tree::new("x");
        let mut tree = initial.clone();
        for n in 1..=1000 {
            let at = if front { 0 } else { n };
            tree = tree.edit(at, at, "\n");
        }
        let expected = if front {
            "\n".repeat(1000) + "x"
        } else {
            "x".to_owned() + &"\n".repeat(1000)
        };
        assert!(tree == Tree::new(&expected));
        for n in (1..=1000).rev() {
            let at = if front { 0 } else { n };
            tree = tree.edit(at, at + 1, "");
        }
        assert!(tree == initial);
    }
}
