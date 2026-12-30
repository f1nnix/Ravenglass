//! What can be folded: a line and everything that is indented under it.
//!
//! Only the indents are looked at, so it works for any language, and for one
//! that isn't known. The line that closes a block (`}`) is indented as the one
//! that begins it, so it isn't in the block and stays to be seen.

use std::ops::Range;

use crate::lines::Text;

/// `head` is seen when the block is folded, the lines up to `end` aren't.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Block {
    pub head: u32,
    pub end: u32,
    /// Cells before the text of `head`: where the block's edge is drawn.
    pub indent: u32,
}

impl Block {
    /// The line isn't seen when the block is folded.
    pub fn hides(&self, line: u32) -> bool {
        self.head < line && line < self.end
    }

    fn holds(&self, line: u32) -> bool {
        self.head <= line && line < self.end
    }
}

/// The blocks of a text by their first line; one is wholly in another or
/// wholly out of it.
pub(crate) fn blocks(text: &Text) -> Vec<Block> {
    let mut out = Vec::new();
    // The lines that may still have something under them.
    let mut open: Vec<(u32, u32)> = Vec::new();
    let mut last = 0;
    let mut close = |open: &mut Vec<(u32, u32)>, indent: u32, last: u32| {
        while let Some((head, own)) = open.pop_if(|o| o.1 >= indent) {
            if last > head {
                out.push(Block { head, end: last + 1, indent: own });
            }
        }
    };
    for (i, line) in (0u32..).zip(text.iter()) {
        let Some(indent) = indent(line) else { continue };
        // `#if` and a line commented out stand at the edge wherever they are.
        if indent == 0 && line.starts_with('#') && open.last().is_some_and(|o| o.1 > 0) {
            continue;
        }
        close(&mut open, indent, last);
        open.push((i, indent));
        last = i;
    }
    close(&mut open, 0, last);
    out.sort_unstable_by_key(|b| b.head);
    out
}

/// Cells before a line's text, `None` if it has none.
fn indent(line: &str) -> Option<u32> {
    let text = line.trim_start();
    (!text.is_empty()).then(|| crate::lines::columns(&line[..line.len() - text.len()]))
}

/// The block to fold for a reader of these lines: one that begins in them,
/// or the one they are a note over, or the smallest they are in.
pub fn near<'a>(blocks: &'a [Block], text: &Text, lines: Range<u32>) -> Option<&'a Block> {
    let first = blocks.get(blocks.partition_point(|b| b.head < lines.start)).filter(|b| b.head < lines.end);
    let is_note = |l: u32| ["//", "/*", "*", "#", "--", "@", ";"].iter().any(|s| text.line(l as usize).trim_start().starts_with(s));
    let under = || lines.clone().all(is_note).then(|| beginning(blocks, lines.end)).flatten().filter(|_| !lines.is_empty());
    first.or_else(under).or_else(|| around(blocks, lines.start))
}

/// All of what is defined at a line: the notes over it, what is under it, and
/// the line that closes it.
pub fn whole(text: &Text, line: u32) -> Range<u32> {
    let of = |l: u32| (l < text.len() as u32).then(|| indent(text.line(l as usize))).flatten();
    let begins = |l: u32, with: &[&str]| with.iter().any(|w| text.line(l as usize).trim_start().starts_with(w));
    let Some(own) = of(line) else { return line..line + 1 };
    let is_note = |l: u32| of(l).is_some_and(|i| i == own && begins(l, &["//", "/*", "*", "#", "--", "@", ";"]) || i == own + 1 && begins(l, &["*"]));
    let start = (0..line).rev().take_while(|l| is_note(*l)).last().unwrap_or(line);
    let mut end = line + 1;
    for l in line + 1..text.len() as u32 {
        match of(l) {
            None => {}
            // `) -> Order {`, `{` in a line of its own, `}`
            Some(i) if i > own || i == own && begins(l, &["}", ")", "]", "{", "end"]) => end = l + 1,
            Some(_) => break,
        }
    }
    start..end
}

fn around(blocks: &[Block], line: u32) -> Option<&Block> {
    let before = blocks.partition_point(|b| b.head <= line);
    blocks[..before].iter().rev().find(|b| b.holds(line))
}

pub fn beginning(blocks: &[Block], head: u32) -> Option<&Block> {
    blocks.binary_search_by_key(&head, |b| b.head).ok().map(|i| &blocks[i])
}

/// What to fold so that only the names are left: a class is opened for its
/// functions, a function isn't.
pub fn outline(blocks: &[Block], text: &Text) -> Vec<u32> {
    const HOLDERS: [&str; 14] = ["class", "struct", "impl", "enum", "extension", "namespace", "mod", "module", "interface", "trait", "protocol", "object", "record", "actor"];
    let is_holder = |head: u32| {
        // Not its arguments, or a function that takes a class would be one.
        let line = text.line(head as usize).split(['(', '=', '"', '\'']).next().unwrap_or_default();
        line.split(|c: char| !c.is_alphanumeric() && c != '_').any(|w| HOLDERS.contains(&w))
    };
    let mut out = Vec::new();
    let mut after = 0;
    for (i, b) in blocks.iter().enumerate() {
        if b.head < after {
            continue;
        }
        let has_inner = blocks.get(i + 1).is_some_and(|n| b.hides(n.head));
        if !(has_inner && is_holder(b.head)) {
            out.push(b.head);
            after = b.end;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_definition_is_taken_with_its_notes_and_its_end() {
        let t = Text::new("use a;\n\n/// It pays.\n#[test]\nfn pay(\n    a: A,\n) -> B {\n    one();\n\n    two();\n}\n\nfn next() {}\nlet x = 1;\n".into());
        assert_eq!(whole(&t, 4), 2..11);
        assert_eq!(whole(&t, 12), 12..13);
        let c = Text::new("  /**\n   * Pays.\n   */\n  void pay()\n  {\n    one();\n  }\n  int n;\n".into());
        assert_eq!(whole(&c, 3), 0..7);
    }

    fn of(text: &str) -> (Text, Vec<Block>) {
        let t = Text::new(text.into());
        let b = blocks(&t);
        (t, b)
    }

    fn lines(b: &[Block]) -> Vec<(u32, u32, u32)> {
        b.iter().map(|b| (b.head, b.end, b.indent)).collect()
    }

    const CODE: &str = "impl A {\n    fn go(\n        x: u8,\n    ) {\n        if x {\n\n            one();\n        }\n    }\n\n    fn stop() {\n        two();\n    }\n}\n";

    #[test]
    fn a_block_is_a_line_and_what_is_indented_under_it() {
        assert_eq!(lines(&of(CODE).1), [(0, 13, 0), (1, 3, 4), (3, 8, 4), (4, 7, 8), (10, 12, 4)]);
        assert_eq!(lines(&of("a:\n\tb:\n\t\t- c\n\n\nd: 1\n").1), [(0, 3, 0), (1, 3, 4)]);
        assert!(of("one\ntwo\n\nthree\n").1.is_empty());
        assert!(of("").1.is_empty());
    }

    #[test]
    fn what_stands_at_the_edge_does_not_end_a_block() {
        assert_eq!(lines(&of("void a() {\n    b();\n#if X\n    c();\n#endif\n}\n").1), [(0, 4, 0)]);
        assert_eq!(lines(&of("def a():\n    b()\n# of c\ndef c():\n    d()\n").1), [(0, 2, 0), (3, 5, 0)]);
    }

    #[test]
    fn the_smallest_block_is_folded() {
        let b = of(CODE).1;
        let head = |line| around(&b, line).map(|b| b.head);
        assert_eq!([head(6), head(4), head(7), head(9), head(13)], [Some(4), Some(4), Some(3), Some(0), None]);
        assert_eq!((beginning(&b, 3).map(|b| b.end), beginning(&b, 5)), (Some(8), None));
    }

    #[test]
    fn a_change_folds_what_it_is_about() {
        let (t, b) = of("import a\n\nstruct S {\n    /// One.\n    fn one() {\n        a();\n        b();\n    }\n}\n");
        let head = |lines| near(&b, &t, lines).map(|b| b.head);
        // The whole file; a note over a function; a line in it; nothing left of a line.
        assert_eq!([head(0..9), head(3..4), head(6..7), head(6..6), head(0..1)], [Some(2), Some(4), Some(4), Some(4), None]);
    }

    #[test]
    fn an_outline_keeps_the_names_of_functions() {
        let (t, b) = of(CODE);
        assert_eq!(outline(&b, &t), [1, 3, 10]);
        let (t, b) = of("def build(kind=class_of(x)):\n    if a:\n        b\n\nenum B {\n    c\n}\n");
        assert_eq!(outline(&b, &t), [0, 4]);
    }
}
