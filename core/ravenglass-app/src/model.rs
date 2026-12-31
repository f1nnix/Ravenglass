//! The review: opening a folder, listing what changed, loading the files,
//! walking through them, and what was read.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::Arc;

use ravenglass_guide::{Lines, Sorted};
use ravenglass_text::{Block, Doc, Facts, GONE, Hunk, Kind, blocks, map_lines};

use crate::comments;
use crate::guided::{BlockState, GUIDE, Guided, Guides, block_of, place_name};
use crate::hub::Hub;
use crate::ops::*;
use crate::points::{self, PointKind, PointRow};
use crate::saved::{Closed, Place, Review, Saved};
use crate::talk::TALK;
use crate::threads::Threads;
use crate::tree::Tree;
use crate::view::{PaletteRow, TreeRow};
use crate::seek::{self, Stop};
use crate::{Event, Nap, Out, PaletteInput, Reply, fuzzy};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    /// No folder.
    #[default]
    Empty,
    Opening,
    Failed(OpenError),
    /// The range is proposed, the reader hasn't agreed yet.
    Proposal,
    Review,
}

/// What of the open file is on the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Seen {
    /// The first and the last line seen.
    pub top: u32,
    pub bottom: u32,
    /// How much of the first line is hidden, in points.
    pub shift: f32,
}

/// Where the shell scrolls to, each time `serial` changes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Reveal {
    pub serial: u64,
    pub target: Target,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Target {
    #[default]
    Top,
    Change(u32),
    Place { line: u32, shift: f32 },
    /// This line, with what was found in it; 0 long: the line itself, or, if
    /// `to` is after it, all lines before `to`.
    Line { old: bool, line: u32, start: u32, len: u32, to: u32 },
}

/// Something to say that can't be seen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toast {
    /// That was the last change; so many files aren't read.
    End { unread: u32 },
    AllRead,
    /// So many files were marked at once.
    Read { files: u32 },
    NotRead { files: u32 },
    /// The merge request is here as it is now; it was, it wasn't.
    Latest,
    Moved,
    /// There is a newer version, but the folder has something of its own.
    Kept,
    /// What was chosen has the very changes that were on the screen.
    Same,
    /// What was chosen can't be compared: `Model::refused` says why.
    Refused,
    /// The comment is at GitLab; it isn't, and its box isn't on the screen.
    Commented,
    NotSent,
    /// The threads can't be got: `Threads::trouble` says why.
    NoThreads,
    /// The user agreed to the merge request, or took that back.
    Approved,
    NotApproved,
    /// GitLab didn't do it: `Threads::undone` says why.
    NotDone,
    /// What was asked for (`Model::sought`) is defined in none of the files,
    /// and nothing else uses it; it is defined here, and nothing uses it.
    NotDefined,
    NotUsed,
    /// The guide is another one now; there wasn't one, and its page didn't
    /// come because the reader was typing; it was taken away.
    Guided,
    Guide,
    Unguided,
}

/// Where a file is to be opened.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Want {
    /// Where it was left, or its first change.
    Left,
    First,
    Last,
    Place(Place),
    Hit(Hit),
    /// Lines as they are now.
    Lines(Lines),
    /// Where this place of the guide is now.
    Link(u32),
}

#[derive(Clone, Debug, Default)]
pub struct File {
    /// What `facts` and `doc` were made of.
    pub loaded: Option<Change>,
    pub facts: Option<Facts>,
    /// Cut as `sorted` says, if there is a guide.
    pub doc: Option<Arc<Doc>>,
    pub sorted: Option<Arc<Sorted>>,
}

#[derive(Clone, Debug)]
pub struct Open {
    pub path: Arc<str>,
    /// The block whose part of it is read; `None`: all of it is.
    pub part: Option<u32>,
    /// `None`: it is being read.
    pub doc: Option<Arc<Doc>>,
    pub current: Option<u32>,
    /// Changes whose old code is shown.
    pub old: BTreeSet<u32>,
    /// Folded places that were opened, by the change after them.
    pub gaps: BTreeSet<u32>,
    /// Changes of other blocks that were opened.
    pub beside: BTreeSet<u32>,
    /// Blocks that are folded, by their first lines.
    pub closed: BTreeSet<u32>,
    /// Threads whose old lines were shown.
    pub(crate) shown: BTreeSet<String>,
    want: Want,
    /// The screen is on its way to `current`: until it is said to be
    /// somewhere, that is where the reader is.
    going: bool,
}

impl Open {
    fn new(path: Arc<str>, part: Option<u32>, doc: Option<Arc<Doc>>, want: Want) -> Open {
        Open { path, part, doc, current: None, old: BTreeSet::new(), gaps: BTreeSet::new(), beside: BTreeSet::new(), closed: BTreeSet::new(), shown: BTreeSet::new(), want, going: false }
    }
}

/// What the palette is open for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaletteKind {
    /// By their names; if there is no such file, lines that have it.
    Files,
    /// Lines of the files.
    Text,
    /// Places of a name.
    Places,
    Points,
    Requests,
}

#[derive(Clone, Debug)]
pub struct Palette {
    pub kind: PaletteKind,
    pub from: Option<PointRow>,
    pub query: String,
    pub rows: Arc<Vec<PaletteRow>>,
    typed: Option<Commit>,
    /// Lines that were found, and the question that isn't answered yet.
    pub(crate) found: Arc<Found>,
    pub(crate) seeking: Option<u64>,
    /// The places are of `Model::sought`, and that is what they are.
    pub(crate) sought: Sought,
}

impl Palette {
    pub(crate) fn new(kind: PaletteKind, from: Option<PointRow>) -> Palette {
        Palette { kind, from, query: String::new(), rows: Arc::default(), typed: None, found: Arc::default(), seeking: None, sought: Sought::default() }
    }
}

#[derive(Default)]
pub struct Model {
    pub phase: Phase,
    pub repo: Option<Repo>,
    pub range: Option<Range>,
    pub listing: Option<Arc<Listing>>,
    pub error: Option<ListError>,
    pub refused: Option<ListError>,
    pub files: HashMap<Arc<str>, File>,
    pub open: Option<Open>,
    /// The page of the merge request is on the screen instead of a file.
    pub talking: bool,
    /// The page of the guide is.
    pub guiding: bool,
    /// The guide stays beside the file that is open.
    pub beside: bool,
    pub reveal: Reveal,
    pub fold: bool,
    pub all: bool,
    pub show_read: bool,
    /// What is looked for is looked for only in the files that changed.
    pub only_changed: bool,
    pub read: BTreeMap<String, u64>,
    pub(crate) said: BTreeMap<String, u64>,
    pub again: BTreeSet<String>,
    /// The guide, and whether the list goes by the files in spite of it.
    pub guided: Option<Arc<Guided>>,
    pub by_files: bool,
    /// The parts of files that were read, by their hashes.
    pub parts: BTreeMap<String, BTreeSet<u64>>,
    /// Files whose long lines aren't broken.
    pub whole: BTreeSet<String>,
    pub rows: Arc<Vec<TreeRow>>,
    /// How far the reader is with each block of the guide.
    pub blocks: Arc<Vec<BlockState>>,
    pub palette: Option<Palette>,
    pub toast: Option<(u64, Toast)>,
    pub hub: Hub,

    path: String,
    /// What the next listing is of; `range` once it came.
    asked: Option<Range>,
    /// The reader chose it, and this was the phase before: they are told if
    /// nothing comes of it that can be seen.
    chose: Option<Phase>,
    /// Ranges to try while the reader hasn't agreed to one.
    proposals: VecDeque<Range>,
    nothing: Option<(Range, Box<Listing>)>,
    /// Answers with another number are of a folder or a range left behind.
    pub(crate) serial: u64,
    pub(crate) count: u64,
    listing_now: bool,
    list_again: bool,
    pub(crate) queue: VecDeque<Arc<str>>,
    loading: usize,
    /// Files that came since the list was made.
    came: usize,
    weight: usize,
    pub(crate) folders: BTreeMap<String, bool>,
    /// Marked as read with their folder before their text was here, as they
    /// were then.
    reading: BTreeMap<Arc<str>, Change>,
    /// The same for blocks of a guide.
    pub(crate) reading_parts: BTreeMap<Arc<str>, BTreeSet<u32>>,
    /// Remarks of the guide that was taken away: the same may come again.
    pub(crate) dismissed: BTreeSet<u64>,
    pub(crate) places: BTreeMap<String, Place>,
    closed: BTreeMap<String, Closed>,
    /// Places the reader came from, and those they came back from.
    pub(crate) back: Vec<Stop>,
    pub(crate) ahead: Vec<Stop>,
    /// The name that was followed the last time, and the answer that is
    /// waited for.
    pub(crate) sought: String,
    pub(crate) seeking: Option<u64>,
    /// Words that were looked for the last time.
    words: String,
    points: Option<Points>,
    pub(crate) saved: Saved,
    /// The guides that are kept for the folder, and for the request.
    pub(crate) guides: Guides,
    pub(crate) shared_guides: Guides,
    /// The comment whose box is open.
    pub(crate) writing: Option<u64>,
    /// What is written at GitLab.
    pub(crate) threads: Threads,
    last_saved: String,
    /// The same of the request.
    last_shared: String,
    nap: bool,
    pub(crate) stale: bool,
}

/// Files read at once.
const LOADS: usize = 8;
/// Documents kept in memory; past this only their facts are.
const WEIGHT: usize = 256 << 20;

impl Model {
    pub fn update(&mut self, event: Event, out: &mut Out) {
        match event {
            Event::Open { path, range } => self.open_folder(path, range, out),
            Event::Begin => {
                if self.phase == Phase::Proposal && self.listing.is_some() {
                    self.phase = Phase::Review;
                    self.proposals.clear();
                    self.start(out);
                    self.touch(out);
                }
            }
            Event::SetRange(range) => self.set_range(range, out),
            Event::Refresh => {
                self.list(out);
                self.ask_threads(out);
            }
            Event::Quitting => self.save(out),
            Event::Select(path) => {
                if self.phase == Phase::Proposal {
                    self.phase = Phase::Review;
                    self.proposals.clear();
                }
                self.show(&path, Want::Left, true, out);
            }
            Event::Step { forward, seen } => self.step(forward, seen, out),
            Event::SelectPart { path, part } => {
                if self.phase == Phase::Proposal {
                    self.phase = Phase::Review;
                    self.proposals.clear();
                }
                self.show_part(&path, Some(part), Want::Left, true, out);
            }
            Event::StepFile { forward } => {
                match self.neighbour(forward) {
                    Some((path, part)) => self.show_part(&path, part, Want::Left, true, out),
                    None if !forward => self.step_page(out),
                    None => {}
                }
            }
            Event::Back => self.travel(true, out),
            Event::Forward => self.travel(false, out),
            Event::Warm => self.warm(out),
            Event::Define { old, line, unit, uses } => self.define(old, line, unit, uses, out),
            Event::Scrolled { doc, seen } => self.scrolled(doc, seen, out),
            Event::ToggleOld(which) => self.toggle_old(which, out),
            Event::ToggleOldAll => {
                let Some((open, doc)) = self.opened() else { return };
                let all: BTreeSet<u32> = (0..).zip(&doc.hunks).filter(|(_, h)| !h.old.is_empty()).map(|(i, _)| i).collect();
                open.old = if open.old.is_superset(&all) && !doc.new.text.is_empty() { BTreeSet::new() } else { all };
            }
            Event::SetFold(fold) => {
                self.fold = fold;
                if let Some(open) = &mut self.open {
                    open.gaps.clear();
                }
                self.touch(out);
            }
            Event::SetWrap(wrap) => {
                let Some(path) = self.open.as_ref().map(|o| o.path.to_string()) else { return };
                if wrap {
                    self.whole.remove(&path);
                } else {
                    self.whole.insert(path);
                }
                self.touch(out);
            }
            Event::OpenAside { from, to } => self.open_aside(from, to),
            Event::OpenGap(n) => {
                if let Some(open) = &mut self.open {
                    open.gaps.insert(n);
                }
            }
            Event::ToggleBlock { line, seen } => self.toggle_block(line, seen, out),
            Event::ToggleBlocks => {
                let Some((open, doc)) = self.opened() else { return };
                open.closed = if open.closed.is_empty() { blocks::outline(&doc.new.blocks, &doc.new.text).into_iter().collect() } else { BTreeSet::new() };
                self.keep_closed(out);
            }
            Event::ShowLine(line) => {
                self.uncover(line);
                self.keep_closed(out);
            }
            Event::ShowAll(all) => {
                // Blocks have only what changed.
                let was_by_blocks = self.by_blocks();
                if was_by_blocks {
                    self.set_order(true, out);
                }
                self.all = all || was_by_blocks;
                self.stale = true;
                self.touch(out);
            }
            Event::ShowRead(read) => {
                self.show_read = read;
                self.stale = true;
                self.touch(out);
            }
            Event::ToggleFolder(path) => {
                if let Some(row) = self.rows.iter().find(|r| *r.path == *path && r.folder) {
                    self.folders.insert(path, !row.open);
                    self.stale = true;
                }
            }
            Event::ToggleFolders => if self.by_blocks() { self.toggle_blocks() } else { self.toggle_folders() },
            Event::SetGuide { guide, quiet } => self.set_guide(*guide, quiet, out),
            Event::ClearGuide => self.clear_guide(out),
            Event::ByFiles(by_files) => self.set_order(by_files, out),
            Event::FollowLink(place) => self.follow_link(place, out),
            Event::Beside(on) => self.set_beside(on, out),
            // Somebody who writes isn't led away from it.
            Event::GoTo { .. } if self.writing.is_some() => {}
            Event::GoTo { path, folder, lines } => self.go_to_address(&path, folder, lines, out),
            Event::Dismiss(remark) => self.dismiss(&remark, out),
            Event::Discuss(remark) => self.discuss(&remark, out),
            Event::SetRead { path, part, read } => {
                match part {
                    Some(part) => self.set_part_read(&path, part, read),
                    None => self.set_read(&path, read),
                }
                self.touch(out);
            }
            Event::SetFolderRead { path, read } => {
                if !self.set_block_read(&path, read) {
                    self.set_folder_read(&path, read);
                }
                self.touch(out);
            }
            Event::ReadAndNext => self.read_and_next(out),
            Event::Palette(input) => self.palette(input, out),
            Event::Accounts(accounts) => self.set_accounts(accounts, out),
            Event::GetIn(folder) => self.get_in(folder, out),
            Event::GetCopy => self.get_copy(out),
            Event::GetLatest => self.get_latest(out),
            Event::Follow => self.follow_request(out),
            Event::CatchUp => self.catch_up(out),
            Event::Comment { old, line } => self.comment(old, line, out),
            Event::TypeComment(text) => self.type_comment(text, out),
            Event::SendComment { turning } => self.send_comment(turning, out),
            Event::DeleteComment => self.delete_comment(out),
            Event::Edit { thread, note } => self.edit(thread, note, out),
            Event::Resolve { thread, resolved } => self.resolve(thread, resolved, out),
            Event::Approve(yes) => self.approve(yes, out),
            Event::CloseComment => self.put_away(),
            Event::Reply(thread) => self.reply(thread, out),
            Event::ToggleThread(thread) => self.toggle_thread(thread),
            Event::Watched(is_seen) => self.watched(is_seen, out),
            Event::Shell(reply) => self.answer(*reply, out),
        }
        if std::mem::take(&mut self.stale) {
            self.rebuild_rows();
        }
    }

    fn answer(&mut self, reply: Reply, out: &mut Out) {
        match reply {
            Reply::Opened { serial, result } if serial == self.serial => match result {
                Ok(repo) => {
                    out.load(serial, repo.root.clone());
                    self.repo = Some(repo);
                }
                Err(e) => self.phase = Phase::Failed(e),
            },
            Reply::Repo { serial, repo } if serial == self.serial => self.restart(repo, out),
            Reply::Kept { serial, text } if serial == self.serial => self.kept(text.as_deref(), out),
            Reply::Guides { serial, of, text } if serial == self.serial => self.guides_came(&of, text.as_deref(), out),
            Reply::Listed { serial, range, result } if serial == self.serial => self.listed(range, result, out),
            Reply::Loaded { serial, file, loaded } if serial == self.serial => self.loaded(file, loaded, out),
            Reply::Points { serial, points } if serial == self.serial => {
                self.points = Some(points);
                self.fill_palette();
            }
            Reply::Resolved { query, commit } => {
                if let Some(p) = self.palette.as_mut().filter(|p| p.kind == PaletteKind::Points && p.query == query) {
                    p.typed = commit;
                    self.fill_palette();
                }
            }
            Reply::Remotes { round, remotes } => self.remotes(round, &remotes, out),
            Reply::Web { round, address, asked, answer } => self.web(round, address, asked, answer, out),
            Reply::Placed { round, request, folder, result } => self.placed(round, request, folder, result, out),
            Reply::Read { serial, name, text } if serial == self.serial => self.caught_up(&name, text.as_deref(), out),
            Reply::Prior { placed, request, here, text, before } => self.prior(placed, &request, here, text.as_deref(), before.as_deref(), out),
            Reply::Versions { draft, look, at, answer } => self.versions(draft, look, at, &answer, out),
            Reply::Spot { draft, look, result } => self.spotted(draft, look, result, out),
            Reply::Commented { draft, answer } => self.commented(draft, &answer, out),
            Reply::Threads { round, page, answer } => self.threads_came(round, page, &answer, out),
            Reply::Seats { doc, threads, seats } => self.seats(doc, threads, seats, out),
            Reply::Done { id, answer } => self.done(id, &answer, out),
            Reply::Approval { round, answer } => self.approval_came(round, &answer),
            Reply::About { round, answer } => self.about_came(round, &answer, out),
            Reply::Defined { round, at, defined } => self.defined(round, &at, defined, out),
            Reply::Found { round, found } => self.found(round, found),
            Reply::Warmed => {}
            Reply::Changed => self.list(out),
            Reply::Slept(Nap::Save) => {
                self.nap = false;
                self.save(out);
            }
            Reply::Slept(Nap::List) => {
                self.listing_now = false;
                self.list(out);
            }
            Reply::Slept(Nap::Threads(round)) => self.time_for_threads(round, out),
            _ => {}
        }
    }

    // ----- a folder and what of it is compared --------------------------------

    pub(crate) fn open_folder(&mut self, path: String, range: Option<Range>, out: &mut Out) {
        self.save(out);
        self.count += 1;
        *self = Model { phase: Phase::Opening, path: path.clone(), asked: range, serial: self.count, count: self.count, reveal: self.reveal, nap: self.nap, hub: std::mem::take(&mut self.hub), threads: self.threads.of_another_folder(), ..Model::default() };
        let serial = self.serial;
        out.git(GitOp::Open { path }, move |o| match o {
            GitOutput::Opened(result) => Some(Reply::Opened { serial, result }),
            _ => None,
        });
    }

    /// The folder's kept reviews are here: go on with the last one of this
    /// branch, or propose one.
    fn kept(&mut self, text: Option<&str>, out: &mut Out) {
        let Some(repo) = self.repo.clone() else { return };
        self.saved = Saved::parse(&repo.root, text);
        self.saved.drafts.retain(|d| !d.text.trim().is_empty());
        for d in &mut self.saved.drafts {
            self.count += 1;
            d.id = self.count;
        }
        out.watch(WatchOp);
        self.ask_guides(out);
        self.ask_threads(out);
        self.propose(out);
    }

    /// Goes on with the last review of the branch, or proposes one.
    fn propose(&mut self, out: &mut Out) {
        let Some(repo) = self.repo.clone() else { return };
        let last = self.saved.find(repo.branch.as_deref(), None).map(|r| r.range.clone());
        match self.asked.clone().or(last) {
            Some(range) => {
                self.phase = Phase::Review;
                self.asked = Some(range);
            }
            None => {
                self.phase = Phase::Proposal;
                self.proposals.push_back(Range::new(Point::Fork, Point::Now));
                self.proposals.push_back(Range::new(Point::Head, Point::Now));
                if let Some(head) = repo.head {
                    self.proposals.push_back(Range::new(Point::Before(head), Point::Now));
                }
                self.asked = self.proposals.pop_front();
            }
        }
        self.list(out);
        self.ask_points(out);
    }

    /// The folder is on another branch: on with that one's review. If it has
    /// none, the one that is under way goes on as long as there is something
    /// to read in it, with the marks: they are of what the files contain.
    fn moved(&mut self, range: Range, listing: Listing, out: &mut Out) {
        let known = self.saved.find(listing.repo.branch.as_deref(), None).is_some();
        if !known && self.phase == Phase::Review && !listing.changes.is_empty() {
            self.save(out);
            self.take(range, listing, out);
            self.touch(out);
        } else {
            self.restart(listing.repo, out);
        }
    }

    /// As if the folder was opened anew, but what is on the screen stays
    /// there until the new list comes.
    fn restart(&mut self, repo: Repo, out: &mut Out) {
        self.save(out);
        self.count += 1;
        let old = std::mem::take(self);
        *self = Model {
            repo: Some(repo),
            serial: old.count,
            count: old.count,
            reveal: old.reveal,
            rows: old.rows,
            toast: old.toast,
            path: old.path,
            saved: old.saved,
            last_saved: old.last_saved,
            last_shared: old.last_shared,
            guides: old.guides,
            shared_guides: old.shared_guides,
            nap: old.nap,
            hub: old.hub,
            threads: old.threads,
            ..Model::default()
        };
        self.propose(out);
    }

    fn set_range(&mut self, range: Range, out: &mut Out) {
        if self.repo.is_none() {
            return;
        }
        self.save(out);
        self.chose = Some(std::mem::replace(&mut self.phase, Phase::Review));
        self.refused = None;
        self.proposals.clear();
        self.asked = Some(range);
        self.count += 1;
        self.serial = self.count;
        (self.listing_now, self.loading) = (false, 0);
        self.queue.clear();
        self.list(out);
    }

    fn list(&mut self, out: &mut Out) {
        let Some(range) = self.asked.clone().filter(|_| self.repo.is_some()) else { return };
        if self.listing_now {
            self.list_again = true;
            return;
        }
        self.listing_now = true;
        self.list_again = false;
        let serial = self.serial;
        out.git(GitOp::List { range: range.clone() }, move |o| match o {
            GitOutput::Listed(result) => Some(Reply::Listed { serial, range, result }),
            _ => None,
        });
    }

    fn listed(&mut self, range: Range, result: Result<Box<Listing>, ListError>, out: &mut Out) {
        self.listing_now = false;
        if self.phase == Phase::Proposal && self.listing.is_none() {
            // The first proposal with something in it.
            let empty = match &result {
                Ok(l) => l.changes.is_empty(),
                Err(_) => true,
            };
            if empty {
                if let (Ok(l), None) = (result, &self.nothing) {
                    self.nothing = Some((range, l));
                }
                if let Some(next) = self.proposals.pop_front() {
                    self.asked = Some(next);
                    return self.list(out);
                }
                match self.nothing.take() {
                    Some((range, l)) => {
                        self.asked = Some(range.clone());
                        self.take(range, *l, out);
                    }
                    None => self.error = Some(ListError::NoFork),
                }
                return;
            }
        }
        let chose = self.chose.take().filter(|_| self.listing.is_some());
        let shown = self.listing.as_ref().filter(|_| chose == Some(Phase::Review)).map(|l| l.changes.clone());
        match result {
            Ok(l) if self.listing.is_some() && self.repo.as_ref().is_some_and(|r| r.branch != l.repo.branch) => return self.moved(range, *l, out),
            Ok(l) => {
                self.error = None;
                if shown.is_some_and(|s| s == l.changes && !s.is_empty()) {
                    self.say(Toast::Same);
                }
                self.take(range, *l, out);
            }
            // Back to what was there: it goes on following the folder.
            Err(e) if chose.is_some() => {
                self.phase = chose.unwrap_or_default();
                self.refused = Some(e);
                self.say(Toast::Refused);
                self.asked = self.range.clone();
                return self.list(out);
            }
            // The folder is on main now.
            Err(ListError::NoFork) if self.range.as_ref() == Some(&range) && self.listing.is_some() => {
                let serial = self.serial;
                return out.git(GitOp::Repo, move |o| match o {
                    GitOutput::Repo(repo) => Some(Reply::Repo { serial, repo }),
                    _ => None,
                });
            }
            // While the agent rebases, git may not know where it is for a
            // moment. What is on the screen stays.
            Err(_) if self.range.as_ref() == Some(&range) && self.listing.is_some() => self.list_again = false,
            Err(e) => self.error = Some(e),
        }
        if self.list_again {
            self.listing_now = true;
            out.sleep(150, Nap::List);
        }
    }

    /// A new listing takes the place of the one before.
    fn take(&mut self, range: Range, listing: Listing, out: &mut Out) {
        if self.range.as_ref() != Some(&range) {
            let kept = self.saved.find(listing.repo.branch.as_deref(), Some(&range)).cloned();
            self.files.clear();
            self.guided = None;
            self.reading.clear();
            self.dismissed.clear();
            self.weight = 0;
            (self.back, self.ahead) = (Vec::new(), Vec::new());
            match kept {
                Some(r) => {
                    self.read = r.read;
                    self.said = r.said;
                    self.again = r.again.into_iter().collect();
                    self.places = r.places;
                    self.closed = r.closed;
                    self.whole = r.whole;
                    (self.parts, self.by_files) = (r.parts, r.by_files);
                    (self.all, self.show_read, self.only_changed, self.fold) = (r.all, r.show_read, r.only_changed, r.fold);
                    self.open = None;
                    self.talking = r.open.as_deref() == Some(TALK) && self.saved.request.is_some();
                    self.guiding = r.open.as_deref() == Some(GUIDE);
                    self.beside = r.beside;
                    if let Some(path) = r.open.filter(|p| self.phase == Phase::Review && *p != TALK && *p != GUIDE) {
                        self.open = Some(Open::new(path.into(), r.part, None, Want::Left));
                    }
                }
                None => {
                    self.read.clear();
                    self.said.clear();
                    self.again.clear();
                    self.places.clear();
                    self.closed.clear();
                    self.whole.clear();
                    self.parts.clear();
                    (self.open, self.talking, self.guiding, self.beside, self.by_files) = (None, false, false, false, false);
                }
            }
            self.range = Some(range);
            self.repo = Some(listing.repo.clone());
            let kept = std::mem::take(&mut self.places);
            self.find_guide(out);
            self.places = kept;
            self.guiding &= self.guided.is_some();
            self.beside &= self.guided.is_some();
        }
        self.repo = Some(listing.repo.clone());
        let listing = Arc::new(listing);
        self.listing = Some(listing.clone());
        let mut files = HashMap::with_capacity(listing.changes.len());
        self.queue.clear();
        for change in listing.changes.iter() {
            let file = self.files.remove(&change.path).unwrap_or_default();
            if file.loaded.as_ref() != Some(change) {
                self.queue.push_back(change.path.clone());
            }
            files.insert(change.path.clone(), file);
        }
        self.files = files;
        self.weight = self.files.values().filter_map(|f| f.doc.as_ref()).map(|d| d.weight()).sum();
        self.stale = true;
        self.see_answers(out);
        match self.open.as_ref().map(|o| o.path.clone()) {
            Some(path) if self.exists(&path) => self.fetch(&path, out),
            // A file that was new and is gone again has nothing to show.
            Some(_) => {
                let next = self.open.take().and_then(|o| self.near(&o.path));
                match next {
                    Some(path) => self.show(&path, Want::Left, false, out),
                    None => self.start(out),
                }
            }
            None if self.phase == Phase::Review && !self.is_page() => self.start(out),
            None => {}
        }
        self.pump(out);
        self.fill_palette();
    }

    /// Opens the first file that isn't read, or the first one.
    pub(crate) fn start(&mut self, out: &mut Out) {
        if self.by_blocks() {
            let all = self.pairs();
            if let Some(p) = all.iter().find(|p| !self.is_pair_read(p)).or(all.first()) {
                self.show_part(&p.path, Some(p.block), Want::Left, false, out);
            }
            return;
        }
        let Some(listing) = &self.listing else { return };
        let first = listing.changes.iter().find(|c| !self.read.contains_key(&*c.path)).or(listing.changes.first()).map(|c| c.path.clone());
        if let Some(path) = first {
            self.show(&path, Want::Left, false, out);
        }
    }

    // ----- loading ----------------------------------------------------------------

    pub fn change(&self, path: &str) -> Option<&Change> {
        let listing = self.listing.as_ref()?;
        let node = listing.tree.find(path)?;
        listing.changes.get(listing.tree.nodes[node as usize].change? as usize)
    }

    pub(crate) fn exists(&self, path: &str) -> bool {
        self.listing.as_ref().is_some_and(|l| l.tree.find(path).is_some())
    }

    /// Reads a file now, before those that wait.
    fn fetch(&mut self, path: &Arc<str>, out: &mut Out) {
        let change = self.change(path).cloned();
        let fresh = change.is_some() && self.files.get(path).is_some_and(|f| f.loaded == change && f.doc.is_some());
        if fresh {
            return;
        }
        self.queue.retain(|p| p != path);
        self.request(path.clone(), change, out);
    }

    pub(crate) fn pump(&mut self, out: &mut Out) {
        while self.loading < LOADS {
            let Some(path) = self.queue.pop_front() else { break };
            let change = self.change(&path).cloned();
            self.request(path, change, out);
        }
    }

    fn request(&mut self, path: Arc<str>, change: Option<Change>, out: &mut Out) {
        let before = self.open.as_ref().filter(|o| o.path == path).and_then(|o| o.doc.clone());
        let file = Wanted { path, change, before };
        let serial = self.serial;
        self.loading += 1;
        out.git(GitOp::Load { file: file.clone() }, move |o| match o {
            GitOutput::Loaded(loaded) => Some(Reply::Loaded { serial, file, loaded: *loaded }),
            _ => None,
        });
    }

    fn loaded(&mut self, file: Wanted, loaded: Loaded, out: &mut Out) {
        self.loading = self.loading.saturating_sub(1);
        let path = file.path.clone();
        // It changed again meanwhile: the newer answer is on its way.
        if self.change(&path) == file.change.as_ref() {
            let facts = loaded.doc.facts;
            let is_open = self.open.as_ref().is_some_and(|o| o.path == path);
            let mut doc = loaded.doc;
            if file.change.is_some() {
                let sorted;
                (doc, sorted) = self.cut(&path, doc);
                self.weight += doc.weight();
                let keep = self.weight < WEIGHT || is_open;
                let was = self.files.insert(path.clone(), File { loaded: file.change.clone(), facts: Some(facts), doc: keep.then(|| doc.clone()), sorted });
                match self.read.get(&*path) {
                    // Only what is beside the changes is another.
                    Some(hash) if *hash != facts.hash && self.has_read_parts(&path) => _ = self.read.insert(path.to_string(), facts.hash),
                    Some(hash) if *hash != facts.hash => {
                        self.read.remove(&*path);
                        self.again.insert(path.to_string());
                        self.touch(out);
                    }
                    Some(_) => self.mark_parts(&path, true),
                    None if self.has_read_parts(&path) => self.set_read(&path, true),
                    // A part that was read isn't there any more.
                    None => {
                        let gone = was.and_then(|w| w.sorted).filter(|w| w.parts.iter().any(|p| self.is_part_read(&path, p) && self.files[&path].sorted.as_ref().is_some_and(|s| s.parts.iter().all(|x| x.hash != p.hash))));
                        if gone.is_some() {
                            self.again.insert(path.to_string());
                        }
                    }
                }
                // The list is made anew for some of them at once: there may
                // be thousands.
                self.came += 1;
                if is_open || self.loading == 0 || self.queue.is_empty() || self.came >= 32 {
                    (self.came, self.stale) = (0, true);
                }
                if self.reading.remove(&path).is_some_and(|c| Some(&c) == file.change.as_ref()) {
                    self.set_read(&path, true);
                    self.touch(out);
                }
                for block in self.reading_parts.remove(&path).into_iter().flatten() {
                    self.set_part_read(&path, block, true);
                    self.touch(out);
                }
            }
            if is_open {
                self.replace(doc, file.before, loaded.map);
                self.settle_part();
                self.keep_closed(out);
            }
            self.seek_threads(out);
        }
        self.pump(out);
    }

    /// The open file has a new text. The reader stays where they are: the
    /// shell keeps the lines in place, this keeps what was opened open.
    pub(crate) fn replace(&mut self, doc: Arc<Doc>, before: Option<Arc<Doc>>, map: Option<Vec<u32>>) {
        let Some(open) = &mut self.open else { return };
        let Some(was) = open.doc.replace(doc.clone()) else { return self.arrive() };
        if was.id == doc.id {
            return;
        }
        if was.kind == doc.kind && was.old.text == doc.old.text && was.new.text == doc.new.text && was.hunks == doc.hunks {
            open.doc = Some(was.clone());
            if let Some(f) = self.files.get_mut(&open.path).filter(|f| f.doc.is_some()) {
                f.doc = Some(was);
            }
            return;
        }
        let map = map.filter(|_| before.is_none_or(|b| b.id == was.id)).unwrap_or_else(|| map_lines(&was.new.text, &doc.new.text));
        comments::follow(&mut self.saved.drafts, &open.path, &was, &doc, &map);
        self.threads.follow(&was, &doc, &map);
        for place in self.back.iter_mut().chain(&mut self.ahead).filter(|s| s.path == open.path).filter_map(|s| s.place.as_mut()) {
            place.line = map.get(place.line as usize).copied().filter(|l| *l != GONE).unwrap_or(place.line);
        }
        let follow = |i: u32| was.hunks.get(i as usize).and_then(|h| follow(h, &map, &doc));
        let current = open.current.and_then(|i| follow(i).or_else(|| (!doc.hunks.is_empty()).then(|| i.min(doc.hunks.len() as u32 - 1))));
        open.current = current.or_else(|| (!doc.hunks.is_empty()).then_some(0));
        open.old = open.old.iter().filter_map(|i| follow(*i)).filter(|i| !doc.hunks[*i as usize].old.is_empty()).collect();
        if doc.new.text.is_empty() && !doc.hunks.is_empty() {
            open.old.insert(0);
        }
        open.beside = open.beside.iter().filter_map(|i| follow(*i)).collect();
        open.gaps = open.gaps.iter().filter_map(|g| {
            let from = if *g == 0 { 0 } else { was.hunks.get(*g as usize - 1)?.new.end };
            let line = (from..map.len() as u32).map(|l| map[l as usize]).find(|l| *l != GONE)?;
            Some(doc.hunks.iter().take_while(|h| h.new.start <= line).count() as u32)
        }).collect();
        open.closed = open.closed.iter().filter_map(|l| map.get(*l as usize).copied()).filter(|l| blocks::beginning(&doc.new.blocks, *l).is_some()).collect();
    }

    /// The open file's text came: go to where it was wanted.
    fn arrive(&mut self) {
        self.settle_part();
        // The first and the last change of the part that is read.
        let own = |doc: &Doc| (0..doc.hunks.len()).filter(|i| self.is_own(*i)).map(|i| i as u32).collect::<Vec<_>>();
        let own = self.open.as_ref().and_then(|o| o.doc.as_ref()).map(|d| own(d)).unwrap_or_default();
        let Some(open) = &mut self.open else { return };
        let Some(doc) = &open.doc else { return };
        let last = own.last().copied();
        let first = own.first().copied();
        comments::find_again(&mut self.saved.drafts, &open.path, doc);
        // One on a line that was taken away is seen only with that line.
        let of_old = self.saved.drafts.iter().filter(|d| d.old && *d.path == *open.path);
        open.old.extend(of_old.filter_map(|d| doc.hunks.iter().position(|h| h.old.contains(&d.line))).map(|i| i as u32));
        if doc.new.text.is_empty() && last.is_some() {
            open.old.insert(0);
        }
        if let Some(closed) = self.closed.get(&*open.path).filter(|c| c.hash == doc.facts.hash) {
            open.closed = closed.lines.iter().copied().filter(|l| blocks::beginning(&doc.new.blocks, *l).is_some()).collect();
        }
        let place = match &open.want {
            Want::Left => self.places.get(&place_name(&open.path, open.part)),
            Want::Place(p) => Some(p),
            _ => None,
        };
        let place = place.copied().filter(|p| p.line < doc.new.text.len().max(1) as u32);
        let there = matches!(open.want, Want::Hit(_) | Want::Lines(_) | Want::Link(_)).then(|| open.want.clone());
        let target = match (place, last) {
            _ if there.is_some() => {
                open.current = first;
                there.and_then(|w| self.land_at(&w)).unwrap_or_default()
            }
            (Some(p), _) => {
                open.current = p.change.filter(|c| own.contains(c)).or(first);
                Target::Place { line: p.line, shift: p.shift }
            }
            (None, Some(last)) => {
                let i = if open.want == Want::Last { last } else { first.unwrap_or(0) };
                (open.current, open.going) = (Some(i), true);
                uncover(&mut open.closed, &doc.new.blocks, doc.hunks[i as usize].new.start);
                Target::Change(i)
            }
            (None, None) => Target::Top,
        };
        self.reveal = Reveal { serial: self.reveal.serial + 1, target };
        self.show_old_threads();
    }

    // ----- walking ------------------------------------------------------------------

    /// A page is on the screen, not a file.
    pub(crate) fn is_page(&self) -> bool {
        self.talking || self.guiding
    }

    /// Where the reader is: a file, or a page.
    pub(crate) fn here(&self) -> Option<Arc<str>> {
        if self.guiding {
            return Some(GUIDE.into());
        }
        if self.talking { Some(TALK.into()) } else { self.open.as_ref().map(|o| o.path.clone()) }
    }

    /// The reader goes from here `to` another place.
    pub(crate) fn leave(&mut self, to: &str, part: Option<u32>, remember: bool) {
        let here = self.here();
        if here.as_deref() == Some(to) && self.open.as_ref().and_then(|o| o.part) == part {
            return;
        }
        if remember {
            self.remember();
        }
        self.put_away();
    }

    /// Back to a place that was left.
    pub(crate) fn go_to(&mut self, to: &Stop, out: &mut Out) {
        let is_here = !self.is_page() && self.open.as_ref().is_some_and(|o| o.path == to.path && o.part == to.part && o.doc.is_some());
        match to.place {
            Some(place) if is_here => {
                self.reveal = Reveal { serial: self.reveal.serial + 1, target: Target::Place { line: place.line, shift: place.shift } };
                if let Some(open) = &mut self.open {
                    open.current = place.change.or(open.current);
                }
            }
            Some(place) => self.show_part(&to.path, to.part, Want::Place(place), false, out),
            None => self.show_part(&to.path, to.part, Want::Left, false, out),
        }
    }

    pub(crate) fn show_hit(&mut self, hit: &Hit, out: &mut Out) {
        self.show_there(&hit.path, Want::Hit(hit.clone()), out);
    }

    /// To a place in a file, which may be the open one.
    pub(crate) fn show_there(&mut self, path: &str, want: Want, out: &mut Out) {
        let is_here = !self.is_page() && self.open.as_ref().is_some_and(|o| *o.path == *path && o.doc.is_some());
        if !is_here {
            return self.show(path, want, true, out);
        }
        self.remember();
        if let Some(target) = self.land_at(&want) {
            self.reveal(target);
        }
        self.keep_closed(out);
        self.touch(out);
    }

    fn land_at(&mut self, want: &Want) -> Option<Target> {
        match want {
            Want::Hit(hit) => self.land(hit),
            Want::Lines(lines) => self.land_on(*lines),
            Want::Link(place) => {
                let (_, doc) = self.opened()?;
                let lines = self.link_lines(*place, &doc)?;
                self.land_on(lines)
            }
            _ => None,
        }
    }

    pub(crate) fn show(&mut self, path: &str, want: Want, remember: bool, out: &mut Out) {
        self.show_part(path, None, want, remember, out);
    }

    /// `part`: what this block has of it; `None`: what is to be read of it
    /// next, if the list goes by blocks.
    pub(crate) fn show_part(&mut self, path: &str, part: Option<u32>, want: Want, remember: bool, out: &mut Out) {
        match path {
            TALK => return self.show_talk(remember, out),
            GUIDE => return self.show_guide(remember, out),
            _ => {}
        }
        if let Some(block) = block_of(path) {
            return self.go_to_block(block, remember, out);
        }
        let Some(listing) = self.listing.clone() else { return };
        let Some(node) = listing.tree.find(path) else { return };
        let part = part.filter(|_| self.by_blocks()).or_else(|| self.part_of(path));
        if self.open.as_ref().is_some_and(|o| *o.path == *path && o.part == part && o.doc.is_some()) && want == Want::Left {
            return;
        }
        let path = listing.tree.nodes[node as usize].path.clone();
        self.leave(&path, part, remember);
        (self.talking, self.guiding) = (false, false);
        // Its folders are open, and stay so when it is left.
        for folder in listing.tree.folders_of(node) {
            let folder = &listing.tree.nodes[folder as usize];
            if self.all || self.folders.get(&*folder.path) == Some(&false) {
                self.folders.insert(folder.path.to_string(), true);
            }
        }
        let change = self.change(&path);
        let doc = change.and_then(|_| self.files.get(&path)?.doc.clone());
        let arrived = doc.is_some();
        self.open = Some(Open::new(path.clone(), part, doc, want));
        if arrived {
            self.arrive();
            self.keep_closed(out);
        }
        self.fetch(&path, out);
        self.seek_threads(out);
        self.stale = true;
        self.touch(out);
    }

    /// The open file and its document.
    pub(crate) fn opened(&mut self) -> Option<(&mut Open, Arc<Doc>)> {
        let open = self.open.as_mut()?;
        let doc = open.doc.clone()?;
        Some((open, doc))
    }

    fn step(&mut self, forward: bool, seen: Seen, out: &mut Out) {
        if self.phase == Phase::Proposal {
            return self.update(Event::Begin, out);
        }
        let mut next = None;
        let own: Vec<bool> = self.open.as_ref().and_then(|o| o.doc.as_ref()).map_or(0..0, |d| 0..d.hunks.len()).map(|i| self.is_own(i)).collect();
        if let Some((open, doc)) = self.opened() {
            let hunks = &doc.hunks;
            let here = open.current.filter(|c| hunks.get(*c as usize).is_some_and(|h| open.going || is_seen(h, seen)));
            next = match (here, forward) {
                (Some(c), true) => (c as usize + 1..hunks.len()).find(|i| own[*i]),
                (Some(c), false) => (0..c as usize).rev().find(|i| own[*i]),
                // The reader scrolled away from it: go on from what is seen.
                (None, true) => (0..hunks.len()).find(|i| own[*i] && hunks[*i].new.start >= seen.top),
                (None, false) => (0..hunks.len()).rev().find(|i| own[*i] && hunks[*i].new.start < seen.top),
            };
            if let Some(i) = next {
                (open.current, open.going) = (Some(i as u32), true);
                uncover(&mut open.closed, &doc.new.blocks, hunks[i].new.start);
            }
        }
        if let Some(i) = next {
            self.keep_closed(out);
            self.reveal = Reveal { serial: self.reveal.serial + 1, target: Target::Change(i as u32) };
        } else if let Some((path, part)) = self.neighbour(forward) {
            self.show_part(&path, part, if forward { Want::First } else { Want::Last }, true, out);
        } else if forward && self.listing.is_some() {
            let unread = self.listing.as_ref().map_or(0, |l| l.changes.iter().filter(|c| !self.read.contains_key(&*c.path)).count() as u32);
            self.say(if unread == 0 { Toast::AllRead } else { Toast::End { unread } });
        }
    }

    /// It was read, and such files aren't in the list.
    fn is_hidden(&self, path: &str) -> bool {
        !self.show_read && self.read.contains_key(path)
    }

    /// The changed file after the open one, or before it, of those that are
    /// in the list.
    fn neighbour(&self, forward: bool) -> Option<(Arc<str>, Option<u32>)> {
        let listing = self.listing.as_ref()?;
        // The pages are before all of them.
        if self.is_page() && !forward {
            return None;
        }
        if self.by_blocks() {
            let all = self.pairs();
            let is_seen = |i: &usize| !self.is_pair_hidden(&all[*i]);
            let next = match self.pair_here(&all) {
                Some(here) if forward => (here + 1..all.len()).find(is_seen),
                Some(here) => (0..here).rev().find(is_seen),
                // It is only looked at: on with what is to be read.
                None if forward => (0..all.len()).find(is_seen),
                None => None,
            };
            return next.map(|i| (all[i].path.clone(), Some(all[i].block)));
        }
        let mut seen = listing.changes.iter().filter(|c| !self.is_hidden(&c.path));
        let Some(open) = &self.open else { return seen.next().map(|c| (c.path.clone(), None)) };
        let here = listing.tree.find(&open.path)?;
        // Nodes are numbered in the order they are shown.
        let at = |c: &&Change| listing.tree.find(&c.path);
        let found = if forward { seen.find(|c| at(c) > Some(here)) } else { seen.rev().find(|c| at(c) < Some(here)) };
        found.map(|c| (c.path.clone(), None))
    }

    /// Before the first file: the pages, from the last one to the first.
    fn step_page(&mut self, out: &mut Out) {
        if !self.is_page() && self.has_talk() {
            self.show_talk(true, out);
        } else if !self.is_beside() {
            self.show_guide(true, out);
        }
    }

    /// The changed file closest to a path that is gone; one that is in the
    /// list, if there is any.
    fn near(&self, path: &str) -> Option<Arc<str>> {
        let changes = &self.listing.as_ref()?.changes;
        let common = |c: &Change| c.path.bytes().zip(path.bytes()).take_while(|(a, b)| a == b).count();
        changes.iter().rev().max_by_key(|c| (!self.is_hidden(&c.path), common(c))).map(|c| c.path.clone())
    }

    fn scrolled(&mut self, id: u64, seen: Seen, out: &mut Out) {
        let Some((open, doc)) = self.opened() else { return };
        if doc.id != id {
            return;
        }
        open.going = false;
        if open.current.is_none_or(|c| !doc.hunks.get(c as usize).is_some_and(|h| is_seen(h, seen)))
            && let Some(i) = doc.hunks.iter().position(|h| is_seen(h, seen))
        {
            open.current = Some(i as u32);
        }
        let (path, place) = (place_name(&open.path, open.part), Place { line: seen.top, shift: seen.shift, change: open.current });
        if self.places.insert(path, place) != Some(place) {
            self.touch(out);
        }
    }

    fn toggle_old(&mut self, which: Option<u32>, out: &mut Out) {
        let Some((open, doc)) = self.opened() else { return };
        let Some(i) = which.or(open.current) else { return };
        if doc.new.text.is_empty() || doc.hunks.get(i as usize).is_none_or(|h| h.old.is_empty()) {
            return;
        }
        open.current = Some(i);
        // Whether it is shown can be seen only if the change is.
        let was_hidden = uncover(&mut open.closed, &doc.new.blocks, doc.hunks[i as usize].new.start);
        if was_hidden || !open.old.remove(&i) {
            open.old.insert(i);
        }
        self.keep_closed(out);
    }

    fn toggle_block(&mut self, line: Option<u32>, seen: Seen, out: &mut Out) {
        let Some((open, doc)) = self.opened() else { return };
        let all = &doc.new.blocks;
        let head = line.or_else(|| {
            // The change that is read says where the reader is, if it is seen.
            let change = open.current.and_then(|c| doc.hunks.get(c as usize)).filter(|h| open.going || is_seen(h, seen));
            let lines = change.map_or(seen.top..seen.bottom, |h| h.new.clone());
            let at = lines.start;
            // The outermost folded one is the one that is seen.
            let folded = open.closed.iter().copied().find(|h| blocks::beginning(all, *h).is_some_and(|b| b.head == at || b.hides(at)));
            folded.or_else(|| blocks::near(all, &doc.new.text, lines).map(|b| b.head))
        });
        let Some(head) = head.filter(|h| blocks::beginning(all, *h).is_some()) else { return };
        if !open.closed.remove(&head) {
            open.closed.insert(head);
        }
        self.keep_closed(out);
    }

    pub(crate) fn uncover(&mut self, line: u32) {
        if let Some((open, doc)) = self.opened() {
            uncover(&mut open.closed, &doc.new.blocks, line);
        }
    }

    /// Unfolds what hides this line, and shows the old code if it is there.
    pub(crate) fn show_line(&mut self, old: bool, line: u32, out: &mut Out) {
        let Some((open, doc)) = self.opened() else { return };
        let mut at = line;
        if old {
            let Some(i) = doc.hunks.iter().position(|h| h.old.contains(&line)) else { return };
            open.old.insert(i as u32);
            at = doc.hunks[i].new.start;
        }
        uncover(&mut open.closed, &doc.new.blocks, at);
        self.keep_closed(out);
    }

    /// What is folded in the open file is remembered when it is left.
    fn keep_closed(&mut self, out: &mut Out) {
        let Some((open, doc)) = self.opened() else { return };
        let (path, now) = (open.path.to_string(), Closed { hash: doc.facts.hash, lines: open.closed.clone() });
        if self.closed.get(&path).map_or(now.lines.is_empty(), |c| *c == now) {
            return;
        }
        if now.lines.is_empty() {
            self.closed.remove(&path);
        } else {
            self.closed.insert(path, now);
        }
        self.touch(out);
    }

    // ----- what was read ----------------------------------------------------------

    pub(crate) fn catch_up(&mut self, out: &mut Out) {
        let (Some(request), Some(range)) = (&self.saved.request, &self.range) else { return };
        if self.phase == Phase::Review && request.is_whole(range) {
            let (serial, name) = (self.serial, request.name());
            let of = name.clone();
            out.load_for(Guides::name(&name), move |text| Reply::Guides { serial, of, text });
            out.load_for(name.clone(), move |text| Reply::Read { serial, name, text });
        }
    }

    fn caught_up(&mut self, name: &str, text: Option<&str>, out: &mut Out) {
        let last = Saved::parse(name, text).reviews.into_iter().next();
        for (path, hash) in last.iter().flat_map(|l| &l.read) {
            if self.read.contains_key(path) || !self.exists(path) {
                continue;
            }
            // One that isn't loaded yet is looked at when it is.
            if self.files.get(&**path).and_then(|f| f.facts).is_some_and(|f| f.hash != *hash) {
                self.again.insert(path.clone());
                continue;
            }
            self.read.insert(path.clone(), *hash);
            self.again.remove(path);
            self.mark_parts(path, true);
            if let Some(note) = last.as_ref().and_then(|l| l.said.get(path)) {
                self.said.insert(path.clone(), *note);
            }
        }
        for (path, known) in last.iter().flat_map(|l| &l.parts) {
            if self.exists(path) {
                self.parts.entry(path.clone()).or_default().extend(known);
            }
        }
        self.finish_read();
        self.stale = true;
        // The other window has written into the file of this folder.
        self.last_saved.clear();
        self.touch(out);
        self.say(Toast::Moved);
    }

    pub(crate) fn set_read(&mut self, path: &str, read: bool) {
        let Some(facts) = self.files.get(path).and_then(|f| f.facts) else { return };
        if read {
            self.read.insert(path.into(), facts.hash);
        } else {
            self.read.remove(path);
        }
        match self.last_said(path) {
            Some(note) => self.said.insert(path.into(), note),
            None => self.said.remove(path),
        };
        self.mark_parts(path, read);
        self.again.remove(path);
        self.stale = true;
    }

    /// A mark is of what a file contains: one whose text isn't here yet
    /// gets it when it comes.
    fn set_folder_read(&mut self, path: &str, read: bool) {
        let Some(listing) = self.listing.clone() else { return };
        let mut files = 0;
        for c in listing.tree.folder(path).into_iter().flat_map(|f| listing.changes_in(f)) {
            let is_here = self.files.get(&c.path).is_some_and(|f| f.loaded.as_ref() == Some(c));
            let was = self.read.contains_key(&*c.path) || self.reading.remove(&c.path).is_some();
            if read && !is_here {
                self.reading.insert(c.path.clone(), c.clone());
            } else if read != self.read.contains_key(&*c.path) {
                self.set_read(&c.path, read);
            }
            files += u32::from(was != read);
        }
        if files > 0 {
            self.say(if read { Toast::Read { files } } else { Toast::NotRead { files } });
        }
    }

    fn read_and_next(&mut self, out: &mut Out) {
        if self.phase == Phase::Proposal {
            return self.update(Event::Begin, out);
        }
        let (Some(listing), Some(open)) = (self.listing.clone(), self.here()) else { return };
        if self.by_blocks() {
            let part = self.open.as_ref().and_then(|o| o.part);
            let all = self.pairs();
            if let Some(part) = part {
                self.set_part_read(&open, part, true);
                self.touch(out);
            }
            let after = self.pair_here(&all).map_or(0, |i| i + 1);
            let next = all[after..].iter().chain(&all[..after]).find(|p| !self.is_pair_read(p));
            return match next {
                Some(p) => self.show_part(&p.path.clone(), Some(p.block), Want::Left, true, out),
                None => self.say(Toast::AllRead),
            };
        }
        self.set_read(&open, true);
        self.touch(out);
        // The page isn't in the tree: after it comes the first file.
        let here = listing.tree.find(&open);
        let after = listing.changes.iter().position(|c| listing.tree.find(&c.path) > here).unwrap_or(0);
        let next = listing.changes[after..].iter().chain(&listing.changes[..after]).find(|c| !self.read.contains_key(&*c.path));
        match next.map(|c| c.path.clone()) {
            Some(path) => self.show(&path, Want::Left, true, out),
            None => self.say(Toast::AllRead),
        }
    }

    pub(crate) fn say(&mut self, toast: Toast) {
        self.count += 1;
        self.toast = Some((self.count, toast));
    }

    // ----- the palette ---------------------------------------------------------------

    fn ask_points(&mut self, out: &mut Out) {
        let serial = self.serial;
        out.git(GitOp::Points, move |o| match o {
            GitOutput::Points(points) => Some(Reply::Points { serial, points }),
            _ => None,
        });
    }

    fn palette(&mut self, input: PaletteInput, out: &mut Out) {
        let fresh = Palette::new;
        if !matches!(input, PaletteInput::Query(_) | PaletteInput::Choose(_)) {
            self.hub.close();
        }
        match input {
            PaletteInput::Files => {
                self.palette = self.listing.is_some().then(|| fresh(PaletteKind::Files, None));
                self.warm(out);
            }
            PaletteInput::Text(words) => {
                if self.listing.is_some() {
                    let query = words.unwrap_or_else(|| self.words.clone());
                    self.palette = Some(Palette { query, ..fresh(PaletteKind::Text, None) });
                    return self.seek(out);
                }
            }
            PaletteInput::Scope { changed } => {
                self.only_changed = changed;
                self.touch(out);
                self.fill_palette();
                return self.seek(out);
            }
            PaletteInput::Points => {
                if self.repo.is_some() {
                    self.palette = Some(fresh(PaletteKind::Points, None));
                    self.ask_points(out);
                }
            }
            PaletteInput::Back => match &mut self.palette {
                Some(p) if p.from.is_some() => *p = fresh(PaletteKind::Points, None),
                // The name that was followed is taken away: nothing is left.
                Some(p) if p.kind == PaletteKind::Places => self.palette = None,
                _ => {}
            },
            PaletteInput::Requests { folders } => self.open_requests(folders, out),
            PaletteInput::Close => self.palette = None,
            PaletteInput::Query(query) => {
                let Some(p) = &mut self.palette else { return };
                p.typed = None;
                if p.kind == PaletteKind::Requests {
                    p.query = query.clone();
                    self.typed_request(&query, out);
                    return self.fill_palette();
                }
                // A revision that is in no list: a short id, `HEAD~3`.
                if p.kind == PaletteKind::Points && query.trim().len() >= 4 {
                    let (rev, asked) = (query.trim().to_string(), query.clone());
                    out.git(GitOp::Resolve { rev }, move |o| match o {
                        GitOutput::Resolved(commit) => Some(Reply::Resolved { query: asked, commit }),
                        _ => None,
                    });
                }
                p.query = query;
                self.fill_palette();
                return self.seek(out);
            }
            PaletteInput::Choose(n) => {
                let Some(row) = self.palette.as_ref().and_then(|p| p.rows.get(n as usize)).cloned() else { return };
                match row {
                    PaletteRow::File { path, .. } => {
                        self.palette = None;
                        return self.update(Event::Select(path.to_string()), out);
                    }
                    PaletteRow::Line { hit, .. } => {
                        self.palette = None;
                        return self.go(&hit, out);
                    }
                    PaletteRow::Request(row) => self.get_request(row.request, None, out),
                    PaletteRow::Point(to) => match self.palette.take().and_then(|p| p.from) {
                        None => self.palette = Some(fresh(PaletteKind::Points, Some(to))),
                        Some(from) if to.kind == PointKind::Folder => {
                            return self.open_folder(to.detail, Some(Range::new(from.point, Point::Now)), out);
                        }
                        Some(from) => return self.set_range(Range::new(from.point, to.point), out),
                    },
                }
            }
        }
        self.fill_palette();
    }

    /// The places of a name, to choose from.
    pub(crate) fn open_places(&mut self, defined: Defined) {
        self.palette = Some(Palette { found: Arc::new(defined.found), sought: defined.sought, ..Palette::new(PaletteKind::Places, None) });
        self.fill_palette();
    }

    pub(crate) fn fill_palette(&mut self) {
        let Some((kind, query)) = self.palette.as_ref().map(|p| (p.kind, p.query.clone())) else { return };
        if kind == PaletteKind::Requests {
            let rows = Arc::new(self.request_rows(&query));
            if let Some(p) = &mut self.palette {
                p.rows = rows;
            }
            return;
        }
        if kind == PaletteKind::Text {
            self.words = query;
        }
        let is_changed = |p: &str| self.files.contains_key(p);
        let Some(p) = &mut self.palette else { return };
        let rows: Vec<PaletteRow> = if kind == PaletteKind::Text {
            seek::rows(&p.found, "", is_changed)
        } else if kind == PaletteKind::Places {
            seek::rows(&p.found, &p.query, is_changed)
        } else if kind == PaletteKind::Files {
            let Some(listing) = &self.listing else { return };
            let file = |path: &Arc<str>| PaletteRow::File { path: path.clone(), changed: self.files.contains_key(path) };
            if p.query.trim().is_empty() {
                // Where the reader was, then what changed.
                let recent = self.back.iter().rev().map(|s| &s.path).filter(|b| ***b != *TALK && ***b != *GUIDE && self.open.as_ref().is_none_or(|o| o.path != **b) && (!self.only_changed || self.files.contains_key(*b)));
                let mut seen = BTreeSet::new();
                recent.chain(listing.changes.iter().map(|c| &c.path)).filter(|x| seen.insert((*x).clone())).take(100).map(file).collect()
            } else {
                let all = listing.tree.paths().filter(|x| !self.only_changed || self.files.contains_key(*x));
                let named: Vec<PaletteRow> = fuzzy::best(&p.query, all.map(|x| (&**x, x)), 100).into_iter().map(file).collect();
                if named.is_empty() { seek::rows(&p.found, "", is_changed) } else { named }
            }
        } else {
            let Some(points) = &self.points else { return };
            points::rows(points, p.from.as_ref().map(|r| &r.point), &p.query, p.typed.as_ref()).into_iter().map(PaletteRow::Point).collect()
        };
        p.rows = Arc::new(rows);
    }

    // ----- keeping --------------------------------------------------------------------

    /// Something worth keeping changed: write it down in a moment.
    pub(crate) fn touch(&mut self, out: &mut Out) {
        if !self.nap && self.phase == Phase::Review {
            self.nap = true;
            out.sleep(500, Nap::Save);
        }
    }

    pub(crate) fn save(&mut self, out: &mut Out) {
        let (Phase::Review, Some(repo), Some(range)) = (&self.phase, &self.repo, &self.range) else { return };
        let known = |p: &str| self.exists(p);
        let review = Review {
            branch: repo.branch.clone(),
            range: range.clone(),
            read: self.read.clone(),
            said: self.said.iter().filter(|(p, _)| self.read.contains_key(*p)).map(|(p, n)| (p.clone(), *n)).collect(),
            again: self.again.iter().cloned().collect(),
            parts: self.parts.iter().filter(|(p, h)| known(p) && !h.is_empty()).map(|(p, h)| (p.clone(), h.clone())).collect(),
            by_files: self.by_files,
            beside: self.beside,
            open: self.here().map(|p| p.to_string()),
            part: self.open.as_ref().and_then(|o| o.part),
            places: self.places.iter().filter(|(p, _)| known(p.split('\n').next().unwrap_or(p))).map(|(p, at)| (p.clone(), *at)).collect(),
            closed: self.closed.iter().filter(|(p, _)| known(p)).map(|(p, c)| (p.clone(), c.clone())).collect(),
            whole: self.whole.iter().filter(|p| known(p)).cloned().collect(),
            all: self.all,
            show_read: self.show_read,
            only_changed: self.only_changed,
            fold: self.fold,
        };
        self.saved.put(review.clone());
        let shared = self.saved.request.clone().filter(|r| r.is_whole(range)).map(|r| Saved { root: r.name(), reviews: vec![review], request: Some(r), drafts: self.saved.drafts.clone(), heard: self.saved.heard });
        let Ok(text) = serde_json::to_string(&self.saved) else { return };
        if text != self.last_saved {
            out.save(repo.root.clone(), text.clone());
            self.last_saved = text;
        }
        // Its next version may be in another folder.
        if let Some(text) = shared.as_ref().and_then(|s| serde_json::to_string(s).ok()).filter(|t| *t != self.last_shared) {
            out.save(shared.map(|s| s.root).unwrap_or_default(), text.clone());
            self.last_shared = text;
        }
    }

    // ----- the rows ---------------------------------------------------------------------

    fn toggle_folders(&mut self) {
        let Some(listing) = &self.listing else { return };
        let is_open = !self.rows.iter().any(|r| r.folder && r.open);
        for n in listing.tree.nodes.iter().filter(|n| n.children.is_some() && (!is_open || self.all || n.changed)) {
            self.folders.insert(n.path.to_string(), is_open);
        }
        self.stale = true;
    }

    /// The folder of the open file, if all that changed in it is read.
    pub(crate) fn is_folder_read(&self) -> bool {
        if let Some(part) = self.open.as_ref().and_then(|o| o.part) {
            return self.is_block_read(part);
        }
        let (Some(l), Some(o)) = (&self.listing, &self.open) else { return false };
        let folder = l.tree.find(&o.path).and_then(|n| l.tree.folders_of(n).next());
        folder.is_some_and(|f| l.changes_in(f).all(|c| self.read.contains_key(&*c.path)))
    }

    fn rebuild_rows(&mut self) {
        let Some(listing) = &self.listing else {
            self.rows = Arc::default();
            return;
        };
        let tree: &Tree = &listing.tree;
        let open = self.open.as_ref().map(|o| &*o.path);
        let waiting = self.waiting();
        // Folders with something left to read.
        let left: HashSet<u32> = listing.changes.iter().filter(|c| !self.read.contains_key(&*c.path)).filter_map(|c| tree.find(&c.path)).flat_map(|n| tree.folders_of(n)).collect();
        let written: BTreeSet<&str> = self.saved.drafts.iter().filter(|d| self.is_begun(d)).map(|d| &*d.path).collect();
        let remarks = self.remarks_by_file();
        let mut found: HashMap<&str, u32> = HashMap::new();
        for ((path, _), n) in &remarks {
            *found.entry(path).or_default() += n;
        }
        let by_blocks = self.by_blocks();
        let shown = if by_blocks { Vec::new() } else { tree.rows(self.all, open, &self.folders, |n| self.is_hidden(&n.path)) };
        let rows = shown.into_iter().map(|r| {
            let n = &tree.nodes[r.node as usize];
            let change = n.change.and_then(|c| listing.changes.get(c as usize));
            let facts = change.and_then(|c| self.files.get(&c.path)?.facts).unwrap_or_default();
            TreeRow {
                path: n.path.clone(),
                name: n.name.clone(),
                depth: n.depth,
                folder: n.children.is_some(),
                open: r.open,
                changed: n.changed,
                status: change.map(|c| c.status),
                added: facts.added,
                removed: facts.removed,
                read: if n.children.is_some() { n.changed && !left.contains(&r.node) } else { self.read.contains_key(&*n.path) },
                again: self.again.contains(&*n.path),
                picked: open == Some(&*n.path),
                threads: waiting.get(&n.path).copied().unwrap_or(0) + found.get(&*n.path).copied().unwrap_or(0),
                written: written.contains(&*n.path),
                ..TreeRow::default()
            }
        });
        let blocks = if by_blocks { self.block_rows(&written, &waiting) } else { Vec::new() };
        let talk = self.has_talk().then(|| TreeRow {
            path: TALK.into(),
            name: TALK.into(),
            changed: true,
            picked: self.talking,
            again: self.has_news(),
            threads: waiting.get(TALK).copied().unwrap_or(0),
            written: written.contains(TALK),
            ..TreeRow::default()
        });
        let rows: Vec<TreeRow> = self.guide_row().into_iter().chain(talk).chain(rows).chain(blocks).collect();
        let states = Arc::new(self.block_states(&self.pairs()));
        (self.rows, self.blocks) = (Arc::new(rows), states);
    }

    /// Where the open file is among the changed ones, from 1; 0: it isn't.
    pub fn position(&self) -> u32 {
        let (Some(l), Some(o)) = (&self.listing, &self.open) else { return 0 };
        l.tree.find(&o.path).and_then(|n| l.tree.nodes[n as usize].change).map_or(0, |c| c + 1)
    }

    pub fn is_loading(&self) -> bool {
        self.listing_now || self.loading > 0
    }

    pub fn proposed(&self) -> Option<&Range> {
        self.asked.as_ref()
    }

    pub fn folder(&self) -> &str {
        &self.path
    }
}

fn is_seen(h: &Hunk, seen: Seen) -> bool {
    h.new.start <= seen.bottom && h.new.end.max(h.new.start + 1) > seen.top
}

/// Unfolds every block that hides `line`; says whether there was one.
fn uncover(closed: &mut BTreeSet<u32>, blocks: &[Block], line: u32) -> bool {
    let before = closed.len();
    closed.retain(|h| !blocks::beginning(blocks, *h).is_some_and(|b| b.hides(line)));
    closed.len() != before
}

/// The change that hunk `h` of an earlier text is in `doc`.
fn follow(h: &Hunk, map: &[u32], doc: &Doc) -> Option<u32> {
    if doc.kind != Kind::Text {
        return None;
    }
    let at = |line: u32| doc.hunks.iter().position(|x| x.new.start <= line && line < x.new.end.max(x.new.start + 1)).map(|i| i as u32);
    let moved = |l: u32| map.get(l as usize).copied().filter(|l| *l != GONE);
    (h.new.start..h.new.end.max(h.new.start + 1))
        .filter_map(moved)
        .find_map(at)
        // All its lines were written anew: what stands after the line above.
        .or_else(|| at(h.new.start.checked_sub(1).map_or(Some(0), |l| moved(l).map(|l| l + 1))?))
        .or_else(|| at(moved(h.new.end)?))
}
