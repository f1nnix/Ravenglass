//! The page of the merge request itself: what its author wrote about it, and
//! what was said about all of it, not about a line. It is the first row of
//! the list. What is said about something that isn't among the files here
//! is on it too, or nobody would see it.

use crate::model::Model;
use crate::ops::*;
use crate::requests;
use crate::threads::Thread;
use crate::{Out, Reply};

/// It stands among the paths of the files, and no file is called so.
pub const TALK: &str = "";

/// The request as its author wrote it down.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct About {
    pub title: String,
    pub author: String,
    /// Seconds since 1970.
    pub time: Option<i64>,
    pub source: String,
    pub target: String,
    /// Markdown.
    pub text: String,
}

impl Model {
    pub(crate) fn has_talk(&self) -> bool {
        self.saved.request.is_some() && self.listing.is_some()
    }

    /// The page takes the place of the open file.
    pub(crate) fn show_talk(&mut self, remember: bool, out: &mut Out) {
        if self.talking || !self.has_talk() {
            return;
        }
        self.leave(TALK, None, remember);
        (self.open, self.talking, self.guiding) = (None, true, false);
        self.stale = true;
        self.touch(out);
        self.hear(out);
    }

    /// The threads that are on the page, the first one first.
    pub(crate) fn talk_threads(&self) -> Vec<&Thread> {
        let mut all: Vec<_> = self.threads.all.iter().filter(|t| self.home(t).is_none()).collect();
        all.sort_by_key(|t| t.notes[0].id);
        all
    }

    /// Somebody wrote there since the reader last saw it.
    pub(crate) fn has_news(&self) -> bool {
        let me = self.user();
        self.talk_threads().iter().flat_map(|t| &t.notes).any(|n| n.id > self.saved.heard && Some(&n.user) != me.as_ref())
    }

    /// The page is on the screen: what is there now is no news.
    pub(crate) fn hear(&mut self, out: &mut Out) {
        if !self.talking || self.threads.rests {
            return;
        }
        let last = self.talk_threads().iter().flat_map(|t| &t.notes).map(|n| n.id).max().unwrap_or(0);
        if last > self.saved.heard {
            self.saved.heard = last;
            self.stale = true;
            self.touch(out);
        }
    }

    pub(crate) fn ask_about(&mut self, round: u64, out: &mut Out) {
        let Some(request) = &self.saved.request else { return };
        let path = requests::one(&request.project, request.number);
        out.web(WebOp { address: request.address.clone(), method: Method::Get, path, body: None }, move |answer| Reply::About { round, answer });
    }

    /// If it can't be got, what is known stays.
    pub(crate) fn about_came(&mut self, round: u64, answer: &WebAnswer, out: &mut Out) {
        if round != self.threads.round {
            return;
        }
        let Some(about) = requests::read_about(&answer.body).filter(|_| answer.status == 200) else {
            self.threads.no_about = Some(self.refusal(answer, false));
            return;
        };
        if let Some(r) = self.saved.request.as_mut().filter(|r| r.title != about.title) {
            r.title = about.title.clone();
            self.touch(out);
        }
        (self.threads.about, self.threads.no_about) = (Some(about), None);
    }
}
