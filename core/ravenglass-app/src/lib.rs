//! Ravenglass's Crux core: one window, which is one review of one folder.
//!
//! All state is in [`Model`], every change to it happens in `update`, in
//! answer to an [`Event`]. The core touches no file and no clock: it asks
//! through [`Effect`]s ([`ops`]) and hears the answers as `Event::Shell`.
//! What the shell draws is [`ViewModel`].
//!
//! * [`ops`]: what the core asks of the runtime: git, the watcher, the store;
//! * [`tree`]: the folder's files as a tree, and the rows of it that are seen;
//! * [`model`]: the review: opening, listing, loading, reading, marks;
//! * [`points`]: from what to what: the two lists to choose from;
//! * [`hub`], [`requests`]: merge requests: the list, and getting one here;
//! * [`comments`]: writing on a line of a merge request, and sending it;
//! * [`threads`]: what is written there already, and where it is here;
//! * [`talk`]: the page of the request itself: its description, and what was
//!   said about all of it;
//! * [`saved`]: what is kept until the next time;
//! * [`guided`]: the guide an agent wrote: blocks, their parts of files;
//! * [`fuzzy`]: finding by a few letters;
//! * [`seek`]: going to where a name is defined, to lines that have some
//!   words, and back.

pub mod acts;
pub mod comments;
pub mod fuzzy;
pub mod guided;
pub mod hub;
pub mod model;
pub mod ops;
pub mod points;
pub mod requests;
pub mod saved;
pub mod seek;
pub mod talk;
pub mod threads;
pub mod tree;
pub mod view;

use std::sync::Arc;

use crux_core::macros::effect;
use crux_core::render::{RenderOperation, render};
use crux_core::{App, Command};
use ravenglass_guide::Lines;

pub use acts::Approval;
pub use comments::CommentTrouble;
pub use guided::{BlockState, Checked, GUIDE, Guided, Numbers, REMARK, Seated};
pub use hub::{Asked, HubTrouble};
pub use model::{Model, PaletteKind, Phase, Reveal, Seen, Target, Toast};
pub use ops::*;
pub use points::{PointKind, PointRow};
pub use requests::{Account, Remote, Request, RequestRow, Why};
pub use talk::{About, TALK};
pub use threads::{Note, Thread};
pub use tree::{Row, Tree};
pub use view::{CommentView, OpenView, PaletteRow, PaletteView, TalkView, ThreadView, TreeRow, ViewModel};

pub use {ravenglass_guide, ravenglass_text};

#[effect]
pub enum Effect {
    Render(RenderOperation),
    Git(GitOp),
    Watch(WatchOp),
    Store(StoreOp),
    Web(WebOp),
    Time(TimeOp),
}

pub type Cmd = Command<Effect, Event>;

/// Something the user did, or an answer of the runtime.
#[derive(Debug)]
pub enum Event {
    /// Review this folder; `range`: this instead of what is kept or proposed.
    Open { path: String, range: Option<Range> },
    /// The proposal is right: read.
    Begin,
    SetRange(Range),
    /// The program is in front again: look at the folder.
    Refresh,
    Quitting,

    /// Read this file (from the tree, the palette), or the page [`TALK`] or
    /// [`GUIDE`].
    Select(String),
    /// What this block has of a file.
    SelectPart { path: String, part: u32 },
    /// To a file, a folder or lines, as they are now.
    GoTo { path: String, folder: bool, lines: Option<Lines> },
    /// To the next change or the one before; `seen` is on the screen now.
    Step { forward: bool, seen: Seen },
    /// To the next changed file or the one before; before the first is the
    /// page of the merge request.
    StepFile { forward: bool },
    /// To the place that was left for this one, and on again.
    Back,
    Forward,
    /// The key that follows names is held: one may be followed soon.
    Warm,
    /// To where the name at `unit` (UTF-16) of this line is defined, or, if
    /// that is what is asked for, used.
    Define { old: bool, line: u32, unit: u32, uses: bool },
    /// The user scrolled the open document `doc`.
    Scrolled { doc: u64, seen: Seen },

    /// Show or hide the old code of a change (`None`: of the current one).
    ToggleOld(Option<u32>),
    /// The same for every change of the file.
    ToggleOldAll,
    /// Only what changed, or whole files.
    SetFold(bool),
    /// Break the long lines of the open file, or leave them whole.
    SetWrap(bool),
    /// Show the lines folded before change `n`.
    OpenGap(u32),
    /// Show these changes, which are the business of other blocks.
    OpenAside { from: u32, to: u32 },
    /// Fold the block that begins at `line`, or unfold it (`None`: the one
    /// the reader is in; `seen` is on the screen now).
    ToggleBlock { line: Option<u32>, seen: Seen },
    /// The same for the whole file: only the names are left, or all is seen.
    ToggleBlocks,
    /// Unfold whatever hides this line.
    ShowLine(u32),
    /// The files that didn't change: in the list or not.
    ShowAll(bool),
    /// Those that were read.
    ShowRead(bool),
    ToggleFolder(String),
    /// Close every folder of the list, or open them if all are closed.
    ToggleFolders,

    /// A file, or what a block has of it.
    SetRead { path: String, part: Option<u32>, read: bool },
    /// Everything that changed in this folder, or in this block.
    SetFolderRead { path: String, read: bool },
    /// The open file is read: on to the next one that isn't.
    ReadAndNext,

    /// A guide, which was checked with the code as it is. `quiet`: the reader
    /// is typing, so its page doesn't come.
    SetGuide { guide: Box<Checked>, quiet: bool },
    ClearGuide,
    /// The list goes by the files, though there is a guide.
    ByFiles(bool),
    /// To this place of the guide. From its page, that stays beside the code.
    FollowLink(u32),
    /// The guide stands beside the open file, or doesn't.
    Beside(bool),
    /// A remark of the guide goes from the screen; its words go into the box
    /// of a comment.
    Dismiss(String),
    Discuss(String),

    Palette(PaletteInput),
    /// The accounts at GitLab, as they are now.
    Accounts(Vec<Account>),
    /// This folder is the copy of the project that wasn't found.
    GetIn(String),
    /// There is none: fetch the project.
    GetCopy,
    /// The merge request of this folder, as it is now.
    GetLatest,
    /// Its latest version is in another folder: on with it there.
    Follow,
    /// That folder is in this window already, and the request was read in
    /// another one: its marks are taken from there.
    CatchUp,
    /// A comment on a line of the open file; `old`: of its old text. On the
    /// page of the merge request it is about all of it.
    Comment { old: bool, line: u32 },
    /// An answer in a thread of the open file.
    Reply(String),
    /// Change a comment of one's own in a thread of the open file.
    Edit { thread: String, note: u64 },
    /// A thread is resolved, or it is open again.
    Resolve { thread: String, resolved: bool },
    /// Agree to the merge request, or take that back.
    Approve(bool),
    /// Fold a thread, or unfold it.
    ToggleThread(String),
    /// The window can be seen, or it can't.
    Watched(bool),
    /// What is in its box now.
    TypeComment(String),
    /// `turning`: and then the thread it answers in is resolved, or open
    /// again if it was.
    SendComment { turning: bool },
    /// The one that is in the box to be changed goes from GitLab.
    DeleteComment,
    /// The box goes, what was typed stays.
    CloseComment,
    Shell(Box<Reply>),
}

#[derive(Debug)]
pub enum PaletteInput {
    /// Find a file.
    Files,
    /// Find lines by their words. `None`: by the last ones.
    Text(Option<String>),
    /// Look only in what changed, or in all files.
    Scope { changed: bool },
    /// Choose from what to what.
    Points,
    /// Choose a merge request; a copy of its project may be in `folders`.
    Requests { folders: Vec<String> },
    Query(String),
    /// Point number `n` of the list as it is now.
    Choose(u32),
    /// From the second point back to the first.
    Back,
    Close,
}

/// An answer, with what is needed to tell whether it still matters.
#[derive(Debug)]
pub enum Reply {
    Opened { serial: u64, result: Result<Repo, OpenError> },
    Repo { serial: u64, repo: Repo },
    Kept { serial: u64, text: Option<String> },
    /// The guides that are kept `of` a folder or a merge request.
    Guides { serial: u64, of: String, text: Option<String> },
    Listed { serial: u64, range: Range, result: Result<Box<Listing>, ListError> },
    Loaded { serial: u64, file: Wanted, loaded: Loaded },
    Points { serial: u64, points: Points },
    Resolved { query: String, commit: Option<Commit> },
    Remotes { round: u64, remotes: Vec<Remote> },
    Web { round: u64, address: String, asked: Asked, answer: WebAnswer },
    Placed { round: u64, request: Arc<Request>, folder: Option<String>, result: Result<Placed, PlaceError> },
    /// What was read of a request, wherever that was.
    Read { serial: u64, name: String, text: Option<String> },
    /// What was kept about the folder a request was put into.
    /// `text`: of that folder; `before`: of the request, wherever it was read.
    Prior { placed: Placed, request: Arc<Request>, here: bool, text: Option<String>, before: Option<String> },
    /// The versions of the merge request, for the line of a comment.
    Versions { draft: u64, look: u64, at: Where, answer: WebAnswer },
    Spot { draft: u64, look: u64, result: Result<Spot, SpotError> },
    Commented { draft: u64, answer: WebAnswer },
    /// A page of the threads of the merge request, and where they are in a
    /// document.
    Threads { round: u64, page: u32, answer: WebAnswer },
    Seats { doc: u64, threads: Vec<(String, Spot)>, seats: Vec<Seat> },
    /// What came of an `Act`.
    Done { id: u64, answer: WebAnswer },
    Approval { round: u64, answer: WebAnswer },
    About { round: u64, answer: WebAnswer },
    Defined { round: u64, at: Where, defined: Defined },
    Found { round: u64, found: Found },
    /// Nothing to do: it was only to be read already.
    Warmed,
    Changed,
    Slept(Nap),
}

/// What a wait was for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nap {
    Save,
    List,
    Threads(u64),
}

#[derive(Default)]
pub struct Ravenglass;

impl App for Ravenglass {
    type Event = Event;
    type Model = Model;
    type ViewModel = ViewModel;
    type Effect = Effect;

    fn update(&self, event: Event, model: &mut Model) -> Cmd {
        let mut out = Out::default();
        model.update(event, &mut out);
        out.0.push(render());
        Command::all(out.0)
    }

    fn view(&self, model: &Model) -> ViewModel {
        view::view(model)
    }
}

/// The commands an update collects.
#[derive(Default)]
pub struct Out(Vec<Cmd>);

impl Out {
    pub fn git(&mut self, op: GitOp, reply: impl FnOnce(GitOutput) -> Option<Reply> + Send + 'static) {
        self.0.push(Command::request_from_shell(op).then_send(move |out| {
            // An answer of another kind would be a mistake of the runtime.
            reply(out).map_or(Event::Shell(Box::new(Reply::Changed)), |r| Event::Shell(Box::new(r)))
        }));
    }

    pub fn watch(&mut self, op: WatchOp) {
        self.0.push(Command::stream_from_shell(op).then_send(|()| Event::Shell(Box::new(Reply::Changed))));
    }

    pub fn load(&mut self, serial: u64, root: String) {
        self.0.push(Command::request_from_shell(StoreOp::Load { root }).then_send(move |text| Event::Shell(Box::new(Reply::Kept { serial, text }))));
    }

    pub fn load_for(&mut self, root: String, reply: impl FnOnce(Option<String>) -> Reply + Send + 'static) {
        self.0.push(Command::request_from_shell(StoreOp::Load { root }).then_send(move |text| Event::Shell(Box::new(reply(text)))));
    }

    pub fn load_both(&mut self, one: String, other: String, reply: impl FnOnce(Option<String>, Option<String>) -> Reply + Send + 'static) {
        self.0.push(Command::new(|ctx| async move {
            let one = ctx.request_from_shell(StoreOp::Load { root: one }).await;
            let other = ctx.request_from_shell(StoreOp::Load { root: other }).await;
            ctx.send_event(Event::Shell(Box::new(reply(one, other))));
        }));
    }

    pub fn web(&mut self, op: WebOp, reply: impl FnOnce(WebAnswer) -> Reply + Send + 'static) {
        self.0.push(Command::request_from_shell(op).then_send(move |answer| Event::Shell(Box::new(reply(answer)))));
    }

    pub fn save(&mut self, root: String, text: String) {
        self.0.push(Command::notify_shell(StoreOp::Save { root, text }).into());
    }

    pub fn sleep(&mut self, ms: u64, nap: Nap) {
        self.0.push(Command::request_from_shell(TimeOp { ms }).then_send(move |()| Event::Shell(Box::new(Reply::Slept(nap)))));
    }
}

#[cfg(test)]
mod tests;
