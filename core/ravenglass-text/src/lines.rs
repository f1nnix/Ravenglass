//! A text cut into lines, and what is marked in them.

use memchr::{memchr_iter, memchr2};

use crate::doc::decode;

/// Columns a tab goes to: the next multiple of this.
pub const TAB: u32 = 4;

/// A line without its line break.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Line {
    /// UTF-8 bytes in the text.
    pub start: u32,
    pub end: u32,
    /// How many cells of a monospaced font it takes.
    pub cols: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Text {
    utf8: String,
    lines: Vec<Line>,
}

impl Text {
    pub fn new(utf8: String) -> Text {
        let bytes = utf8.as_bytes();
        let mut lines = Vec::with_capacity(bytes.len() / 32 + 1);
        let mut start = 0;
        let mut add = |start: usize, mut end: usize| {
            if end > start && bytes[end - 1] == b'\r' {
                end -= 1;
            }
            lines.push(Line { start: start as u32, end: end as u32, cols: columns(&utf8[start..end]) });
        };
        for end in memchr_iter(b'\n', bytes) {
            add(start, end);
            start = end + 1;
        }
        if start < bytes.len() {
            add(start, bytes.len());
        }
        Text { utf8, lines }
    }

    /// Of a file; `None` if that isn't text.
    pub fn read(bytes: &[u8]) -> Option<Text> {
        decode(bytes).map(Text::new)
    }

    pub fn as_str(&self) -> &str {
        &self.utf8
    }

    pub fn len(&self) -> usize {
        self.lines.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    pub fn lines(&self) -> &[Line] {
        &self.lines
    }

    pub fn line(&self, i: usize) -> &str {
        self.lines.get(i).map_or("", |l| &self.utf8[l.start as usize..l.end as usize])
    }

    pub fn iter(&self) -> impl Iterator<Item = &str> {
        self.lines.iter().map(|l| &self.utf8[l.start as usize..l.end as usize])
    }

    /// The line that says where line `i` is: the closest one above it that is
    /// indented less and names something (a function, a class, a heading).
    pub fn scope(&self, i: usize) -> Option<usize> {
        let indent = |l: &str| l.len() - l.trim_start().len();
        let here = (i..self.len()).map(|k| self.line(k)).find(|l| !l.trim().is_empty())?;
        let mut limit = indent(here);
        let mut found = None;
        for k in (0..i.min(self.len())).rev().take(5000) {
            let l = self.line(k);
            if limit == 0 {
                break;
            }
            let names = l.trim_start().starts_with(|c: char| c.is_alphabetic() || c == '_' || c == '#' || c == '@');
            if names && indent(l) < limit {
                limit = indent(l);
                found = Some(k);
                // The function is worth more than the `if` inside it.
                let head = l.trim_start();
                if !["if", "else", "for", "while", "match", "switch", "case", "do", "try", "guard", "with"]
                    .iter()
                    .any(|w| head.strip_prefix(w).is_some_and(|r| !r.starts_with(|c: char| c.is_alphanumeric() || c == '_')))
                {
                    break;
                }
            }
        }
        found
    }
}

pub(crate) fn columns(line: &str) -> u32 {
    if line.is_ascii() && memchr2(b'\t', b'\0', line.as_bytes()).is_none() {
        return line.len() as u32;
    }
    line.chars().fold(0, |at, c| at + if c == '\t' { TAB - at % TAB } else { cells(c) })
}

fn cells(c: char) -> u32 {
    match c as u32 {
        0..0x300 => 1,
        0x300..=0x36F | 0x200B..=0x200F | 0xFE00..=0xFE0F => 0,
        0x1100..=0x115F | 0x2E80..=0xA4CF | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF | 0xFE30..=0xFE6F | 0xFF00..=0xFF60 | 0xFFE0..=0xFFE6 | 0x1F300..=0x1FAFF | 0x20000..=0x3FFFD => 2,
        _ => 1,
    }
}

/// A marked piece of a line, in UTF-16 units from the line's start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub start: u32,
    pub len: u32,
    pub kind: u8,
}

/// The marks of every line, one after another.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Spans {
    /// Where each line's marks begin in `items`, and one more for the end;
    /// empty if nothing is marked.
    pub firsts: Vec<u32>,
    pub items: Vec<Span>,
}

impl Spans {
    pub fn of(&self, line: usize) -> &[Span] {
        match (self.firsts.get(line), self.firsts.get(line + 1)) {
            (Some(&a), Some(&b)) => &self.items[a as usize..b as usize],
            _ => &[],
        }
    }

    /// From marks sorted by line.
    pub fn from_sorted(lines: usize, marks: Vec<(u32, Span)>) -> Spans {
        if marks.is_empty() {
            return Spans::default();
        }
        let mut firsts = Vec::with_capacity(lines + 1);
        let mut items = Vec::with_capacity(marks.len());
        let mut marks = marks.into_iter().peekable();
        for line in 0..lines as u32 {
            firsts.push(items.len() as u32);
            while let Some((_, span)) = marks.next_if(|(l, _)| *l <= line) {
                items.push(span);
            }
        }
        firsts.push(items.len() as u32);
        Spans { firsts, items }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_have_no_breaks_and_know_their_width() {
        let t = Text::new("a\r\n\tбв\n\n日本".into());
        assert_eq!(t.iter().collect::<Vec<_>>(), ["a", "\tбв", "", "日本"]);
        assert_eq!(t.lines().iter().map(|l| l.cols).collect::<Vec<_>>(), [1, 6, 0, 4]);
        assert_eq!(Text::new("a\n".into()).len(), 1);
        assert_eq!(Text::new(String::new()).len(), 0);
    }

    #[test]
    fn a_scope_is_the_function_around_a_line() {
        let t = Text::new("impl A {\n    fn go() {\n        if x {\n            one();\n        }\n    }\n}\n".into());
        assert_eq!(t.scope(3), Some(1));
        assert_eq!(t.scope(1), Some(0));
        assert_eq!(t.scope(0), None);
    }
}
