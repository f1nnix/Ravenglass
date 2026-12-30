//! Which block each changed line is in. Always exactly one: what no block
//! names is in the one after the last, "Not in the guide".

use std::collections::HashMap;
use std::ops::Range;

use ravenglass_text::{Doc, Hunk, Text, content_hash};

use crate::address::{Address, Lines};

/// What the blocks have, by files and folders. Addresses in it have lines,
/// no names: those were looked for already.
#[derive(Clone, Debug, Default)]
pub struct Plan {
    files: HashMap<String, Vec<Claim>>,
    folders: HashMap<String, Claim>,
    rest: u32,
}

#[derive(Clone, Copy, Debug)]
struct Claim {
    lines: Option<Lines>,
    block: u32,
    /// Its place among all of them: files of a block are read in this order.
    order: u32,
}

/// What of one file is whose.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Claims {
    /// The first that has a line has it.
    pub lines: Vec<(Lines, u32)>,
    pub rest: u32,
}

/// What a block has of a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Part {
    pub block: u32,
    pub added: u32,
    pub removed: u32,
    /// Of the lines that changed: the same lines, the same number, wherever
    /// in the file they are.
    pub hash: u64,
}

/// The changes of a file, cut so that each is in one block.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sorted {
    pub hunks: Vec<Hunk>,
    /// The block of each.
    pub of: Vec<u32>,
    /// By their blocks. At least one, also for a file without changed lines.
    pub parts: Vec<Part>,
}

impl Plan {
    /// `blocks`: how many there are. `claims`: what each has, in the order of
    /// the guide.
    pub fn new<'a>(blocks: usize, claims: impl Iterator<Item = (u32, &'a Address)>) -> Plan {
        let mut plan = Plan { rest: blocks as u32, ..Plan::default() };
        for (order, (block, a)) in (0..).zip(claims) {
            let claim = Claim { lines: a.lines, block, order };
            if a.folder {
                plan.folders.entry(a.path.clone()).or_insert(claim);
            } else {
                plan.files.entry(a.path.clone()).or_default().push(claim);
            }
        }
        plan
    }

    fn folder(&self, path: &str) -> Option<&Claim> {
        let mut at = path;
        while let Some((folder, _)) = at.rsplit_once('/') {
            if let Some(c) = self.folders.get(folder) {
                return Some(c);
            }
            at = folder;
        }
        None
    }

    /// The narrowest address wins: lines, the file, the deepest folder.
    pub fn of(&self, path: &str) -> Claims {
        let own = self.files.get(path).map_or(&[][..], |c| c);
        let whole = own.iter().find(|c| c.lines.is_none()).or_else(|| self.folder(path));
        Claims { lines: own.iter().filter_map(|c| Some((c.lines?, c.block))).collect(), rest: whole.map_or(self.rest, |c| c.block) }
    }

    /// Where a file stands in this block.
    pub fn order(&self, path: &str, block: u32) -> u32 {
        let own = self.files.get(path).into_iter().flatten().filter(|c| c.block == block).map(|c| c.order).min();
        own.or_else(|| self.folder(path).map(|c| c.order)).unwrap_or(u32::MAX)
    }
}

impl Claims {
    /// The blocks that may have something of the file, before its text is
    /// here.
    pub fn blocks(&self) -> Vec<u32> {
        let mut all: Vec<u32> = self.lines.iter().map(|l| l.1).chain([self.rest]).collect();
        all.sort_unstable();
        all.dedup();
        all
    }

    /// The first claim, among those of one side, that has this line.
    fn at(&self, old: bool, line: u32) -> Option<u32> {
        self.lines.iter().find(|(l, _)| l.old == old && l.from <= line && line < l.to).map(|l| l.1)
    }

    /// Lines with their blocks; `else_`: of those nobody named.
    fn cut(&self, old: bool, lines: &Range<u32>, else_: u32) -> Vec<(Range<u32>, u32)> {
        let mut borders: Vec<u32> = self.lines.iter().filter(|(l, _)| l.old == old).flat_map(|(l, _)| [l.from, l.to]).filter(|b| lines.start < *b && *b < lines.end).chain([lines.end]).collect();
        borders.sort_unstable();
        borders.dedup();
        let mut out: Vec<(Range<u32>, u32)> = Vec::with_capacity(borders.len());
        let mut from = lines.start;
        for to in borders.into_iter().filter(|_| !lines.is_empty()) {
            let block = self.at(old, from).unwrap_or(else_);
            match out.last_mut() {
                Some(l) if l.1 == block => l.0.end = to,
                _ => out.push((from..to, block)),
            }
            from = to;
        }
        out
    }

    /// Whose the lines are that were taken away here, if nobody names them:
    /// of the block that has the lines round them.
    fn round(&self, line: u32) -> u32 {
        let has = |(l, _): &&(Lines, u32), at: u32| !l.old && l.from <= at && at < l.to;
        let before = line.checked_sub(1);
        let both = self.lines.iter().find(|l| has(l, line) && before.is_some_and(|b| has(l, b)));
        let one = || self.lines.iter().find(|l| has(l, line) || before.is_some_and(|b| has(l, b)));
        both.or_else(one).map_or(self.rest, |l| l.1)
    }
}

/// Cuts the changes of a file at the borders of blocks.
pub fn sort(doc: &Doc, claims: &Claims) -> Sorted {
    let mut out = Sorted::default();
    for h in doc.whole_hunks() {
        let mut new = claims.cut(false, &h.new, claims.rest).into_iter();
        let first = new.next();
        // Removed lines go with the first of those that took their place.
        let own = first.as_ref().map_or_else(|| claims.round(h.new.start), |f| f.1);
        let mut old = claims.cut(true, &h.old, own);
        let at = h.new.start..h.new.start;
        // They stand right over it, so only the last of them can be with it.
        let with = old.pop_if(|o| first.as_ref().is_some_and(|f| f.1 == o.1)).map_or(h.old.end..h.old.end, |o| o.0);
        for (lines, block) in old {
            out.push(Hunk { old: lines, new: at.clone() }, block);
        }
        if let Some((lines, block)) = first {
            out.push(Hunk { old: with, new: lines }, block);
        }
        for (lines, block) in new {
            out.push(Hunk { old: h.old.end..h.old.end, new: lines }, block);
        }
    }
    if out.hunks.is_empty() {
        out.parts.push(Part { block: claims.rest, added: 0, removed: 0, hash: doc.facts.hash });
    }
    for (h, block) in out.hunks.iter().zip(&out.of) {
        let i = out.parts.binary_search_by_key(block, |p| p.block).unwrap_or_else(|i| {
            out.parts.insert(i, Part { block: *block, added: 0, removed: 0, hash: 0 });
            i
        });
        let p = &mut out.parts[i];
        p.added += h.new.len() as u32;
        p.removed += h.old.len() as u32;
        let numbers = [p.hash, hash(&doc.old.text, &h.old), hash(&doc.new.text, &h.new)];
        p.hash = content_hash(Some(&numbers.map(u64::to_le_bytes).concat()));
    }
    // To have read one of two that are alike isn't to have read both.
    let own: Vec<u64> = out.parts.iter().map(|p| p.hash).collect();
    for (i, hash) in own.iter().copied().enumerate() {
        let same = own[..i].iter().filter(|h| **h == hash).count() as u64;
        if same > 0 {
            out.parts[i].hash = content_hash(Some(&[hash, same].map(u64::to_le_bytes).concat()));
        }
    }
    out
}

fn hash(text: &Text, lines: &Range<u32>) -> u64 {
    let of = |i: u32| text.lines()[i as usize];
    if lines.is_empty() { 0 } else { content_hash(Some(&text.as_str().as_bytes()[of(lines.start).start as usize..of(lines.end - 1).end as usize])) }
}

impl Sorted {
    fn push(&mut self, h: Hunk, block: u32) {
        self.hunks.push(h);
        self.of.push(block);
    }

    pub fn part(&self, block: u32) -> Option<&Part> {
        self.parts.iter().find(|p| p.block == block)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(old: &str, new: &str) -> Doc {
        let text = |t: &str| t.split_whitespace().map(|w| format!("{w}\n")).collect::<String>();
        Doc::bare(Some(text(old).as_bytes()), Some(text(new).as_bytes()))
    }

    fn plan(claims: &[(u32, &str)], blocks: usize) -> Plan {
        let all: Vec<_> = claims.iter().map(|(b, a)| (*b, Address::parse(a).unwrap())).collect();
        Plan::new(blocks, all.iter().map(|(b, a)| (*b, a)))
    }

    /// `old new block`, lines from 0.
    fn cut(d: &Doc, claims: &[(u32, &str)]) -> Vec<String> {
        let s = sort(d, &plan(claims, 9).of("a.rs"));
        assert_eq!(d.cut(s.hunks.clone()).whole_hunks(), d.hunks, "every line is in one block");
        s.hunks.iter().zip(&s.of).map(|(h, b)| format!("{}-{} {}-{} {b}", h.old.start, h.old.end, h.new.start, h.new.end)).collect()
    }

    #[test]
    fn the_narrowest_address_wins() {
        let p = plan(&[(0, "src/"), (1, "src/deep/"), (2, "src/deep/a.rs"), (3, "src/deep/a.rs:2-3")], 4);
        let rest = |path: &str| p.of(path).rest;
        assert_eq!((rest("src/x.rs"), rest("src/deep/x.rs"), rest("src/deep/a.rs"), rest("other.rs"), rest("srcs/x.rs")), (0, 1, 2, 4, 4));
        assert_eq!(p.of("src/deep/a.rs").blocks(), [2, 3]);
        assert_eq!((p.order("src/deep/a.rs", 3), p.order("src/x.rs", 0), p.order("other.rs", 4)), (3, 0, u32::MAX));
    }

    #[test]
    fn a_change_is_cut_at_the_borders_of_blocks() {
        let d = doc("a b c", "a 1 2 3 4 5 b X");
        assert_eq!(cut(&d, &[(0, "a.rs:3-4"), (1, "a.rs")]), ["1-1 1-2 1", "1-1 2-4 0", "1-1 4-6 1", "2-3 7-8 1"]);
        assert_eq!(cut(&d, &[(0, "a.rs:1-20")]), ["1-1 1-6 0", "2-3 7-8 0"]);
        assert_eq!(cut(&d, &[]), ["1-1 1-6 9", "2-3 7-8 9"]);
        // The first that names a line has it.
        assert_eq!(cut(&d, &[(0, "a.rs:2-3"), (1, "a.rs:2-6")]), ["1-1 1-3 0", "1-1 3-6 1", "2-3 7-8 9"]);
    }

    #[test]
    fn removed_lines_go_with_those_round_them_unless_they_are_named() {
        let d = doc("a b c d e", "a X Y e");
        assert_eq!(cut(&d, &[(0, "a.rs:2"), (1, "a.rs:3")]), ["1-4 1-2 0", "4-4 2-3 1"]);
        assert_eq!(cut(&d, &[(0, "a.rs:2-3"), (1, "a.rs:old:3")]), ["1-2 1-1 0", "2-3 1-1 1", "3-4 1-3 0"]);
        assert_eq!(cut(&d, &[(0, "a.rs:2-3"), (1, "a.rs:old:4")]), ["1-3 1-1 0", "3-4 1-1 1", "4-4 1-3 0"]);
        let gone = doc("a b c d", "a d");
        assert_eq!(cut(&gone, &[(0, "a.rs:1"), (1, "a.rs")]), ["1-3 1-1 0"]);
        assert_eq!(cut(&gone, &[(0, "a.rs:1-2"), (1, "a.rs:2")]), ["1-3 1-1 0"]);
        assert_eq!(cut(&gone, &[(1, "a.rs")]), ["1-3 1-1 1"]);
    }

    #[test]
    fn a_file_that_is_gone_is_cut_too() {
        let d = Doc::bare(Some(b"1\n2\n3\n4\n"), None);
        assert_eq!(cut(&d, &[(0, "a.rs:old:1-2"), (1, "a.rs:old:3-4")]), ["0-2 0-0 0", "2-4 0-0 1"]);
    }

    #[test]
    fn two_parts_are_never_taken_for_one() {
        let s = sort(&doc("a b", "a 1 b 1"), &plan(&[(0, "a.rs:2"), (1, "a.rs")], 2).of("a.rs"));
        assert_eq!(s.parts.len(), 2);
        assert_ne!(s.parts[0].hash, s.parts[1].hash);
    }

    #[test]
    fn a_part_is_known_by_its_lines_wherever_they_are() {
        let one = sort(&doc("a b", "a 1 2 b 3"), &plan(&[(0, "a.rs:2-3")], 1).of("a.rs"));
        let two = sort(&doc("a b", "x a 1 2 b 4"), &plan(&[(0, "a.rs:3-4")], 1).of("a.rs"));
        assert_eq!((one.parts[0].added, one.parts[1].added), (2, 1));
        assert_eq!(one.part(0), two.part(0));
        assert_ne!(one.part(1).map(|p| p.hash), two.part(1).map(|p| p.hash));
        let none = sort(&Doc::bare(Some(b"\0"), Some(b"\0\0")), &plan(&[(0, "a.rs")], 1).of("a.rs"));
        assert_eq!((none.parts.len(), none.parts[0].block), (1, 0));
    }
}
