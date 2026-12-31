//! Going to a place in the code and back: where a name is defined, lines
//! that have some words, and the way that was gone.

use std::collections::BTreeSet;
use std::sync::Arc;

use ravenglass_text::Doc;

use crate::guided::{GUIDE, place_name};
use crate::model::{Model, PaletteKind, Phase, Target, Toast};
use crate::ops::{Defined, Found, GitOp, GitOutput, Hit, Sought, Where};
use crate::saved::Place;
use crate::talk::TALK;
use crate::view::PaletteRow;
use crate::{Out, Reply};

/// A place the reader left.
#[derive(Clone, Debug)]
pub(crate) struct Stop {
    pub path: Arc<str>,
    /// The block whose part of the file was read.
    pub part: Option<u32>,
    /// `None`: a page, or a file that never came.
    pub place: Option<Place>,
    /// The guide was beside it.
    pub beside: bool,
}

/// Places that are remembered, each way.
const MOST: usize = 100;
/// Lines the shell leaves round a change when the rest is folded.
const AROUND: u32 = 3;

impl Model {
    // ----- the way back -----------------------------------------------------------

    fn stop(&self) -> Option<Stop> {
        let path = self.here()?;
        let part = self.open.as_ref().and_then(|o| o.part);
        let place = if self.is_page() { None } else { self.places.get(&place_name(&path, part)).copied() };
        Some(Stop { path, part, place, beside: self.beside })
    }

    /// The reader goes somewhere of their own will: from there they can come
    /// back here, but not go on to where they came back from before.
    pub(crate) fn remember(&mut self) {
        let Some(here) = self.stop() else { return };
        self.ahead.clear();
        self.back.push(here);
        let extra = self.back.len().saturating_sub(MOST);
        self.back.drain(..extra);
    }

    /// To the place before this one, or on to the one after it.
    pub(crate) fn travel(&mut self, back: bool, out: &mut Out) {
        let here = self.stop();
        while let Some(to) = if back { self.back.pop() } else { self.ahead.pop() } {
            let is_there = match &*to.path {
                TALK => self.has_talk(),
                GUIDE => self.guided.is_some(),
                path => self.exists(path),
            };
            let is_here = here.as_ref().is_some_and(|h| (&h.path, h.part, h.place) == (&to.path, to.part, to.place));
            if !is_there || is_here {
                continue;
            }
            if let Some(here) = here {
                if back { self.ahead.push(here) } else { self.back.push(here) }
            }
            // Beside a file the guide stands as the reader has it now.
            if self.guiding {
                self.beside = to.beside;
            }
            return self.go_to(&to, out);
        }
    }

    // ----- to a line --------------------------------------------------------------

    /// To what was found, wherever that is.
    pub(crate) fn go(&mut self, hit: &Hit, out: &mut Out) {
        if self.phase == Phase::Proposal {
            self.phase = Phase::Review;
        }
        self.show_hit(hit, out);
    }

    /// The open file's line that a hit is, now that its text is here: where
    /// the reader is to be, with everything that hid it unfolded.
    pub(crate) fn land(&mut self, hit: &Hit) -> Option<Target> {
        let (_, doc) = self.opened()?;
        let (old, line) = seat(&doc, hit);
        let at = self.unfold(old, line)?;
        self.open_round(at);
        Some(Target::Line { old, line, start: hit.start, len: hit.len, to: line })
    }

    /// Shows a line of the open file, if its change or what didn't change is
    /// folded; the line of the new text that is there.
    pub(crate) fn unfold(&mut self, old: bool, line: u32) -> Option<u32> {
        let fold = self.fold;
        let (open, doc) = self.opened()?;
        let mut at = line;
        if old {
            let i = doc.hunks.iter().position(|h| h.old.contains(&line))?;
            open.old.insert(i as u32);
            open.current = Some(i as u32);
            at = doc.hunks[i].new.start;
        } else if let Some(i) = doc.hunks.iter().position(|h| h.new.contains(&line)) {
            open.current = Some(i as u32);
        } else if fold && !doc.hunks.iter().any(|h| h.new.start <= line + AROUND && line < h.new.end + AROUND) {
            open.gaps.insert(doc.hunks.iter().take_while(|h| h.new.start <= line).count() as u32);
        }
        // It may be the business of another block.
        let change = open.current.filter(|c| doc.hunks.get(*c as usize).is_some_and(|h| if old { h.old.contains(&line) } else { h.new.contains(&line) }));
        if let Some(c) = change.filter(|c| !self.is_own(*c as usize)) {
            let block = self.files.get(&*self.open.as_ref()?.path).and_then(|f| f.sorted.as_ref()).and_then(|s| s.of.get(c as usize).copied());
            if let Some(open) = &mut self.open {
                (open.part, open.beside) = (block, BTreeSet::new());
            }
            self.settle_part();
            self.stale = true;
        }
        self.uncover(at);
        Some(at)
    }

    // ----- where a name is defined --------------------------------------------------

    fn spot_at(&mut self, old: bool, line: u32) -> Option<Where> {
        let change = self.open.as_ref().and_then(|o| self.change(&o.path));
        let old_path = change.and_then(|c| c.old_path.clone());
        let (open, doc) = self.opened()?;
        Some(Where { path: open.path.clone(), old_path, old, line, doc })
    }

    /// Something is about to be looked for: so that it is found at once.
    pub(crate) fn warm(&mut self, out: &mut Out) {
        let Some(files) = self.listing.clone() else { return };
        let open = self.spot_at(false, 0);
        out.git(GitOp::Warm { files, open }, |_| Some(Reply::Warmed));
    }

    /// `uses`: where it is used instead.
    pub(crate) fn define(&mut self, old: bool, line: u32, unit: u32, uses: bool, out: &mut Out) {
        let Some(files) = self.listing.clone() else { return };
        let Some(at) = self.spot_at(old, line) else { return };
        self.count += 1;
        let round = self.count;
        self.seeking = Some(round);
        out.git(GitOp::Define { round, files, at: at.clone(), unit, uses }, move |o| match o {
            GitOutput::Defined(defined) => Some(Reply::Defined { round, at, defined }),
            _ => None,
        });
    }

    /// One place: there. Several: the reader chooses.
    pub(crate) fn defined(&mut self, round: u64, at: &Where, mut defined: Defined, out: &mut Out) {
        // The reader went on, or asked for something else.
        if self.seeking != Some(round) || self.palette.is_some() || self.here().as_ref() != Some(&at.path) {
            return;
        }
        self.seeking = None;
        if defined.name.is_empty() {
            return;
        }
        // A use that was asked from isn't news.
        if defined.sought != Sought::Definitions {
            defined.found.hits.retain(|h| !(h.path == at.path && h.old == at.old && h.line == at.line));
        }
        self.sought = defined.name.clone();
        match (&defined.found.hits[..], defined.sought) {
            ([], Sought::Uses) => self.say(Toast::NotUsed),
            ([], _) => self.say(Toast::NotDefined),
            ([one], Sought::Definitions | Sought::Uses) => self.go(&one.clone(), out),
            ([first, ..], Sought::Definitions) if defined.sure == 1 => self.go(&first.clone(), out),
            _ => self.open_places(defined),
        }
    }

    // ----- words in the files -------------------------------------------------------

    /// Asks for the lines that have the words of the palette, if it shows
    /// lines. What is there stays until the answer comes.
    pub(crate) fn seek(&mut self, out: &mut Out) {
        let Some(files) = self.listing.clone() else { return };
        self.count += 1;
        let (round, changed) = (self.count, self.only_changed);
        let Some(p) = self.palette.as_mut().filter(|p| matches!(p.kind, PaletteKind::Files | PaletteKind::Text)) else { return };
        // Files are looked for by their names first.
        let is_wanted = p.kind == PaletteKind::Text || !p.rows.iter().any(|r| matches!(r, PaletteRow::File { .. }));
        let query = p.query.trim().to_string();
        p.seeking = None;
        if !is_wanted || query.len() < 2 {
            p.found = Arc::default();
            return self.fill_palette();
        }
        p.seeking = Some(round);
        out.git(GitOp::Find { round, files, query, changed }, move |o| match o {
            GitOutput::Found(found) => Some(Reply::Found { round, found }),
            _ => None,
        });
    }

    pub(crate) fn found(&mut self, round: u64, found: Found) {
        let Some(p) = self.palette.as_mut().filter(|p| p.seeking == Some(round)) else { return };
        p.seeking = None;
        p.found = Arc::new(found);
        self.fill_palette();
    }
}

/// The rows for places that were found; `query`: only those that have it.
pub(crate) fn rows(found: &Found, query: &str, is_changed: impl Fn(&str) -> bool) -> Vec<PaletteRow> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let has = |h: &&Hit| {
        let all = format!("{} {}", h.path, h.text).to_lowercase();
        words.iter().all(|w| all.contains(w))
    };
    found.hits.iter().filter(has).map(|h| PaletteRow::Line { hit: h.clone(), changed: is_changed(&h.path) }).collect()
}

/// Where a hit is in a document: the file may have changed since, and an old
/// line may still be there.
fn seat(doc: &Doc, hit: &Hit) -> (bool, u32) {
    let is_gone = doc.new.text.is_empty() && !doc.old.text.is_empty();
    let text = if hit.old { &doc.old.text } else { &doc.new.text };
    let is_it = |line: u32| hit.len == 0 || text.line(line as usize).replace('\t', " ").contains(hit.text.trim_end());
    let count = text.len() as u32;
    let near = || (1..count).flat_map(|d| [hit.line.checked_sub(d), hit.line.checked_add(d)]).flatten().filter(|l| *l < count).take(4000).find(|l| is_it(*l));
    let line = if hit.line < count && is_it(hit.line) { hit.line } else { near().unwrap_or(hit.line.min(count.saturating_sub(1))) };
    if !hit.old || is_gone || doc.hunks.iter().any(|h| h.old.contains(&line)) {
        return (hit.old, line);
    }
    // It didn't change: the same line of the new text.
    let before = doc.hunks.iter().rev().find(|h| h.old.end <= line);
    (false, before.map_or(line, |h| line - h.old.end + h.new.end))
}
