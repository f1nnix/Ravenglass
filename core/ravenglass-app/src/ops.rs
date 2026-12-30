//! What the core asks of the runtime, and what it is told.

use std::sync::Arc;

use crux_core::capability::Operation;
use ravenglass_text::Doc;
use serde::{Deserialize, Serialize};

use crate::requests::{Remote, Request};
use crate::tree::Tree;

// ----- from what to what -------------------------------------------------------

/// A state of the files to compare.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Point {
    /// Where the branch left main (or last took it in).
    Fork,
    /// The last commit.
    Head,
    /// The files as they are, with what isn't committed.
    Now,
    /// Just before this commit: it is the first one that is seen.
    Before(String),
    /// Just after this commit.
    Commit(String),
    /// A branch, by its full name. As the first point: where the two parted.
    Branch(String),
    /// Exactly this revision, however it is written (a tag, `HEAD~3`).
    Rev(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Range {
    pub from: Point,
    pub to: Point,
}

impl Range {
    pub fn new(from: Point, to: Point) -> Range {
        Range { from, to }
    }
}

// ----- git ---------------------------------------------------------------------

/// Reading a repository. Only `Place` ever writes into one, and only because
/// the user asked for that merge request; `Copy` makes one of its own.
#[derive(Clone, Debug)]
pub enum GitOp {
    /// The repository `path` is in.
    Open { path: String },
    /// The branch and the last commit, as they are now.
    Repo,
    /// What changed over `range`.
    List { range: Range },
    /// Read a file and compare it.
    Load { file: Wanted },
    /// What there is to choose from.
    Points,
    /// The commit a revision names.
    Resolve { rev: String },
    /// Where the folder's work is pushed to and pulled from.
    Remotes,
    /// Put a merge request into a folder of its own: a worktree of the first
    /// of `folders` that is a copy of its project, or of the program's copy.
    Place { request: Arc<Request>, folders: Vec<String> },
    /// The same, in a copy made for it. `ssh`: the project's address for ssh.
    Copy { request: Arc<Request>, ssh: Option<String> },
    /// Where a line on the screen is in a merge request, in the newest of
    /// `versions` that is here.
    Spot { versions: Vec<Version>, at: Where },
    /// The other way round: where lines of a merge request are in a document.
    Seats { doc: Arc<Doc>, spots: Vec<Spot> },
    /// The reader is about to look for something, or to follow a name of what
    /// is open: what that needs is read already.
    Warm { files: Arc<Listing>, open: Option<Where> },
    /// Lines of the files that have these words. A later search stops the
    /// ones before it: nobody waits for them any more.
    Find { round: u64, files: Arc<Listing>, query: String, changed: bool },
    /// Where the name at `unit` of a line is defined; or where it is used, if
    /// that is asked for, or if it is defined right there.
    Define { round: u64, files: Arc<Listing>, at: Where, unit: u32, uses: bool },
}

#[derive(Debug)]
pub enum GitOutput {
    Opened(Result<Repo, OpenError>),
    Repo(Repo),
    Listed(Result<Box<Listing>, ListError>),
    Loaded(Box<Loaded>),
    Points(Points),
    Resolved(Option<Commit>),
    Remotes(Vec<Remote>),
    Placed(Result<Placed, PlaceError>),
    Spot(Result<Spot, SpotError>),
    /// One for each that was asked for.
    Seats(Vec<Seat>),
    Found(Found),
    Defined(Defined),
    Warmed,
}

/// A place in a file that was found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hit {
    pub path: Arc<str>,
    /// The file is gone: it is a line of its old text.
    pub old: bool,
    pub line: u32,
    /// What was found in the line, in UTF-16 units; 0 long: the line itself.
    pub start: u32,
    pub len: u32,
    /// The line, without its indent, and what was found in that.
    pub text: Arc<str>,
    pub marks: Vec<(u32, u32)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    pub hits: Vec<Hit>,
    /// There are others.
    pub more: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sought {
    /// Where the name is defined.
    #[default]
    Definitions,
    /// Where it is used: that is what was asked for.
    Uses,
    /// The same, because it isn't defined in these files.
    NotDefined,
}

/// What came of following a name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Defined {
    /// Empty: there is no name at that place.
    pub name: String,
    pub sought: Sought,
    /// The likeliest first.
    pub found: Found,
    /// So many of them fit as well as the first.
    pub sure: u32,
}

impl Operation for GitOp {
    type Output = GitOutput;
}

/// A line of the open file.
#[derive(Clone, Debug)]
pub struct Where {
    pub path: Arc<str>,
    pub old_path: Option<Arc<str>>,
    /// It is one of the old text.
    pub old: bool,
    pub line: u32,
    pub doc: Arc<Doc>,
}

/// What a merge request was at one of its pushes, by commits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub head: String,
    /// Where it and its target were last one.
    pub base: String,
    /// The target, as it was then.
    pub start: String,
}

/// A line of a merge request as GitLab counts it, from 1: an added line has
/// only a new number, one that was taken away only an old one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spot {
    pub version: Version,
    pub old_path: String,
    pub new_path: String,
    pub old_line: Option<u32>,
    pub new_line: Option<u32>,
}

/// The line of a document a thread is under.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Seat {
    /// It is one of the old text.
    pub old: bool,
    pub line: u32,
    /// The very line isn't there: this is the closest one.
    pub moved: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpotError {
    /// None of the versions is here.
    NoVersion,
    /// The request doesn't have this line, or doesn't change this file.
    NotThere,
    Failed(String),
}

/// A folder with the files of a merge request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placed {
    pub root: String,
    pub branch: Option<String>,
    /// The full name of the branch it is to be merged into, as it is here.
    pub target: String,
    pub state: PlacedState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlacedState {
    Made,
    /// It was here, with the latest version.
    Same,
    /// It was here with an older version, and has the latest now.
    Moved,
    /// It has an older version and something of its own, so it was left alone.
    Kept,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlaceError {
    /// None of the folders is a copy of the project.
    NoCopy,
    Failed(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpenError {
    NoGit,
    NoFolder,
    NotARepository,
    Failed(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListError {
    /// There is no main to have left, or this is main.
    NoFork,
    /// This point is not in the repository (any more).
    NoPoint(Point),
    Failed(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Repo {
    /// The folder with the files.
    pub root: String,
    pub name: String,
    /// `None`: no branch, a commit was checked out.
    pub branch: Option<String>,
    /// `None`: nothing was committed yet.
    pub head: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Listing {
    pub repo: Repo,
    /// The branch the fork was looked for in, as people call it: `main`.
    pub main: Option<String>,
    /// The commit the comparison begins at, for what is said about it.
    pub base: Option<Commit>,
    /// Commits of this branch between the two points.
    pub commits: u32,
    /// Sorted as the tree is.
    pub changes: Arc<Vec<Change>>,
    pub tree: Arc<Tree>,
}

impl Listing {
    /// The changes in a folder and in all that are in it.
    pub fn changes_in(&self, folder: u32) -> impl Iterator<Item = &Change> {
        let nodes = &self.tree.nodes[folder as usize..];
        // What is in a folder comes right after it.
        nodes[1..].iter().take_while(|n| n.depth > nodes[0].depth).filter_map(|n| self.changes.get(n.change? as usize))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Status {
    Added,
    Modified,
    Deleted,
    Renamed,
}

/// A changed file. Two that are equal have the same contents.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub path: Arc<str>,
    /// What it was called, if it was called otherwise.
    pub old_path: Option<Arc<str>>,
    pub status: Status,
    pub old: Option<Blob>,
    pub new: Option<Blob>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Blob {
    pub mode: u32,
    pub source: Source,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Object(String),
    /// On the disk, when it looked like this.
    File { modified: i128, size: u64, inode: u64 },
}

/// A file to read.
#[derive(Clone, Debug)]
pub struct Wanted {
    pub path: Arc<str>,
    /// `None`: it didn't change, it is only looked at.
    pub change: Option<Change>,
    /// The document on the screen: its lines are to be found in the new one.
    pub before: Option<Arc<Doc>>,
}

#[derive(Clone, Debug)]
pub struct Loaded {
    pub doc: Arc<Doc>,
    /// Where each line of `Wanted::before` is now.
    pub map: Option<Vec<u32>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Commit {
    pub id: String,
    pub subject: String,
    pub author: String,
    /// Seconds since 1970.
    pub time: i64,
}

#[derive(Clone, Debug, Default)]
pub struct Points {
    pub main: Option<String>,
    /// Newest first; the first `own` of them are of this branch.
    pub commits: Vec<Commit>,
    pub own: usize,
    pub branches: Vec<Branch>,
    pub tags: Vec<(String, i64)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Branch {
    /// `refs/heads/fix`
    pub full: String,
    /// `fix`, `origin/fix`
    pub name: String,
    pub time: i64,
    /// It is the one checked out here.
    pub current: bool,
    /// The other folder it is checked out in.
    pub folder: Option<String>,
}

// ----- the rest ------------------------------------------------------------------

/// Ask GitLab at `address`, in the name of the account there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebOp {
    pub address: String,
    pub method: Method,
    /// After `/api/v4/`.
    pub path: String,
    /// JSON to send there.
    pub body: Option<String>,
}

/// All but `Get` change something there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Method {
    #[default]
    Get,
    Post,
    Put,
    Delete,
}

impl Method {
    pub fn name(self) -> &'static str {
        match self {
            Method::Get => "GET",
            Method::Post => "POST",
            Method::Put => "PUT",
            Method::Delete => "DELETE",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WebAnswer {
    /// 0: there was no answer, `trouble` says why.
    pub status: u16,
    pub body: Vec<u8>,
    pub trouble: Option<String>,
    /// There was no way to the server: nothing has reached it.
    pub never_left: bool,
}

impl Operation for WebOp {
    type Output = WebAnswer;
}

/// Hear of changes in the folder; every answer says there were some. A new
/// watch replaces the one before.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatchOp;

impl Operation for WatchOp {
    type Output = ();
}

/// What is kept about the reviews of a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoreOp {
    Load { root: String },
    Save { root: String, text: String },
}

impl Operation for StoreOp {
    type Output = Option<String>;
}

/// Answers after `ms`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimeOp {
    pub ms: u64,
}

impl Operation for TimeOp {
    type Output = ();
}
