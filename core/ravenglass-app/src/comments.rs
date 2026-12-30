//! Comments on the lines of a merge request or on all of it, and answers in
//! its threads: what
//! the user writes, which line of the request it is about, and sending it.
//! This is all that is ever written to GitLab, and only when the user says so.
//!
//! What was typed isn't lost: it is kept with the reviews of the folder till
//! it is sent or the user deletes it.

use std::sync::Arc;

use ravenglass_text::{Doc, GONE, Kind, Text};
use serde::{Deserialize, Serialize};

use crate::model::{Model, Toast};
use crate::ops::*;
use crate::requests;
use crate::talk::TALK;
use crate::{Out, Reply};

/// A comment that isn't sent.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Draft {
    /// `TALK`: it is about the whole request, or answers on its page.
    pub path: String,
    /// The line is one of the old text.
    #[serde(default)]
    pub old: bool,
    pub line: u32,
    /// What the line says: it is found by that in a file that has changed.
    #[serde(default)]
    pub words: String,
    pub text: String,
    /// It answers in this thread.
    #[serde(default)]
    pub reply: Option<String>,
    /// It is to stand in place of this comment of that thread.
    #[serde(default)]
    pub edits: Option<u64>,
    /// Once it is there, the thread is resolved, or open again if it was.
    #[serde(skip)]
    turning: bool,
    /// It was sent, and there was no answer: it may be there.
    #[serde(default)]
    pub unsure: bool,
    /// The last note there was before that.
    #[serde(default)]
    pub after: Option<u64>,
    #[serde(skip)]
    pub id: u64,
    #[serde(skip)]
    pub is_sending: bool,
    #[serde(skip)]
    pub trouble: Option<CommentTrouble>,
    #[serde(skip)]
    spot: Looked,
}

impl Draft {
    pub fn is(&self, other: &Draft) -> bool {
        let all = |d: &Draft| (d.path.clone(), d.old, d.line, d.text.clone(), d.reply.clone(), d.edits);
        all(self) == all(other)
    }
}

/// Where the line is in the request.
#[derive(Clone, Debug, Default)]
enum Looked {
    #[default]
    Unknown,
    /// It is being looked for; an answer with another number is too late.
    Asked(u64),
    Known(Spot),
}

/// Why a comment isn't there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommentTrouble {
    /// The user signed out of its server.
    NoAccount { address: String },
    /// The token isn't good any more.
    Denied { address: String },
    /// It is good for reading only.
    ReadOnly { address: String },
    /// Nothing was sent yet.
    Unreachable { address: String, why: String },
    /// It was sent, and nobody said what came of it.
    Unsure { address: String, why: String },
    NoRequest,
    /// The thread it answers in was deleted.
    NoThread,
    /// GitLab doesn't know the commits of this folder.
    NoVersion,
    /// There are commits in the request that aren't in this folder.
    Newer,
    /// The user may not do this.
    NotAllowed,
    /// The line isn't in the request: it was written here, later.
    NotThere,
    /// What GitLab or git said.
    Refused(String),
}

impl Model {
    /// The lines of this file may be in the request the folder is of.
    pub fn takes_comments(&self, path: &str, doc: &Doc) -> bool {
        self.saved.request.is_some() && doc.kind == Kind::Text && self.change(path).is_some()
    }

    fn draft(&mut self, id: u64) -> Option<&mut Draft> {
        self.saved.drafts.iter_mut().find(|d| d.id == id)
    }

    /// The box is to be at this line.
    pub(crate) fn comment(&mut self, old: bool, line: u32, out: &mut Out) {
        if self.talking {
            return self.begin(Draft { path: TALK.into(), ..Draft::default() });
        }
        let Some((path, doc)) = self.open.as_ref().and_then(|o| Some((o.path.clone(), o.doc.clone()?))) else { return };
        let side = side(&doc, old);
        if line as usize >= side.len() || !self.takes_comments(&path, &doc) {
            return;
        }
        self.show_line(old, line, out);
        let words = side.line(line as usize).to_string();
        let id = self.take_up(Draft { path: path.to_string(), old, line, words, ..Draft::default() });
        self.locate(id, out);
    }

    /// The place of a box under this thread; `None`: it isn't on the screen.
    fn under(&self, thread: &str) -> Option<Draft> {
        if self.talking {
            return self.talk_threads().iter().any(|t| t.id == thread).then(|| Draft { path: TALK.into(), ..Draft::default() });
        }
        let open = self.open.as_ref()?;
        let (Seat { old, line, .. }, doc) = (self.seat(thread)?, open.doc.as_ref()?);
        let text = side(doc, old);
        let words = if (line as usize) < text.len() { text.line(line as usize).to_string() } else { String::new() };
        Some(Draft { path: open.path.to_string(), old, line, words, ..Draft::default() })
    }

    /// The box is there, and needs no line to be found.
    fn begin(&mut self, new: Draft) {
        let (id, trouble) = (self.take_up(new), self.signed_out());
        if let Some(d) = self.draft(id).filter(|d| !d.is_sending) {
            d.trouble = trouble;
        }
    }

    /// The box is to be under this thread.
    pub(crate) fn reply(&mut self, thread: String, out: &mut Out) {
        let Some(at) = self.under(&thread) else { return };
        self.unfold_thread(&thread);
        self.show_line(at.old, at.line, out);
        self.begin(Draft { reply: Some(thread), ..at });
    }

    /// The box is to be under this thread, with a comment of it.
    pub(crate) fn edit(&mut self, thread: String, note: u64, out: &mut Out) {
        let Some(at) = self.under(&thread) else { return };
        let Some(text) = self.said_in(&thread, note).map(str::to_string) else { return };
        self.show_line(at.old, at.line, out);
        self.begin(Draft { text, reply: Some(thread), edits: Some(note), ..at });
    }

    fn said_in(&self, thread: &str, note: u64) -> Option<&str> {
        let t = self.threads.all.iter().find(|t| t.id == thread)?;
        t.notes.iter().find(|n| n.id == note).map(|n| &*n.text)
    }

    /// There is something in it that isn't at GitLab.
    pub(crate) fn is_begun(&self, d: &Draft) -> bool {
        let was = d.reply.as_ref().zip(d.edits).and_then(|(t, n)| self.said_in(t, n));
        !d.text.trim().is_empty() && was != Some(&d.text)
    }

    /// `true`: there were some.
    pub(crate) fn drop_drafts(&mut self, which: impl Fn(&Draft) -> bool) -> bool {
        let gone: Vec<u64> = self.saved.drafts.iter().filter(|d| which(d)).map(|d| d.id).collect();
        self.saved.drafts.retain(|d| !gone.contains(&d.id));
        self.writing = self.writing.filter(|w| !gone.contains(w));
        !gone.is_empty()
    }

    /// The one that was begun there, or this new one, is in the box now.
    fn take_up(&mut self, new: Draft) -> u64 {
        let same = |d: &Draft| d.path == new.path && (&d.reply, d.edits) == (&new.reply, new.edits) && (d.reply.is_some() || (d.old, d.line) == (new.old, new.line));
        if self.saved.drafts.iter().find(|d| same(d)).map(|d| d.id) != self.writing {
            self.put_away();
        }
        let id = match self.saved.drafts.iter().find(|d| same(d)) {
            Some(d) => d.id,
            None => {
                self.count += 1;
                self.saved.drafts.push(Draft { id: self.count, ..new });
                self.count
            }
        };
        self.writing = Some(id);
        id
    }

    pub(crate) fn signed_out(&self) -> Option<CommentTrouble> {
        let request = self.saved.request.as_ref()?;
        (!self.hub.accounts.iter().any(|a| a.address == request.address)).then(|| CommentTrouble::NoAccount { address: request.address.clone() })
    }

    /// The line a comment is at: an answer is where its thread is.
    pub(crate) fn place_of(&self, d: &Draft) -> (bool, u32) {
        d.reply.as_ref().and_then(|t| self.seat(t)).map_or((d.old, d.line), |s| (s.old, s.line))
    }

    pub(crate) fn type_comment(&mut self, text: String, out: &mut Out) {
        let Some(i) = self.saved.drafts.iter().position(|d| Some(d.id) == self.writing && !d.is_sending) else { return };
        // The list has a mark for a file with something written.
        let was = self.is_begun(&self.saved.drafts[i]);
        self.saved.drafts[i].text = text;
        self.stale |= was != self.is_begun(&self.saved.drafts[i]);
        self.touch(out);
    }

    /// Words for the box that is open, if nothing is written there yet.
    pub(crate) fn suggest(&mut self, text: String, out: &mut Out) {
        let is_empty = self.saved.drafts.iter().any(|d| Some(d.id) == self.writing && d.text.trim().is_empty());
        if is_empty {
            self.type_comment(text, out);
        }
    }

    /// The box goes. What is in it is kept, if there is anything.
    pub(crate) fn put_away(&mut self) {
        let Some(i) = self.writing.take().and_then(|id| self.saved.drafts.iter().position(|d| d.id == id)) else { return };
        let d = &self.saved.drafts[i];
        if !d.is_sending && !self.is_begun(d) {
            self.saved.drafts.remove(i);
        }
    }

    pub(crate) fn send_comment(&mut self, turning: bool, out: &mut Out) {
        let Some(id) = self.writing else { return };
        let Some(d) = self.draft(id).filter(|d| !d.is_sending && !d.text.trim().is_empty()) else { return };
        (d.is_sending, d.turning, d.trouble) = (true, turning, None);
        if d.reply.is_some() || *d.path == *TALK {
            return match self.signed_out() {
                None => self.post(id, out),
                Some(trouble) => self.failed(id, trouble),
            };
        }
        match d.spot {
            Looked::Known(_) => self.post(id, out),
            Looked::Unknown => self.locate(id, out),
            Looked::Asked(_) => {}
        }
    }

    /// Which line of the request it is: GitLab says which versions it has,
    /// git where the line is in the one that is here.
    fn locate(&mut self, id: u64, out: &mut Out) {
        let Some(request) = self.saved.request.clone() else { return };
        let Some((path, doc)) = self.open.as_ref().and_then(|o| Some((o.path.clone(), o.doc.clone()?))) else { return };
        let old_path = self.change(&path).and_then(|c| c.old_path.clone());
        let signed_out = self.signed_out();
        self.count += 1;
        let look = self.count;
        // One that is on its way knows where it goes.
        let Some(d) = self.draft(id).filter(|d| *d.path == *path && !(d.is_sending && matches!(d.spot, Looked::Known(_)))) else { return };
        d.trouble = None;
        if signed_out.is_some() {
            (d.trouble, d.is_sending, d.spot) = (signed_out, false, Looked::Unknown);
            return;
        }
        d.spot = Looked::Asked(look);
        let at = Where { path, old_path, old: d.old, line: d.line, doc };
        out.web(WebOp { address: request.address, method: Method::Get, path: requests::versions(&request.project, request.number), body: None }, move |answer| Reply::Versions { draft: id, look, at, answer });
    }

    fn is_asked(&mut self, id: u64, look: u64) -> bool {
        self.draft(id).is_some_and(|d| matches!(d.spot, Looked::Asked(l) if l == look))
    }

    pub(crate) fn versions(&mut self, id: u64, look: u64, at: Where, answer: &WebAnswer, out: &mut Out) {
        if !self.is_asked(id, look) {
            return;
        }
        match requests::read_versions(&answer.body).filter(|_| answer.status == 200) {
            Some(versions) => out.git(GitOp::Spot { versions, at }, move |o| match o {
                GitOutput::Spot(result) => Some(Reply::Spot { draft: id, look, result }),
                _ => None,
            }),
            None => {
                let trouble = self.refusal(answer, false);
                self.failed(id, trouble);
            }
        }
    }

    pub(crate) fn spotted(&mut self, id: u64, look: u64, result: Result<Spot, SpotError>, out: &mut Out) {
        if !self.is_asked(id, look) {
            return;
        }
        match result {
            Ok(spot) => {
                let Some(d) = self.draft(id) else { return };
                d.spot = Looked::Known(spot);
                if d.is_sending {
                    self.post(id, out);
                }
            }
            Err(e) => self.failed(id, match e {
                SpotError::NoVersion => CommentTrouble::NoVersion,
                SpotError::NotThere => CommentTrouble::NotThere,
                SpotError::Failed(why) => CommentTrouble::Refused(why),
            }),
        }
    }

    fn post(&mut self, id: u64, out: &mut Out) {
        let Some(request) = self.saved.request.clone() else { return };
        let after = self.last_note();
        let Some(d) = self.draft(id) else { return };
        let (method, path, body) = match (&d.reply, d.edits, &d.spot) {
            (Some(thread), Some(note), _) => (Method::Put, requests::note_at(&request.project, request.number, thread, note), requests::reply(&d.text)),
            (Some(thread), None, _) => (Method::Post, requests::replies(&request.project, request.number, thread), requests::reply(&d.text)),
            (None, ..) if *d.path == *TALK => (Method::Post, requests::discussions(&request.project, request.number), requests::reply(&d.text)),
            (None, _, Looked::Known(spot)) => (Method::Post, requests::discussions(&request.project, request.number), requests::comment(&d.text, spot)),
            _ => return,
        };
        // Until there is an answer, nobody knows. One that was sent in vain
        // before may still turn up.
        d.after = if d.unsure { d.after } else { after };
        d.unsure = true;
        self.touch(out);
        out.web(WebOp { address: request.address, method, path, body: Some(body) }, move |answer| Reply::Commented { draft: id, answer });
    }

    pub(crate) fn commented(&mut self, id: u64, answer: &WebAnswer, out: &mut Out) {
        // 202: it was nothing but commands to GitLab, and it did them.
        // 200 may be somebody else's page, about signing in.
        let is_changed = || answer.status == 200 && self.saved.drafts.iter().any(|d| d.id == id && d.edits.is_some()) && requests::read_note(&answer.body).is_some();
        if matches!(answer.status, 201 | 202) || is_changed() {
            let sent = self.saved.drafts.iter().find(|d| d.id == id).cloned();
            self.drop_drafts(|d| d.id == id);
            if !sent.as_ref().is_some_and(|d| self.stays(d, answer)) {
                self.say(Toast::Commented);
            }
            self.stale = true;
            self.ask_threads_anew(out);
            if let Some(thread) = sent.filter(|d| d.turning).and_then(|d| d.reply) {
                let was = self.threads.all.iter().any(|t| t.id == thread && t.is_resolved);
                self.resolve(thread, !was, out);
            }
        } else {
            let reply = self.draft(id).is_some_and(|d| d.reply.is_some());
            let trouble = match self.refusal(answer, true) {
                CommentTrouble::NoRequest if reply => CommentTrouble::NoThread,
                other => other,
            };
            let unsure = matches!(trouble, CommentTrouble::Unsure { .. });
            if let Some(d) = self.draft(id) {
                d.unsure = unsure;
            }
            self.failed(id, trouble);
            // It may be among the threads.
            if unsure {
                self.ask_threads_anew(out);
            }
        }
        self.touch(out);
    }

    /// What was sent is a part of a thread now, at the place of its box.
    /// `false`: that can't be seen.
    fn stays(&mut self, d: &Draft, answer: &WebAnswer) -> bool {
        let is_talk = *d.path == *TALK;
        let is_open = if is_talk { self.talking } else { self.open.as_ref().is_some_and(|o| *o.path == *d.path && o.doc.is_some()) };
        match &d.reply {
            Some(thread) => {
                let is_seen = is_open && (is_talk || self.seat(thread).is_some());
                requests::read_note(&answer.body).is_some_and(|n| self.put_note(thread, n)) && is_seen
            }
            None => {
                let thread = requests::read_thread(&answer.body).filter(|t| is_open && t.spot.is_none() == is_talk);
                let is_one = thread.is_some();
                if let Some(t) = thread {
                    self.put_thread(t, Seat { old: d.old, line: d.line, moved: false });
                }
                is_one
            }
        }
    }

    fn failed(&mut self, id: u64, trouble: CommentTrouble) {
        let writing = self.writing;
        let Some(d) = self.draft(id) else { return };
        let was_sending = std::mem::take(&mut d.is_sending);
        d.trouble = Some(trouble);
        if matches!(d.spot, Looked::Asked(_)) {
            d.spot = Looked::Unknown;
        }
        // The user has gone on and wouldn't see it.
        if was_sending && writing != Some(id) {
            self.say(Toast::NotSent);
        }
    }

    pub(crate) fn refusal(&self, answer: &WebAnswer, was_sent: bool) -> CommentTrouble {
        let address = self.saved.request.as_ref().map(|r| r.address.clone()).unwrap_or_default();
        let (error, said) = requests::read_refusal(answer);
        match answer.status {
            401 => CommentTrouble::Denied { address },
            403 if error == "insufficient_scope" => if was_sent { CommentTrouble::ReadOnly { address } } else { CommentTrouble::Denied { address } },
            404 => CommentTrouble::NoRequest,
            // Whoever stands before GitLab may have let it through.
            0 | 500.. => {
                let why = answer.trouble.clone().unwrap_or_else(|| format!("HTTP {}", answer.status));
                if was_sent && !answer.never_left { CommentTrouble::Unsure { address, why } } else { CommentTrouble::Unreachable { address, why } }
            }
            _ => CommentTrouble::Refused(said),
        }
    }
}

fn side(doc: &Doc, old: bool) -> &Text {
    if old { &doc.old.text } else { &doc.new.text }
}

/// The file has another text: its comments go along with their lines. One
/// whose line is gone stays by the line above it.
pub(crate) fn follow(drafts: &mut [Draft], path: &str, was: &Doc, doc: &Doc, map: &[u32]) {
    for d in drafts.iter_mut().filter(|d| d.path == path) {
        if d.old {
            if was.old.text != doc.old.text {
                find(d, doc);
            }
            continue;
        }
        let Some(line) = (0..=d.line).rev().find_map(|l| map.get(l as usize).copied().filter(|l| *l != GONE)) else {
            d.line = 0;
            continue;
        };
        (d.line, d.words) = (line, doc.new.text.line(line as usize).into());
    }
}

/// The file is opened, and may have changed since the comments were written.
pub(crate) fn find_again(drafts: &mut [Draft], path: &Arc<str>, doc: &Doc) {
    for d in drafts.iter_mut().filter(|d| *d.path == **path) {
        find(d, doc);
    }
}

/// The closest line that says the same.
fn find(d: &mut Draft, doc: &Doc) {
    let text = side(doc, d.old);
    if text.is_empty() || text.lines().get(d.line as usize).is_some_and(|_| text.line(d.line as usize) == d.words) {
        return;
    }
    let same = (0..text.len()).filter(|i| text.line(*i) == d.words).min_by_key(|i| i.abs_diff(d.line as usize));
    d.line = same.unwrap_or((d.line as usize).min(text.len() - 1)) as u32;
}
