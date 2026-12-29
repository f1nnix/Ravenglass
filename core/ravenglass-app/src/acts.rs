//! What a reviewer does besides writing: a thread is resolved or opened
//! again, their own comment taken back, the request approved. Each goes to
//! GitLab when the user presses it. To do one twice changes nothing, so
//! without an answer it is enough to ask how things are.

use crate::comments::CommentTrouble;
use crate::model::{Model, Toast};
use crate::ops::*;
use crate::requests;
use crate::{Out, Reply};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// `true`: it is resolved; `false`: open again.
    Resolve { thread: String, resolved: bool },
    Delete { thread: String, note: u64 },
    /// `false`: the approval is taken back.
    Approve(bool),
}

/// Who agreed to the request, and whether the user may.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Approval {
    pub is_mine: bool,
    pub can_approve: bool,
    /// The names of the others.
    pub others: Vec<String>,
}

impl Model {
    pub(crate) fn resolve(&mut self, thread: String, resolved: bool, out: &mut Out) {
        if self.threads.all.iter().any(|t| t.id == thread && t.can_resolve && t.is_resolved != resolved) {
            self.act(Act::Resolve { thread, resolved }, out);
        }
    }

    /// The comment that is in the box to be changed.
    pub(crate) fn delete_comment(&mut self, out: &mut Out) {
        let writing = self.saved.drafts.iter().find(|d| Some(d.id) == self.writing && !d.is_sending);
        if let Some((thread, note)) = writing.and_then(|d| Some((d.reply.clone()?, d.edits?))) {
            self.act(Act::Delete { thread, note }, out);
        }
    }

    pub(crate) fn approve(&mut self, yes: bool, out: &mut Out) {
        if self.threads.approval.as_ref().is_some_and(|a| if yes { a.can_approve && !a.is_mine } else { a.is_mine }) {
            self.act(Act::Approve(yes), out);
        }
    }

    pub(crate) fn is_doing(&self, act: impl Fn(&Act) -> bool) -> bool {
        self.threads.doing.iter().any(|d| act(&d.1))
    }

    fn act(&mut self, act: Act, out: &mut Out) {
        let is_same = |a: &Act| match (a, &act) {
            (Act::Resolve { thread: a, .. }, Act::Resolve { thread: b, .. }) => a == b,
            (Act::Approve(_), Act::Approve(_)) => true,
            (a, b) => a == b,
        };
        let Some(request) = self.saved.request.clone().filter(|_| !self.is_doing(is_same)) else { return };
        if let Some(trouble) = self.signed_out() {
            return self.not_done(trouble);
        }
        let (project, number) = (&request.project, request.number);
        let (method, path, body) = match &act {
            Act::Resolve { thread, resolved } => (Method::Put, requests::thread_at(project, number, thread), Some(serde_json::json!({ "resolved": resolved }))),
            Act::Delete { thread, note } => (Method::Delete, requests::note_at(project, number, thread, *note), None),
            // What was read is what is approved: if there is more by now,
            // GitLab says no.
            Act::Approve(true) => {
                let Some(head) = self.listing.as_ref().and_then(|l| l.repo.head.clone()) else { return self.not_done(CommentTrouble::NoVersion) };
                (Method::Post, requests::approve(project, number), Some(serde_json::json!({ "sha": head })))
            }
            Act::Approve(false) => (Method::Post, requests::unapprove(project, number), Some(serde_json::json!({}))),
        };
        self.count += 1;
        let id = self.count;
        self.threads.doing.push((id, act));
        out.web(WebOp { address: request.address, method, path, body: body.map(|b| b.to_string()) }, move |answer| Reply::Done { id, answer });
    }

    pub(crate) fn done(&mut self, id: u64, answer: &WebAnswer, out: &mut Out) {
        // Those of a folder left behind aren't there.
        let Some(i) = self.threads.doing.iter().position(|d| d.0 == id) else { return };
        let act = self.threads.doing.remove(i).1;
        // An answer that isn't about that is somebody else's page.
        let is_done = matches!(answer.status, 200 | 201);
        let resolved = requests::read_thread(&answer.body).filter(|_| is_done).map(|t| t.is_resolved);
        let approval = requests::read_approval(&answer.body, self.user().as_deref()).filter(|_| is_done);
        match &act {
            Act::Resolve { thread, resolved: to } if resolved == Some(*to) => self.set_resolved(thread, *to),
            // Gone is gone, whoever did it.
            Act::Delete { thread, note } if matches!(answer.status, 204 | 404) => self.remove_note(thread, *note),
            Act::Approve(yes) if approval.is_some() => {
                self.threads.approval = approval;
                self.say(if *yes { Toast::Approved } else { Toast::NotApproved });
            }
            _ => self.not_done(match (self.refusal(answer, true), &act, answer.status) {
                // The token was good a moment ago: it is the user who may not.
                (CommentTrouble::Denied { .. }, Act::Approve(_), _) => CommentTrouble::NotAllowed,
                (CommentTrouble::Refused(_), _, 403) => CommentTrouble::NotAllowed,
                (CommentTrouble::Refused(_), Act::Approve(_), 409) => CommentTrouble::Newer,
                (CommentTrouble::NoRequest, Act::Resolve { .. }, _) => CommentTrouble::NoThread,
                (CommentTrouble::Unsure { address, why }, ..) => CommentTrouble::Unreachable { address, why },
                (other, ..) => other,
            }),
        }
        self.stale = true;
        self.touch(out);
        self.ask_threads_anew(out);
    }

    fn not_done(&mut self, trouble: CommentTrouble) {
        self.threads.undone = Some(trouble);
        self.say(Toast::NotDone);
    }

    // ----- who approved it -----------------------------------------------------------

    pub(crate) fn ask_approval(&mut self, round: u64, out: &mut Out) {
        let Some(request) = &self.saved.request else { return };
        let path = requests::approvals(&request.project, request.number);
        out.web(WebOp { address: request.address.clone(), method: Method::Get, path, body: None }, move |answer| Reply::Approval { round, answer });
    }

    /// Not every GitLab has it, nor everybody may see it: then there is
    /// nothing about it on the screen.
    pub(crate) fn approval_came(&mut self, round: u64, answer: &WebAnswer) {
        if round != self.threads.round {
            return;
        }
        match answer.status {
            200 => self.threads.approval = requests::read_approval(&answer.body, self.user().as_deref()),
            400..=499 => self.threads.approval = None,
            _ => {}
        }
    }
}
