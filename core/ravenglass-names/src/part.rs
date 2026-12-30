//! The part of a file that says what a name in it is: its own item, and the
//! first lines of what that is in, one inside the other. The parser gets only
//! that: a file of a megabyte takes it a tenth of a second.
//!
//! It goes by how the lines are indented. Where that says something else than
//! the code, the parser meets an error, and the file is parsed whole.

use memchr::memchr_iter;

use ravenglass_text::highlight::{HighlightState, TokenKind, highlight_line};

use crate::define::LONG;
use crate::languages::Lang;

struct Line {
    start: usize,
    /// With the line break.
    end: usize,
    /// `None`: nothing is in it, or only a comment.
    indent: Option<usize>,
}

/// More of one item isn't looked at.
const MOST: usize = 3000;

/// What to parse to tell what is at `places`, in the order of the file.
/// Places in functions are passed over: nobody sees those names from outside.
/// `None`: the lines don't say.
pub(crate) fn around(lang: Lang, text: &str, places: &[usize]) -> Option<Vec<tree_sitter::Range>> {
    let bytes = text.as_bytes();
    let mut lines = Vec::with_capacity(bytes.len() / 24);
    let mut start = 0;
    for end in memchr_iter(b'\n', bytes).map(|i| i + 1).chain(Some(bytes.len())) {
        lines.push(Line { start, end, indent: indent(lang, &text[start..end]) });
        start = end;
    }
    let mut part = Part { lang, text, lines, kept: Vec::new() };
    part.kept.resize(part.lines.len(), false);
    // `<?php`, `package`: a file may begin with what everything after needs.
    if lang == Lang::Php {
        part.kept[..part.lines.len().min(3)].iter_mut().filter(|_| text.starts_with("<?php")).take(1).for_each(|k| *k = true);
    }
    let mut unsure = Vec::new();
    for at in places {
        let line = part.lines.partition_point(|l| l.end <= *at).min(part.lines.len() - 1);
        // `self.total = 1` makes a field, in whatever function.
        if !is_remark(lang, part.line(line)) && part.keep(line, bytes[..*at].ends_with(b".")).is_none() {
            unsure.push(*at);
        }
    }
    // Code in quotes, for a test, is indented as it likes.
    if !unsure.is_empty() {
        for at in in_code(lang, text, &unsure) {
            // Not as sure as the whole file, which is soon parsed if it
            // isn't very long.
            if text.len() < LONG || !lang.has_braces() {
                return None;
            }
            part.whole(part.lines.partition_point(|l| l.end <= at).min(part.lines.len() - 1))?;
        }
    }
    Some(part.ranges())
}

/// Those of the places that aren't in a text between quotes or in a comment.
/// To colour a file takes a tenth of the time to parse it.
fn in_code(lang: Lang, text: &str, places: &[usize]) -> Vec<usize> {
    let mut out = Vec::new();
    let mut state = HighlightState::default();
    let mut places = places.iter().peekable();
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        let end = start + line.len();
        let tokens = highlight_line(line.trim_end_matches(['\n', '\r']), lang.colours(), &mut state);
        while let Some(at) = places.next_if(|p| **p < end) {
            let unit = line[..at - start].encode_utf16().count();
            if !tokens.iter().any(|t| t.range.contains(&unit) && matches!(t.kind, TokenKind::String | TokenKind::Comment)) {
                out.push(*at);
            }
        }
        if places.peek().is_none() {
            break;
        }
        start = end;
    }
    out
}

fn is_remark(lang: Lang, line: &str) -> bool {
    ["//", "/*", "* ", "*/"].iter().any(|c| line.starts_with(c))
        || match lang {
            Lang::Python | Lang::Ruby | Lang::Bash | Lang::Php => line.starts_with('#'),
            // `#if` asks for a name, `#define` gives one.
            Lang::C | Lang::Cpp | Lang::CSharp | Lang::Swift => line.strip_prefix('#').is_some_and(|l| !l.trim_start().starts_with("define")),
            _ => false,
        }
}

fn indent(lang: Lang, line: &str) -> Option<usize> {
    let rest = line.trim_start();
    let is_aside = rest.is_empty()
        || is_remark(lang, rest)
        || rest.starts_with('#') && !matches!(lang, Lang::JavaScript | Lang::TypeScript | Lang::Tsx)
        || rest.starts_with('@') && !rest.contains(['(', ' '])
        // `private:`, and in Ruby just `private`
        || matches!(lang, Lang::Cpp | Lang::Ruby) && matches!(word(rest), "public" | "private" | "protected" | "signals" | "module_function") && rest[word(rest).len()..].trim_matches([':', ' ', '\r', '\n']).is_empty();
    // A tab is as good as four spaces: a file has one or the other.
    (!is_aside).then(|| line[..line.len() - rest.len()].bytes().map(|b| if b == b'\t' { 4 } else { 1 }).sum())
}

/// The end of what began in a line above.
fn closes(line: &str) -> bool {
    line.starts_with(['}', ')', ']', '>']) || matches!(word(line), "end" | "fi" | "done" | "esac")
}

fn word(line: &str) -> &str {
    &line[..line.find(|c: char| !c.is_alphanumeric() && c != '_').unwrap_or(line.len())]
}

/// It can't be the first line of an item.
fn goes_on(line: &str) -> bool {
    closes(line) || line.starts_with(['{', ':', '.', '-', '?', '=', ',', '&', '|']) || matches!(word(line), "where" | "throws" | "extends" | "implements" | "permits" | "with" | "satisfies")
}

/// Such lines stand only in functions: what is in them is in the function.
fn is_flow(lang: Lang, line: &str) -> bool {
    let line = line.trim_start_matches(['}', ' ']);
    matches!(
        word(line),
        "if" | "else" | "for" | "while" | "loop" | "match" | "switch" | "case" | "default" | "guard" | "do" | "try" | "catch" | "finally" | "elif" | "elsif" | "unless" | "until" | "except" | "rescue" | "ensure" | "begin"
            | "when" | "select" | "foreach" | "defer" | "return" | "unsafe" | "repeat"
    ) && !line.starts_with("unsafe impl")
        && !line.starts_with("unsafe fn")
        && !line.starts_with("unsafe trait")
        && !line.starts_with("unsafe extern")
        || line.starts_with('.')
        || lang == Lang::Rust && line.trim_end().ends_with("=> {")
}

/// Something is in the lines after it.
fn opens(lang: Lang, line: &str) -> bool {
    let code = line.find(if lang.has_braces() { " //" } else { " #" }).map_or(line, |i| line[..i].trim_end());
    if lang == Lang::Ruby && (matches!(word(line), "module" | "class" | "def" | "begin") || code.ends_with(" do")) {
        return true;
    }
    code.ends_with(['{', '(', '[', '<', ',', '=', ':', '>', '|', '}']) || code.ends_with("*/")
}

/// By the first lines of an item, up to where its body begins.
fn is_function(lang: Lang, head: &str) -> bool {
    let has = |w: &str| head.match_indices(w).any(|(i, _)| !head[..i].ends_with(|c: char| c.is_alphanumeric() || c == '_' || c == '.') && !head[i + w.len()..].starts_with(|c: char| c.is_alphanumeric() || c == '_'));
    match lang {
        Lang::Rust => has("fn"),
        Lang::Go => has("func"),
        Lang::Swift => ["func", "init", "deinit", "subscript", "get", "set", "didSet", "willSet"].iter().any(|w| has(w)) || (has("var") || has("let")) && !has("case"),
        Lang::Kotlin => !has("class") && ["fun", "init", "constructor", "get", "set"].iter().any(|w| has(w)),
        Lang::Python | Lang::Ruby => has("def"),
        Lang::Php => has("function") || has("fn"),
        Lang::TypeScript | Lang::Tsx | Lang::JavaScript => has("function") || head.trim_end().ends_with("=> {") || head.contains('(') && head.trim_end().ends_with(") {") && !has("class"),
        Lang::C | Lang::Cpp | Lang::Java | Lang::CSharp => head.contains('(') && !["class", "struct", "enum", "union", "namespace", "interface", "record", "extern"].iter().any(|w| has(w)),
        Lang::Bash | Lang::Other => false,
    }
}

impl Lang {
    fn has_braces(self) -> bool {
        !matches!(self, Lang::Python | Lang::Ruby | Lang::Bash | Lang::Other)
    }

    /// `if` may stand outside of functions.
    fn has_loose_code(self) -> bool {
        self.is_script() || matches!(self, Lang::Python | Lang::Ruby | Lang::Bash | Lang::Php)
    }

    fn is_script(self) -> bool {
        matches!(self, Lang::JavaScript | Lang::TypeScript | Lang::Tsx)
    }
}

struct Part<'a> {
    lang: Lang,
    text: &'a str,
    lines: Vec<Line>,
    kept: Vec<bool>,
}

impl Part<'_> {
    fn line(&self, i: usize) -> &str {
        self.text[self.lines[i].start..self.lines[i].end].trim()
    }

    fn keep(&mut self, line: usize, in_functions: bool) -> Option<()> {
        let own = self.lines[line].indent.unwrap_or(0);
        let first = self.first(line, own);
        // What it is in, the closest first.
        let mut heads: Vec<(usize, usize, usize)> = Vec::new();
        let mut most = own.min(self.lines[first].indent.unwrap_or(own));
        let mut i = first;
        let (mut has_flow, mut is_odd) = (false, false);
        while most > 0 && i > 0 {
            i -= 1;
            let Some(indent) = self.lines[i].indent.filter(|n| *n < most) else { continue };
            most = indent;
            let is_flow = is_flow(self.lang, self.line(i));
            let head = if is_flow { i } else { self.first(i, indent) };
            // What an object in a function has is seen where the object is.
            let may_be_seen = in_functions || self.lang.is_script() && !heads.is_empty();
            if !may_be_seen && (is_flow && !self.lang.has_loose_code() || is_function(self.lang, &self.text[self.lines[head].start..self.lines[i].end])) {
                return Some(());
            }
            if is_flow {
                has_flow = true;
                continue;
            }
            // Text between quotes, or code that isn't indented as it should
            // be. It doesn't matter if all of it is in a function.
            if !opens(self.lang, self.line(i)) {
                is_odd = true;
                continue;
            }
            heads.push((head, i, indent));
            i = head;
        }
        if is_odd {
            return None;
        }
        if self.lang == Lang::Python {
            // In a text between three quotes.
            let from = heads.first().map_or(0, |h| self.lines[h.1].end);
            let text = &self.text[from..self.lines[line].start];
            let is_quoted = text.matches("\"\"\"").count() % 2 == 1 || text.matches("'''").count() % 2 == 1;
            // Without the `if` its lines would be indented for nothing.
            if is_quoted || has_flow {
                return None;
            }
        }
        self.kept[first..=line].fill(true);
        self.item(line, own);
        for (head, i, indent) in heads {
            self.kept[head..=i].fill(true);
            self.close(line + 1, indent);
        }
        Some(())
    }

    /// Keeps all of what stands at the edge of the file around `line`.
    fn whole(&mut self, line: usize) -> Option<()> {
        let edge = (0..=line).rev().find(|i| self.lines[*i].indent == Some(0) && !goes_on(self.line(*i)))?;
        let end = (line + 1..self.lines.len()).find(|i| self.lines[*i].indent == Some(0) && !goes_on(self.line(*i))).unwrap_or(self.lines.len());
        let first = self.first(edge, 0);
        self.kept[first..end].fill(true);
        Some(())
    }

    /// Where what `line` belongs to begins: `fn open(⏎ path: &str,⏎ ) {`.
    fn first(&self, line: usize, own: usize) -> usize {
        let mut i = line;
        while i > 0 && (goes_on(self.line(i)) || self.lines[i].indent.is_some_and(|n| n > own)) && self.lines[i - 1].indent.is_some() && line - i < 200 {
            i -= 1;
        }
        // `static int⏎open(…)`
        if matches!(self.lang, Lang::C | Lang::Cpp | Lang::Java | Lang::CSharp) {
            let ends = |i: usize| self.line(i).ends_with([';', '}', '{', ',', ':', '(']);
            while i > 0 && self.lines[i - 1].indent == Some(own) && !ends(i - 1) {
                i -= 1;
            }
        }
        i
    }

    /// Keeps the item from `line` on, without what is in its braces.
    fn item(&mut self, line: usize, own: usize) {
        let has_braces = self.lang.has_braces();
        let mut is_body = has_braces && self.line(line).ends_with('{');
        for i in line + 1..self.lines.len().min(line + MOST) {
            let Some(indent) = self.lines[i].indent else {
                continue;
            };
            let text = self.line(i);
            if indent > own {
                self.kept[i] |= !is_body;
                continue;
            }
            if indent < own || !goes_on(text) {
                return;
            }
            is_body = has_braces && text.ends_with('{');
            self.kept[i] = true;
        }
    }

    /// Keeps the end of what began with `indent` before `from`.
    fn close(&mut self, from: usize, indent: usize) {
        for i in from..self.lines.len() {
            if self.lines[i].indent.is_some_and(|n| n <= indent) {
                let text = self.line(i);
                if self.lines[i].indent != Some(indent) || !closes(text) {
                    return;
                }
                let is_last = !text.ends_with(['{', '(', '[']);
                self.kept[i] = true;
                if is_last {
                    return;
                }
            }
        }
    }

    fn ranges(&self) -> Vec<tree_sitter::Range> {
        let mut out: Vec<tree_sitter::Range> = Vec::new();
        for (row, line) in self.lines.iter().enumerate().filter(|(i, _)| self.kept[*i]) {
            let end_point = tree_sitter::Point { row: row + 1, column: 0 };
            match out.last_mut() {
                Some(last) if last.end_byte == line.start => (last.end_byte, last.end_point) = (line.end, end_point),
                _ => out.push(tree_sitter::Range { start_byte: line.start, end_byte: line.end, start_point: tree_sitter::Point { row, column: 0 }, end_point }),
            }
        }
        // The last line has no line break.
        if let Some(last) = out.last_mut().filter(|l| l.end_byte == self.text.len()) {
            let line = &self.lines[self.lines.len() - 1];
            last.end_point = tree_sitter::Point { row: self.lines.len() - 1, column: line.end - line.start };
        }
        out
    }
}
