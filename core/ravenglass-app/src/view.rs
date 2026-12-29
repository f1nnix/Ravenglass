//! What the shell draws.

use std::collections::BTreeSet;
use std::sync::Arc;

use ravenglass_text::Doc;

use crate::acts::{Act, Approval};
use crate::comments::{CommentTrouble, Draft};
use crate::hub::HubTrouble;
use crate::model::{Model, PaletteKind, Phase, Reveal, Toast};
use crate::ops::{Commit, ListError, Range, Repo, Seat, Status};
use crate::points::PointRow;
use crate::requests::{Request, RequestRow};
use crate::talk::{About, TALK};
use crate::threads::{Note, Thread};

#[derive(Clone, Debug, Default)]
pub struct ViewModel {
    pub phase: Phase,
    /// The folder that was asked for.
    pub path: String,
    pub repo: Option<Repo>,
    pub range: Option<Range>,
    pub main: Option<String>,
    pub base: Option<Commit>,
    pub commits: u32,
    pub error: Option<ListError>,
    pub loading: bool,

    pub rows: Arc<Vec<TreeRow>>,
    pub all: bool,
    pub show_read: bool,
    /// Every file of the folder.
    pub every: u32,
    pub changed: u32,
    pub read: u32,
    pub added: u32,
    pub removed: u32,

    pub open: Option<OpenView>,
    /// The page of the merge request, if that is on the screen.
    pub talk: Option<TalkView>,
    pub reveal: Reveal,
    pub fold: bool,

    pub palette: Option<PaletteView>,
    /// The merge request the folder was made for.
    pub request: Option<Request>,
    /// The one that is being brought here.
    pub getting: Option<Arc<Request>>,
    /// With its whole project: that takes longer.
    pub copying: bool,
    pub trouble: Option<HubTrouble>,
    /// GitLab hasn't answered everything yet.
    pub asking: bool,
    /// Open this folder, when the number changes.
    pub placed: Option<(u64, String, bool)>,
    pub toast: Option<(u64, Toast)>,
    /// Why what was chosen can't be compared.
    pub refused: Option<ListError>,
    /// Why the threads can't be got, and why GitLab didn't do something.
    pub missing: Option<CommentTrouble>,
    pub undone: Option<CommentTrouble>,
    pub approval: Option<Approval>,
    /// It is on its way there, or back.
    pub is_approving: bool,
    /// The name the user has at the GitLab of the request.
    pub user: Option<String>,
}

/// A file or a folder; the first may be the page `TALK`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TreeRow {
    pub path: Arc<str>,
    pub name: Arc<str>,
    pub depth: u16,
    pub folder: bool,
    pub open: bool,
    /// It changed, or something in it did.
    pub changed: bool,
    pub status: Option<Status>,
    pub added: u32,
    pub removed: u32,
    pub read: bool,
    /// It changed after it was read.
    pub again: bool,
    pub picked: bool,
    /// Threads in it that aren't resolved; it has a comment that isn't sent.
    pub threads: u32,
    pub written: bool,
}

#[derive(Clone, Debug)]
pub struct OpenView {
    pub path: Arc<str>,
    pub old_path: Option<Arc<str>>,
    pub status: Option<Status>,
    /// `None`: it is being read; what was on the screen may stay a moment.
    pub doc: Option<Arc<Doc>>,
    pub current: Option<u32>,
    pub old: BTreeSet<u32>,
    pub gaps: BTreeSet<u32>,
    pub closed: BTreeSet<u32>,
    /// Its long lines are broken to fit the window.
    pub wraps: bool,
    pub read: bool,
    /// So is everything that changed in its folder.
    pub folder_read: bool,
    pub again: bool,
    /// Its number among the changed files, from 1; 0: it didn't change.
    pub position: u32,
    /// It is a file of a merge request.
    pub takes_comments: bool,
    /// Lines with a comment that isn't sent; `true`: of the old text.
    pub drafts: Vec<(bool, u32)>,
    pub comment: Option<CommentView>,
    /// From the first line to the last.
    pub threads: Vec<ThreadView>,
}

/// What is written about the request itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TalkView {
    pub about: About,
    /// All of `about` is GitLab's word; before that only its title and its
    /// author are known.
    pub is_known: bool,
    pub threads: Vec<ThreadView>,
    pub comment: Option<CommentView>,
    /// A comment about the request was begun and put away.
    pub has_draft: bool,
    /// Why what is there may not be all.
    pub trouble: Option<CommentTrouble>,
}

/// A thread under a line, or on the page of the request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadView {
    pub id: String,
    pub old: bool,
    pub line: u32,
    /// Its own line isn't there any more.
    pub moved: bool,
    /// It is about the file, not about a line.
    pub of_file: bool,
    /// On the page: the file it is about.
    pub file: Option<String>,
    pub can_resolve: bool,
    pub is_resolved: bool,
    /// It is on its way to be the other of the two.
    pub is_turning: bool,
    pub is_unfolded: bool,
    /// An answer was begun, and isn't sent.
    pub has_draft: bool,
    pub notes: Vec<Note>,
}

/// The box a comment is written in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommentView {
    /// Another one has another text.
    pub id: u64,
    pub old: bool,
    pub line: u32,
    pub text: String,
    /// The thread it answers in.
    pub reply: Option<String>,
    /// The comment there it is to take the place of.
    pub edits: Option<u64>,
    /// In whose name.
    pub user: String,
    pub is_sending: bool,
    pub trouble: Option<CommentTrouble>,
}

#[derive(Clone, Debug)]
pub struct PaletteView {
    pub kind: PaletteKind,
    /// The first point, once it is chosen.
    pub from: Option<PointRow>,
    pub query: String,
    pub rows: Arc<Vec<PaletteRow>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaletteRow {
    File { path: Arc<str>, changed: bool },
    Point(PointRow),
    Request(RequestRow),
}

fn comment(m: &Model, d: &Draft) -> CommentView {
    let address = m.saved.request.as_ref().map(|r| r.address.clone()).unwrap_or_default();
    let user = m.user().unwrap_or_default();
    let is_sending = d.is_sending || m.is_doing(|a| matches!(a, Act::Delete { note, .. } if Some(*note) == d.edits));
    let unsure = (d.unsure && !d.is_sending).then_some(CommentTrouble::Unsure { address, why: String::new() });
    let (old, line) = m.place_of(d);
    CommentView { id: d.id, old, line, text: d.text.clone(), reply: d.reply.clone(), edits: d.edits, user, is_sending, trouble: d.trouble.clone().or(unsure) }
}

/// `seat`: where it is in the open file.
fn thread(m: &Model, t: &Thread, seat: Option<Seat>) -> ThreadView {
    let at = seat.unwrap_or(Seat { old: false, line: 0, moved: false });
    ThreadView {
        id: t.id.clone(),
        old: at.old,
        line: at.line,
        moved: at.moved,
        of_file: seat.is_some() && t.spot.as_ref().is_some_and(|s| s.old_line.or(s.new_line).is_none()),
        file: t.file.clone().filter(|_| seat.is_none()),
        can_resolve: t.can_resolve,
        is_resolved: t.is_resolved,
        is_turning: m.is_doing(|a| matches!(a, Act::Resolve { thread, .. } if *thread == t.id)),
        is_unfolded: m.is_unfolded(t),
        has_draft: m.saved.drafts.iter().any(|d| d.reply.as_ref() == Some(&t.id) && d.edits.is_none() && m.is_begun(d)),
        notes: t.notes.clone(),
    }
}

fn talk(m: &Model) -> TalkView {
    let first = || m.saved.request.as_ref().map(|r| About { title: r.title.clone(), author: r.author.clone(), target: r.target.clone(), source: r.source.clone().unwrap_or_default(), ..About::default() });
    TalkView {
        about: m.threads.about.clone().or_else(first).unwrap_or_default(),
        is_known: m.threads.about.is_some(),
        threads: m.talk_threads().into_iter().map(|t| thread(m, t, None)).collect(),
        comment: m.saved.drafts.iter().find(|d| Some(d.id) == m.writing && *d.path == *TALK).map(|d| comment(m, d)),
        has_draft: m.saved.drafts.iter().any(|d| *d.path == *TALK && d.reply.is_none() && m.is_begun(d)),
        trouble: m.threads.trouble.clone().or_else(|| m.threads.no_about.clone().filter(|_| m.threads.about.is_none())),
    }
}

pub fn view(m: &Model) -> ViewModel {
    let listing = m.listing.as_deref();
    let facts = m.files.values().filter_map(|f| f.facts);
    let (added, removed) = facts.fold((0, 0), |(a, r), f| (a + f.added, r + f.removed));
    ViewModel {
        phase: m.phase.clone(),
        path: m.folder().into(),
        repo: m.repo.clone(),
        range: m.range.clone().or_else(|| m.proposed().cloned()),
        main: listing.and_then(|l| l.main.clone()),
        base: listing.and_then(|l| l.base.clone()),
        commits: listing.map_or(0, |l| l.commits),
        error: m.error.clone(),
        loading: m.is_loading(),
        rows: m.rows.clone(),
        all: m.all,
        show_read: m.show_read,
        every: listing.map_or(0, |l| l.tree.files),
        changed: listing.map_or(0, |l| l.changes.len() as u32),
        read: listing.map_or(0, |l| l.changes.iter().filter(|c| m.read.contains_key(&*c.path)).count() as u32),
        added,
        removed,
        open: m.open.as_ref().map(|o| {
            let change = m.change(&o.path);
            OpenView {
                path: o.path.clone(),
                old_path: change.and_then(|c| c.old_path.clone()),
                status: change.map(|c| c.status),
                doc: o.doc.clone(),
                current: o.current,
                old: o.old.clone(),
                gaps: o.gaps.clone(),
                closed: o.closed.clone(),
                wraps: !m.whole.contains(&*o.path),
                read: m.read.contains_key(&*o.path),
                folder_read: m.is_folder_read(),
                again: m.again.contains(&*o.path),
                position: m.position(),
                takes_comments: o.doc.as_ref().is_some_and(|d| m.takes_comments(&o.path, d)),
                drafts: m.saved.drafts.iter().filter(|d| *d.path == *o.path && m.is_begun(d)).map(|d| m.place_of(d)).collect(),
                comment: m.saved.drafts.iter().find(|d| Some(d.id) == m.writing && *d.path == *o.path).map(|d| comment(m, d)),
                threads: m.seated().into_iter().map(|(t, s)| thread(m, t, Some(s))).collect(),
            }
        }),
        talk: m.talking.then(|| talk(m)),
        reveal: m.reveal,
        fold: m.fold,
        palette: m.palette.as_ref().map(|p| PaletteView { kind: p.kind, from: p.from.clone(), query: p.query.clone(), rows: p.rows.clone() }),
        request: m.saved.request.clone(),
        getting: m.hub.getting.clone(),
        copying: m.hub.copying,
        trouble: m.hub.trouble.clone(),
        asking: m.hub.is_busy(),
        placed: m.hub.placed.clone(),
        toast: m.toast,
        refused: m.refused.clone(),
        missing: m.threads.trouble.clone(),
        undone: m.threads.undone.clone(),
        approval: m.threads.approval.clone(),
        is_approving: m.is_doing(|a| matches!(a, Act::Approve(_))),
        user: m.user(),
    }
}
