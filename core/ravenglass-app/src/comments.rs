//! Comments on the lines of a merge request: what the user writes, which
//! line of the request it is about, and sending it. This is all that is ever
//! written to GitLab, and only when the user says so.
//!
//! What was typed isn't lost: it is kept with the reviews of the folder till
//! it is sent or the user deletes it.

use std::sync::Arc;

use ravenglass_text::{Doc, GONE, Kind, Text};
use serde::{Deserialize, Serialize};

use crate::model::{Model, Toast};
use crate::ops::*;
use crate::requests;
use crate::{Out, Reply};

/// A comment that isn't sent.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Draft {
    pub path: String,
    /// The line is one of the old text.
    #[serde(default)]
    pub old: bool,
    pub line: u32,
    /// What the line says: it is found by that in a file that has changed.
    #[serde(default)]
    pub words: String,
    pub text: String,
    /// It was sent, and there was no answer: it may be there.
    #[serde(default)]
    pub unsure: bool,
    #[serde(skip)]
    pub id: u64,
    #[serde(skip)]
    pub is_sending: bool,
    #[serde(skip)]
    pub trouble: Option<CommentTrouble>,
    #[serde(skip)]
    spot: Looked,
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
    /// GitLab doesn't know the commits of this folder.
    NoVersion,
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
        let Some((path, doc)) = self.open.as_ref().and_then(|o| Some((o.path.clone(), o.doc.clone()?))) else { return };
        let side = side(&doc, old);
        if line as usize >= side.len() || !self.takes_comments(&path, &doc) {
            return;
        }
        self.show_line(old, line, out);
        let words = side.line(line as usize).to_string();
        let same = |d: &Draft| *d.path == *path && (d.old, d.line) == (old, line);
        if self.saved.drafts.iter().find(|d| same(d)).map(|d| d.id) != self.writing {
            self.put_away();
        }
        let id = match self.saved.drafts.iter().find(|d| same(d)) {
            Some(d) => d.id,
            None => {
                self.count += 1;
                self.saved.drafts.push(Draft { path: path.to_string(), old, line, words, id: self.count, ..Draft::default() });
                self.count
            }
        };
        self.writing = Some(id);
        self.locate(id, out);
    }

    pub(crate) fn type_comment(&mut self, text: String, out: &mut Out) {
        if let Some(d) = self.writing.and_then(|id| self.draft(id)).filter(|d| !d.is_sending) {
            d.text = text;
            self.touch(out);
        }
    }

    /// The box goes. What is in it is kept, if there is anything.
    pub(crate) fn put_away(&mut self) {
        if let Some(id) = self.writing.take() {
            self.saved.drafts.retain(|d| d.id != id || d.is_sending || !d.text.trim().is_empty());
        }
    }

    pub(crate) fn send_comment(&mut self, out: &mut Out) {
        let Some(id) = self.writing else { return };
        let Some(d) = self.draft(id).filter(|d| !d.is_sending && !d.text.trim().is_empty()) else { return };
        d.is_sending = true;
        d.trouble = None;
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
        let is_in = self.hub.accounts.iter().any(|a| a.address == request.address);
        self.count += 1;
        let look = self.count;
        // One that is on its way knows where it goes.
        let Some(d) = self.draft(id).filter(|d| *d.path == *path && !(d.is_sending && matches!(d.spot, Looked::Known(_)))) else { return };
        d.trouble = None;
        if !is_in {
            (d.trouble, d.is_sending, d.spot) = (Some(CommentTrouble::NoAccount { address: request.address }), false, Looked::Unknown);
            return;
        }
        d.spot = Looked::Asked(look);
        let at = Where { path, old_path, old: d.old, line: d.line, doc };
        out.web(WebOp { address: request.address, path: requests::versions(&request.project, request.number), body: None }, move |answer| Reply::Versions { draft: id, look, at, answer });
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
        let Some(d) = self.draft(id) else { return };
        let Looked::Known(spot) = &d.spot else { return };
        let body = requests::comment(&d.text, spot);
        // Until there is an answer, nobody knows.
        d.unsure = true;
        self.touch(out);
        out.web(WebOp { address: request.address, path: requests::discussions(&request.project, request.number), body: Some(body) }, move |answer| Reply::Commented { draft: id, answer });
    }

    pub(crate) fn commented(&mut self, id: u64, answer: &WebAnswer, out: &mut Out) {
        // 202: it was nothing but commands to GitLab, and it did them.
        if matches!(answer.status, 201 | 202) {
            self.saved.drafts.retain(|d| d.id != id);
            if self.writing == Some(id) {
                self.writing = None;
            }
            self.say(Toast::Commented);
        } else {
            let trouble = self.refusal(answer, true);
            if let Some(d) = self.draft(id) {
                d.unsure = matches!(trouble, CommentTrouble::Unsure { .. });
            }
            self.failed(id, trouble);
        }
        self.touch(out);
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

    fn refusal(&self, answer: &WebAnswer, was_sent: bool) -> CommentTrouble {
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
