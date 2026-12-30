//! What changed between two texts: whole lines, then the words inside them.

use std::ops::Range;

use imara_diff::{Algorithm, Diff, InternedInput};

use crate::lines::{Span, Spans, Text};

/// Lines `old` became lines `new`. One of them may be empty.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hunk {
    pub old: Range<u32>,
    pub new: Range<u32>,
}

/// In [`map_lines`]: the line isn't in the newer text.
pub const GONE: u32 = u32::MAX;

/// Line breaks don't count: a file saved with others has no changed lines.
pub fn hunks(old: &Text, new: &Text) -> Vec<Hunk> {
    let mut input: InternedInput<&str> = InternedInput::default();
    input.update_before(old.iter());
    input.update_after(new.iter());
    let mut diff = Diff::compute(Algorithm::Histogram, &input);
    diff.postprocess_lines(&input);
    diff.hunks().map(|h| Hunk { old: h.before, new: h.after }).collect()
}

/// Where each line of `from` is in `to`, [`GONE`] if it isn't there.
pub fn map_lines(from: &Text, to: &Text) -> Vec<u32> {
    map(from.len(), hunks(from, to).into_iter())
}

/// The same for lines of which only these numbers are known.
pub fn map_numbers(from: &[u32], to: &[u32]) -> Vec<u32> {
    let mut input: InternedInput<u32> = InternedInput::default();
    input.update_before(from.iter().copied());
    input.update_after(to.iter().copied());
    let mut diff = Diff::compute(Algorithm::Histogram, &input);
    diff.postprocess_no_heuristic(&input);
    map(from.len(), diff.hunks().map(|h| Hunk { old: h.before, new: h.after }))
}

fn map(count: usize, hunks: impl Iterator<Item = Hunk>) -> Vec<u32> {
    let mut map = Vec::with_capacity(count);
    let mut shift = 0i64;
    for h in hunks {
        while (map.len() as u32) < h.old.start {
            map.push((map.len() as i64 + shift) as u32);
        }
        map.resize(h.old.end as usize, GONE);
        shift = h.new.end as i64 - h.old.end as i64;
    }
    while map.len() < count {
        map.push((map.len() as i64 + shift) as u32);
    }
    map
}

/// Hunks longer than this are seen as rewritten: their words aren't compared.
const MAX_LINES: u32 = 120;
/// How much of the text has to stay for the changed words to be worth marking.
const ENOUGH: f64 = 0.4;

/// The words that differ inside changed lines: of the old text, of the new.
pub fn words(old: &Text, new: &Text, hunks: &[Hunk]) -> (Spans, Spans) {
    let (mut a, mut b) = (Vec::new(), Vec::new());
    for h in hunks {
        if h.old.is_empty() || h.new.is_empty() || h.old.len() as u32 > MAX_LINES || h.new.len() as u32 > MAX_LINES {
            continue;
        }
        let (x, y) = (cut(old, &h.old), cut(new, &h.new));
        let mut input: InternedInput<&str> = InternedInput::default();
        input.update_before(x.iter().map(|w| w.text));
        input.update_after(y.iter().map(|w| w.text));
        let diff = Diff::compute(Algorithm::Myers, &input);
        let weight = |w: &[Word], keep: &dyn Fn(usize) -> bool| {
            w.iter().enumerate().filter(|(i, w)| keep(*i) && !w.is_space()).map(|(_, w)| w.text.len()).sum::<usize>() as f64
        };
        let same = weight(&y, &|i| !diff.is_added(i as u32));
        let most = weight(&x, &|_| true).max(weight(&y, &|_| true));
        if same < most * ENOUGH {
            continue;
        }
        mark(old, &x, &|i| diff.is_removed(i as u32), &mut a);
        mark(new, &y, &|i| diff.is_added(i as u32), &mut b);
    }
    (Spans::from_sorted(old.len(), a), Spans::from_sorted(new.len(), b))
}

struct Word<'a> {
    text: &'a str,
    line: u32,
    /// Bytes from the line's start.
    start: usize,
}

impl Word<'_> {
    fn is_space(&self) -> bool {
        self.text.trim().is_empty()
    }
}

/// Words, runs of spaces and single signs, with a break after each line.
fn cut<'a>(text: &'a Text, lines: &Range<u32>) -> Vec<Word<'a>> {
    let mut out = Vec::new();
    for line in lines.clone() {
        let s = text.line(line as usize);
        let kind = |c: char| if c.is_alphanumeric() || c == '_' { 0 } else if c.is_whitespace() { 1 } else { 2 };
        let mut from = 0;
        let mut last = None;
        for (i, c) in s.char_indices() {
            let k = kind(c);
            if last.is_some_and(|l| l != k || k == 2) {
                out.push(Word { text: &s[from..i], line, start: from });
                from = i;
            }
            last = Some(k);
        }
        if from < s.len() {
            out.push(Word { text: &s[from..], line, start: from });
        }
        out.push(Word { text: "\n", line, start: s.len() });
    }
    out
}

fn mark(text: &Text, words: &[Word], differs: &dyn Fn(usize) -> bool, out: &mut Vec<(u32, Span)>) {
    let mut i = 0;
    while i < words.len() {
        let line = words[i].line;
        let end = words[i..].iter().position(|w| w.line != line).map_or(words.len(), |n| i + n);
        let s = text.line(line as usize);
        let mut pieces: Vec<Range<usize>> = Vec::new();
        for (k, w) in words.iter().enumerate().take(end).skip(i) {
            if w.text == "\n" || !differs(k) {
                continue;
            }
            let to = w.start + w.text.len();
            match pieces.last_mut() {
                // Two marks with nothing but a space between them are one.
                Some(p) if s[p.end..w.start].trim().is_empty() => p.end = to,
                _ => pieces.push(w.start..to),
            }
        }
        let marked: usize = pieces.iter().map(|p| p.len()).sum();
        // A line that is new nearly from end to end says nothing by its words.
        if marked * 10 < s.trim().len() * 8 {
            for p in pieces.iter().filter(|p| !s[(*p).clone()].trim().is_empty()) {
                let start = utf16(&s[..p.start]);
                out.push((line, Span { start, len: utf16(&s[p.clone()]), kind: 0 }));
            }
        }
        i = end;
    }
}

pub(crate) fn utf16(s: &str) -> u32 {
    if s.is_ascii() { s.len() as u32 } else { s.encode_utf16().count() as u32 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: &str) -> Text {
        Text::new(s.into())
    }

    #[test]
    fn hunks_say_what_became_what() {
        let h = hunks(&t("a\nb\nc\nd\n"), &t("a\nB\nc\nd\ne\n"));
        assert_eq!(h, [Hunk { old: 1..2, new: 1..2 }, Hunk { old: 4..4, new: 4..5 }]);
        assert!(hunks(&t("a\nb"), &t("a\r\nb\r\n")).is_empty());
    }

    #[test]
    fn a_new_function_is_marked_from_its_first_line() {
        let h = hunks(&t("fn a() {\n    1\n}\n\nfn c() {\n    3\n}\n"), &t("fn a() {\n    1\n}\n\nfn b() {\n    2\n}\n\nfn c() {\n    3\n}\n"));
        assert_eq!(h, [Hunk { old: 4..4, new: 4..8 }]);
    }

    #[test]
    fn lines_are_followed_from_text_to_text() {
        assert_eq!(map_lines(&t("a\nb\nc\nd"), &t("x\na\nc\nd\ny")), [1, GONE, 2, 3]);
        assert_eq!(map_lines(&t("a\nb"), &t("a\nb")), [0, 1]);
        assert_eq!(map_lines(&t("a\nb"), &t("")), [GONE, GONE]);
    }

    #[test]
    fn only_the_words_that_differ_are_marked() {
        let (old, new) = (t("let ключ = one(a, b);\n"), t("let ключ = two(a, b);\n"));
        let (a, b) = words(&old, &new, &hunks(&old, &new));
        assert_eq!(a.of(0), [Span { start: 11, len: 3, kind: 0 }]);
        assert_eq!(b.of(0), [Span { start: 11, len: 3, kind: 0 }]);
        let (old, new) = (t("let a = 1;\n"), t("return nothing.at_all()\n"));
        let (a, b) = words(&old, &new, &hunks(&old, &new));
        assert!(a.of(0).is_empty() && b.of(0).is_empty());
    }
}
