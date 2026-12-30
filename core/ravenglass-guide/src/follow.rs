//! Lines of a text that was changed since they were named.

use std::ops::Range;

use ravenglass_text::{GONE, Text, content_hash, map_numbers};

use crate::address::Lines;

/// Each line by a number: enough to find it again in another text.
pub fn numbers(text: &Text) -> Vec<u32> {
    text.iter().map(|l| content_hash(Some(l.as_bytes())) as u32).collect()
}

/// Where the lines of one text are in another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Way {
    /// It is the same text.
    Same,
    /// By the lines of the first, and how many the second has.
    Moved(Vec<u32>, u32),
}

impl Way {
    pub fn new(from: &[u32], to: &[u32]) -> Way {
        if from == to { Way::Same } else { Way::Moved(map_numbers(from, to), to.len() as u32) }
    }

    /// From the first of the lines that is still there to the last. What was
    /// written between them belongs to them; so does what took the place of
    /// the first or of the last. Nothing is left: an empty range, there.
    pub fn follow(&self, lines: Range<u32>) -> Range<u32> {
        let Way::Moved(map, len) = self else { return lines };
        let there = |l: u32| map.get(l as usize).copied().filter(|l| *l != GONE);
        let start = there(lines.start).unwrap_or_else(|| (0..lines.start.min(map.len() as u32)).rev().find_map(there).map_or(0, |l| l + 1));
        let end = lines.end.checked_sub(1).and_then(there).map(|l| l + 1).unwrap_or_else(|| (lines.end..map.len() as u32).find_map(there).unwrap_or(*len));
        start..end.max(start)
    }

    pub fn lines(&self, l: Lines) -> Lines {
        let r = self.follow(l.from..l.to);
        Lines { from: r.start, to: r.end, ..l }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn followed(from: &str, to: &str, lines: Range<u32>) -> Range<u32> {
        let text = |t: &str| Text::new(t.split_whitespace().map(|w| format!("{w}\n")).collect());
        Way::new(&numbers(&text(from)), &numbers(&text(to))).follow(lines)
    }

    #[test]
    fn lines_go_where_they_went() {
        assert_eq!(followed("a b c d", "a b c d", 1..3), 1..3);
        assert_eq!(followed("a b c d", "x y a b c d", 1..3), 3..5);
        // Between them: theirs. Beside them: not theirs.
        assert_eq!(followed("a b c d", "a b x c d", 1..3), 1..4);
        assert_eq!(followed("a b c d", "a x b c y d", 1..3), 2..4);
    }

    #[test]
    fn what_took_the_place_of_a_line_belongs_to_it() {
        assert_eq!(followed("a b c d", "a B c d", 1..3), 1..3);
        assert_eq!(followed("a b c d", "a b C C2 d", 1..3), 1..4);
        assert_eq!(followed("a b c d", "a X Y d", 1..3), 1..3);
    }

    #[test]
    fn nothing_is_left_of_what_was_taken_away() {
        assert_eq!(followed("a b c d", "a d", 1..3), 1..1);
        assert_eq!(followed("a b c", "a", 1..3), 1..1);
        assert_eq!(followed("a b c", "", 0..2), 0..0);
    }
}
