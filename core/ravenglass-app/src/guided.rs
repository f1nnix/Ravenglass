//! A guide to the review: an agent cut the change into blocks, in the order
//! to read them. It was checked before it came here (`ravenglass-guide`), and
//! is followed when the code changes. The list goes by its blocks then, and
//! what is read is kept for each block's part of a file.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use ravenglass_guide::{Address, Claims, Guide, Lines, Part, Plan, Role, Sorted, follow, sort};
use ravenglass_text::{Doc, Kind, Side, Text};
use serde::{Deserialize, Serialize};

use crate::model::{Model, Phase, Reveal, Target, Toast, Want};
use crate::ops::{Range, Seat};
use crate::view::TreeRow;
use crate::{Out, Reply};

/// The page of the guide stands among the paths of the files, as `TALK`
/// does, and its blocks do with their numbers after this. No path begins so.
pub const GUIDE: &str = "/";
/// Before the id of a remark, where threads have theirs.
pub const REMARK: &str = "remark ";
/// Guides kept for a folder.
const MOST: usize = 12;

/// A guide and what the code was like when it was checked.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checked {
    pub text: String,
    /// Where each of its places was, without names.
    pub seats: Vec<Seated>,
    /// The lines of the files where some are named, by numbers.
    pub lines: BTreeMap<String, Numbers>,
    /// What each block had of each file: its number, and the hash of that.
    pub parts: BTreeMap<String, Vec<(u32, u64)>>,
    /// Remarks the reader doesn't want to see.
    #[serde(default)]
    pub dismissed: BTreeSet<u64>,
    /// A later one has a greater number.
    #[serde(default)]
    pub edition: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seated {
    pub path: String,
    #[serde(default)]
    pub folder: bool,
    /// Whether it is of the old text, the first line and the one after the
    /// last.
    #[serde(default)]
    pub lines: Option<(bool, u32, u32)>,
}

/// Of each text eight letters for a line: as numbers they take twice as much.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Numbers {
    pub new: String,
    #[serde(default)]
    pub old: String,
}

impl From<&Address> for Seated {
    fn from(a: &Address) -> Seated {
        Seated { path: a.path.clone(), folder: a.folder, lines: a.lines.map(|l| (l.old, l.from, l.to)) }
    }
}

impl From<&Seated> for Address {
    fn from(s: &Seated) -> Address {
        Address { path: s.path.clone(), folder: s.folder, lines: s.lines.map(|(old, from, to)| Lines { old, from, to }), name: None }
    }
}

impl Numbers {
    pub fn of(doc: &Doc) -> Numbers {
        let write = |t: &Text| follow::numbers(t).iter().fold(String::with_capacity(t.len() * 8), |s, n| s + &format!("{n:08x}"));
        Numbers { new: write(&doc.new.text), old: write(&doc.old.text) }
    }

    fn read(text: &str) -> Vec<u32> {
        text.as_bytes().chunks(8).map(|c| std::str::from_utf8(c).ok().and_then(|c| u32::from_str_radix(c, 16).ok()).unwrap_or(0)).collect()
    }
}

/// The guides that are kept for a folder, or for a merge request.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Guides {
    /// Whose they are; the store's files have no other name in them.
    pub of: String,
    /// The last one first.
    pub all: Vec<Own>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Own {
    pub branch: Option<String>,
    pub range: Range,
    pub guide: Checked,
}

impl Guides {
    /// They have a file of their own: a review is written down again and
    /// again, a guide once.
    pub(crate) fn name(of: &str) -> String {
        format!("guides\n{of}")
    }

    fn parse(of: &str, text: Option<&str>) -> Guides {
        let kept = text.and_then(|t| serde_json::from_str::<Guides>(t).ok()).filter(|g| g.of == of);
        kept.unwrap_or_else(|| Guides { of: of.into(), all: Vec::new() })
    }

    fn put(&mut self, branch: Option<String>, range: Range, guide: Option<Checked>) {
        self.all.retain(|o| !(o.branch == branch && o.range == range));
        self.all.splice(..0, guide.map(|guide| Own { branch, range, guide }));
        self.all.truncate(MOST);
    }
}

/// The guide the review is read by.
#[derive(Debug)]
pub struct Guided {
    pub guide: Guide,
    pub kept: Checked,
    plan: Plan,
    lines: HashMap<String, (Vec<u32>, Vec<u32>)>,
    /// From those lines to the ones a file has now: the same is asked for
    /// each remark, each time something is shown.
    ways: Mutex<HashMap<(String, bool), Way>>,
}

type Way = (Weak<Side>, Arc<follow::Way>);

/// How far the reader is with a block.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BlockState {
    pub files: u32,
    pub added: u32,
    pub removed: u32,
    /// Changed lines and files that aren't read.
    pub left: u32,
    pub unread: u32,
    /// It has other lines than when the guide was written.
    pub is_other: bool,
}

/// What a block has of a file, in the order of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Pair {
    pub block: u32,
    pub path: Arc<str>,
    /// `None`: its text isn't here yet.
    pub part: Option<Part>,
}

impl Guided {
    /// `None`: the text isn't a guide for this version of the program.
    pub fn new(kept: Checked) -> Option<Guided> {
        let guide = Guide::parse(&kept.text).ok().filter(|g| g.places.len() == kept.seats.len())?;
        let seats: Vec<Address> = kept.seats.iter().map(Address::from).collect();
        let plan = Plan::new(guide.blocks.len(), guide.places.iter().zip(&seats).filter_map(|(p, a)| if let Role::Changes(b) = p.role { Some((b, a)) } else { None }));
        let lines = kept.lines.iter().map(|(p, n)| (p.clone(), (Numbers::read(&n.new), Numbers::read(&n.old)))).collect();
        Some(Guided { guide, kept, plan, lines, ways: Mutex::default() })
    }

    /// The number after the last block: what is in none.
    pub fn rest(&self) -> u32 {
        self.guide.blocks.len() as u32
    }

    fn way(&self, path: &str, old: bool, doc: &Doc) -> Arc<follow::Way> {
        let Some((new, was)) = self.lines.get(path) else { return Arc::new(follow::Way::Same) };
        let (lines, side) = if old { (was, &doc.old) } else { (new, &doc.new) };
        let of = Arc::downgrade(side);
        let mut ways = self.ways.lock().unwrap_or_else(PoisonError::into_inner);
        let key = (path.to_string(), old);
        if let Some((_, way)) = ways.get(&key).filter(|w| w.0.ptr_eq(&of)) {
            return way.clone();
        }
        let way = Arc::new(follow::Way::new(lines, &follow::numbers(&side.text)));
        ways.insert(key, (of, way.clone()));
        way
    }

    /// What of this file is whose, by the lines it has now.
    fn claims(&self, path: &str, doc: &Doc) -> Claims {
        let mut claims = self.plan.of(path);
        for old in [false, true] {
            if claims.lines.iter().any(|(l, _)| l.old == old) {
                let way = self.way(path, old, doc);
                for (l, _) in claims.lines.iter_mut().filter(|(l, _)| l.old == old) {
                    *l = way.lines(*l);
                }
            }
        }
        claims
    }

    pub fn sort(&self, path: &str, doc: &Doc) -> Sorted {
        sort(doc, &self.claims(path, doc))
    }

    /// Where a place is now, in the document of its file.
    pub fn seat(&self, place: usize, doc: &Doc) -> Option<Lines> {
        let s = self.kept.seats.get(place)?;
        let (old, from, to) = s.lines?;
        Some(self.way(&s.path, old, doc).lines(Lines { old, from, to }))
    }

    /// The text with the addresses as they are now. A name stays a name, and
    /// lines that were deleted are said to be gone.
    pub fn text_now(&self, doc: impl Fn(&str) -> Option<Arc<Doc>>) -> String {
        let mut docs: HashMap<&str, Option<Arc<Doc>>> = HashMap::new();
        let now: Vec<Option<String>> = self.guide.places.iter().enumerate().map(|(i, p)| {
            let path = &*p.address.path;
            p.address.lines?;
            let doc = docs.entry(path).or_insert_with(|| doc(path)).clone()?;
            let lines = self.seat(i, &doc)?;
            Some(if lines.from < lines.to { Address { lines: Some(lines), ..p.address.clone() }.to_string() } else { p.address.gone() })
        }).collect();
        self.guide.rewritten(&now)
    }

    pub fn is_dismissed(&self, remark: usize) -> bool {
        self.guide.remarks.get(remark).is_none_or(|r| self.kept.dismissed.contains(&r.id))
    }

    fn remark(&self, id: &str) -> Option<usize> {
        let id = id.strip_prefix(REMARK)?.parse::<u64>().ok()?;
        self.guide.remarks.iter().position(|r| r.id == id)
    }
}

/// Under which name the place in a part of a file is kept.
pub(crate) fn place_name(path: &str, part: Option<u32>) -> String {
    part.map_or_else(|| path.into(), |p| format!("{path}\n{p}"))
}

fn row_name(block: u32) -> String {
    format!("{GUIDE}{block}")
}

pub(crate) fn block_of(row: &str) -> Option<u32> {
    row.strip_prefix(GUIDE)?.parse().ok()
}

impl Model {
    pub(crate) fn by_blocks(&self) -> bool {
        self.guided.is_some() && !self.by_files
    }

    // ----- coming and going --------------------------------------------------------

    /// Asks for what is kept, when a folder is opened.
    pub(crate) fn ask_guides(&mut self, out: &mut Out) {
        let serial = self.serial;
        for of in [self.repo.as_ref().map(|r| r.root.clone()), self.saved.request.as_ref().map(|r| r.name())].into_iter().flatten() {
            out.load_for(Guides::name(&of), move |text| Reply::Guides { serial, of, text });
        }
    }

    pub(crate) fn guides_came(&mut self, of: &str, text: Option<&str>, out: &mut Out) {
        let all = Guides::parse(of, text);
        if self.saved.request.as_ref().is_some_and(|r| r.name() == of) { self.shared_guides = all } else { self.guides = all }
        if self.range.is_none() {
            return;
        }
        // Another window may have got a later one for the same request.
        let is_later = |g: &Arc<Guided>| self.shared_guides.all.first().is_some_and(|s| s.guide.edition > g.kept.edition) && self.saved.request.as_ref().is_some_and(|r| r.name() == of);
        if self.guided.as_ref().is_none_or(is_later) {
            self.find_guide(out);
            self.finish_read();
        }
    }

    /// The guide of the review that begins, if it has one: the later of the
    /// one kept with it and the one kept with the merge request.
    pub(crate) fn find_guide(&mut self, out: &mut Out) {
        let (Some(repo), Some(range)) = (&self.repo, &self.range) else { return };
        let own = self.guides.all.iter().find(|o| o.branch == repo.branch && o.range == *range);
        let shared = self.shared_guides.all.first().filter(|_| self.saved.request.as_ref().is_some_and(|r| r.is_whole(range)));
        let last = own.into_iter().chain(shared).max_by_key(|o| o.guide.edition).map(|o| o.guide.clone());
        self.take_guide(last.and_then(Guided::new), out);
    }

    /// Every file that is here is cut anew.
    fn take_guide(&mut self, guided: Option<Guided>, out: &mut Out) {
        let read = self.read_lines();
        self.guided = guided.map(Arc::new);
        self.places.retain(|p, _| !p.contains('\n'));
        self.reading_parts.clear();
        // What was read of parts is kept: the same guide may come again.
        self.guiding &= self.guided.is_some();
        self.beside &= self.guided.is_some();
        let docs: Vec<(Arc<str>, Arc<Doc>)> = self.files.iter().filter_map(|(p, f)| Some((p.clone(), f.doc.clone()?))).collect();
        for (path, doc) in docs {
            let (doc, sorted) = self.cut(&path, doc);
            self.keep_read(&path, &doc, sorted.as_deref(), &read);
            if self.open.as_ref().is_some_and(|o| o.path == path && o.doc.is_some()) {
                let count = doc.new.text.len() as u32;
                self.replace(doc.clone(), None, Some((0..count).collect()));
            }
            if let Some(f) = self.files.get_mut(&path) {
                (f.doc, f.sorted) = (Some(doc), sorted);
            }
        }
        // Their texts were too much to be kept: they are read again.
        let missing: Vec<Arc<str>> = self.files.iter_mut().filter(|(_, f)| f.doc.is_none() && f.facts.is_some()).map(|(p, f)| { f.sorted = None; p.clone() }).collect();
        if self.guided.is_some() {
            self.queue.extend(missing);
            self.pump(out);
        }
        self.settle_part();
        self.stale = true;
    }

    /// A document as the guide cuts it.
    pub(crate) fn cut(&self, path: &str, doc: Arc<Doc>) -> (Arc<Doc>, Option<Arc<Sorted>>) {
        let sorted = self.guided.as_ref().map(|g| Arc::new(g.sort(path, &doc)));
        let hunks = sorted.as_ref().map_or_else(|| doc.whole_hunks(), |s| s.hunks.clone());
        let doc = if hunks == doc.hunks { doc } else { Arc::new(doc.cut(hunks)) };
        (doc, sorted)
    }

    /// `quiet`: the reader is typing somewhere.
    pub(crate) fn set_guide(&mut self, mut kept: Checked, quiet: bool, out: &mut Out) {
        let was = self.guided.clone();
        if was.as_ref().is_none_or(|w| w.kept.text != kept.text) {
            self.folders.retain(|f, _| !f.starts_with(GUIDE));
        }
        let last = [&self.guides, &self.shared_guides].into_iter().flat_map(|g| &g.all).map(|o| o.guide.edition).max().unwrap_or(0);
        kept.edition = last + 1;
        // The same words about the same file: the reader has seen them.
        kept.dismissed = was.as_ref().map_or_else(|| self.dismissed.clone(), |w| w.kept.dismissed.clone());
        let Some(next) = Guided::new(kept) else { return };
        if self.phase == Phase::Proposal && self.listing.is_some() {
            self.phase = Phase::Review;
        }
        self.take_guide(Some(next), out);
        self.keep_guide(out);
        self.touch(out);
        // The first one is what the reader waits for. A better one of the same
        // comes while they read, and somebody who writes isn't interrupted.
        if was.is_none() && self.writing.is_none() && !quiet {
            self.by_files = false;
            self.settle_part();
            self.show_guide(true, out);
            // Its page is read with all of its blocks in sight.
            self.folders.retain(|f, _| !f.starts_with(GUIDE));
        } else {
            self.say(if was.is_some() { Toast::Guided } else { Toast::Guide });
        }
    }

    pub(crate) fn clear_guide(&mut self, out: &mut Out) {
        let Some(was) = &self.guided else { return };
        self.dismissed = was.kept.dismissed.clone();
        let was_there = self.guiding;
        self.take_guide(None, out);
        self.keep_guide(out);
        self.touch(out);
        self.say(Toast::Unguided);
        if was_there {
            self.start(out);
        }
    }

    fn keep_guide(&mut self, out: &mut Out) {
        let (Some(repo), Some(range)) = (self.repo.clone(), self.range.clone()) else { return };
        let kept = self.guided.as_ref().map(|g| g.kept.clone());
        self.guides.of = repo.root.clone();
        self.guides.put(repo.branch, range.clone(), kept.clone());
        let mut write = |g: &Guides| if let Ok(text) = serde_json::to_string(g) { out.save(Guides::name(&g.of), text) };
        write(&self.guides);
        if let Some(r) = self.saved.request.as_ref().filter(|r| r.is_whole(&range)) {
            self.shared_guides = Guides { of: r.name(), all: kept.map(|guide| Own { branch: None, range, guide }).into_iter().collect() };
            write(&self.shared_guides);
        }
    }

    // ----- the page -------------------------------------------------------------------

    pub(crate) fn show_guide(&mut self, remember: bool, out: &mut Out) {
        if self.guiding || self.guided.is_none() {
            return;
        }
        self.leave(GUIDE, None, remember);
        (self.open, self.talking, self.guiding, self.beside) = (None, false, true, false);
        self.stale = true;
        self.touch(out);
    }

    /// The guide is on the screen together with a file. It isn't on the page
    /// of the request, but is there again after it.
    pub(crate) fn is_beside(&self) -> bool {
        self.beside && self.open.is_some() && self.guided.is_some()
    }

    pub(crate) fn set_beside(&mut self, on: bool, out: &mut Out) {
        if self.guided.is_none() || self.open.is_none() || self.beside == on {
            return;
        }
        self.beside = on;
        self.touch(out);
    }

    /// The code goes by the files again, or by the blocks.
    pub(crate) fn set_order(&mut self, by_files: bool, out: &mut Out) {
        if self.guided.is_none() || self.by_files == by_files {
            return;
        }
        self.by_files = by_files;
        self.settle_part();
        self.stale = true;
        self.touch(out);
    }

    /// The part of the open file that is read: the one of the change the
    /// reader is at, if there was none, or it isn't there any more.
    pub(crate) fn settle_part(&mut self) {
        let by_blocks = self.by_blocks();
        let Some(open) = &mut self.open else { return };
        let sorted = self.files.get(&open.path).and_then(|f| f.sorted.as_ref()).filter(|_| by_blocks);
        let part = match sorted {
            None if by_blocks && open.doc.is_none() => open.part,
            None => None,
            Some(s) => open.part.filter(|p| s.part(*p).is_some()).or_else(|| s.of.get(open.current.unwrap_or(0) as usize).copied()).or_else(|| s.parts.first().map(|p| p.block)),
        };
        if part != open.part {
            (open.part, open.beside) = (part, BTreeSet::new());
        }
        if let Some(p) = part {
            self.folders.insert(row_name(p), true);
        }
    }

    /// Which part of a file is meant when only the file is named: the first
    /// that isn't read.
    pub(crate) fn part_of(&self, path: &str) -> Option<u32> {
        let guided = self.guided.as_ref().filter(|_| self.by_blocks() && self.change(path).is_some())?;
        if let Some(o) = self.open.as_ref().filter(|o| *o.path == *path && o.part.is_some()) {
            return o.part;
        }
        let Some(sorted) = self.files.get(path).and_then(|f| f.sorted.as_ref()) else { return guided.plan.of(path).blocks().first().copied() };
        sorted.parts.iter().find(|p| !self.is_part_read(path, p)).or(sorted.parts.first()).map(|p| p.block)
    }

    /// The changes of the open file that are the business of other blocks and
    /// are folded, with those blocks.
    pub(crate) fn aside(&self) -> Vec<(u32, u32)> {
        let Some((open, own)) = self.open.as_ref().and_then(|o| Some((o, o.part?))) else { return Vec::new() };
        let Some(sorted) = self.files.get(&open.path).and_then(|f| f.sorted.as_ref()).filter(|_| open.doc.is_some()) else { return Vec::new() };
        (0..).zip(&sorted.of).filter(|(i, b)| **b != own && !open.beside.contains(i)).map(|(i, b)| (i, *b)).collect()
    }

    /// Whether a change of the open file is of the part that is read.
    pub(crate) fn is_own(&self, change: usize) -> bool {
        let Some((open, own)) = self.open.as_ref().and_then(|o| Some((o, o.part?))) else { return true };
        self.files.get(&open.path).and_then(|f| f.sorted.as_ref()).is_none_or(|s| s.of.get(change).is_none_or(|b| *b == own))
    }

    /// These changes of other blocks are to be seen, with what is between
    /// them.
    pub(crate) fn open_aside(&mut self, from: u32, to: u32) {
        let fold = self.fold;
        if let Some(open) = &mut self.open {
            open.beside.extend(from..=to);
            if fold {
                open.gaps.extend(from..=to + 1);
            }
        }
    }

    /// Unfolds the changes of other blocks that a line is folded with.
    pub(crate) fn open_round(&mut self, line: u32) {
        let aside: BTreeSet<u32> = self.aside().into_iter().map(|a| a.0).collect();
        let Some((_, doc)) = self.opened().filter(|_| !aside.is_empty()) else { return };
        let after = doc.hunks.iter().take_while(|h| h.new.start <= line).count() as u32;
        let from = (0..after).rev().take_while(|i| aside.contains(i)).last();
        let to = (after..doc.hunks.len() as u32).take_while(|i| aside.contains(i)).last();
        if let Some(a) = from.or(to.map(|_| after)) {
            self.open_aside(a, to.unwrap_or_else(|| after - 1));
        }
    }

    // ----- to a place -------------------------------------------------------------------

    /// To what isn't read of a block, or to its beginning.
    pub(crate) fn go_to_block(&mut self, block: u32, remember: bool, out: &mut Out) {
        let was_there = self.guiding;
        let own: Vec<Pair> = self.pairs().into_iter().filter(|p| p.block == block).collect();
        if let Some(p) = own.iter().find(|p| !self.is_pair_read(p)).or(own.first()) {
            self.show_part(&p.path.clone(), Some(block), Want::First, remember, out);
        }
        self.beside |= was_there && !self.guiding;
    }

    /// To lines as they are now, or to a file or a folder.
    pub(crate) fn go_to_address(&mut self, path: &str, folder: bool, lines: Option<Lines>, out: &mut Out) {
        self.go_there(path, folder, lines.map(Want::Lines), out);
    }

    /// Where a link of the guide leads. Who follows it from the page wants to
    /// read on there: it stays beside the code.
    pub(crate) fn follow_link(&mut self, place: u32, out: &mut Out) {
        let Some(guided) = self.guided.clone() else { return };
        let Some(seat) = guided.kept.seats.get(place as usize) else { return };
        let was_there = self.guiding;
        self.go_there(&seat.path, seat.folder, seat.lines.map(|_| Want::Link(place)), out);
        self.beside |= was_there && !self.guiding;
    }

    fn go_there(&mut self, path: &str, folder: bool, want: Option<Want>, out: &mut Out) {
        if self.phase == Phase::Proposal && self.listing.is_some() {
            self.phase = Phase::Review;
        }
        let path: Arc<str> = if folder {
            let Some(l) = self.listing.clone() else { return };
            let Some(first) = l.tree.folder(path).and_then(|f| l.changes_in(f).next()) else { return };
            first.path.clone()
        } else {
            path.into()
        };
        match want {
            Some(want) => self.show_there(&path, want, out),
            None => self.show(&path, Want::Left, true, out),
        }
    }

    /// The lines of the open file that are wanted, with everything that hid
    /// them unfolded.
    pub(crate) fn land_on(&mut self, lines: Lines) -> Option<Target> {
        let (_, doc) = self.opened()?;
        let side = if lines.old { &doc.old } else { &doc.new };
        let last = (side.text.len() as u32).checked_sub(1)?;
        let (from, to) = (lines.from.min(last), lines.to.min(last + 1));
        let line = self.unfold(lines.old, from)?;
        self.open_round(line);
        Some(Target::Line { old: lines.old, line: from, start: 0, len: 0, to })
    }

    pub(crate) fn link_lines(&self, place: u32, doc: &Doc) -> Option<Lines> {
        self.guided.as_ref()?.seat(place as usize, doc)
    }

    // ----- what was read ------------------------------------------------------------------

    pub(crate) fn is_part_read(&self, path: &str, part: &Part) -> bool {
        self.read.contains_key(path) || self.parts.get(path).is_some_and(|p| p.contains(&part.hash))
    }

    /// What is read of the open file is marked as read.
    pub(crate) fn is_open_read(&self) -> bool {
        let Some(open) = &self.open else { return false };
        let part = open.part.and_then(|p| self.files.get(&open.path)?.sorted.as_ref()?.part(p).copied());
        part.map_or_else(|| self.read.contains_key(&*open.path), |p| self.is_part_read(&open.path, &p))
    }

    /// The line at the top of the screen.
    pub(crate) fn top(&self) -> Option<u32> {
        let open = self.open.as_ref()?;
        self.places.get(&place_name(&open.path, open.part)).map(|p| p.line)
    }

    /// All parts of a file are marked, or none is.
    pub(crate) fn mark_parts(&mut self, path: &str, read: bool) {
        match self.files.get(path).and_then(|f| f.sorted.clone()).filter(|_| read) {
            Some(s) => self.parts.entry(path.into()).or_default().extend(s.parts.iter().map(|p| p.hash)),
            None => { self.parts.remove(path); }
        }
    }

    pub(crate) fn set_part_read(&mut self, path: &str, block: u32, read: bool) {
        let Some(sorted) = self.files.get(path).and_then(|f| f.sorted.clone()) else {
            // Its text isn't here yet: it gets the mark when it comes.
            let blocks = self.reading_parts.entry(path.into()).or_default();
            _ = if read { blocks.insert(block) } else { blocks.remove(&block) };
            return;
        };
        let Some(part) = sorted.part(block).copied() else { return };
        if read {
            self.parts.entry(path.into()).or_default().insert(part.hash);
        } else {
            // The others were read with it, and still are.
            if self.read.contains_key(path) {
                self.set_read(path, false);
                self.parts.entry(path.into()).or_default().extend(sorted.parts.iter().map(|p| p.hash));
            }
            if let Some(p) = self.parts.get_mut(path) {
                p.remove(&part.hash);
            }
        }
        if read && sorted.parts.iter().all(|p| self.is_part_read(path, p)) {
            self.set_read(path, true);
        }
        self.stale = true;
    }

    /// The file has another content than when it was read, or its parts were
    /// read somewhere else: `true`, if all that changed in it was read.
    pub(crate) fn has_read_parts(&self, path: &str) -> bool {
        let (Some(s), Some(known)) = (self.files.get(path).and_then(|f| f.sorted.as_ref()), self.parts.get(path)) else { return false };
        s.parts.iter().all(|p| known.contains(&p.hash))
    }

    /// Files all of whose parts are read are read.
    pub(crate) fn finish_read(&mut self) {
        let done: Vec<Arc<str>> = self.files.keys().filter(|p| !self.read.contains_key(&***p) && self.has_read_parts(p)).cloned().collect();
        done.iter().for_each(|p| self.set_read(p, true));
    }

    /// The changed lines that were read of files that aren't read to the end:
    /// another guide may cut them otherwise.
    fn read_lines(&self) -> HashMap<Arc<str>, Vec<ravenglass_text::Hunk>> {
        let some = self.files.iter().filter(|(p, _)| self.parts.contains_key(&***p) && !self.read.contains_key(&***p));
        some.filter_map(|(p, f)| {
            let s = f.sorted.as_ref()?;
            let is_read = |b: &u32| s.part(*b).is_some_and(|x| self.is_part_read(p, x));
            Some((p.clone(), s.hunks.iter().zip(&s.of).filter(|(_, b)| is_read(b)).map(|(h, _)| h.clone()).collect()))
        }).collect()
    }

    fn keep_read(&mut self, path: &Arc<str>, doc: &Doc, sorted: Option<&Sorted>, read: &HashMap<Arc<str>, Vec<ravenglass_text::Hunk>>) {
        let Some(s) = sorted else { return };
        if self.read.get(&**path) == Some(&doc.facts.hash) {
            self.parts.insert(path.to_string(), s.parts.iter().map(|p| p.hash).collect());
            return;
        }
        let Some(lines) = read.get(path) else { return };
        let has = |r: &std::ops::Range<u32>, side: fn(&ravenglass_text::Hunk) -> &std::ops::Range<u32>| r.clone().all(|l| lines.iter().any(|h| side(h).contains(&l)));
        let is_read = |b: u32| s.hunks.iter().zip(&s.of).filter(|(_, x)| **x == b).all(|(h, _)| has(&h.old, |h| &h.old) && has(&h.new, |h| &h.new));
        let known = s.parts.iter().filter(|p| p.added + p.removed > 0 && is_read(p.block)).map(|p| p.hash);
        self.parts.entry(path.to_string()).or_default().extend(known);
    }

    // ----- the list -------------------------------------------------------------------------

    /// What each block has, in the order it is read.
    pub(crate) fn pairs(&self) -> Vec<Pair> {
        let (Some(guided), Some(listing)) = (&self.guided, &self.listing) else { return Vec::new() };
        let mut all: Vec<(u32, u32, u32, Pair)> = Vec::with_capacity(listing.changes.len() + 16);
        for (i, c) in (0..).zip(listing.changes.iter()) {
            let mut add = |block: u32, part: Option<Part>| all.push((block, guided.plan.order(&c.path, block), i, Pair { block, path: c.path.clone(), part }));
            match self.files.get(&c.path).and_then(|f| f.sorted.as_ref()) {
                Some(s) => s.parts.iter().for_each(|p| add(p.block, Some(*p))),
                None => guided.plan.of(&c.path).blocks().into_iter().for_each(|b| add(b, None)),
            }
        }
        all.sort_unstable_by_key(|a| (a.0, a.1, a.2));
        all.into_iter().map(|a| a.3).collect()
    }

    pub(crate) fn is_pair_read(&self, p: &Pair) -> bool {
        p.part.as_ref().map_or_else(|| self.read.contains_key(&*p.path), |x| self.is_part_read(&p.path, x))
    }

    pub(crate) fn is_pair_hidden(&self, p: &Pair) -> bool {
        !self.show_read && self.is_pair_read(p)
    }

    /// Where the reader is among them.
    pub(crate) fn pair_here(&self, all: &[Pair]) -> Option<usize> {
        let open = self.open.as_ref()?;
        all.iter().position(|p| p.path == open.path && Some(p.block) == open.part)
    }

    pub(crate) fn block_states(&self, all: &[Pair]) -> Vec<BlockState> {
        let Some(guided) = &self.guided else { return Vec::new() };
        let mut out = vec![BlockState::default(); guided.guide.blocks.len() + 1];
        let mut had: HashMap<(&str, u32), u64> = guided.kept.parts.iter().flat_map(|(p, all)| all.iter().map(move |(b, h)| ((&**p, *b), *h))).collect();
        for p in all {
            let s = &mut out[p.block as usize];
            let (added, removed) = p.part.map_or((0, 0), |x| (x.added, x.removed));
            (s.files, s.added, s.removed) = (s.files + 1, s.added + added, s.removed + removed);
            if !self.is_pair_read(p) {
                (s.left, s.unread) = (s.left + added + removed, s.unread + 1);
            }
            let was = had.remove(&(&*p.path, p.block));
            s.is_other |= p.part.is_some_and(|x| was != Some(x.hash));
        }
        for (_, block) in had.into_keys() {
            if let Some(s) = out.get_mut(block as usize) {
                s.is_other = true;
            }
        }
        out
    }

    /// The files of the open block, or those of `block`.
    pub(crate) fn set_block_read(&mut self, row: &str, read: bool) -> bool {
        let Some(block) = block_of(row) else { return false };
        let mut files = 0;
        for p in self.pairs().into_iter().filter(|p| p.block == block) {
            let waits = p.part.is_none() && self.reading_parts.get(&p.path).is_some_and(|b| b.contains(&block));
            if (waits || self.is_pair_read(&p)) != read {
                self.set_part_read(&p.path, block, read);
                files += 1;
            }
        }
        if files > 0 {
            self.say(if read { Toast::Read { files } } else { Toast::NotRead { files } });
        }
        true
    }

    pub(crate) fn is_block_read(&self, block: u32) -> bool {
        self.pairs().iter().filter(|p| p.block == block).all(|p| self.is_pair_read(p))
    }

    /// Remarks that aren't dismissed, by the file they are about and the
    /// block they are in.
    pub(crate) fn remarks_by_file(&self) -> HashMap<(&str, Option<u32>), u32> {
        let mut out = HashMap::new();
        let Some(g) = &self.guided else { return out };
        for (_, r) in g.guide.remarks.iter().enumerate().filter(|(i, _)| !g.is_dismissed(*i)) {
            *out.entry((&*g.kept.seats[r.place as usize].path, r.block)).or_default() += 1;
        }
        out
    }

    pub(crate) fn guide_row(&self) -> Option<TreeRow> {
        self.guided.as_ref().map(|_| TreeRow { path: GUIDE.into(), name: GUIDE.into(), changed: true, picked: self.guiding, ..TreeRow::default() })
    }

    /// The list by blocks: a row for each, and under it its files.
    pub(crate) fn block_rows(&self, written: &BTreeSet<&str>, waiting: &HashMap<Arc<str>, u32>) -> Vec<TreeRow> {
        let (Some(guided), Some(listing)) = (&self.guided, &self.listing) else { return Vec::new() };
        let pairs = self.pairs();
        let (states, remarks, here) = (self.block_states(&pairs), self.remarks_by_file(), self.pair_here(&pairs));
        // Threads belong to the file: they are counted once.
        let mut first: HashMap<&str, u32> = HashMap::with_capacity(pairs.len());
        for p in &pairs {
            first.entry(&p.path).or_insert(p.block);
        }
        let mut out = Vec::with_capacity(pairs.len() + states.len());
        let mut at = 0;
        for (block, s) in (0..).zip(&states) {
            let own = at..at + s.files as usize;
            at = own.end;
            let is_here = here.is_some_and(|h| own.contains(&h));
            if s.files == 0 || s.unread == 0 && !self.show_read && !is_here {
                continue;
            }
            let name = row_name(block);
            let is_open = self.folders.get(&name).copied().unwrap_or(false);
            let title = guided.guide.title_of(block).unwrap_or_default();
            out.push(TreeRow {
                path: name.into(),
                name: title.into(),
                folder: true,
                open: is_open,
                changed: true,
                added: s.left,
                read: s.unread == 0,
                again: s.is_other && block < guided.rest(),
                block: Some(block),
                skim: guided.guide.blocks.get(block as usize).is_some_and(|b| b.skim),
                ..TreeRow::default()
            });
            for i in own.filter(|_| is_open) {
                let p = &pairs[i];
                if self.is_pair_hidden(p) && here != Some(i) {
                    continue;
                }
                let node = listing.tree.find(&p.path).map(|n| &listing.tree.nodes[n as usize]);
                let part = p.part.unwrap_or(Part { block, added: 0, removed: 0, hash: 0 });
                let name = p.path.rsplit('/').next().unwrap_or_default();
                let is_first = first.get(&*p.path) == Some(&block);
                let own = remarks.get(&(&*p.path, Some(block))).copied().unwrap_or(0);
                out.push(TreeRow {
                    path: p.path.clone(),
                    name: name.into(),
                    depth: 1,
                    changed: true,
                    status: node.and_then(|n| listing.changes.get(n.change? as usize)).map(|c| c.status),
                    added: part.added,
                    removed: part.removed,
                    read: self.is_pair_read(p),
                    again: !self.is_pair_read(p) && self.again.contains(&*p.path),
                    picked: here == Some(i),
                    threads: own + if is_first { waiting.get(&p.path).copied().unwrap_or(0) } else { 0 },
                    written: is_first && written.contains(&*p.path),
                    block: Some(block),
                    ..TreeRow::default()
                });
            }
        }
        out
    }

    /// All blocks of the list are opened, or closed.
    pub(crate) fn toggle_blocks(&mut self) {
        let is_open = !self.rows.iter().any(|r| r.folder && r.open);
        for b in 0..=self.guided.as_ref().map_or(0, |g| g.rest()) {
            self.folders.insert(row_name(b), is_open);
        }
        self.stale = true;
    }

    // ----- remarks ------------------------------------------------------------------------------

    /// Those about the open file, where they are in it.
    pub(crate) fn seated_remarks(&self) -> Vec<(usize, Seat)> {
        let (Some(g), Some((path, doc))) = (&self.guided, self.open.as_ref().and_then(|o| Some((&o.path, o.doc.as_ref()?)))) else { return Vec::new() };
        if doc.kind != Kind::Text {
            return Vec::new();
        }
        let about = |i: &usize| *g.kept.seats[g.guide.remarks[*i].place as usize].path == **path && !g.is_dismissed(*i);
        (0..g.guide.remarks.len()).filter(about).map(|i| {
            // Under the last of its lines.
            let at = g.seat(g.guide.remarks[i].place as usize, doc).map_or(Seat { old: false, line: 0, moved: false }, |l| Seat { old: l.old, line: l.to.saturating_sub(1).max(l.from), moved: l.from == l.to });
            let old = at.old || doc.new.text.is_empty();
            // If the end of the file was deleted, it is under what is last now.
            let last = (if old { &doc.old } else { &doc.new }).text.len().saturating_sub(1) as u32;
            (i, Seat { old, line: at.line.min(last), ..at })
        }).collect()
    }

    pub(crate) fn is_remark_unfolded(&self, id: u64) -> bool {
        !self.threads.is_turned(&format!("{REMARK}{id}"))
    }

    pub(crate) fn dismiss(&mut self, id: &str, out: &mut Out) {
        let Some(guided) = self.guided.clone() else { return };
        let Some(i) = guided.remark(id) else { return };
        let mut kept = guided.kept.clone();
        kept.dismissed.insert(guided.guide.remarks[i].id);
        self.guided = Guided::new(kept).map(Arc::new);
        self.keep_guide(out);
        self.stale = true;
    }

    /// Its words go into the box of a comment at its line: the reader changes
    /// them and sends them, or doesn't.
    pub(crate) fn discuss(&mut self, id: &str, out: &mut Out) {
        let Some(guided) = self.guided.clone() else { return };
        let Some(i) = guided.remark(id) else { return };
        let Some((_, at)) = self.seated_remarks().into_iter().find(|r| r.0 == i) else { return };
        self.comment(at.old, at.line, out);
        self.suggest(ravenglass_guide::guide::without_links(&guided.guide.remarks[i].text), out);
    }

    /// To a target of the open file.
    pub(crate) fn reveal(&mut self, target: Target) {
        self.reveal = Reveal { serial: self.reveal.serial + 1, target };
    }
}

