//! Threads of a merge request: what people wrote on its lines at GitLab.
//! They are asked for when the folder is opened, when the user comes back to
//! the program or has sent something, and every half a minute between.
//!
//! GitLab says which line of which version a thread is on. Git finds that
//! line in the text on the screen, which may be another one.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use ravenglass_text::{Doc, GONE, Kind};

use crate::acts::{Act, Approval};
use crate::comments::{CommentTrouble, Draft};
use crate::model::{Model, Toast};
use crate::ops::*;
use crate::requests;
use crate::talk::{About, TALK};
use crate::{Nap, Out, Reply};

/// Between one question and the next, in ms.
const AGAIN: u64 = 30_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thread {
    pub id: String,
    /// Without any line: it is about the whole file. `None`: about the whole
    /// request, or a place in a picture.
    pub spot: Option<Spot>,
    /// The path of the file it is about, if it is about one.
    pub file: Option<String>,
    /// At least one.
    pub notes: Vec<Note>,
    pub can_resolve: bool,
    pub is_resolved: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub id: u64,
    /// The name of a person, and the one they sign in with.
    pub author: String,
    pub user: String,
    /// Seconds since 1970.
    pub time: i64,
    pub text: String,
}

/// What is known of the threads of the request the folder is of.
#[derive(Default)]
pub struct Threads {
    pub all: Vec<Thread>,
    /// Why they can't be got now.
    pub trouble: Option<CommentTrouble>,
    /// GitLab has answered.
    is_known: bool,
    /// Answers to an earlier question have another number.
    pub(crate) round: u64,
    asking: bool,
    /// The pages that are here already.
    coming: Vec<Thread>,
    /// The window can't be seen: nobody needs them now. And whether it was
    /// time to ask meanwhile.
    pub(crate) rests: bool,
    is_due: bool,
    found: HashMap<String, Found>,
    /// Threads that git looks for, by the document.
    seeking: HashSet<(u64, String)>,
    /// Folded by the user, or unfolded if they are resolved.
    turned: BTreeSet<String>,
    /// What is on its way to GitLab, by its number, and why the last such
    /// thing wasn't done.
    pub(crate) doing: Vec<(u64, Act)>,
    pub undone: Option<CommentTrouble>,
    /// `None`: it isn't known, or there is no such thing there.
    pub approval: Option<Approval>,
    /// `None`: it isn't known yet, or not to be had.
    pub about: Option<About>,
    pub no_about: Option<CommentTrouble>,
}

/// A document, and the threads that are to be found in it.
type Sought = (Arc<Doc>, Vec<(String, Spot)>);

/// Where a thread is in a document.
struct Found {
    doc: u64,
    spot: Spot,
    seat: Seat,
    /// There may be more commits here now.
    is_old: bool,
}

impl Threads {
    pub(crate) fn of_another_folder(&self) -> Threads {
        Threads { rests: self.rests, ..Threads::default() }
    }

    pub(crate) fn is_turned(&self, id: &str) -> bool {
        self.turned.contains(id)
    }

    /// The open file has another text: its threads go along with their lines
    /// till git says where they are.
    pub(crate) fn follow(&mut self, was: &Doc, doc: &Doc, map: &[u32]) {
        for f in self.found.values_mut().filter(|f| f.doc == was.id) {
            (f.doc, f.is_old) = (doc.id, true);
            if !f.seat.old {
                let line = (0..=f.seat.line).rev().find_map(|l| map.get(l as usize).copied().filter(|l| *l != GONE));
                f.seat.line = line.unwrap_or(0);
            }
        }
    }
}

impl Model {
    /// Which file here a line of the request is in.
    fn file_of(&self, spot: &Spot) -> Option<Arc<str>> {
        let changes = &self.listing.as_ref()?.changes;
        let was = |c: &Change| *c.old_path.as_deref().unwrap_or(&c.path) == *spot.old_path;
        self.change(&spot.new_path).or_else(|| changes.iter().find(|c| was(c))).map(|c| c.path.clone())
    }

    /// The file here that a thread is shown in. `None`: it is on the page of
    /// the request, for it is about all of it, or about what can't be seen
    /// here.
    pub(crate) fn home(&self, t: &Thread) -> Option<Arc<str>> {
        let path = self.file_of(t.spot.as_ref()?)?;
        self.doc_of(&path).is_none_or(|d| d.kind == Kind::Text).then_some(path)
    }

    fn doc_of(&self, path: &str) -> Option<Arc<Doc>> {
        let open = self.open.as_ref().filter(|o| *o.path == *path).and_then(|o| o.doc.clone());
        open.or_else(|| self.files.get(path)?.doc.clone())
    }

    /// The threads of the open file and their places in it, as they are read.
    pub(crate) fn seated(&self) -> Vec<(&Thread, Seat)> {
        let Some(doc) = self.open.as_ref().and_then(|o| o.doc.as_ref()) else { return Vec::new() };
        let seat = |t: &Thread| self.threads.found.get(&t.id).filter(|f| f.doc == doc.id).map(|f| f.seat);
        let mut all: Vec<_> = self.threads.all.iter().filter_map(|t| Some((t, seat(t)?))).collect();
        all.sort_by_key(|(t, s)| (s.line, t.notes[0].id));
        all
    }

    pub(crate) fn seat(&self, thread: &str) -> Option<Seat> {
        self.seated().into_iter().find(|t| t.0.id == thread).map(|t| t.1)
    }

    pub(crate) fn is_unfolded(&self, t: &Thread) -> bool {
        t.is_resolved == self.threads.turned.contains(&t.id)
    }

    /// Threads that aren't resolved, by their files; those of the page are
    /// under its name, but for remarks that nobody can resolve.
    pub(crate) fn waiting(&self) -> HashMap<Arc<str>, u32> {
        let mut out = HashMap::new();
        for t in self.threads.all.iter().filter(|t| !t.is_resolved) {
            match self.home(t) {
                Some(path) => *out.entry(path).or_default() += 1,
                None if t.can_resolve => *out.entry(TALK.into()).or_default() += 1,
                None => {}
            }
        }
        out
    }

    pub(crate) fn toggle_thread(&mut self, id: String) {
        if !self.threads.turned.remove(&id) {
            self.threads.turned.insert(id);
        }
    }

    /// It is folded when it is resolved, and unfolded when it is open again,
    /// whatever was done to it before.
    pub(crate) fn set_resolved(&mut self, id: &str, resolved: bool) {
        if let Some(t) = self.threads.all.iter_mut().find(|t| t.id == id) {
            t.is_resolved = resolved;
            self.threads.turned.remove(id);
        }
    }

    pub(crate) fn unfold_thread(&mut self, id: &str) {
        if self.threads.all.iter().any(|t| t.id == id && !self.is_unfolded(t)) {
            self.toggle_thread(id.into());
        }
    }

    /// The last note in the threads of a file; `None`: they aren't known yet.
    pub(crate) fn last_said(&self, path: &str) -> Option<u64> {
        let here = |t: &&Thread| self.home(t).is_some_and(|p| *p == *path);
        self.threads.is_known.then(|| self.threads.all.iter().filter(here).flat_map(|t| &t.notes).map(|n| n.id).max().unwrap_or(0))
    }

    /// Somebody answered in a file that was read: it has to be read again.
    pub(crate) fn see_answers(&mut self, out: &mut Out) {
        let me = self.user();
        let mut theirs: HashMap<Arc<str>, u64> = HashMap::new();
        for t in &self.threads.all {
            let Some(path) = self.home(t) else { continue };
            let last = t.notes.iter().filter(|n| Some(&n.user) != me.as_ref()).map(|n| n.id).max().unwrap_or(0);
            let known = theirs.entry(path).or_default();
            *known = last.max(*known);
        }
        for path in self.read.keys().cloned().collect::<Vec<_>>() {
            match (self.said.get(&path), theirs.get(&*path)) {
                (Some(before), Some(last)) if last > before => {
                    self.read.remove(&path);
                    self.again.insert(path);
                }
                (Some(_), _) => continue,
                (None, _) => {
                    let Some(last) = self.last_said(&path) else { return };
                    self.said.insert(path, last);
                }
            }
            self.stale = true;
            self.touch(out);
        }
    }

    /// Who the user is at the server of the request.
    pub(crate) fn user(&self) -> Option<String> {
        let address = &self.saved.request.as_ref()?.address;
        self.hub.accounts.iter().find(|a| a.address == *address).map(|a| a.user.clone())
    }

    /// The last note there is, for telling a new one from it.
    pub(crate) fn last_note(&self) -> Option<u64> {
        self.threads.is_known.then(|| self.threads.all.iter().flat_map(|t| &t.notes).map(|n| n.id).max().unwrap_or(0))
    }

    // ----- asking -----------------------------------------------------------------

    /// What was asked before doesn't count any more.
    pub(crate) fn ask_threads_anew(&mut self, out: &mut Out) {
        self.threads.asking = false;
        self.ask_threads(out);
    }

    pub(crate) fn ask_threads(&mut self, out: &mut Out) {
        let Some(request) = self.saved.request.as_ref().filter(|_| !self.threads.asking) else { return };
        self.threads.is_due = false;
        self.count += 1;
        self.threads.round = self.count;
        self.threads.coming.clear();
        if !self.hub.accounts.iter().any(|a| a.address == request.address) {
            let address = request.address.clone();
            self.threads.approval = None;
            return self.no_threads(CommentTrouble::NoAccount { address });
        }
        self.threads.asking = true;
        self.ask_page(1, out);
    }

    fn ask_page(&mut self, page: u32, out: &mut Out) {
        let Some(request) = &self.saved.request else { return };
        let (round, path) = (self.threads.round, requests::threads(&request.project, request.number, page));
        out.web(WebOp { address: request.address.clone(), method: Method::Get, path, body: None }, move |answer| Reply::Threads { round, page, answer });
    }

    pub(crate) fn threads_came(&mut self, round: u64, page: u32, answer: &WebAnswer, out: &mut Out) {
        if round != self.threads.round {
            return;
        }
        match requests::read_threads(&answer.body).filter(|_| answer.status == 200) {
            Some((count, threads)) => {
                self.threads.coming.extend(threads);
                if count >= requests::PAGE && page < 100 {
                    return self.ask_page(page + 1, out);
                }
                (self.threads.trouble, self.threads.is_known) = (None, true);
                let all = std::mem::take(&mut self.threads.coming);
                self.take_threads(all, out);
                self.ask_approval(round, out);
                self.ask_about(round, out);
            }
            None => {
                let trouble = self.refusal(answer, false);
                let is_denied = matches!(trouble, CommentTrouble::Denied { .. });
                self.no_threads(trouble);
                // A server may shut out who comes again and again with a bad
                // token: the next question is after a new one, or when the
                // user comes back.
                if is_denied {
                    self.threads.asking = false;
                    return;
                }
            }
        }
        self.threads.asking = false;
        out.sleep(AGAIN, Nap::Threads(round));
    }

    /// Said once, not each time they are asked for in vain.
    fn no_threads(&mut self, trouble: CommentTrouble) {
        if self.threads.trouble.replace(trouble).is_none() {
            self.say(Toast::NoThreads);
        }
    }

    pub(crate) fn time_for_threads(&mut self, round: u64, out: &mut Out) {
        if round != self.threads.round {
        } else if self.threads.rests {
            self.threads.is_due = true;
        } else {
            self.ask_threads(out);
        }
    }

    pub(crate) fn watched(&mut self, is_seen: bool, out: &mut Out) {
        self.threads.rests = !is_seen;
        if is_seen && self.threads.is_due {
            self.ask_threads(out);
        }
        self.hear(out);
    }

    fn take_threads(&mut self, mut all: Vec<Thread>, out: &mut Out) {
        // One that was written between two pages pushes another to the next.
        let mut seen = HashSet::new();
        all.retain(|t| seen.insert(t.id.clone()));
        self.settle(&all, out);
        if all == self.threads.all {
            return;
        }
        let is_as_before = |id: &String| all.iter().find(|t| t.id == *id).is_some_and(|t| self.threads.all.iter().any(|b| b.id == t.id && b.is_resolved == t.is_resolved));
        self.threads.turned.retain(is_as_before);
        self.threads.all = all;
        self.threads.found.retain(|id, _| seen.contains(id));
        self.stale = true;
        self.see_answers(out);
        self.seek_threads(out);
        self.show_old_threads();
        self.hear(out);
    }

    /// Comments that were sent and got no answer: some are here.
    fn settle(&mut self, all: &[Thread], out: &mut Out) {
        let Some(user) = self.user() else { return };
        let is_here = |d: &Draft| {
            let there = |t: &&Thread| match (&d.reply, &t.spot) {
                (Some(r), _) => *r == t.id,
                (None, Some(s)) => *s.new_path == *d.path || *s.old_path == *d.path,
                (None, None) => *d.path == *TALK,
            };
            let is_it = |n: &Note, after: u64| n.id > after && n.user == user && n.text.trim() == d.text.trim();
            if let (Some(thread), Some(edits)) = (&d.reply, d.edits) {
                return d.unsure && !d.is_sending && all.iter().filter(|t| t.id == *thread).flat_map(|t| &t.notes).any(|n| n.id == edits && n.text.trim() == d.text.trim());
            }
            d.unsure && !d.is_sending && d.after.is_some_and(|after| all.iter().filter(there).flat_map(|t| &t.notes).any(|n| is_it(n, after)))
        };
        if self.drop_drafts(is_here) {
            self.stale = true;
            self.touch(out);
        }
    }

    // ----- their places -----------------------------------------------------------

    /// Asks git where the threads are in every text that is here, so that a
    /// file is opened with them at once.
    pub(crate) fn seek_threads(&mut self, out: &mut Out) {
        let mut wanted: HashMap<u64, Sought> = HashMap::new();
        for t in &self.threads.all {
            let Some((spot, doc)) = t.spot.as_ref().zip(self.home(t).and_then(|p| self.doc_of(&p))) else { continue };
            if self.threads.found.get(&t.id).is_some_and(|f| f.doc == doc.id && f.spot == *spot && !f.is_old) || self.threads.seeking.contains(&(doc.id, t.id.clone())) {
                continue;
            }
            wanted.entry(doc.id).or_insert_with(|| (doc, Vec::new())).1.push((t.id.clone(), spot.clone()));
        }
        for (id, (doc, threads)) in wanted {
            self.threads.seeking.extend(threads.iter().map(|t| (id, t.0.clone())));
            let spots = threads.iter().map(|t| t.1.clone()).collect();
            out.git(GitOp::Seats { doc, spots }, move |o| match o {
                GitOutput::Seats(seats) => Some(Reply::Seats { doc: id, threads, seats }),
                _ => None,
            });
        }
    }

    pub(crate) fn seats(&mut self, doc: u64, threads: Vec<(String, Spot)>, seats: Vec<Seat>, out: &mut Out) {
        for (id, _) in &threads {
            self.threads.seeking.remove(&(doc, id.clone()));
        }
        // Git couldn't: they are looked for again with the next text.
        if seats.len() != threads.len() {
            return;
        }
        for ((id, spot), seat) in threads.into_iter().zip(seats) {
            let is_now = self.threads.all.iter().any(|t| t.id == id && self.home(t).and_then(|p| self.doc_of(&p)).is_some_and(|d| d.id == doc));
            if is_now {
                self.threads.found.insert(id, Found { doc, spot, seat, is_old: false });
            }
        }
        self.show_old_threads();
        // GitLab may have said another place meanwhile.
        self.seek_threads(out);
    }

    /// More of the request is in the repository: it may have the versions
    /// that some of the lines are counted in.
    pub(crate) fn seek_again(&mut self) {
        for f in self.threads.found.values_mut() {
            f.is_old = true;
        }
    }

    /// This thread is known to be here: it was just sent from this line.
    pub(crate) fn put_thread(&mut self, thread: Thread, seat: Seat) {
        if let Some((doc, spot)) = self.open.as_ref().and_then(|o| o.doc.as_ref()).map(|d| d.id).zip(thread.spot.clone()) {
            self.threads.found.insert(thread.id.clone(), Found { doc, spot, seat, is_old: false });
        }
        self.threads.all.retain(|t| t.id != thread.id);
        self.threads.all.push(thread);
        self.stale = true;
    }

    pub(crate) fn put_note(&mut self, thread: &str, note: Note) -> bool {
        let Some(t) = self.threads.all.iter_mut().find(|t| t.id == thread) else { return false };
        match t.notes.iter_mut().find(|n| n.id == note.id) {
            Some(n) => *n = note,
            None => t.notes.push(note),
        }
        true
    }

    pub(crate) fn remove_note(&mut self, thread: &str, note: u64) {
        if let Some(t) = self.threads.all.iter_mut().find(|t| t.id == thread) {
            t.notes.retain(|n| n.id != note);
        }
        self.threads.all.retain(|t| !t.notes.is_empty());
        self.drop_drafts(|d| d.edits == Some(note));
    }

    /// A thread on a line that was taken away is seen only with that line.
    /// Shown once: the user may hide the old code again.
    pub(crate) fn show_old_threads(&mut self) {
        let seated: Vec<(String, u32)> = self.seated().into_iter().filter(|(t, s)| s.old && !t.is_resolved).map(|(t, s)| (t.id.clone(), s.line)).collect();
        let Some((open, doc)) = self.opened() else { return };
        for (id, line) in seated {
            if let Some(i) = doc.hunks.iter().position(|h| h.old.contains(&line)).filter(|_| open.shown.insert(id)) {
                open.old.insert(i as u32);
            }
        }
    }
}
