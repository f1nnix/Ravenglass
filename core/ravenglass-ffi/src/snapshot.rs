//! What the window shows, in small records. The words are the shell's: here
//! are only names and numbers.

use std::sync::Arc;

use ravenglass_app as app;
use ravenglass_app::{ListError, OpenError, Point, ViewModel};

use crate::document::Document;

#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Empty,
    Opening,
    Failed,
    Proposal,
    Review,
}

#[derive(uniffi::Enum, Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    NoGit,
    NoFolder,
    NotARepository,
    /// There is no main branch to compare with.
    NoFork,
    /// The point isn't there any more.
    NoPoint { point: PointItem },
    /// What git said.
    Failed { message: String },
}

#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointKind {
    Fork,
    Head,
    Now,
    /// A commit and what came after it.
    Before,
    Commit,
    Branch,
    Folder,
    Tag,
    Rev,
}

/// A point, as it is named.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct PointItem {
    pub kind: PointKind,
    pub name: String,
}

#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct CommitItem {
    pub id: String,
    pub subject: String,
    pub author: String,
    pub time: i64,
}

#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileStatus {
    Added,
    Modified,
    Deleted,
    Renamed,
}

#[derive(uniffi::Record, Clone)]
pub struct OpenItem {
    pub path: String,
    pub old_path: Option<String>,
    /// `None`: it didn't change.
    pub status: Option<FileStatus>,
    /// `None`: it is being read.
    pub document: Option<Arc<Document>>,
    pub document_id: u64,
    pub current: Option<u32>,
    pub changes: u32,
    /// Changes whose old code is shown.
    pub old: Vec<u32>,
    /// Folded places that were opened, by the change after them.
    pub gaps: Vec<u32>,
    /// First lines of the blocks that are folded.
    pub closed: Vec<u32>,
    /// Its long lines are broken to fit the window.
    pub wraps: bool,
    pub added: u32,
    pub removed: u32,
    pub read: bool,
    /// So is everything that changed in its folder.
    pub folder_read: bool,
    pub again: bool,
    pub position: u32,
    /// Its lines can be commented on.
    pub takes_comments: bool,
    /// Lines with a comment that isn't sent.
    pub drafts: Vec<LineItem>,
    pub comment: Option<CommentItem>,
    /// What is written at GitLab, from the first line to the last.
    pub threads: Vec<ThreadItem>,
}

/// The page of the merge request.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct TalkItem {
    pub title: String,
    pub author: String,
    pub time: Option<i64>,
    /// The branches it goes from and to.
    pub source: String,
    pub target: String,
    /// Its description, Markdown; `None`: it isn't known yet.
    pub text: Option<String>,
    /// The first one first.
    pub threads: Vec<ThreadItem>,
    pub comment: Option<CommentItem>,
    /// A comment about the request was begun and put away.
    pub has_draft: bool,
    /// Why what is there may not be all.
    pub trouble: Option<CommentTrouble>,
}

/// A thread under a line, or on the page of the merge request.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct ThreadItem {
    pub id: String,
    pub at: LineItem,
    /// Its own line isn't there any more: this is the closest one.
    pub has_moved: bool,
    /// It is about the whole file.
    pub is_of_file: bool,
    /// On the page: the path of the file it is about, if it is about one.
    pub file: Option<String>,
    pub can_resolve: bool,
    pub is_resolved: bool,
    /// It is on its way to be the other of the two.
    pub is_turning: bool,
    pub is_unfolded: bool,
    /// An answer was begun, and isn't sent.
    pub has_draft: bool,
    /// At least one.
    pub notes: Vec<NoteItem>,
}

#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct NoteItem {
    pub id: u64,
    pub author: String,
    /// The user wrote it.
    pub is_mine: bool,
    pub time: i64,
    /// As it was typed: Markdown.
    pub text: String,
}

/// A line of the open file; `old`: of its old text.
#[derive(uniffi::Record, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LineItem {
    pub old: bool,
    pub line: u32,
}

/// The box a comment is written in.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct CommentItem {
    /// Take `text` when this changes: until then the box knows better.
    pub id: u64,
    pub at: LineItem,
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

/// Why a comment isn't at GitLab.
#[derive(uniffi::Enum, Clone, Debug, PartialEq, Eq)]
pub enum CommentTrouble {
    NoAccount { address: String },
    Denied { address: String },
    /// The token may only read.
    ReadOnly { address: String },
    /// Nothing was sent.
    Unreachable { address: String, message: String },
    /// It was, and there was no answer.
    Unsure { address: String, message: String },
    NoRequest,
    NoThread,
    NoVersion,
    /// There is more in the request than in this folder.
    Newer,
    NotAllowed,
    NotThere,
    /// What GitLab or git said.
    Refused { message: String },
}

#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq)]
pub enum RevealTarget {
    Top,
    Change { change: u32 },
    Place { line: u32, shift: f32 },
}

#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaletteKind {
    Files,
    Points,
    Requests,
}

/// Why a merge request is in the list.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequestWhy {
    Review,
    Here,
    Mine,
}

#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct RequestItem {
    pub address: String,
    pub project: String,
    pub number: u64,
    pub title: String,
    pub author: String,
    /// Its page.
    pub link: String,
    pub is_draft: bool,
}

/// Why a merge request, or the list of them, isn't here.
#[derive(uniffi::Enum, Clone, Debug, PartialEq, Eq)]
pub enum HubTrouble {
    NoAccount,
    Denied { address: String },
    Unreachable { address: String, message: String },
    NoRequest,
    /// `message`: git tried to fetch it, and couldn't.
    NoCopy { project: String, message: Option<String> },
    Another { folder: String, project: String },
    Failed { message: String },
}

#[derive(uniffi::Record, Clone, Debug)]
pub struct PaletteState {
    pub kind: PaletteKind,
    /// The first point, once it is chosen.
    pub from: Option<PaletteItem>,
    pub query: String,
    /// `Core::palette_rows` has changed when this has.
    pub version: u64,
}

#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct PaletteItem {
    /// `None`: a file, `name` is its path; or a merge request.
    pub kind: Option<PointKind>,
    pub name: String,
    pub detail: String,
    pub time: i64,
    pub count: u32,
    pub changed: bool,
    pub request: Option<RequestItem>,
    pub why: Option<RequestWhy>,
}

#[derive(uniffi::Enum, Clone, Debug, PartialEq, Eq)]
pub enum ToastKind {
    End { unread: u32 },
    AllRead,
    /// So many files were marked with their folder.
    Read { files: u32 },
    NotRead { files: u32 },
    Latest,
    Moved,
    Kept,
    /// The chosen comparison has the same changes, or can't be made.
    Same,
    Refused { trouble: Trouble },
    Commented,
    NotSent,
    /// The threads can't be got.
    NoThreads { trouble: CommentTrouble },
    Approved,
    NotApproved,
    /// GitLab didn't do what was asked of it.
    NotDone { trouble: CommentTrouble },
}

/// Who agreed to the merge request.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct ApprovalItem {
    pub is_mine: bool,
    pub can_approve: bool,
    /// It is on its way there, or back.
    pub is_busy: bool,
    /// The names of the others.
    pub others: Vec<String>,
}

#[derive(uniffi::Record, Clone)]
pub struct Snapshot {
    pub stage: Stage,
    pub path: String,
    pub root: String,
    pub name: String,
    pub branch: Option<String>,
    pub from: Option<PointItem>,
    pub to: Option<PointItem>,
    /// The main branch, if there is one.
    pub main: Option<String>,
    pub base: Option<CommitItem>,
    pub commits: u32,
    pub trouble: Option<Trouble>,
    pub loading: bool,
    /// `Core::rows` has changed when this has.
    pub rows_version: u64,
    pub all: bool,
    pub show_read: bool,
    pub every: u32,
    pub changed: u32,
    pub read: u32,
    pub added: u32,
    pub removed: u32,
    pub open: Option<OpenItem>,
    /// The page of the merge request, if it is on the screen instead.
    pub talk: Option<TalkItem>,
    /// Scroll to `reveal` when this changes.
    pub reveal_serial: u64,
    pub reveal: RevealTarget,
    pub fold: bool,
    pub palette: Option<PaletteState>,
    /// The merge request the folder was made for.
    pub request: Option<RequestItem>,
    /// `None`: it isn't known, or this GitLab doesn't have it.
    pub approval: Option<ApprovalItem>,
    /// The one that is being brought here.
    pub getting: Option<RequestItem>,
    /// Its whole project is on the way.
    pub copying: bool,
    pub hub_trouble: Option<HubTrouble>,
    /// GitLab hasn't answered everything yet.
    pub asking: bool,
    /// Open the folder `placed` when this changes.
    pub placed_serial: u64,
    pub placed: String,
    /// In this window, with `Follow`: it is what is read here.
    pub placed_here: bool,
    pub toast_serial: u64,
    pub toast: Option<ToastKind>,
}

fn short(id: &str) -> String {
    if id.len() >= 40 && id.bytes().all(|b| b.is_ascii_hexdigit()) { id[..7].into() } else { id.into() }
}

impl From<&Point> for PointItem {
    fn from(p: &Point) -> PointItem {
        let item = |kind, name: String| PointItem { kind, name };
        match p {
            Point::Fork => item(PointKind::Fork, String::new()),
            Point::Head => item(PointKind::Head, String::new()),
            Point::Now => item(PointKind::Now, String::new()),
            Point::Before(id) => item(PointKind::Before, short(id)),
            Point::Commit(id) => item(PointKind::Commit, short(id)),
            Point::Branch(full) => item(PointKind::Branch, full.trim_start_matches("refs/heads/").trim_start_matches("refs/remotes/").into()),
            Point::Rev(rev) => match rev.strip_prefix("refs/tags/") {
                Some(tag) => item(PointKind::Tag, tag.into()),
                None => item(PointKind::Rev, short(rev)),
            },
        }
    }
}

impl From<&app::Request> for RequestItem {
    fn from(r: &app::Request) -> RequestItem {
        RequestItem { address: r.address.clone(), project: r.project.clone(), number: r.number, title: r.title.clone(), author: r.author.clone(), link: r.link(), is_draft: r.is_draft }
    }
}

impl From<&app::HubTrouble> for HubTrouble {
    fn from(t: &app::HubTrouble) -> HubTrouble {
        match t.clone() {
            app::HubTrouble::NoAccount => HubTrouble::NoAccount,
            app::HubTrouble::Denied { address } => HubTrouble::Denied { address },
            app::HubTrouble::Unreachable { address, why } => HubTrouble::Unreachable { address, message: why },
            app::HubTrouble::NoRequest => HubTrouble::NoRequest,
            app::HubTrouble::NoCopy { request, why } => HubTrouble::NoCopy { project: request.project.clone(), message: why },
            app::HubTrouble::Another { folder, request } => HubTrouble::Another { folder, project: request.project.clone() },
            app::HubTrouble::Failed(message) => HubTrouble::Failed { message },
        }
    }
}

impl From<&app::CommentTrouble> for CommentTrouble {
    fn from(t: &app::CommentTrouble) -> CommentTrouble {
        use app::CommentTrouble as T;
        match t.clone() {
            T::NoAccount { address } => CommentTrouble::NoAccount { address },
            T::Denied { address } => CommentTrouble::Denied { address },
            T::ReadOnly { address } => CommentTrouble::ReadOnly { address },
            T::Unreachable { address, why } => CommentTrouble::Unreachable { address, message: why },
            T::Unsure { address, why } => CommentTrouble::Unsure { address, message: why },
            T::NoRequest => CommentTrouble::NoRequest,
            T::NoThread => CommentTrouble::NoThread,
            T::NoVersion => CommentTrouble::NoVersion,
            T::Newer => CommentTrouble::Newer,
            T::NotAllowed => CommentTrouble::NotAllowed,
            T::NotThere => CommentTrouble::NotThere,
            T::Refused(message) => CommentTrouble::Refused { message },
        }
    }
}

impl From<&app::CommentView> for CommentItem {
    fn from(c: &app::CommentView) -> CommentItem {
        CommentItem { id: c.id, at: LineItem { old: c.old, line: c.line }, text: c.text.clone(), reply: c.reply.clone(), edits: c.edits, user: c.user.clone(), is_sending: c.is_sending, trouble: c.trouble.as_ref().map(Into::into) }
    }
}

impl ThreadItem {
    fn new(t: &app::ThreadView, me: Option<&str>) -> ThreadItem {
        let note = |n: &app::Note| NoteItem { id: n.id, author: n.author.clone(), is_mine: Some(&*n.user) == me, time: n.time, text: n.text.clone() };
        ThreadItem {
            id: t.id.clone(),
            at: LineItem { old: t.old, line: t.line },
            has_moved: t.moved,
            is_of_file: t.of_file,
            file: t.file.clone(),
            can_resolve: t.can_resolve,
            is_resolved: t.is_resolved,
            is_turning: t.is_turning,
            is_unfolded: t.is_unfolded,
            has_draft: t.has_draft,
            notes: t.notes.iter().map(note).collect(),
        }
    }
}

impl From<&app::PointRow> for PaletteItem {
    fn from(r: &app::PointRow) -> PaletteItem {
        let kind = match r.kind {
            app::PointKind::Fork => PointKind::Fork,
            app::PointKind::Head => PointKind::Head,
            app::PointKind::Now => PointKind::Now,
            app::PointKind::Commit if matches!(r.point, Point::Before(_)) => PointKind::Before,
            app::PointKind::Commit => PointKind::Commit,
            app::PointKind::Branch => PointKind::Branch,
            app::PointKind::Folder => PointKind::Folder,
            app::PointKind::Tag => PointKind::Tag,
            app::PointKind::Rev => PointKind::Rev,
        };
        PaletteItem { kind: Some(kind), name: r.name.clone(), detail: r.detail.clone(), time: r.time, count: r.count, changed: false, request: None, why: None }
    }
}

impl From<&app::PaletteRow> for PaletteItem {
    fn from(r: &app::PaletteRow) -> PaletteItem {
        match r {
            app::PaletteRow::Point(p) => p.into(),
            app::PaletteRow::File { path, changed } => PaletteItem { kind: None, name: path.to_string(), detail: String::new(), time: 0, count: 0, changed: *changed, request: None, why: None },
            app::PaletteRow::Request(r) => PaletteItem {
                kind: None,
                name: r.request.title.clone(),
                detail: String::new(),
                time: r.request.time,
                count: 0,
                changed: false,
                request: Some((&*r.request).into()),
                why: Some(match r.why {
                    app::Why::Review => RequestWhy::Review,
                    app::Why::Here => RequestWhy::Here,
                    app::Why::Mine => RequestWhy::Mine,
                }),
            },
        }
    }
}

pub(crate) fn status(s: app::Status) -> FileStatus {
    match s {
        app::Status::Added => FileStatus::Added,
        app::Status::Modified => FileStatus::Modified,
        app::Status::Deleted => FileStatus::Deleted,
        app::Status::Renamed => FileStatus::Renamed,
    }
}

fn trouble(e: &ListError) -> Trouble {
    match e {
        ListError::NoFork => Trouble::NoFork,
        ListError::NoPoint(p) => Trouble::NoPoint { point: p.into() },
        ListError::Failed(m) => Trouble::Failed { message: m.clone() },
    }
}

impl Snapshot {
    pub(crate) fn new(v: &ViewModel, rows_version: u64, palette_version: u64, document: Option<Arc<Document>>) -> Snapshot {
        let (stage, failed) = match &v.phase {
            app::Phase::Empty => (Stage::Empty, None),
            app::Phase::Opening => (Stage::Opening, None),
            app::Phase::Proposal => (Stage::Proposal, None),
            app::Phase::Review => (Stage::Review, None),
            app::Phase::Failed(e) => (
                Stage::Failed,
                Some(match e {
                    OpenError::NoGit => Trouble::NoGit,
                    OpenError::NoFolder => Trouble::NoFolder,
                    OpenError::NotARepository => Trouble::NotARepository,
                    OpenError::Failed(m) => Trouble::Failed { message: m.clone() },
                }),
            ),
        };
        let listing = v.error.as_ref().map(trouble);
        let repo = v.repo.as_ref();
        Snapshot {
            stage,
            path: v.path.clone(),
            root: repo.map(|r| r.root.clone()).unwrap_or_default(),
            name: repo.map(|r| r.name.clone()).unwrap_or_default(),
            branch: repo.and_then(|r| r.branch.clone()),
            from: v.range.as_ref().map(|r| (&r.from).into()),
            to: v.range.as_ref().map(|r| (&r.to).into()),
            main: v.main.clone(),
            base: v.base.as_ref().map(|c| CommitItem { id: short(&c.id), subject: c.subject.clone(), author: c.author.clone(), time: c.time }),
            commits: v.commits,
            trouble: failed.or(listing),
            loading: v.loading,
            rows_version,
            all: v.all,
            show_read: v.show_read,
            every: v.every,
            changed: v.changed,
            read: v.read,
            added: v.added,
            removed: v.removed,
            open: v.open.as_ref().map(|o| OpenItem {
                path: o.path.to_string(),
                old_path: o.old_path.as_ref().map(|p| p.to_string()),
                status: o.status.map(status),
                document_id: document.as_ref().map_or(0, |d| d.0.id),
                current: o.current,
                changes: document.as_ref().map_or(0, |d| d.0.hunks.len() as u32),
                old: o.old.iter().copied().collect(),
                gaps: o.gaps.iter().copied().collect(),
                closed: o.closed.iter().copied().collect(),
                wraps: o.wraps,
                added: document.as_ref().map_or(0, |d| d.0.facts.added),
                removed: document.as_ref().map_or(0, |d| d.0.facts.removed),
                document,
                read: o.read,
                folder_read: o.folder_read,
                again: o.again,
                position: o.position,
                takes_comments: o.takes_comments,
                drafts: o.drafts.iter().map(|d| LineItem { old: d.0, line: d.1 }).collect(),
                comment: o.comment.as_ref().map(Into::into),
                threads: o.threads.iter().map(|t| ThreadItem::new(t, v.user.as_deref())).collect(),
            }),
            talk: v.talk.as_ref().map(|t| TalkItem {
                title: t.about.title.clone(),
                author: t.about.author.clone(),
                time: t.about.time,
                source: t.about.source.clone(),
                target: t.about.target.clone(),
                text: t.is_known.then(|| t.about.text.clone()),
                threads: t.threads.iter().map(|x| ThreadItem::new(x, v.user.as_deref())).collect(),
                comment: t.comment.as_ref().map(Into::into),
                has_draft: t.has_draft,
                trouble: t.trouble.as_ref().map(Into::into),
            }),
            reveal_serial: v.reveal.serial,
            reveal: match v.reveal.target {
                app::Target::Top => RevealTarget::Top,
                app::Target::Change(change) => RevealTarget::Change { change },
                app::Target::Place { line, shift } => RevealTarget::Place { line, shift },
            },
            fold: v.fold,
            palette: v.palette.as_ref().map(|p| PaletteState { kind: match p.kind { app::PaletteKind::Files => PaletteKind::Files, app::PaletteKind::Points => PaletteKind::Points, app::PaletteKind::Requests => PaletteKind::Requests }, from: p.from.as_ref().map(Into::into), query: p.query.clone(), version: palette_version }),
            request: v.request.as_ref().map(Into::into),
            approval: v.approval.as_ref().map(|a| ApprovalItem { is_mine: a.is_mine, can_approve: a.can_approve, is_busy: v.is_approving, others: a.others.clone() }),
            getting: v.getting.as_deref().map(Into::into),
            copying: v.copying,
            hub_trouble: v.trouble.as_ref().map(Into::into),
            asking: v.asking,
            placed_serial: v.placed.as_ref().map_or(0, |p| p.0),
            placed: v.placed.as_ref().map(|p| p.1.clone()).unwrap_or_default(),
            placed_here: v.placed.as_ref().is_some_and(|p| p.2),
            toast_serial: v.toast.map_or(0, |t| t.0),
            toast: v.toast.map(|t| match t.1 {
                app::Toast::End { unread } => ToastKind::End { unread },
                app::Toast::AllRead => ToastKind::AllRead,
                app::Toast::Read { files } => ToastKind::Read { files },
                app::Toast::NotRead { files } => ToastKind::NotRead { files },
                app::Toast::Latest => ToastKind::Latest,
                app::Toast::Moved => ToastKind::Moved,
                app::Toast::Kept => ToastKind::Kept,
                app::Toast::Same => ToastKind::Same,
                app::Toast::Refused => ToastKind::Refused { trouble: v.refused.as_ref().map_or(Trouble::NoFork, trouble) },
                app::Toast::Commented => ToastKind::Commented,
                app::Toast::NotSent => ToastKind::NotSent,
                app::Toast::Approved => ToastKind::Approved,
                app::Toast::NotApproved => ToastKind::NotApproved,
                app::Toast::NotDone => ToastKind::NotDone { trouble: v.undone.as_ref().map_or(CommentTrouble::NoRequest, Into::into) },
                app::Toast::NoThreads => ToastKind::NoThreads { trouble: v.missing.as_ref().map_or(CommentTrouble::NoRequest, Into::into) },
            }),
        }
    }
}
