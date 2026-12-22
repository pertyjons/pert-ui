//! The source beside each example. A card names the place in the source that
//! built it, and the listing is cut from that file: the statements the example
//! depends on and the helpers it calls. What is shown is what runs.
use crate::card::Sheet;
use pert_ui::ApplicationError;
use pert_ui::component::*;
use pert_ui::prelude::*;
use pert_ui_extras::document::{Document, DocumentDecoration, DocumentDecorations, TextDocument};
use std::{collections::BTreeSet, ops::Range, panic::Location, rc::Rc, sync::LazyLock};

/// Every file that builds examples, by the end of its path.
const FILES: &[(&str, &str)] = &[
    ("src/live.rs", include_str!("live.rs")),
    ("pages/animation.rs", include_str!("pages/animation.rs")),
    ("pages/chips.rs", include_str!("pages/chips.rs")),
    ("pages/controls.rs", include_str!("pages/controls.rs")),
    ("controls/wheel.rs", include_str!("pages/controls/wheel.rs")),
    ("pages/data.rs", include_str!("pages/data.rs")),
    (
        "data/drag_and_drop.rs",
        include_str!("pages/data/drag_and_drop.rs"),
    ),
    ("data/files.rs", include_str!("pages/data/files.rs")),
    ("pages/gradients.rs", include_str!("pages/gradients.rs")),
    ("pages/layout.rs", include_str!("pages/layout.rs")),
    ("pages/matrix.rs", include_str!("pages/matrix.rs")),
    (
        "layout/composition.rs",
        include_str!("pages/layout/composition.rs"),
    ),
    (
        "layout/manipulation.rs",
        include_str!("pages/layout/manipulation.rs"),
    ),
    (
        "layout/navigation.rs",
        include_str!("pages/layout/navigation.rs"),
    ),
    (
        "layout/sections.rs",
        include_str!("pages/layout/sections.rs"),
    ),
    (
        "layout/tool_windows.rs",
        include_str!("pages/layout/tool_windows.rs"),
    ),
    (
        "layout/transforms.rs",
        include_str!("pages/layout/transforms.rs"),
    ),
    ("pages/properties.rs", include_str!("pages/properties.rs")),
    ("pages/start.rs", include_str!("pages/start.rs")),
    ("pages/surfaces.rs", include_str!("pages/surfaces.rs")),
    ("pages/tracker.rs", include_str!("pages/tracker.rs")),
    ("pages/text.rs", include_str!("pages/text.rs")),
    ("pages/tools.rs", include_str!("pages/tools.rs")),
];
/// Where an example's helpers may live besides its own file.
static SHARED: LazyLock<[Syntax<'static>; 2]> = LazyLock::new(|| {
    SHARED_SOURCES
        .each_ref()
        .map(|source| Syntax::new(source.as_str()))
});
static SHARED_SOURCES: LazyLock<[String; 2]> =
    LazyLock::new(|| [include_str!("gallery.rs"), include_str!("samples.rs")].map(newlines));

/// The source with every line ending as `\n`. A checkout can end lines with
/// `\r\n`, as Git on Windows does, and a listing is cut from pieces of the
/// source and joined with `\n`, so mixed endings would leave a `\r` behind.
fn newlines(source: &str) -> String {
    source.replace("\r\n", "\n").replace('\r', "\n")
}
/// The gallery's own frame around an example, which is not part of it.
const FRAME: &[&str] = &["section", "frame", "page", "wide_page", "intro", "help"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Space,
    Comment,
    Text,
    Lifetime,
    Number,
    Word,
    Mark,
}
type Token = (Kind, Range<usize>);

/// Splits Rust source into tokens that cover all of it.
fn tokens(source: &str) -> Vec<Token> {
    let bytes = source.as_bytes();
    let at = |index: usize| bytes.get(index).copied().unwrap_or(0);
    let word = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_' || byte >= 0x80;
    let mut tokens = Vec::new();
    let mut start = 0;
    while start < bytes.len() {
        let mut end = start + 1;
        let first = at(start);
        // `r#"…"#` is text, and `r#type` is a name.
        let quoted = |mut index: usize| {
            while at(index) == b'#' {
                index += 1;
            }
            at(index) == b'"'
        };
        let raw = match first {
            b'r' => quoted(start + 1),
            b'b' | b'c' => at(start + 1) == b'r' && quoted(start + 2),
            _ => false,
        };
        let kind = if first.is_ascii_whitespace() {
            while at(end).is_ascii_whitespace() {
                end += 1;
            }
            Kind::Space
        } else if first == b'/' && at(end) == b'/' {
            while end < bytes.len() && at(end) != b'\n' {
                end += 1;
            }
            Kind::Comment
        } else if first == b'/' && at(end) == b'*' {
            end += 1;
            let mut depth = 1;
            while end < bytes.len() && depth > 0 {
                let step = match (at(end), at(end + 1)) {
                    (b'/', b'*') => 1,
                    (b'*', b'/') => -1,
                    _ => 0,
                };
                depth += step;
                end += if step == 0 { 1 } else { 2 };
            }
            Kind::Comment
        } else if raw {
            let quote = source[start..].find('"').map_or(end, |found| start + found);
            let hashes = source[start..quote].matches('#').count();
            let close = format!("\"{}", "#".repeat(hashes));
            end = source[quote + 1..]
                .find(&close)
                .map_or(bytes.len(), |found| quote + 1 + found + close.len());
            Kind::Text
        } else if first == b'"' {
            while end < bytes.len() && at(end) != b'"' {
                end += if at(end) == b'\\' { 2 } else { 1 };
            }
            end += 1;
            Kind::Text
        } else if first == b'\'' {
            let letter = source[end..].chars().next().map_or(1, char::len_utf8);
            if at(end) == b'\\' {
                end += 2;
                while end < bytes.len() && at(end) != b'\'' {
                    end += 1;
                }
                end += 1;
                Kind::Text
            } else if at(end + letter) == b'\'' {
                end += letter + 1;
                Kind::Text
            } else {
                while word(at(end)) {
                    end += 1;
                }
                Kind::Lifetime
            }
        } else if first.is_ascii_digit() {
            while word(at(end)) || (at(end) == b'.' && at(end + 1).is_ascii_digit()) {
                end += 1;
            }
            Kind::Number
        } else if word(first) {
            if first == b'r' && at(end) == b'#' && word(at(end + 1)) {
                end += 1;
            }
            while word(at(end)) {
                end += 1;
            }
            Kind::Word
        } else {
            Kind::Mark
        };
        end = end.min(bytes.len());
        tokens.push((kind, start..end));
        start = end;
    }
    tokens
}

/// A file's tokens without spaces and comments, which is what structure is
/// read from.
struct Syntax<'a> {
    source: &'a str,
    tokens: Vec<Token>,
    /// The token that closes each opening bracket.
    closers: Vec<Option<usize>>,
}
impl<'a> Syntax<'a> {
    fn new(source: &'a str) -> Self {
        let mut tokens = tokens(source);
        tokens.retain(|(kind, _)| !matches!(kind, Kind::Space | Kind::Comment));
        let mut closers = vec![None; tokens.len()];
        let mut open = Vec::new();
        for (index, (kind, range)) in tokens.iter().enumerate() {
            match (*kind, &source[range.clone()]) {
                (Kind::Mark, "(" | "[" | "{") => open.push(index),
                (Kind::Mark, ")" | "]" | "}") => {
                    if let Some(opener) = open.pop() {
                        closers[opener] = Some(index);
                    }
                }
                _ => {}
            }
        }
        Self {
            source,
            tokens,
            closers,
        }
    }
    fn text(&self, index: usize) -> &'a str {
        self.tokens
            .get(index)
            .map_or("", |(_, range)| &self.source[range.clone()])
    }
    fn word(&self, index: usize) -> Option<&'a str> {
        matches!(self.tokens.get(index), Some((Kind::Word, _))).then(|| self.text(index))
    }
    /// The bracket that closes the one at `open`.
    fn closing(&self, open: usize) -> Option<usize> {
        self.closers.get(open).copied().flatten()
    }
    /// The end of the item or statement whose body may be a block: the first
    /// `;` or closing brace at its own depth.
    fn item_end(&self, start: usize) -> Option<usize> {
        let mut index = start;
        while index < self.tokens.len() {
            match (self.tokens[index].0, self.text(index)) {
                (Kind::Mark, ";") => return Some(index),
                (Kind::Mark, "{") => return self.closing(index),
                (Kind::Mark, "(" | "[") => index = self.closing(index)?,
                _ => {}
            }
            index += 1;
        }
        None
    }
    /// The body braces of the innermost function around a token.
    fn function_around(&self, token: usize) -> Option<Range<usize>> {
        (0..token)
            .rev()
            .filter(|&index| self.word(index) == Some("fn"))
            .find_map(|index| {
                let end = self.item_end(index)?;
                let open = (index..end).find(|&open| {
                    self.text(open) == "{"
                        && self.closing(open) == Some(end)
                        && self.tokens[open].0 == Kind::Mark
                })?;
                (open < token && token < end).then_some(open..end)
            })
    }
    /// The blocks around a token within its function, the innermost first: an
    /// example can be made in a loop, with values of the loop's own.
    fn blocks_around(&self, token: usize) -> Vec<Range<usize>> {
        let Some(body) = self.function_around(token) else {
            return Vec::new();
        };
        (body.start..token)
            .rev()
            .filter(|&open| self.tokens[open].0 == Kind::Mark && self.text(open) == "{")
            .filter_map(|open| {
                let close = self.closing(open)?;
                (token < close).then_some(open..close)
            })
            .collect()
    }
    /// The statements between two body braces.
    fn statements(&self, body: Range<usize>) -> Vec<Range<usize>> {
        let mut statements = Vec::new();
        let mut start = body.start + 1;
        let mut index = start;
        while index < body.end {
            let block = matches!(
                self.word(start),
                Some("for" | "if" | "while" | "loop" | "match" | "fn" | "impl" | "struct")
            );
            let mut ended = false;
            match (self.tokens[index].0, self.text(index)) {
                (Kind::Mark, ";") => ended = true,
                (Kind::Mark, open @ ("{" | "(" | "[")) => {
                    let Some(close) = self.closing(index) else {
                        return statements;
                    };
                    index = close;
                    ended =
                        block && open == "{" && !matches!(self.text(close + 1), "." | "?" | "else");
                }
                _ => {}
            }
            if ended {
                statements.push(start..index + 1);
                start = index + 1;
            }
            index += 1;
        }
        if start < body.end {
            statements.push(start..body.end);
        }
        statements
    }
    /// The names a piece of code uses: variables, also inside format strings,
    /// but not fields, methods or path segments.
    fn names(&self, range: Range<usize>) -> BTreeSet<String> {
        let mut names = BTreeSet::new();
        for index in range {
            match self.tokens[index].0 {
                // A field follows one dot; a range's end follows two.
                Kind::Word
                    if index == 0
                        || self.text(index - 1) != "."
                        || (index > 1 && self.text(index - 2) == ".") =>
                {
                    names.insert(self.text(index).to_owned());
                }
                Kind::Text => {
                    for part in self.text(index).split('{').skip(1) {
                        let name: String = part
                            .chars()
                            .take_while(|c| c.is_alphanumeric() || *c == '_')
                            .collect();
                        names.insert(name);
                    }
                }
                _ => {}
            }
        }
        names
    }
    /// What a piece of code may take from elsewhere in its file: the functions
    /// it calls, and the types and constants it names.
    fn borrowed(&self, range: Range<usize>) -> BTreeSet<String> {
        range
            .filter(|&index| {
                let Some(word) = self.word(index) else {
                    return false;
                };
                let outside = index > 0 && matches!(self.text(index - 1), "." | ":");
                !outside
                    && !KEYWORDS.contains(&word)
                    && (word.starts_with(|c: char| c.is_uppercase()) || self.text(index + 1) == "(")
            })
            .map(|index| self.text(index).to_owned())
            .collect()
    }
    /// What a `let` introduces: every lower-case name left of its `=`.
    /// And where what it is made of begins.
    fn introduced(&self, statement: Range<usize>) -> Option<(BTreeSet<String>, usize)> {
        if self.word(statement.start) != Some("let") {
            return None;
        }
        let end = statement
            .clone()
            .find(|&index| self.text(index) == "=" && self.tokens[index].0 == Kind::Mark)
            .unwrap_or(statement.end);
        let mut names = self.names(statement.start + 1..end);
        names.remove("mut");
        names.retain(|name| name.starts_with(|c: char| c.is_lowercase()));
        Some((names, end))
    }
    /// The parameters of the function around a token that `names` use, as they
    /// are declared: what the listing is given.
    fn given(&self, token: usize, names: &BTreeSet<String>) -> Vec<String> {
        let Some(body) = self.function_around(token) else {
            return Vec::new();
        };
        let name = (0..body.start).rfind(|&index| self.word(index) == Some("fn"));
        let open = name.and_then(|name| (name..body.start).find(|&index| self.text(index) == "("));
        let Some((open, close)) = open.and_then(|open| Some((open, self.closing(open)?))) else {
            return Vec::new();
        };
        let mut given = Vec::new();
        let (mut start, mut index) = (open + 1, open + 1);
        while index <= close {
            match self.text(index) {
                "(" | "[" | "{" => index = self.closing(index).unwrap_or(close),
                "," if self.within_angles(start..index) => {}
                "," | ")" => {
                    let used = (start..index)
                        .take_while(|&at| self.text(at) != ":")
                        .filter_map(|at| self.word(at))
                        .any(|word| !matches!(word, "ui" | "self") && names.contains(word));
                    if used {
                        given.push(self.cut(start..index).replace('\n', " "));
                    }
                    start = index + 1;
                }
                _ => {}
            }
            index += 1;
        }
        given
    }
    /// Whether a piece of a type ends inside `<…>`.
    fn within_angles(&self, range: Range<usize>) -> bool {
        let count = |mark| range.clone().filter(|&at| self.text(at) == mark).count();
        count("<") > count(">")
    }
    /// Whether a piece of code makes a card or a page, which is another
    /// example and no part of this one.
    fn frames(&self, range: Range<usize>) -> bool {
        range
            .into_iter()
            .any(|index| self.word(index).is_some_and(|word| CARDS.contains(&word)))
    }
    /// The statements of `body` before `limit` that `names` depend on, and
    /// `names` with everything those use. A statement that introduces nothing
    /// belongs to the values it works on: it connects them, or changes them.
    fn slice(
        &self,
        body: Range<usize>,
        limit: usize,
        names: &mut BTreeSet<String>,
    ) -> Vec<Range<usize>> {
        let statements: Vec<_> = self
            .statements(body)
            .into_iter()
            .filter(|statement| statement.end <= limit)
            .collect();
        let mut taken = BTreeSet::new();
        let mut locals = BTreeSet::new();
        loop {
            let before = taken.len();
            for (index, statement) in statements.iter().enumerate().rev() {
                if taken.contains(&index) {
                    continue;
                }
                let mut used = self.names(statement.clone());
                let wanted = match self.introduced(statement.clone()) {
                    Some((introduced, rest)) if !introduced.is_empty() => {
                        // Only what is used of it, and not what it is named
                        // beside, makes other statements part of the example.
                        let wanted: Vec<_> = introduced.intersection(names).cloned().collect();
                        used = self.names(rest..statement.end);
                        let found = !wanted.is_empty();
                        locals.extend(wanted);
                        found
                    }
                    _ => !used.is_disjoint(&locals) && !self.frames(statement.clone()),
                };
                if wanted {
                    taken.insert(index);
                    names.extend(used);
                }
            }
            if taken.len() == before {
                break;
            }
        }
        taken
            .into_iter()
            .map(|index| statements[index].clone())
            .collect()
    }
    /// The items of this file called `name`: a function, a constant, or a type
    /// with what is implemented for it.
    fn items(&self, name: &str) -> Vec<String> {
        let mut items = Vec::new();
        let mut index = 0;
        while index < self.tokens.len() {
            let mut start = index;
            if self.text(index) == "pub" {
                index += 1;
                if self.text(index) == "(" {
                    index = self.closing(index).unwrap_or(index) + 1;
                }
                start = index;
            }
            let keyword = self.word(index);
            let Some(end) = keyword
                .filter(|word| {
                    matches!(*word, "fn" | "const" | "struct" | "enum" | "impl" | "type")
                })
                .and_then(|_| self.item_end(index))
            else {
                // Skips attributes, uses and modules token by token.
                index += 1;
                continue;
            };
            let named = match keyword {
                Some("impl") => self.implementor(index, end) == Some(name),
                _ => self.word(index + 1) == Some(name),
            };
            if named {
                let first = self.attributes(index, start);
                // The gallery's own checks are not part of an example.
                let check = (first..start).any(|at| self.word(at) == Some("test"));
                if !check {
                    items.push(self.cut(first..end + 1));
                }
            }
            index = end + 1;
        }
        items
    }
    /// Where an item begins with its attributes, such as what it derives, and
    /// otherwise at `start`, which leaves out its visibility.
    fn attributes(&self, keyword: usize, start: usize) -> usize {
        let mut first = keyword;
        if let Some(open) = (first.saturating_sub(4)..first).find(|&at| self.text(at) == "pub")
            && (open + 1 == first || self.closing(open + 1) == Some(first - 1))
        {
            first = open;
        }
        let item = first;
        while let Some(open) = (0..first).rev().find(|&at| {
            self.text(at) == "#" && self.closing(at + 1).is_some_and(|end| end + 1 == first)
        }) {
            first = open;
        }
        if first == item { start } else { first }
    }
    /// The type an `impl` is for, whatever traits and bounds it names.
    fn implementor(&self, start: usize, end: usize) -> Option<&'a str> {
        let head = start + 1..(start..end).find(|&at| self.text(at) == "{")?;
        let mut depth = 0;
        let mut own = None;
        for at in head {
            match self.text(at) {
                "<" => depth += 1,
                // The arrow of a function type closes nothing.
                ">" if self.text(at - 1) != "-" => depth -= 1,
                "for" if depth == 0 => own = None,
                "where" if depth == 0 => break,
                // The last segment of a path is the type's own name.
                _ if depth == 0 && self.word(at).is_some() => own = self.word(at),
                _ => {}
            }
        }
        own
    }
    /// A range of tokens as source, with its comments, moved to the left edge.
    fn cut(&self, range: Range<usize>) -> String {
        let start = self.tokens[range.start].1.start;
        let end = self.tokens[range.end - 1].1.end;
        let line = self.source[..start].rfind('\n').map_or(0, |at| at + 1);
        let mut first = line;
        // Comment lines directly above belong to what follows them.
        if self.source[line..start].trim().is_empty() {
            while let Some(above) = first.checked_sub(1) {
                let begin = self.source[..above].rfind('\n').map_or(0, |at| at + 1);
                if !self.source[begin..above].trim_start().starts_with("//") {
                    break;
                }
                first = begin;
            }
            let text = format!("{}{}", &self.source[first..line], &self.source[line..end]);
            return outdent(&text);
        }
        outdent(&format!(
            "{}{}",
            " ".repeat(start - line - self.source[line..start].trim_start().len()),
            &self.source[start..end]
        ))
    }
}

/// Moves text left by the indentation of its least indented line, the first
/// line's included.
fn outdent(text: &str) -> String {
    let indent = |line: &str| line.len() - line.trim_start().len();
    let least = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(indent)
        .min()
        .unwrap_or(0);
    text.lines()
        .map(|line| line.get(least.min(indent(line))..).unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The children a card was given, without the texts that explain the example.
fn children(syntax: &Syntax<'_>, range: Range<usize>) -> Option<String> {
    let whole = || syntax.cut(range.clone());
    if syntax.text(range.start) != "[" || syntax.closing(range.start)? + 1 != range.end {
        return Some(whole());
    }
    let mut text = String::new();
    let mut dropped = false;
    let mut from = syntax.tokens[range.start].1.start;
    let mut item = range.start + 1;
    let mut index = item;
    while index < range.end {
        match (syntax.tokens[index].0, syntax.text(index)) {
            (Kind::Mark, "(" | "[" | "{") => index = syntax.closing(index)?,
            (Kind::Mark, "," | "]") => {
                if matches!(syntax.word(item), Some("intro" | "help")) {
                    text.push_str(&syntax.source[from..syntax.tokens[item - 1].1.end]);
                    // The last item has no comma to take with it.
                    let last = if syntax.text(index) == "," {
                        index
                    } else {
                        index - 1
                    };
                    from = syntax.tokens[last].1.end;
                    dropped = true;
                }
                item = index + 1;
            }
            _ => {}
        }
        index += 1;
    }
    if !dropped {
        return Some(whole());
    }
    text.push_str(&syntax.source[from..syntax.tokens[range.end - 1].1.end]);
    // The opening bracket is inline; the items and the closing one are indented.
    let (open, rest) = text.split_once('\n').unwrap_or((&text, ""));
    let rest: Vec<_> = rest.lines().collect();
    let indent = rest
        .iter()
        .filter(|line| !line.trim().is_empty())
        .map(|line| line.len() - line.trim_start().len())
        .min()
        .unwrap_or(0);
    let rest = rest
        .iter()
        .map(|line| line.get(indent.min(line.len())..).unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n");
    Some(format!("{open}\n{rest}"))
}

/// The helpers a listing mentions, from its own file or the gallery's.
fn helpers(syntax: &Syntax<'_>, names: BTreeSet<String>) -> Vec<String> {
    let mut seen: BTreeSet<String> = FRAME.iter().map(|name| (*name).to_owned()).collect();
    let mut wanted: Vec<_> = names.into_iter().collect();
    let mut found = Vec::new();
    // Two rounds reach a helper's own helpers and stop before the plumbing.
    for _ in 0..2 {
        let mut next = BTreeSet::new();
        for name in std::mem::take(&mut wanted) {
            if !seen.insert(name.clone()) {
                continue;
            }
            let items = std::iter::once(syntax)
                .chain(SHARED.iter())
                .map(|file| file.items(&name))
                .find(|items| !items.is_empty())
                .unwrap_or_default();
            for item in items {
                let own = Syntax::new(&item);
                next.extend(own.borrowed(0..own.tokens.len()));
                found.push(item);
            }
        }
        wanted = next.into_iter().collect();
    }
    found
}

/// The byte of a place in the source. Its line and column count from one, and
/// its column counts characters.
fn offset(source: &str, line: u32, column: u32) -> Option<usize> {
    let start = source
        .split_inclusive('\n')
        .take(usize::try_from(line).ok()?.checked_sub(1)?)
        .map(str::len)
        .sum::<usize>();
    let column = usize::try_from(column).ok()?.checked_sub(1)?;
    let (within, _) = source.get(start..)?.char_indices().nth(column)?;
    Some(start + within)
}

/// The listing of the example whose card was made at `place`: the children it
/// was given, what they depend on and the helpers they call. `None` when the
/// file or the call is not found, which a test rules out for every card.
pub(crate) fn listing(place: &Location<'_>) -> Option<String> {
    let path = place.file().replace('\\', "/");
    let (_, source) = FILES.iter().find(|(end, _)| path.ends_with(end))?;
    listing_at(source, place.line(), place.column())
}

/// The listing of the example whose card call is at `line` and `column` of
/// `source`, as [`listing`] describes.
fn listing_at(source: &str, line: u32, column: u32) -> Option<String> {
    // Removing `\r` before a line ending moves no line and no column before it.
    let source = newlines(source);
    let offset = offset(&source, line, column)?;
    let syntax = Syntax::new(&source);
    let call = syntax
        .tokens
        .iter()
        .position(|(_, range)| range.contains(&offset))?;
    let open = (call..).find(|&index| matches!(syntax.text(index), "(" | ""))?;
    let close = syntax.closing(open)?;
    let mut commas = Vec::new();
    let mut index = open + 1;
    while index < close {
        match (syntax.tokens[index].0, syntax.text(index)) {
            (Kind::Mark, ",") => commas.push(index),
            (Kind::Mark, "(" | "[" | "{") => index = syntax.closing(index)?,
            _ => {}
        }
        index += 1;
    }
    // The card's key and title come before what it shows.
    let first = *commas.get(1)? + 1;
    let last = match commas.last() {
        Some(&comma) if comma + 1 == close => comma,
        _ => close,
    };
    if first >= last {
        return None;
    }
    let mut names = syntax.names(first..last);
    let mut slice = Vec::new();
    for block in syntax.blocks_around(call) {
        // What an outer block introduces comes before what an inner one does.
        slice.splice(0..0, syntax.slice(block, call, &mut names));
    }
    let given = syntax.given(call, &names);
    let mut borrowed = syntax.borrowed(first..last);
    let mut parts = Vec::new();
    if !given.is_empty() {
        parts.push(format!("// Given: {}", given.join(", ")));
    }
    for statement in slice {
        borrowed.extend(syntax.borrowed(statement.clone()));
        parts.push(syntax.cut(statement));
    }
    let shown = children(&syntax, first..last)?;
    let helpers = helpers(&syntax, borrowed);
    // An expression cannot stand before the helpers; a statement can, and the
    // listing then ends with what it made.
    parts.push(if helpers.is_empty() {
        format!("Column::new({shown})")
    } else {
        format!("let example = Column::new({shown});")
    });
    let mut text = parts.join("\n");
    let ends = !helpers.is_empty();
    for helper in helpers {
        text.push_str("\n\n");
        text.push_str(&helper);
    }
    if ends {
        text.push_str("\n\nexample");
    }
    Some(text)
}

/// The items called `names` in the start page's file, in that order.
pub(crate) fn items(source: &str, names: &[&str]) -> String {
    let source = newlines(source);
    let syntax = Syntax::new(&source);
    let items: Vec<_> = names.iter().flat_map(|name| syntax.items(name)).collect();
    items.join("\n\n")
}

/// The method `name` of `owner` in the source: of the trait implementation when
/// `owner` is a trait, and of the type's own otherwise.
pub(crate) fn method(source: &str, owner: &str, of: &str, name: &str) -> String {
    let head = if owner == of {
        format!("impl {of} {{")
    } else {
        format!("impl {owner} for {of} {{")
    };
    let Some(block) = Syntax::new(&newlines(source))
        .items(of)
        .into_iter()
        .find(|item| item.lines().any(|line| line == head))
    else {
        return String::new();
    };
    let body = block.split_once('{').map_or("", |(_, body)| body);
    let body = body.rsplit_once('}').map_or("", |(body, _)| body);
    items(body, &[name])
}

/// What makes the gallery's cards and pages.
const CARDS: &[&str] = &["section", "frame", "panel", "page", "wide_page"];

const KEYWORDS: &[&str] = &[
    "as", "const", "crate", "dyn", "else", "enum", "false", "fn", "for", "if", "impl", "in", "let",
    "loop", "match", "mod", "move", "mut", "pub", "ref", "return", "self", "static", "struct",
    "super", "trait", "true", "type", "use", "where", "while",
];

/// Tokens already carry UTF-8 byte ranges in the original listing, the
/// coordinate system Document uses for decorations and selection.
fn marks(code: &str, previous: Option<&str>) -> Vec<DocumentDecoration> {
    use DocumentDecoration::{Foreground, Gutter};
    let tokens = tokens(code);
    let mut marks = Vec::new();
    for (index, (kind, range)) in tokens.iter().enumerate() {
        let text = &code[range.clone()];
        let calls = tokens
            .get(index + 1)
            .is_some_and(|(kind, next)| *kind == Kind::Mark && &code[next.clone()] == "(");
        let role = match kind {
            Kind::Comment => ColorRole::Muted,
            Kind::Text => ColorRole::Warning,
            Kind::Number | Kind::Lifetime => ColorRole::Error,
            Kind::Word if KEYWORDS.contains(&text) || calls => ColorRole::Link,
            _ => continue,
        };
        marks.push(Foreground(range.clone(), role));
    }
    if let Some(previous) = previous {
        for (row, line) in code.lines().enumerate() {
            let line = line.trim();
            if !line.starts_with("fn ")
                && line.chars().any(char::is_alphanumeric)
                && !previous.lines().any(|old| old.trim() == line)
            {
                marks.push(DocumentDecoration::LineBackground(
                    row,
                    ColorRole::SurfaceContainer,
                ));
                marks.push(Gutter(row, ColorRole::Primary));
            }
        }
    }
    marks
}

/// Keep the text and all marks on the same revision, including when a
/// workbench replaces its listing.
pub(crate) fn source_document(
    code: &str,
    previous: Option<&str>,
) -> Result<(TextDocument, DocumentDecorations), RuntimeError> {
    let normalized_code = code.contains('\r').then(|| newlines(code));
    let code = normalized_code.as_deref().unwrap_or(code);
    let normalized_previous = previous.filter(|text| text.contains('\r')).map(newlines);
    let previous = normalized_previous.as_deref().or(previous);
    let doc = TextDocument::new(code).map_err(ApplicationError::new)?;
    let decorations =
        DocumentDecorations::new(&doc, marks(code, previous)).map_err(ApplicationError::new)?;
    Ok((doc, decorations))
}

/// Sizes a read-only Document to short listings. Longer listings scroll
/// inside the document, which also owns wrapping, selection and copying.
pub(crate) struct CodeView {
    code: ReadSignal<String>,
    previous: Option<ReadSignal<String>>,
    shown: Option<(String, Option<String>)>,
}
impl CodeView {
    pub(crate) fn new(code: ReadSignal<String>) -> Self {
        Self {
            code,
            previous: None,
            shown: None,
        }
    }
}
impl Component for CodeView {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        let code = cx.read(&self.code)?;
        let previous = self.previous.as_ref().map(|s| cx.read(s)).transpose()?;
        if self
            .shown
            .as_ref()
            .is_some_and(|(text, base)| text == &code && base == &previous)
            && cx.children_adopted()
        {
            return Ok(());
        }
        let (doc, decorations) = source_document(&code, previous.as_deref())?;
        let view = Document::view(doc)
            .style(TextStyle::MonospaceCaption)
            .line_numbers(true)
            .fixed_decorations(decorations);
        cx.request_children(vec![view.key("source-document").with_label("Source code")]);
        self.shown = Some((code, previous));
        Ok(())
    }
    fn measure(&self, cx: &MeasureContext<'_>, space: Constraints) -> Result<Size, RuntimeError> {
        let width = space.width().unwrap_or(400.);
        let style = TextStyle::MonospaceCaption;
        let digit = cx.text("0", None, style)?.size();
        let limit = space.height().unwrap_or(420.).min(420.);
        let code = self.shown.as_ref().map_or("", |(code, _)| code.as_str());
        let rows = code.split('\n').count();
        if rows as f32 * digit.height() >= limit {
            return Ok(Size::new(width, limit)?);
        }
        // Estimate the number column for short listings. Document owns exact
        // glyph metrics, wrapping and scrolling, including at tiny widths.
        let available = (width - cx.metric(MetricRole::ScrollbarLane)).max(0.);
        let gutter = (3. * (digit.width() + cx.metric(MetricRole::ItemGap))).min(available * 0.5);
        let wrap = (available - gutter).max(1.);
        let mut height = 0.;
        for line in code.split('\n') {
            height += cx
                .text(line, Some(wrap), style)?
                .size()
                .height()
                .max(digit.height());
            if height >= limit {
                break;
            }
        }
        Ok(Size::new(width, height.min(limit))?)
    }
    fn inspect(&self) -> ComponentDetails {
        let mut details = ComponentDetails::default();
        if let Some((code, _)) = &self.shown {
            details
                .properties
                .insert("code".into(), InspectValue::Text(code.clone()));
        }
        details
    }
}

type Produce = Rc<dyn Fn() -> String>;

enum Source {
    /// Cut from the source when it is first shown.
    Fixed(Produce),
    Bound(ReadSignal<String>),
}

/// A listing with a button that copies it. It costs nothing until it is shown.
pub(crate) struct CodePanel {
    source: Source,
    previous: Option<ReadSignal<String>>,
    described: bool,
}
impl CodePanel {
    pub(crate) fn new(produce: impl Fn() -> String + 'static) -> Self {
        Self {
            source: Source::Fixed(Rc::new(produce)),
            previous: None,
            described: false,
        }
    }
    pub(crate) fn bound(code: ReadSignal<String>) -> Self {
        Self {
            source: Source::Bound(code),
            previous: None,
            described: false,
        }
    }
    /// Mark new statements in a lesson without changing its copied source.
    pub(crate) fn compared_to(mut self, previous: ReadSignal<String>) -> Self {
        self.previous = Some(previous);
        self
    }
}
impl Component for CodePanel {
    fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
        if self.described {
            return Ok(());
        }
        self.described = true;
        let code = match &self.source {
            Source::Fixed(produce) => cx.signal(newlines(&produce())).read_only(),
            Source::Bound(code) => code.clone(),
        };
        let copied = cx.signal("Copy".to_owned());
        let (text, caption) = (code.clone(), copied.clone());
        let copy = Button::new(copied.read_only(), move |cx| {
            let result = cx.set_clipboard_text(&text.get()?);
            caption.set(match result {
                Ok(()) => "Copied".to_owned(),
                Err(error) => format!("Not copied: {error}"),
            })
        })
        .leading_icon(Icon::Copy);
        let mut view = CodeView::new(code);
        view.previous = self.previous.take();
        cx.request_children(vec![
            Sheet::new([
                Container::new(view.key("code-lines"))
                    .padding(MetricRole::ItemGap)
                    .background_role(ColorRole::Surface)
                    .border_role(ColorRole::PanelBorder)
                    .key("code-surface"),
                Row::new([copy.key("copy-code")]).key("code-actions"),
            ])
            .full()
            .gap(MetricRole::ItemGap)
            .key("code")
            .structural(),
        ]);
        Ok(())
    }
    fn measure_limits(&self, cx: &MeasureContext<'_>) -> Result<SizeLimits, RuntimeError> {
        if cx.is_empty() {
            Ok(SizeLimits::default())
        } else {
            cx.limits(0)
        }
    }
    fn clips_children(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_cover_the_source_and_keep_text_whole() {
        let source =
            "let a = r#\"x \" y\"#; // it's\nlet b = ('\\'', 'ö', \"\\\"{\"); fn f<'a>() {}";
        let tokens = tokens(source);
        assert_eq!(
            tokens
                .iter()
                .map(|(_, range)| &source[range.clone()])
                .collect::<String>(),
            source
        );
        let of = |kind| {
            tokens
                .iter()
                .filter(|token| token.0 == kind)
                .map(|(_, range)| &source[range.clone()])
                .collect::<Vec<_>>()
        };
        assert_eq!(
            of(Kind::Text),
            ["r#\"x \" y\"#", "'\\''", "'ö'", "\"\\\"{\""]
        );
        assert_eq!(of(Kind::Comment), ["// it's"]);
        assert_eq!(of(Kind::Lifetime), ["'a"]);
    }

    #[test]
    fn a_raw_name_is_no_text_and_a_comment_holds_no_braces() {
        let source = "fn card() { let r#type = 1; /* } /* } */ \" */ section(\"a\", r\"}\", cr#\"}\"#) } fn x() {}";
        let syntax = Syntax::new(source);
        let call = (0..syntax.tokens.len())
            .find(|&index| syntax.text(index) == "section")
            .unwrap();
        let body = syntax.function_around(call).unwrap();
        assert!(source[..syntax.tokens[body.end].1.start].ends_with("cr#\"}\"#) "));
        assert!((0..syntax.tokens.len()).any(|index| syntax.word(index) == Some("r#type")));
        let whole: String = tokens(source)
            .iter()
            .map(|token| &source[token.1.clone()])
            .collect();
        assert_eq!(whole, source);
        // An unfinished comment ends with the source, also inside a character.
        for source in ["/* ö", "/* /*", "/", "r#", "'"] {
            let end = tokens(source).last().map(|(_, range)| range.end);
            assert_eq!(end, Some(source.len()), "{source}");
        }
    }

    #[test]
    fn an_implementation_belongs_to_its_type_and_not_to_its_traits() {
        let source = "impl<R: Clone, S> Component for Readout<R, S> { }
impl Clone for Other where Other: Copy { }
impl<F: Fn(u8) -> Vec<Other>> path::To<F> { }
impl Other { }";
        let syntax = Syntax::new(source);
        let count = |name| syntax.items(name).len();
        assert_eq!(count("Readout"), 1);
        assert_eq!(count("Other"), 2);
        assert_eq!(count("To"), 1);
        for name in ["Clone", "Component", "Copy", "R", "Vec", "path"] {
            assert_eq!(count(name), 0, "{name}");
        }
    }

    #[test]
    fn a_place_counts_characters_and_lines_of_either_kind() {
        let source = "let a = 1;\r\n/* åäö */ section(\r\n";
        let at = source.find("section").unwrap();
        assert_eq!(offset(source, 2, 11), Some(at));
        assert_eq!(offset(source, 1, 1), Some(0));
        assert_eq!(offset(source, 9, 1), None);
    }

    #[test]
    fn a_listing_is_the_same_whichever_line_endings_the_checkout_has() {
        let (_, source) = FILES
            .iter()
            .find(|(end, _)| *end == "pages/chips.rs")
            .unwrap();
        let unix = newlines(source);
        let windows = unix.replace('\n', "\r\n");
        let mut cards = 0;
        for (index, text) in unix.lines().enumerate() {
            let Some(at) = text.find("section(") else {
                continue;
            };
            let line = u32::try_from(index + 1).unwrap();
            let column = u32::try_from(text[..at].chars().count() + 1).unwrap();
            let Some(expected) = listing_at(&unix, line, column) else {
                continue;
            };
            cards += 1;
            assert_eq!(
                listing_at(&windows, line, column),
                Some(expected),
                "line {line}"
            );
        }
        assert!(cards > 0, "no card call found");
        let shown = items(&windows, &["tag_editor"]);
        assert!(
            shown.contains("fn tag_editor(") && !shown.contains('\r'),
            "{shown}"
        );
    }

    #[test]
    fn a_listing_keeps_the_statements_that_connect_its_values() {
        let source = "fn card(ui: &Ui) -> Element {
    let slot = Slot::default();
    let shown = slot.clone();
    let other = ui.signal(1);
    slot.set(shown.clone());
    let _ = ui.keep_alive(slot);
    other.set(2);
    cards.push(section(\"b\", \"B\", [label(shown)]));
    section(\"a\", \"A\", [label(shown)])
}";
        let syntax = Syntax::new(source);
        let call = (0..syntax.tokens.len())
            .rfind(|&index| syntax.text(index) == "section")
            .unwrap();
        let body = syntax.function_around(call).unwrap();
        let mut names = BTreeSet::from(["shown".to_owned()]);
        let cut: Vec<_> = syntax
            .slice(body, call, &mut names)
            .into_iter()
            .map(|statement| syntax.cut(statement))
            .collect();
        assert_eq!(
            cut,
            [
                "let slot = Slot::default();",
                "let shown = slot.clone();",
                "slot.set(shown.clone());",
                "let _ = ui.keep_alive(slot);",
            ]
        );
    }

    #[test]
    fn every_color_of_a_listing_reads_well_in_both_themes() {
        use pert_ui::{OpaqueColor, Palette};
        let sample = "let A = call(1, \"hello\"); // comment";
        for palette in [Palette::dark(), Palette::light()] {
            for background in [ColorRole::Surface, ColorRole::SurfaceContainer] {
                let fill = OpaqueColor::try_from(palette.color(background)).unwrap();
                for mark in marks(sample, None) {
                    if let DocumentDecoration::Foreground(_, role) = mark {
                        let color = OpaqueColor::try_from(palette.color(role)).unwrap();
                        let ratio = color.contrast_ratio(fill);
                        assert!(ratio >= 4.5, "{role:?} on {background:?} has {ratio}");
                    }
                }
            }
        }
    }

    #[test]
    fn lesson_marks_use_document_bytes_and_only_flag_changed_statements() {
        use DocumentDecoration::{Foreground, Gutter};
        let code = "fn next() {\n    let x = \"ö⭐\";\n    show(x);\n}";
        let marks = marks(code, Some("fn first() {\nlet x = \"ö⭐\";\n}"));
        let doc = TextDocument::new(code).unwrap();
        assert!(
            marks.iter().any(
                |mark| matches!(mark, Foreground(range, _) if &code[range.clone()] == "\"ö⭐\"")
            )
        );
        let rows: Vec<_> = marks
            .iter()
            .filter_map(|mark| match mark {
                Gutter(row, _) => Some(*row),
                _ => None,
            })
            .collect();
        assert_eq!(rows, [2]);
        assert!(marks.contains(&DocumentDecoration::LineBackground(
            2,
            ColorRole::SurfaceContainer
        )));
        assert_eq!(
            DocumentDecorations::new(&doc, marks).unwrap().revision(),
            doc.revision()
        );
    }

    #[test]
    fn source_document_accepts_windows_line_endings() {
        let (doc, decorations) = source_document(
            "fn main() {\r\n    let x = 1;\r\n}\r\n",
            Some("fn main() {}\r\n"),
        )
        .unwrap();
        assert_eq!(decorations.revision(), doc.revision());
        assert!(!doc.to_string().contains('\r'));
    }

    #[test]
    fn a_slice_keeps_what_the_example_depends_on_and_nothing_else() {
        let source = "fn f() {\n    let a = 1;\n    let unrelated = 2;\n    // Doubled.\n    let b = a * 2;\n    let mut list = Vec::new();\n    for x in 0..b {\n        list.push(x);\n    }\n    done(list)\n}";
        let syntax = Syntax::new(source);
        let call = (0..syntax.tokens.len())
            .find(|&index| syntax.text(index) == "done")
            .unwrap();
        let body = syntax.function_around(call).unwrap();
        let mut names = BTreeSet::from(["list".to_owned()]);
        let slice: Vec<_> = syntax
            .slice(body, call, &mut names)
            .into_iter()
            .map(|statement| syntax.cut(statement))
            .collect();
        assert_eq!(
            slice,
            [
                "let a = 1;",
                "// Doubled.\nlet b = a * 2;",
                "let mut list = Vec::new();",
                "for x in 0..b {\n    list.push(x);\n}",
            ]
        );
    }

    #[test]
    fn items_find_functions_constants_and_types_with_their_impls() {
        let source = "const N: u8 = 1;\npub(crate) struct Dial { on: bool }\nimpl Component for Dial {\n    fn paint(&self) {}\n}\nfn other() -> Dial { Dial { on: true } }\n";
        assert_eq!(items(source, &["N"]), "const N: u8 = 1;");
        assert_eq!(
            items(source, &["Dial"]),
            "struct Dial { on: bool }\n\nimpl Component for Dial {\n    fn paint(&self) {}\n}"
        );
        assert_eq!(items(source, &["missing"]), "");
    }
}
