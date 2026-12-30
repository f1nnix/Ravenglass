//! What is wrong with a guide, and what it leaves out.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use ravenglass_text::Doc;

use crate::address::{Address, Lines};
use crate::guide::{Guide, Role, Trouble};
use crate::sort::{Plan, sort};

/// Lines of a block that are read well at once.
pub const ENOUGH: u32 = 400;
/// Lines that aren't named but are so close to each other are one place.
const CLOSE: u32 = 4;
const MOST_SAID: usize = 12;

pub struct Changed {
    pub path: Arc<str>,
    pub doc: Arc<Doc>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sum {
    pub files: u32,
    pub added: u32,
    pub removed: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// With one of these it isn't a guide.
    pub errors: Vec<Trouble>,
    pub warnings: Vec<Trouble>,
    /// What each block has; the last one is what is in none.
    pub blocks: Vec<Sum>,
    /// What is in none.
    pub left: Vec<Address>,
    /// The parts of each file: their blocks and hashes.
    pub parts: BTreeMap<String, Vec<(u32, u64)>>,
}

/// `seats`: where each place of the guide is, without names, or why it is
/// nowhere.
pub fn check(guide: &Guide, seats: &[Result<Address, String>], files: &[Changed]) -> Report {
    let mut out = Report { blocks: vec![Sum::default(); guide.blocks.len() + 1], ..Report::default() };
    let title = |b: u32| guide.title_of(b).unwrap_or_default();
    let by_path: HashMap<&str, &Doc> = files.iter().map(|f| (&*f.path, &*f.doc)).collect();
    let mut whole: HashMap<(&str, bool), (u32, u32)> = HashMap::new();
    let mut lines: HashMap<&str, Vec<(Lines, u32, u32)>> = HashMap::new();
    for (p, seat) in guide.places.iter().zip(seats) {
        let mut wrong = |say: String| out.errors.push(Trouble { line: p.line, say });
        let seat = match seat {
            Ok(s) => s,
            Err(why) => { wrong(why.clone()); continue }
        };
        let Role::Changes(block) = p.role else { continue };
        let is_there = if seat.folder { files.iter().any(|f| f.path.strip_prefix(&*seat.path).is_some_and(|r| r.starts_with('/'))) } else { by_path.contains_key(&*seat.path) };
        if !is_there {
            wrong(format!("Nothing changed in `{}`.", p.address));
            continue;
        }
        if let Some(l) = seat.lines {
            let doc = by_path[&*seat.path];
            let all = lines.entry(&seat.path).or_default();
            // Two may share a line that didn't change: a brace, say.
            let twice = all.iter().filter(|o| o.2 != block).find_map(|(o, line, b)| Some((common(o, &l, doc)?, *line, *b)));
            if let Some((c, line, b)) = twice {
                wrong(format!("`{}` is in “{}” and in “{}” (line {line}).", Address { lines: Some(c), ..Address::file(&seat.path) }, title(block), title(b)));
            } else if changed(doc, &l).next().is_none() {
                out.warnings.push(Trouble { line: p.line, say: format!("Nothing changed in `{}`.", p.address) });
            }
            all.push((l, p.line, block));
        } else if let Some((b, line)) = whole.insert((&seat.path, seat.folder), (block, p.line)).filter(|w| w.0 != block) {
            wrong(format!("`{}` is in “{}” and in “{}” (line {line}).", p.address, title(block), title(b)));
        }
    }
    if !out.errors.is_empty() {
        return out;
    }
    let claims = guide.places.iter().zip(seats).filter_map(|(p, s)| if let Role::Changes(b) = p.role { Some((b, s.as_ref().ok()?)) } else { None });
    let plan = Plan::new(guide.blocks.len(), claims);
    let rest = guide.blocks.len() as u32;
    for f in files {
        let s = sort(&f.doc, &plan.of(&f.path));
        for p in &s.parts {
            let sum = &mut out.blocks[p.block as usize];
            (sum.files, sum.added, sum.removed) = (sum.files + 1, sum.added + p.added, sum.removed + p.removed);
        }
        if s.parts.len() == 1 && s.parts[0].block == rest {
            out.left.push(Address::file(&f.path));
        } else {
            let mut left: Vec<Lines> = Vec::new();
            for h in s.hunks.iter().zip(&s.of).filter(|(_, b)| **b == rest).map(|(h, _)| h) {
                let l = if h.new.is_empty() { Lines { old: true, from: h.old.start, to: h.old.end } } else { Lines { old: false, from: h.new.start, to: h.new.end } };
                match left.last_mut() {
                    Some(a) if a.old == l.old && l.from <= a.to + CLOSE => a.to = l.to,
                    _ => left.push(l),
                }
            }
            out.left.extend(left.into_iter().map(|l| Address { lines: Some(l), ..Address::file(&f.path) }));
        }
        out.parts.insert(f.path.to_string(), s.parts.iter().map(|p| (p.block, p.hash)).collect());
    }
    for (b, sum) in guide.blocks.iter().zip(&out.blocks) {
        let count = sum.added + sum.removed;
        if count > ENOUGH && !b.skim {
            out.warnings.push(Trouble { line: b.line, say: format!("“{}” has {count} changed lines. Up to about {ENOUGH} are read well at once: cut it, or say `changes skim` if a glance is enough.", b.title) });
        }
    }
    let left = out.blocks[rest as usize];
    if left.files > 0 {
        let some: Vec<String> = out.left.iter().take(MOST_SAID).map(|a| format!("`{a}`")).collect();
        let more = out.left.len().saturating_sub(MOST_SAID);
        let more = if more > 0 { format!(" and {more} more") } else { String::new() };
        out.warnings.push(Trouble { line: 0, say: format!("{} in {} are in no block; the reader sees them last, under “Not in the guide”: {}{more}.", number(left.added + left.removed, "changed line"), number(left.files, "file"), some.join(", ")) });
    }
    out.warnings.sort_by_key(|t| t.line);
    out
}

fn number(n: u32, of: &str) -> String {
    format!("{n} {of}{}", if n == 1 { "" } else { "s" })
}

/// The changed lines that are among these.
fn changed<'a>(doc: &'a Doc, l: &'a Lines) -> impl Iterator<Item = Lines> + 'a {
    // What was taken away between two lines is where they are.
    let is_cut = |h: &ravenglass_text::Hunk| !l.old && h.new.is_empty() && l.from <= h.new.start && h.new.start <= l.to;
    doc.hunks.iter().filter_map(move |h| {
        let r = if l.old { &h.old } else { &h.new };
        let (from, to) = (r.start.max(l.from), r.end.min(l.to));
        (from < to || is_cut(h)).then_some(Lines { old: l.old, from, to })
    })
}

/// From the first changed line that is among both to the last.
fn common(a: &Lines, b: &Lines, doc: &Doc) -> Option<Lines> {
    let both = Lines { old: a.old, from: a.from.max(b.from), to: a.to.min(b.to) };
    if a.old != b.old || both.from >= both.to {
        return None;
    }
    let all: Vec<Lines> = changed(doc, &both).filter(|l| l.from < l.to).collect();
    Some(Lines { to: all.last()?.to, ..*all.first()? })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(words: &str) -> Vec<u8> {
        words.split_whitespace().map(|w| format!("{w}\n")).collect::<String>().into_bytes()
    }

    fn report(guide: &str) -> Report {
        let file = |path: &str, old: &str, new: &str| Changed { path: path.into(), doc: Arc::new(Doc::bare(Some(&text(old)), Some(&text(new)))) };
        let files = [file("src/a.rs", "a b c d", "a 1 2 3 b c 4 d"), file("src/b.rs", "x y z", "x z"), file("docs/c.md", "k", "l")];
        let g = Guide::parse(guide).unwrap();
        let seats: Vec<_> = g.places.iter().map(|p| Ok(p.address.clone())).collect();
        check(&g, &seats, &files)
    }

    fn says(all: &[Trouble]) -> Vec<String> {
        all.iter().map(|t| format!("{} {}", t.line, t.say)).collect()
    }

    #[test]
    fn a_whole_guide_has_every_line_in_a_block() {
        let r = report("## A\n```changes\nsrc/a.rs:2-3\n```\n## B\n```changes\nsrc/\ndocs/c.md\n```\n");
        assert_eq!((&r.errors, &r.warnings, &r.left), (&vec![], &vec![], &vec![]));
        assert_eq!(r.blocks, [Sum { files: 1, added: 2, removed: 0 }, Sum { files: 3, added: 3, removed: 2 }, Sum::default()]);
        assert_eq!(r.parts["src/a.rs"].iter().map(|p| p.0).collect::<Vec<_>>(), [0, 1]);
    }

    #[test]
    fn what_is_in_no_block_is_named() {
        let r = report("## A\n```changes\nsrc/a.rs:2-3\n```\n");
        assert_eq!(r.left.iter().map(ToString::to_string).collect::<Vec<_>>(), ["src/a.rs:4-7", "src/b.rs", "docs/c.md"]);
        assert!(r.warnings[0].say.starts_with("5 changed lines in 3 files are in no block"), "{:?}", r.warnings);
    }

    #[test]
    fn two_blocks_never_have_the_same_line() {
        let r = report("## A\n```changes\nsrc/a.rs:2-4\n```\n## B\n```changes\nsrc/a.rs:3-6\n```\n");
        assert_eq!(says(&r.errors), ["7 `src/a.rs:3-4` is in “B” and in “A” (line 3)."]);
        // A line that didn't change is nobody's.
        assert_eq!(report("## A\n```changes\nsrc/a.rs:2-5\n```\n## B\n```changes\nsrc/a.rs:5-7\nsrc/\ndocs/\n```\n").errors, []);
        let r = report("## A\n```changes\nsrc/\n```\n## B\n```changes\nsrc/\n```\n");
        assert_eq!(says(&r.errors), ["7 `src/` is in “B” and in “A” (line 3)."]);
    }

    #[test]
    fn a_block_has_only_what_changed() {
        let r = report("## A\n```changes\nsrc/x.rs\nlib/\nsrc/a.rs:1\n```\n");
        assert_eq!(says(&r.errors), ["3 Nothing changed in `src/x.rs`.", "4 Nothing changed in `lib/`."]);
        assert_eq!(says(&r.warnings), ["5 Nothing changed in `src/a.rs:1`."]);
        // `y` was taken away between these two.
        assert_eq!(report("## A\n```changes\nsrc/b.rs:1-2\nsrc/\ndocs/\n```\n").warnings, []);
    }
}
