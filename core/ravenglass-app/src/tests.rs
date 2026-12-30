//! Journeys through the core with a small shell in memory: a folder is two
//! maps of texts, git is a comparison of them.

use std::collections::BTreeMap;
use std::sync::Arc;

use crux_core::{Core, Request};
use ravenglass_text::{Doc, map_lines};

use crate::view::TreeRow;
use crate::*;

mod guided;

type Files = BTreeMap<&'static str, String>;

struct Shell {
    core: Core<Ravenglass>,
    branch: Option<&'static str>,
    has_main: bool,
    /// main's files, the last commit's, those on the disk.
    main: Files,
    head: Files,
    disk: Files,
    kept: BTreeMap<String, String>,
    watch: Option<Request<WatchOp>>,
    sleeping: Vec<Request<TimeOp>>,
    /// Answers to loads are held back while this is set.
    hold: bool,
    held: Vec<Request<GitOp>>,
    listed: Vec<Range>,
    /// Questions to GitLab, and a request that is being brought here.
    asked: Vec<Request<WebOp>>,
    placing: Vec<Request<GitOp>>,
    /// Lines that are looked for in a merge request.
    spotting: Vec<Request<GitOp>>,
    /// Questions about its threads, and about who approved it.
    pages: Vec<Request<WebOp>>,
    approvals: Vec<Request<WebOp>>,
    /// And about the request itself.
    abouts: Vec<Request<WebOp>>,
    /// Words and names that are looked for in the files.
    seeking: Vec<Request<GitOp>>,
}

fn files(list: &[(&'static str, &str)]) -> Files {
    list.iter().map(|(p, t)| (*p, t.to_string())).collect()
}

fn id(text: &str) -> String {
    format!("{:x}", ravenglass_text::content_hash(Some(text.as_bytes())))
}

impl Shell {
    fn new(main: &[(&'static str, &str)], disk: &[(&'static str, &str)]) -> Shell {
        Shell { core: Core::new(), branch: Some("fix"), has_main: true, main: files(main), head: files(main), disk: files(disk), kept: BTreeMap::new(), watch: None, sleeping: vec![], hold: false, held: vec![], listed: vec![], asked: vec![], placing: vec![], spotting: vec![], pages: vec![], approvals: vec![], abouts: vec![], seeking: vec![] }
    }

    fn opened(main: &[(&'static str, &str)], disk: &[(&'static str, &str)]) -> Shell {
        let mut s = Shell::new(main, disk);
        s.send(Event::Open { path: "/r".into(), range: None });
        s
    }

    fn reading(main: &[(&'static str, &str)], disk: &[(&'static str, &str)]) -> Shell {
        let mut s = Shell::opened(main, disk);
        s.send(Event::Begin);
        s
    }

    fn send(&mut self, event: Event) {
        let effects = self.core.process_event(event);
        self.run(effects);
    }

    fn run(&mut self, effects: Vec<Effect>) {
        for e in effects {
            match e {
                Effect::Render(_) => {}
                Effect::Git(r) if self.hold && matches!(r.operation, GitOp::Load { .. }) => self.held.push(r),
                Effect::Git(r) if matches!(r.operation, GitOp::Place { .. } | GitOp::Copy { .. }) => self.placing.push(r),
                Effect::Git(r) if matches!(r.operation, GitOp::Spot { .. }) => self.spotting.push(r),
                Effect::Git(r) if matches!(r.operation, GitOp::Find { .. } | GitOp::Define { .. }) => self.seeking.push(r),
                Effect::Git(r) => self.git(r),
                Effect::Web(r) if r.operation.path.contains("discussions?") => self.pages.push(r),
                Effect::Web(r) if r.operation.path.ends_with("approvals") => self.approvals.push(r),
                Effect::Web(r) if r.operation.path == "projects/shop%2Fweb/merge_requests/1" => self.abouts.push(r),
                Effect::Web(r) => self.asked.push(r),
                Effect::Watch(r) => self.watch = Some(r),
                Effect::Time(r) => self.sleeping.push(r),
                Effect::Store(mut r) => match r.operation.clone() {
                    StoreOp::Load { root } => {
                        let kept = self.kept.get(&root).cloned();
                        let more = self.core.resolve(&mut r, kept).unwrap();
                        self.run(more);
                    }
                    StoreOp::Save { root, text } => {
                        self.kept.insert(root, text);
                    }
                },
            }
        }
    }

    fn git(&mut self, mut r: Request<GitOp>) {
        let repo = Repo { root: "/r".into(), name: "r".into(), branch: self.branch.map(Into::into), head: Some("h1".into()) };
        let out = match r.operation.clone() {
            GitOp::Open { .. } => GitOutput::Opened(Ok(repo)),
            GitOp::Repo => GitOutput::Repo(repo),
            GitOp::List { range } => {
                self.listed.push(range.clone());
                GitOutput::Listed(match range.from {
                    Point::Fork if !self.has_main => Err(ListError::NoFork),
                    Point::Head => Ok(self.compare(&self.head, repo)),
                    Point::Rev(_) => Err(ListError::NoPoint(range.from)),
                    _ => Ok(self.compare(&self.main, repo)),
                })
            }
            GitOp::Load { file } => {
                let new = self.disk.get(&*file.path).map(|t| t.as_bytes());
                let doc = Arc::new(match &file.change {
                    None => Doc::plain(&file.path, new.unwrap_or_default()),
                    Some(c) => {
                        let old = c.old.as_ref().map(|b| match &b.source { Source::Object(id) => self.text(id), _ => unreachable!() });
                        Doc::changed(&file.path, &file.path, old.as_deref().map(str::as_bytes), new)
                    }
                });
                let map = file.before.map(|b| map_lines(&b.new.text, &doc.new.text));
                GitOutput::Loaded(Box::new(Loaded { doc, map }))
            }
            GitOp::Points => GitOutput::Points(Points { main: Some("main".into()), commits: vec![Commit { id: "h1".into(), subject: "one".into(), ..Commit::default() }], own: 1, ..Points::default() }),
            GitOp::Warm { .. } => GitOutput::Warmed,
            GitOp::Resolve { .. } => GitOutput::Resolved(None),
            GitOp::Remotes => GitOutput::Remotes(vec![Remote { name: "origin".into(), url: "git@g.test:shop/web.git".into() }]),
            // Here a line has the same number in every version.
            GitOp::Seats { spots, .. } => GitOutput::Seats(spots.iter().map(|s| Seat { old: s.new_line.is_none() && s.old_line.is_some(), line: s.new_line.or(s.old_line).map_or(0, |l| l - 1), moved: false }).collect()),
            GitOp::Place { .. } | GitOp::Copy { .. } | GitOp::Spot { .. } | GitOp::Find { .. } | GitOp::Define { .. } => unreachable!(),
        };
        let more = self.core.resolve(&mut r, out).unwrap();
        self.run(more);
    }

    fn text(&self, wanted: &str) -> String {
        self.main.values().chain(self.head.values()).find(|t| id(t) == wanted).unwrap().clone()
    }

    fn compare(&self, base: &Files, repo: Repo) -> Box<Listing> {
        let mut changes = vec![];
        let blob = |t: &String| Blob { mode: 0o100644, source: Source::Object(id(t)) };
        for path in base.keys().chain(self.disk.keys().filter(|p| !base.contains_key(*p))) {
            let (old, new) = (base.get(path), self.disk.get(path));
            if old == new {
                continue;
            }
            let status = match (old, new) { (None, _) => Status::Added, (_, None) => Status::Deleted, _ => Status::Modified };
            changes.push(Change { path: (*path).into(), old_path: None, status, old: old.map(blob), new: new.map(blob) });
        }
        let all: Vec<&str> = self.disk.keys().copied().collect();
        let (tree, changes) = Tree::build(&all, changes);
        Box::new(Listing { repo, main: Some("main".into()), base: None, commits: 1, changes: Arc::new(changes), tree: Arc::new(tree) })
    }

    /// The agent wrote a file (or removed it), and the watcher noticed.
    fn write(&mut self, path: &'static str, text: Option<&str>) {
        match text {
            Some(t) => self.disk.insert(path, t.into()),
            None => self.disk.remove(path),
        };
        let mut watch = self.watch.take().expect("a watch");
        let more = self.core.resolve(&mut watch, ()).unwrap();
        self.watch = Some(watch);
        self.run(more);
    }

    fn switch(&mut self, branch: &'static str, has_main: bool) {
        (self.branch, self.has_main) = (Some(branch), has_main);
        self.send(Event::Refresh);
    }

    fn wake(&mut self) {
        for mut r in std::mem::take(&mut self.sleeping) {
            let more = self.core.resolve(&mut r, ()).unwrap();
            self.run(more);
        }
    }

    fn release(&mut self) {
        self.hold = false;
        for r in std::mem::take(&mut self.held) {
            self.git(r);
        }
    }

    /// GitLab answers the first question that has this in it.
    fn answer(&mut self, what: &str, status: u16, body: &str) {
        // A request that is chosen is asked about in the same words.
        let mut r = match self.asked.iter().position(|r| r.operation.path.contains(what)) {
            Some(i) => self.asked.remove(i),
            None => self.abouts.pop().filter(|r| r.operation.path.contains(what)).unwrap_or_else(|| panic!("nobody asked {what}")),
        };
        let more = self.core.resolve(&mut r, WebAnswer { status, body: body.into(), never_left: status == 0 && body == "no way", ..WebAnswer::default() }).unwrap();
        self.run(more);
    }

    fn placed(&mut self, result: Result<Placed, PlaceError>) {
        let mut r = self.placing.remove(0);
        let more = self.core.resolve(&mut r, GitOutput::Placed(result)).unwrap();
        self.run(more);
    }

    /// The numbers of the requests in the list.
    fn requests(&self) -> Vec<u64> {
        self.view().palette.map(|p| p.rows.iter().map(|r| match r { view::PaletteRow::Request(r) => r.request.number, _ => 0 }).collect()).unwrap_or_default()
    }

    fn view(&self) -> ViewModel {
        self.core.view()
    }

    /// Files and folders, without the page of the request.
    fn rows(&self) -> Vec<String> {
        self.view().rows.iter().filter(|r| !r.path.is_empty()).map(|r: &TreeRow| format!("{}{}{}", if r.changed { "" } else { "~" }, r.path, if r.read { " +" } else if r.again { " ?" } else { "" })).collect()
    }

    /// The open file, its current change, and where the screen goes.
    fn at(&self) -> (String, Option<u32>, Target) {
        let v = self.view();
        let o = v.open.expect("an open file");
        (o.path.to_string(), o.current, v.reveal.target)
    }

    fn step(&mut self, forward: bool, top: u32, bottom: u32) {
        self.send(Event::Step { forward, seen: Seen { top, bottom, shift: 0.0 } });
    }
}

fn lines(range: std::ops::Range<u32>) -> String {
    range.map(|i| format!("line {i}\n")).collect()
}

/// 100 lines, with these written anew.
fn edited(changed: &[u32]) -> String {
    (0..100).map(|i| if changed.contains(&i) { format!("other {i}\n") } else { format!("line {i}\n") }).collect()
}

#[test]
fn a_branch_is_proposed_whole_and_read_at_once() {
    let mut s = Shell::opened(&[("a.rs", "1\n"), ("b.rs", "1\n"), ("c.rs", "1\n")], &[("a.rs", "2\n"), ("b.rs", "1\n"), ("c.rs", "2\n")]);
    let v = s.view();
    assert_eq!((v.phase, v.range), (Phase::Proposal, Some(Range::new(Point::Fork, Point::Now))));
    assert_eq!((v.changed, v.added, v.removed, v.every), (2, 2, 2, 3));
    assert_eq!(s.rows(), ["a.rs", "c.rs"]);
    s.send(Event::Begin);
    assert_eq!(s.at(), ("a.rs".into(), Some(0), Target::Change(0)));
    assert_eq!(s.view().phase, Phase::Review);
}

#[test]
fn without_a_fork_what_is_not_committed_is_proposed() {
    let mut s = Shell::new(&[("a.rs", "1\n")], &[("a.rs", "2\n")]);
    s.has_main = false;
    s.send(Event::Open { path: "/r".into(), range: None });
    assert_eq!(s.view().range, Some(Range::new(Point::Head, Point::Now)));
}

#[test]
fn an_empty_branch_proposes_the_last_commit_and_else_says_so() {
    let mut s = Shell::new(&[("a.rs", "1\n")], &[("a.rs", "1\n")]);
    s.send(Event::Open { path: "/r".into(), range: None });
    assert_eq!(s.listed.len(), 3);
    let v = s.view();
    assert_eq!((v.changed, v.error, v.range), (0, None, Some(Range::new(Point::Fork, Point::Now))));
}

#[test]
fn one_key_goes_through_the_whole_review() {
    let old = lines(0..100);
    let mut s = Shell::reading(&[("a.rs", &old), ("b.rs", &old), ("c.rs", "x\n")], &[("a.rs", &edited(&[10, 50])), ("b.rs", &edited(&[90])), ("c.rs", "x\n")]);
    assert_eq!(s.at(), ("a.rs".into(), Some(0), Target::Change(0)));
    s.step(true, 0, 30);
    assert_eq!(s.at(), ("a.rs".into(), Some(1), Target::Change(1)));
    s.step(true, 40, 70);
    assert_eq!(s.at(), ("b.rs".into(), Some(0), Target::Change(0)));
    s.step(true, 80, 99);
    assert_eq!(s.at().0, "b.rs");
    assert_eq!(s.view().toast.map(|t| t.1), Some(Toast::End { unread: 2 }));
    s.step(false, 80, 99);
    assert_eq!(s.at(), ("a.rs".into(), Some(1), Target::Change(1)));
}

#[test]
fn a_step_goes_on_from_what_is_seen() {
    let mut s = Shell::reading(&[("a.rs", &lines(0..100))], &[("a.rs", &edited(&[5, 40, 80]))]);
    // Scrolled by hand to where no change is seen.
    let doc = s.view().open.unwrap().doc.unwrap().id;
    s.send(Event::Scrolled { doc, seen: Seen { top: 50, bottom: 70, shift: 0.0 } });
    s.step(true, 50, 70);
    assert_eq!(s.at().1, Some(2));
    s.send(Event::Scrolled { doc, seen: Seen { top: 50, bottom: 70, shift: 0.0 } });
    s.step(false, 50, 70);
    assert_eq!(s.at().1, Some(1));
    // To where change 0 is seen: it becomes the current one.
    s.send(Event::Scrolled { doc, seen: Seen { top: 0, bottom: 20, shift: 3.0 } });
    assert_eq!(s.at().1, Some(0));
}

#[test]
fn a_read_file_that_changes_has_to_be_read_again() {
    let mut s = Shell::reading(&[("a.rs", "1\n"), ("b.rs", "1\n")], &[("a.rs", "2\n"), ("b.rs", "2\n")]);
    s.send(Event::ShowRead(true));
    s.send(Event::ReadAndNext);
    assert_eq!((s.rows(), s.at().0), (vec!["a.rs +".into(), "b.rs".to_string()], "b.rs".into()));
    s.write("b.rs", Some("3\n"));
    assert_eq!(s.rows(), ["a.rs +", "b.rs"]);
    s.write("a.rs", Some("3\n"));
    assert_eq!(s.rows(), ["a.rs ?", "b.rs"]);
    // Even if it becomes what was read: that isn't known to the reader.
    s.write("a.rs", Some("2\n"));
    assert_eq!(s.rows(), ["a.rs ?", "b.rs"]);
    s.send(Event::ReadAndNext);
    assert_eq!(s.at().0, "a.rs");
    s.send(Event::ReadAndNext);
    assert_eq!(s.view().toast.map(|t| t.1), Some(Toast::AllRead));
    assert_eq!(s.view().read, 2);
}

#[test]
fn what_was_read_leaves_the_list() {
    let (main, disk) = ([("a/x.rs", "1\n"), ("b.rs", "1\n"), ("c.rs", "1\n")], [("a/x.rs", "2\n"), ("b.rs", "2\n"), ("c.rs", "2\n")]);
    let mut s = Shell::reading(&main, &disk);
    assert_eq!((s.rows(), s.at().0), (vec!["a".to_string(), "a/x.rs".into(), "b.rs".into(), "c.rs".into()], "a/x.rs".into()));
    // At once, with its folder, though it is still open; and back.
    s.send(Event::SetRead { path: "a/x.rs".into(), part: None, read: true });
    assert_eq!((s.rows(), s.at().0, s.view().read, s.view().changed), (vec!["b.rs".to_string(), "c.rs".into()], "a/x.rs".into(), 1, 3));
    s.send(Event::SetRead { path: "a/x.rs".into(), part: None, read: false });
    assert_eq!(s.rows(), ["a", "a/x.rs", "b.rs", "c.rs"]);
    s.send(Event::ReadAndNext);
    assert_eq!((s.rows(), s.at().0), (vec!["b.rs".to_string(), "c.rs".into()], "b.rs".into()));
    // Steps go through what is in the list; the way back is as it was.
    s.send(Event::StepFile { forward: false });
    assert_eq!(s.at().0, "b.rs");
    s.send(Event::ShowRead(true));
    assert_eq!(s.rows(), ["a +", "a/x.rs +", "b.rs", "c.rs"]);
    s.send(Event::StepFile { forward: false });
    assert_eq!(s.at().0, "a/x.rs");
    s.send(Event::StepFile { forward: true });
    s.send(Event::ShowRead(false));
    s.send(Event::Back);
    assert_eq!((s.at().0, s.rows()), ("a/x.rs".into(), vec!["b.rs".to_string(), "c.rs".into()]));
    // The agent changed it: it is there again.
    s.write("a/x.rs", Some("3\n"));
    assert_eq!(s.rows(), ["a", "a/x.rs ?", "b.rs", "c.rs"]);
    for _ in 0..3 {
        s.send(Event::ReadAndNext);
    }
    assert_eq!((s.rows().len(), s.view().read, s.view().toast.map(|t| t.1)), (0, 3, Some(Toast::AllRead)));
    // What is shown is kept with the review.
    s.send(Event::ShowRead(true));
    s.send(Event::Quitting);
    let kept = s.kept.clone();
    let mut s = Shell::new(&main, &disk);
    s.kept = kept;
    s.send(Event::Open { path: "/r".into(), range: None });
    assert!(s.view().show_read);
}

#[test]
fn a_folder_is_read_at_once() {
    let main = [("a.rs", "1\n"), ("t/one.rs", "1\n"), ("t/u/still.rs", "1\n"), ("t/u/two.rs", "1\n"), ("tt.rs", "1\n")];
    let disk = [("a.rs", "2\n"), ("t/one.rs", "2\n"), ("t/u/still.rs", "1\n"), ("t/u/two.rs", "2\n"), ("tt.rs", "2\n")];
    let mut s = Shell::reading(&main, &disk);
    let toast = |s: &Shell| s.view().toast.map(|t| t.1);
    assert_eq!(s.rows(), ["t", "t/u", "t/u/two.rs", "t/one.rs", "a.rs", "tt.rs"]);
    s.send(Event::SetRead { path: "t/one.rs".into(), part: None, read: true });
    // All below it, and only that; what was read already isn't counted.
    s.send(Event::SetFolderRead { path: "t".into(), read: true });
    assert_eq!((s.rows(), s.view().read, toast(&s)), (vec!["a.rs".to_string(), "tt.rs".into()], 3 - 1, Some(Toast::Read { files: 1 })));
    s.send(Event::ShowRead(true));
    assert_eq!(s.rows(), ["t +", "t/u +", "t/u/two.rs +", "t/one.rs +", "a.rs", "tt.rs"]);
    s.send(Event::Select("t/one.rs".into()));
    assert!(s.view().open.unwrap().folder_read);
    s.send(Event::SetFolderRead { path: "t/u".into(), read: false });
    assert_eq!((s.rows(), toast(&s)), (["t", "t/u", "t/u/two.rs", "t/one.rs +", "a.rs", "tt.rs"].map(String::from).to_vec(), Some(Toast::NotRead { files: 1 })));
    s.send(Event::SetFolderRead { path: "t".into(), read: true });
    // The agent writes in it: that file has to be read.
    s.write("t/u/two.rs", Some("3\n"));
    assert_eq!(s.rows(), ["t", "t/u", "t/u/two.rs ?", "t/one.rs +", "a.rs", "tt.rs"]);
    // There is nothing of the kind.
    s.send(Event::SetFolderRead { path: "a.rs".into(), read: true });
    assert_eq!(s.view().read, 1);
}

#[test]
fn a_folder_is_read_before_its_files_are_here() {
    let mut s = Shell::new(&[("a.rs", "1\n"), ("t/one.rs", "1\n"), ("t/two.rs", "1\n")], &[("a.rs", "2\n"), ("t/one.rs", "2\n"), ("t/two.rs", "2\n")]);
    s.hold = true;
    s.send(Event::Open { path: "/r".into(), range: None });
    s.send(Event::Begin);
    s.send(Event::SetFolderRead { path: "t".into(), read: true });
    assert_eq!((s.view().read, s.view().toast.map(|t| t.1)), (0, Some(Toast::Read { files: 2 })));
    // Twice is once.
    s.send(Event::SetFolderRead { path: "t".into(), read: true });
    assert_eq!(s.view().toast.map(|t| t.1), Some(Toast::Read { files: 2 }));
    s.release();
    assert_eq!((s.rows(), s.view().read), (vec!["a.rs".to_string()], 2));
}

#[test]
fn all_folders_close_and_open() {
    let main = [("a/b/x.rs", "1\n"), ("a/y.rs", "1\n"), ("c/still.rs", "1\n"), ("d/z.rs", "1\n")];
    let mut s = Shell::reading(&main, &[("a/b/x.rs", "2\n"), ("a/y.rs", "2\n"), ("c/still.rs", "1\n"), ("d/z.rs", "2\n")]);
    let all = ["a", "a/b", "a/b/x.rs", "a/y.rs", "d", "d/z.rs"];
    assert_eq!(s.rows(), all);
    s.send(Event::ToggleFolders);
    assert_eq!(s.rows(), ["a", "d"]);
    // Of those only the one with the next file opens.
    s.send(Event::StepFile { forward: true });
    assert_eq!((s.at().0, s.rows()), ("a/y.rs".into(), ["a", "a/b", "a/y.rs", "d"].map(String::from).to_vec()));
    s.send(Event::ToggleFolders);
    s.send(Event::ToggleFolders);
    assert_eq!(s.rows(), all);
    // With all files in the list, all of it.
    s.send(Event::ShowAll(true));
    assert_eq!(s.rows().iter().filter(|r| r.starts_with("~")).count(), 1);
    s.send(Event::ToggleFolders);
    s.send(Event::ToggleFolders);
    assert_eq!(s.rows(), ["a", "a/b", "a/b/x.rs", "a/y.rs", "~c", "~c/still.rs", "d", "d/z.rs"]);
}

#[test]
fn the_reader_keeps_the_place_while_the_agent_writes() {
    let mut s = Shell::reading(&[("a.rs", &lines(0..100)), ("b.rs", "1\n")], &[("a.rs", &edited(&[10, 50])), ("b.rs", "1\n")]);
    s.step(true, 0, 30);
    s.send(Event::ToggleOld(None));
    let reveal = s.view().reveal.serial;
    // Two lines on top, and another file joins the list.
    s.write("a.rs", Some(&format!("new\nnew\n{}", edited(&[10, 50]))));
    s.write("0.rs", Some("x\n"));
    let v = s.view();
    let o = v.open.unwrap();
    assert_eq!((o.current, o.old.iter().copied().collect::<Vec<_>>(), v.reveal.serial), (Some(2), vec![2], reveal));
    assert_eq!(s.rows(), ["0.rs", "a.rs"]);
    // Its change is taken back: the file stays open, without changes.
    s.write("a.rs", Some(&lines(0..100)));
    let v = s.view();
    let o = v.open.unwrap();
    assert_eq!((&*o.path, o.position, o.doc.unwrap().hunks.len(), v.reveal.serial), ("a.rs", 0, 0, reveal));
    assert_eq!(s.rows(), ["0.rs", "~a.rs"]);
    // It is gone for good: the closest changed file is opened.
    s.write("a.rs", None);
    s.main.remove("a.rs");
    s.write("b.rs", Some("2\n"));
    assert_eq!(s.at().0, "0.rs");
}

#[test]
fn all_files_are_shown_and_one_of_them_is_read() {
    let mut s = Shell::reading(&[("a.rs", "1\n"), ("d/x.rs", "1\n"), ("d/y.rs", "1\n"), ("z.rs", "1\n")], &[("a.rs", "1\n"), ("d/x.rs", "1\n"), ("d/y.rs", "1\n"), ("z.rs", "2\n")]);
    assert_eq!(s.rows(), ["z.rs"]);
    s.send(Event::ShowAll(true));
    assert_eq!(s.rows(), ["~d", "~a.rs", "z.rs"]);
    s.send(Event::ToggleFolder("d".into()));
    s.send(Event::Select("d/x.rs".into()));
    assert_eq!(s.at().0, "d/x.rs");
    s.send(Event::ShowAll(false));
    assert_eq!(s.rows(), ["~d", "~d/x.rs", "z.rs"]);
    s.send(Event::Back);
    assert_eq!((s.at().0, s.rows()), ("z.rs".into(), vec!["z.rs".to_string()]));
}

#[test]
fn a_file_is_opened_where_it_was_left() {
    let mut s = Shell::reading(&[("a.rs", &lines(0..100)), ("b.rs", "1\n")], &[("a.rs", &edited(&[10, 50])), ("b.rs", "2\n")]);
    let doc = s.view().open.unwrap().doc.unwrap().id;
    s.send(Event::Scrolled { doc, seen: Seen { top: 42, bottom: 70, shift: 7.5 } });
    s.send(Event::Select("b.rs".into()));
    s.send(Event::Select("a.rs".into()));
    assert_eq!(s.at(), ("a.rs".into(), Some(1), Target::Place { line: 42, shift: 7.5 }));
}

#[test]
fn the_same_review_goes_on_the_next_time() {
    let (main, disk) = ([("a.rs", "1\n"), ("b.rs", "1\n"), ("c.rs", "1\n")], [("a.rs", "2\n"), ("b.rs", "2\n"), ("c.rs", "2\n")]);
    let mut s = Shell::reading(&main, &disk);
    s.send(Event::ShowRead(true));
    s.send(Event::ReadAndNext);
    s.send(Event::ReadAndNext);
    s.send(Event::SetFold(true));
    s.send(Event::Quitting);
    let kept = s.kept.clone();
    // Meanwhile the agent changed a file that was read.
    let mut s = Shell::new(&main, &[("a.rs", "3\n"), ("b.rs", "2\n"), ("c.rs", "2\n")]);
    s.kept = kept.clone();
    s.send(Event::Open { path: "/r".into(), range: None });
    let v = s.view();
    assert_eq!((v.phase, v.fold, s.at().0), (Phase::Review, true, "c.rs".into()));
    assert_eq!(s.rows(), ["a.rs ?", "b.rs +", "c.rs"]);
    // Another branch in the same folder is another review.
    let mut s = Shell::new(&main, &disk);
    s.kept = kept;
    s.branch = Some("other");
    s.send(Event::Open { path: "/r".into(), range: None });
    assert_eq!((s.view().phase, s.view().read), (Phase::Proposal, 0));
}

#[test]
fn the_review_is_of_the_branch_that_is_checked_out() {
    let mut s = Shell::reading(&[("a.rs", "1\n"), ("b.rs", "1\n")], &[("a.rs", "2\n"), ("b.rs", "2\n")]);
    s.send(Event::ShowRead(true));
    s.send(Event::ReadAndNext);
    let disk = s.disk.clone();
    // On main there is nothing since main: what isn't committed is proposed.
    (s.head, s.disk) = (s.main.clone(), files(&[("a.rs", "1\n"), ("b.rs", "3\n")]));
    s.switch("main", false);
    let v = s.view();
    assert_eq!((v.phase, v.range.map(|r| r.from), s.rows()), (Phase::Proposal, Some(Point::Head), vec!["b.rs".to_string()]));
    // Back again: the review goes on, with its marks and at its place.
    s.disk = disk;
    s.switch("fix", true);
    assert_eq!((s.view().phase, s.at().0, s.rows()), (Phase::Review, "b.rs".into(), vec!["a.rs +".to_string(), "b.rs".into()]));
}

#[test]
fn a_renamed_branch_keeps_its_review() {
    let mut s = Shell::reading(&[("a.rs", "1\n"), ("b.rs", "1\n")], &[("a.rs", "2\n"), ("b.rs", "2\n")]);
    s.send(Event::ShowRead(true));
    s.send(Event::ReadAndNext);
    let before = s.view().reveal.serial;
    s.switch("better-name", true);
    let v = s.view();
    assert_eq!((v.phase, v.reveal.serial, s.at().0, s.rows()), (Phase::Review, before, "b.rs".into(), vec!["a.rs +".to_string(), "b.rs".into()]));
}

#[test]
fn each_range_has_its_own_marks() {
    let mut s = Shell::reading(&[("a.rs", "1\n"), ("b.rs", "1\n")], &[("a.rs", "2\n"), ("b.rs", "2\n")]);
    s.head = files(&[("a.rs", "1\n"), ("b.rs", "2\n")]);
    s.send(Event::ShowRead(true));
    s.send(Event::ReadAndNext);
    s.send(Event::Palette(PaletteInput::Points));
    let rows = s.view().palette.unwrap().rows;
    let nth = |rows: &[PaletteRow], kind| rows.iter().position(|r| matches!(r, PaletteRow::Point(p) if p.kind == kind)).unwrap() as u32;
    s.send(Event::Palette(PaletteInput::Choose(nth(&rows, PointKind::Head))));
    let p = s.view().palette.unwrap();
    assert_eq!(p.from.unwrap().point, Point::Head);
    s.send(Event::Palette(PaletteInput::Choose(nth(&p.rows, PointKind::Now))));
    assert!(s.view().palette.is_none());
    assert_eq!((s.view().range, s.rows()), (Some(Range::new(Point::Head, Point::Now)), vec!["a.rs".to_string()]));
    s.send(Event::SetRange(Range::new(Point::Fork, Point::Now)));
    assert_eq!((s.rows(), s.at().0), (vec!["a.rs +".to_string(), "b.rs".into()], "b.rs".into()));
}

#[test]
fn a_late_answer_does_not_replace_a_newer_one() {
    let mut s = Shell::reading(&[("a.rs", "1\n")], &[("a.rs", "2\n")]);
    s.hold = true;
    s.write("a.rs", Some("3\n"));
    let late = std::mem::take(&mut s.held);
    s.write("a.rs", Some("4\n"));
    s.release();
    // The first load is answered last, with what it read then.
    s.disk.insert("a.rs", "3\n".into());
    for r in late {
        s.git(r);
    }
    assert_eq!(s.view().open.unwrap().doc.unwrap().new.text.line(0), "4");
}

#[test]
fn to_read_ahead_changes_nothing() {
    let mut s = Shell::reading(&[("a.rs", "1\n")], &[("a.rs", "2\n")]);
    let (lists, before) = (s.listed.len(), format!("{:?}", s.view()));
    s.send(Event::Warm);
    assert_eq!((s.listed.len(), format!("{:?}", s.view())), (lists, before));
}

#[test]
fn a_deleted_file_shows_what_it_was() {
    let mut s = Shell::reading(&[("a.rs", "1\n2\n")], &[("b.rs", "1\n")]);
    let o = s.view().open.unwrap();
    assert_eq!((o.status, o.old.len()), (Some(Status::Deleted), 1));
    s.send(Event::ToggleOld(None));
    assert_eq!(s.view().open.unwrap().old.len(), 1);
}

#[test]
fn files_are_found_by_a_few_letters() {
    let mut s = Shell::reading(&[("src/list.rs", "1\n"), ("src/other.rs", "1\n")], &[("src/list.rs", "1\n"), ("src/other.rs", "2\n")]);
    s.send(Event::Palette(PaletteInput::Files));
    s.send(Event::Palette(PaletteInput::Query("lst".into())));
    assert_eq!(*s.view().palette.unwrap().rows, [PaletteRow::File { path: "src/list.rs".into(), changed: false }]);
    s.send(Event::Palette(PaletteInput::Choose(0)));
    assert_eq!((s.at().0, s.view().palette.is_none()), ("src/list.rs".into(), true));
}

#[test]
fn it_is_written_down_once_in_a_while() {
    let mut s = Shell::reading(&[("a.rs", "1\n")], &[("a.rs", "2\n")]);
    assert!(s.kept.is_empty());
    s.send(Event::SetFold(true));
    assert_eq!(s.sleeping.len(), 1);
    s.wake();
    assert!(s.kept["/r"].contains("\"fold\":true"));
}

#[test]
fn a_file_remembers_that_its_lines_are_whole() {
    let (main, disk) = ([("a.md", "1\n"), ("b.rs", "1\n")], [("a.md", "2\n"), ("b.rs", "2\n")]);
    let mut s = Shell::reading(&main, &disk);
    let wraps = |s: &Shell| s.view().open.unwrap().wraps;
    assert!(wraps(&s));
    s.send(Event::SetWrap(false));
    assert!(!wraps(&s));
    // Only this one.
    s.send(Event::StepFile { forward: true });
    assert!(wraps(&s));
    s.send(Event::StepFile { forward: false });
    assert!(!wraps(&s));
    s.send(Event::Quitting);
    let kept = s.kept.clone();
    let mut s = Shell::new(&main, &disk);
    s.kept = kept;
    s.send(Event::Open { path: "/r".into(), range: None });
    assert!(!wraps(&s));
    s.send(Event::SetWrap(true));
    assert!(wraps(&s));
}

#[test]
fn steps_faster_than_the_screen_go_one_by_one() {
    let mut s = Shell::reading(&[("a.rs", &lines(0..100))], &[("a.rs", &edited(&[5, 40, 60, 80]))]);
    // The screen still shows the first lines at every press.
    for i in 1..4 {
        s.step(true, 0, 20);
        assert_eq!(s.at().1, Some(i));
    }
}

/// Four functions of five lines in a class, with these lines written anew.
fn code(changed: &[u32]) -> String {
    let line = |i: u32| match i {
        0 => "class A {".to_string(),
        21 => "}".into(),
        _ => match (i - 1) % 5 {
            0 => format!("    fn f{i}() {{"),
            4 => "    }".into(),
            _ if changed.contains(&i) => format!("        new({i});"),
            _ => format!("        old({i});"),
        },
    };
    (0..22).map(|i| line(i) + "\n").collect()
}

fn closed(s: &Shell) -> Vec<u32> {
    s.view().open.unwrap().closed.into_iter().collect()
}

#[test]
fn a_block_is_folded_and_a_step_unfolds_what_it_goes_to() {
    let mut s = Shell::reading(&[("a.rs", &code(&[]))], &[("a.rs", &code(&[2, 13]))]);
    let all = Seen { top: 0, bottom: 21, shift: 0.0 };
    // The one with the change that is read, and back.
    s.send(Event::ToggleBlock { line: None, seen: all });
    assert_eq!(closed(&s), [1]);
    s.send(Event::ToggleBlock { line: None, seen: all });
    assert!(closed(&s).is_empty());
    // Only the names are left; the next change is never passed by.
    s.send(Event::ToggleBlocks);
    assert_eq!(closed(&s), [1, 6, 11, 16]);
    s.step(true, 0, 21);
    assert_eq!((s.at().1, closed(&s)), (Some(1), vec![1, 6, 16]));
    // Old code is asked for in a folded place: the place opens.
    s.send(Event::ToggleOld(Some(0)));
    assert_eq!((closed(&s), s.view().open.unwrap().old.len()), (vec![6, 16], 1));
    s.send(Event::ShowLine(8));
    s.send(Event::ToggleBlocks);
    assert!(closed(&s).is_empty());
    // A new file begins with what is in no block.
    s.write("a.rs", Some(&format!("// a\n\n{}", code(&[2]))));
    s.main.insert("a.rs", String::new());
    s.send(Event::Refresh);
    s.send(Event::ToggleBlock { line: None, seen: Seen { top: 0, bottom: 23, shift: 0.0 } });
    assert_eq!(closed(&s), [2]);
    s.send(Event::ToggleBlocks);
    // What begins no block can't be folded.
    s.send(Event::ToggleBlock { line: Some(4), seen: all });
    assert!(closed(&s).is_empty());
}

#[test]
fn folded_blocks_stay_with_their_lines() {
    let main = [("a.rs", &*code(&[])), ("b.rs", "1\n")];
    let mut s = Shell::reading(&main, &[("a.rs", &code(&[2])), ("b.rs", "2\n")]);
    let seen = Seen { top: 0, bottom: 21, shift: 0.0 };
    s.send(Event::ToggleBlock { line: Some(6), seen });
    // The agent writes above it.
    s.write("a.rs", Some(&format!("// a\n// b\n{}", code(&[2]))));
    assert_eq!(closed(&s), [8]);
    s.send(Event::Select("b.rs".into()));
    assert!(closed(&s).is_empty());
    s.send(Event::Select("a.rs".into()));
    assert_eq!(closed(&s), [8]);
    s.send(Event::Quitting);
    let (kept, disk) = (s.kept.clone(), s.disk.clone());
    let mut s = Shell::new(&main, &[]);
    (s.kept, s.disk) = (kept, disk);
    s.send(Event::Open { path: "/r".into(), range: None });
    assert_eq!(closed(&s), [8]);
}

fn request(n: u64) -> String {
    format!(r#"{{"iid":{n},"title":"t{n}","state":"opened","source_branch":"s","target_branch":"main","web_url":"https://g.test/shop/web/-/merge_requests/{n}","updated_at":"2026-12-0{n}T10:00:00Z"}}"#)
}

fn with_requests() -> Shell {
    let mut s = Shell::reading(&[("a.rs", "1\n")], &[("a.rs", "2\n")]);
    s.send(Event::Accounts(vec![Account { address: "https://g.test".into(), user: "ann".into() }]));
    s.send(Event::Palette(PaletteInput::Requests { folders: vec!["/other".into()] }));
    s
}

#[test]
fn requests_come_as_they_are_answered_and_stay_till_the_next_answers() {
    let mut s = with_requests();
    s.answer("projects/", 200, &format!("[{},{}]", request(1), request(2)));
    assert_eq!((s.requests(), s.view().asking), (vec![2, 1], true));
    s.answer("reviewer", 200, &format!("[{}]", request(1)));
    s.answer("assigned", 500, "");
    s.answer("created", 200, "[]");
    assert_eq!((s.requests(), s.view().asking), (vec![1, 2], false));
    assert!(matches!(s.view().trouble, Some(HubTrouble::Unreachable { .. })));
    // Opened again: what was here is shown at once, and late answers to
    // what was asked before aren't taken for new ones.
    s.send(Event::Palette(PaletteInput::Requests { folders: vec![] }));
    assert_eq!((s.requests(), s.view().trouble), (vec![1, 2], None));
    s.send(Event::Palette(PaletteInput::Requests { folders: vec![] }));
    s.answer("reviewer", 401, "");
    assert_eq!(s.view().trouble, None);
    // One that isn't in the list is asked for by itself, one that is, isn't.
    s.asked.clear();
    s.send(Event::Palette(PaletteInput::Query("!7".into())));
    s.answer("merge_requests/7", 200, &request(7));
    assert_eq!(s.requests(), [7]);
    s.send(Event::Palette(PaletteInput::Query("!8".into())));
    s.answer("merge_requests/8", 404, "");
    assert_eq!((s.requests(), s.view().trouble), (vec![], Some(HubTrouble::NoRequest)));
    s.send(Event::Palette(PaletteInput::Query("t2".into())));
    assert_eq!((s.requests(), s.view().trouble, s.asked.len()), (vec![2], None, 0));
}

#[test]
fn a_request_nobody_waits_for_opens_nothing() {
    let mut s = with_requests();
    s.answer("projects/", 200, &format!("[{}]", request(1)));
    s.send(Event::Palette(PaletteInput::Choose(0)));
    s.answer("merge_requests/1", 200, &request(1));
    let GitOp::Place { folders, .. } = &s.placing[0].operation else { panic!() };
    assert_eq!(folders, &["/r", "/other"]);
    s.send(Event::Palette(PaletteInput::Close));
    let placed = |state| Ok(Placed { root: "/r.worktrees/mr-1".into(), branch: None, target: "refs/remotes/origin/main".into(), state });
    s.placed(placed(PlacedState::Made));
    assert_eq!((s.view().placed, s.view().getting), (None, None));
    // Now somebody does, and the review there begins where the two parted.
    s.send(Event::Palette(PaletteInput::Requests { folders: vec![] }));
    s.send(Event::Palette(PaletteInput::Choose(0)));
    s.answer("merge_requests/1", 200, &request(1));
    s.placed(placed(PlacedState::Same));
    assert_eq!(s.view().placed.map(|p| p.1).as_deref(), Some("/r.worktrees/mr-1"));
    let kept = saved::Saved::parse("/r.worktrees/mr-1", s.kept.get("/r.worktrees/mr-1").map(String::as_str));
    assert_eq!((kept.reviews.len(), kept.reviews[0].range.from.clone(), kept.request.map(|r| r.number)), (1, Point::Branch("refs/remotes/origin/main".into()), Some(1)));
}

#[test]
fn the_user_says_where_a_project_is_or_has_it_fetched() {
    let mut s = with_requests();
    s.answer("projects/", 200, &format!("[{}]", request(1)));
    s.send(Event::Palette(PaletteInput::Choose(0)));
    s.answer("merge_requests/1", 200, &request(1));
    s.placed(Err(PlaceError::NoCopy));
    assert!(matches!(s.view().trouble, Some(HubTrouble::NoCopy { why: None, .. })) && s.view().getting.is_none());
    // This folder isn't it; and there is none.
    s.send(Event::GetIn("/there".into()));
    s.answer("merge_requests/1", 200, &request(1));
    let GitOp::Place { folders, .. } = &s.placing[0].operation else { panic!() };
    assert_eq!(folders, &["/there"]);
    s.placed(Err(PlaceError::NoCopy));
    assert!(matches!(s.view().trouble, Some(HubTrouble::Another { folder, .. }) if folder == "/there"));
    s.send(Event::GetCopy);
    assert_eq!((s.view().trouble, s.view().getting.is_some(), s.view().copying), (None, true, true));
    s.answer("projects/shop%2Fweb", 200, r#"{"ssh_url_to_repo":"git@g.test:shop/web.git"}"#);
    let GitOp::Copy { ssh, .. } = &s.placing[0].operation else { panic!() };
    assert_eq!(ssh.as_deref(), Some("git@g.test:shop/web.git"));
    s.placed(Err(PlaceError::Failed("Permission denied".into())));
    assert!(matches!(s.view().trouble, Some(HubTrouble::NoCopy { why: Some(why), .. }) if why == "Permission denied") && !s.view().copying);
    // Once more. Without the project's own word the address that is known
    // will do.
    s.send(Event::GetCopy);
    s.answer("projects/shop%2Fweb", 403, "");
    assert!(matches!(s.placing[0].operation, GitOp::Copy { ssh: None, .. }));
}

#[test]
fn only_an_address_goes_to_git() {
    let read = |url: &str| crate::requests::read_ssh(format!(r#"{{"ssh_url_to_repo":"{url}"}}"#).as_bytes(), "shop/web").is_some();
    assert!(read("git@g.test:shop/web.git") && read("ssh://git@ssh.g.test:2222/shop/web.git") && read("git@g.test:Shop/Web.git"));
    for bad in ["", "/tmp/shop/web", "file:///shop/web.git", "ext::sh -c x shop/web", "--upload-pack=x:shop/web", "ssh://-oProxyCommand/shop/web", "git@-x:shop/web.git", "git@g.test:else/other.git"] {
        assert!(!read(bad), "{bad}");
    }
}

#[test]
fn a_choice_that_changes_nothing_on_the_screen_is_answered() {
    let mut s = Shell::reading(&[("a.rs", "1\n"), ("b.rs", "1\n")], &[("a.rs", "2\n"), ("b.rs", "1\n")]);
    let was = s.view().range;
    let said = |s: &Shell| s.view().toast.map(|t| t.1);
    s.send(Event::SetRange(Range::new(Point::Branch("refs/heads/main".into()), Point::Now)));
    assert_eq!((said(&s), s.view().changed), (Some(Toast::Same), 1));
    s.send(Event::SetRange(was.clone().unwrap()));
    // One that can't be compared: why, and the review is as it was.
    let gone = Point::Rev("gone".into());
    s.send(Event::SetRange(Range::new(gone.clone(), Point::Now)));
    assert_eq!((said(&s), s.view().refused, s.view().range, s.view().error), (Some(Toast::Refused), Some(ListError::NoPoint(gone.clone())), was, None));
    s.write("b.rs", Some("2\n"));
    assert_eq!((s.view().changed, s.view().phase), (2, Phase::Review));
    // Not agreed to yet: it still isn't.
    let mut s = Shell::new(&[("a.rs", "1\n")], &[("a.rs", "2\n")]);
    s.send(Event::Open { path: "/r".into(), range: None });
    s.send(Event::SetRange(Range::new(gone, Point::Now)));
    assert_eq!((s.view().phase, said(&s)), (Phase::Proposal, Some(Toast::Refused)));
}

/// Reading a merge request, signed in to its server.
fn in_request(main: &[(&'static str, &str)], disk: &[(&'static str, &str)]) -> Shell {
    let mut s = Shell::new(main, disk);
    let request = crate::Request { address: "https://g.test".into(), project: "shop/web".into(), number: 1, is_open: true, ..crate::Request::default() };
    let mut saved = saved::Saved { root: "/r".into(), request: Some(request), ..saved::Saved::default() };
    saved.put(saved::Review::new(Some("fix".into()), Range::new(Point::Fork, Point::Now)));
    s.kept.insert("/r".into(), serde_json::to_string(&saved).unwrap());
    s.send(Event::Accounts(vec![Account { address: "https://g.test".into(), user: "ann".into() }]));
    s.send(Event::Open { path: "/r".into(), range: None });
    s
}

const COMMIT: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn versions() -> String {
    format!(r#"[{{"id":5,"head_commit_sha":"{COMMIT}","base_commit_sha":"{COMMIT}","start_commit_sha":"{COMMIT}"}}]"#)
}

impl Shell {
    fn spotted(&mut self, result: Result<(Option<u32>, Option<u32>), SpotError>) {
        let mut r = self.spotting.remove(0);
        let GitOp::Spot { versions, at } = &r.operation else { panic!() };
        let (version, path) = (versions[0].clone(), at.path.to_string());
        let result = result.map(|(old_line, new_line)| Spot { version, old_path: path.clone(), new_path: path, old_line, new_line });
        let more = self.core.resolve(&mut r, GitOutput::Spot(result)).unwrap();
        self.run(more);
    }

    fn comment(&self) -> Option<CommentView> {
        self.view().open.and_then(|o| o.comment)
    }

    fn drafts(&self) -> Vec<(bool, u32)> {
        self.view().open.map(|o| o.drafts).unwrap_or_default()
    }

    /// What is on its way to GitLab.
    fn posted(&self) -> Vec<serde_json::Value> {
        self.asked.iter().filter_map(|r| serde_json::from_str(r.operation.body.as_ref()?).ok()).collect()
    }
}

#[test]
fn a_comment_goes_to_its_line_of_the_request() {
    let mut s = in_request(&[("a.rs", "1\n2\n3\n")], &[("a.rs", "1\ntwo\n3\n")]);
    assert!(s.view().open.unwrap().takes_comments);
    s.send(Event::Comment { old: false, line: 1 });
    let c = s.comment().unwrap();
    assert_eq!((c.old, c.line, &*c.user, &*c.text, c.is_sending), (false, 1, "ann", "", false));
    // Nothing to send: nothing is sent.
    s.send(Event::TypeComment(" \n".into()));
    s.send(Event::SendComment { turning: false });
    assert!(!s.comment().unwrap().is_sending);
    // Sent before it is known where it goes: it goes as soon as that is.
    s.send(Event::TypeComment("Why \"two\"?".into()));
    s.send(Event::SendComment { turning: false });
    s.send(Event::SendComment { turning: false });
    s.answer("merge_requests/1/versions", 200, &versions());
    assert!(s.comment().unwrap().is_sending && s.posted().is_empty());
    s.spotted(Ok((None, Some(2))));
    let sent = s.posted();
    assert_eq!((sent.len(), sent[0]["body"].as_str()), (1, Some("Why \"two\"?")));
    assert_eq!(sent[0]["position"], serde_json::json!({ "position_type": "text", "base_sha": COMMIT, "start_sha": COMMIT, "head_sha": COMMIT, "old_path": "a.rs", "new_path": "a.rs", "new_line": 2 }));
    // On its way it isn't changed, and not sent once more.
    s.send(Event::TypeComment("else".into()));
    s.send(Event::SendComment { turning: false });
    assert_eq!((s.posted().len(), &*s.comment().unwrap().text), (1, "Why \"two\"?"));
    s.answer("merge_requests/1/discussions", 201, "{}");
    assert_eq!((s.comment(), s.drafts(), s.view().toast.map(|t| t.1)), (None, vec![], Some(Toast::Commented)));
}

#[test]
fn what_was_typed_is_kept_till_it_is_sent() {
    let mut s = in_request(&[("a.rs", &lines(0..20)), ("b.rs", "1\n")], &[("a.rs", &edited(&[4, 9])), ("b.rs", "2\n")]);
    s.send(Event::Comment { old: false, line: 4 });
    s.send(Event::TypeComment("first".into()));
    // Another line: this box closes, and its line has a mark.
    s.send(Event::Comment { old: false, line: 9 });
    assert_eq!((s.drafts(), s.comment().unwrap().line, s.comment().unwrap().text), (vec![(false, 4)], 9, String::new()));
    s.send(Event::CloseComment);
    assert_eq!((s.drafts(), s.comment()), (vec![(false, 4)], None));
    // The agent writes above it: it goes along with its line.
    s.write("a.rs", Some(&format!("new\n{}", edited(&[4, 9]))));
    assert_eq!(s.drafts(), [(false, 5)]);
    // Another file, and back.
    s.send(Event::Select("b.rs".into()));
    assert_eq!((s.drafts(), s.comment()), (vec![], None));
    s.send(Event::Select("a.rs".into()));
    s.send(Event::Comment { old: false, line: 5 });
    assert_eq!(s.comment().unwrap().text, "first");
    s.wake();
    s.send(Event::Quitting);
    // The next time; the file has changed meanwhile.
    s.disk.insert("a.rs", format!("1\n2\nnew\n{}", edited(&[4, 9])));
    s.send(Event::Open { path: "/r".into(), range: None });
    assert_eq!((s.drafts(), s.comment()), (vec![(false, 7)], None));
    // Nothing is left of it when the text is deleted.
    s.send(Event::Comment { old: false, line: 7 });
    s.send(Event::TypeComment(String::new()));
    s.send(Event::CloseComment);
    s.send(Event::Comment { old: false, line: 7 });
    assert_eq!((s.drafts(), s.comment().unwrap().text), (vec![], String::new()));
}

#[test]
fn a_comment_on_a_line_that_was_taken_away_shows_it() {
    let mut s = in_request(&[("a.rs", "1\n2\n3\n")], &[("a.rs", "1\n3\n")]);
    s.send(Event::Comment { old: true, line: 1 });
    assert_eq!((s.view().open.unwrap().old.into_iter().collect::<Vec<_>>(), s.comment().map(|c| (c.old, c.line))), (vec![0], Some((true, 1))));
    s.answer("versions", 200, &versions());
    s.spotted(Ok((Some(2), None)));
    s.send(Event::TypeComment("It was needed".into()));
    s.send(Event::SendComment { turning: false });
    assert_eq!((&s.posted()[0]["position"]["old_line"], s.posted()[0]["position"].get("new_line")), (&serde_json::json!(2), None));
}

#[test]
fn a_comment_that_did_not_arrive_says_why() {
    let mut s = in_request(&[("a.rs", "1\n"), ("b.rs", "1\n")], &[("a.rs", "2\n"), ("b.rs", "2\n")]);
    let trouble = |s: &Shell| s.comment().and_then(|c| c.trouble);
    let address = || "https://g.test".to_string();
    s.send(Event::Comment { old: false, line: 0 });
    s.send(Event::TypeComment("no".into()));
    s.answer("versions", 200, &versions());
    s.spotted(Err(SpotError::NotThere));
    assert_eq!(trouble(&s), Some(CommentTrouble::NotThere));
    // Asked for again, it is looked for again.
    s.send(Event::SendComment { turning: false });
    s.answer("versions", 502, "");
    assert_eq!((trouble(&s), s.comment().unwrap().is_sending), (Some(CommentTrouble::Unreachable { address: address(), why: "HTTP 502".into() }), false));
    s.send(Event::SendComment { turning: false });
    s.answer("versions", 200, &versions());
    s.spotted(Ok((Some(1), Some(1))));
    // The token is only for reading; the text stays.
    s.answer("discussions", 403, r#"{"error":"insufficient_scope","error_description":"more is needed"}"#);
    assert_eq!((trouble(&s), &*s.comment().unwrap().text), (Some(CommentTrouble::ReadOnly { address: address() }), "no"));
    s.send(Event::SendComment { turning: false });
    s.answer("discussions", 400, r#"{"message":"400 Bad request - Note {:line_code=>[\"can't be blank\"]}"}"#);
    assert!(matches!(trouble(&s), Some(CommentTrouble::Refused(why)) if why.contains("line_code")));
    // A yes that isn't GitLab's own.
    s.send(Event::SendComment { turning: false });
    s.answer("discussions", 200, "<html>");
    assert_eq!(trouble(&s), Some(CommentTrouble::Refused("HTTP 200".into())));
    // There is no network: it hasn't gone anywhere.
    s.send(Event::SendComment { turning: false });
    s.answer("discussions", 0, "no way");
    assert!(matches!(trouble(&s), Some(CommentTrouble::Unreachable { .. })));
    // No answer: it may be there, and that is still so after a restart.
    s.send(Event::SendComment { turning: false });
    s.send(Event::Select("b.rs".into()));
    s.answer("discussions", 504, "");
    assert_eq!(s.view().toast.map(|t| t.1), Some(Toast::NotSent));
    s.send(Event::Quitting);
    s.send(Event::Open { path: "/r".into(), range: None });
    s.send(Event::Select("a.rs".into()));
    s.send(Event::Comment { old: false, line: 0 });
    assert!(matches!(trouble(&s), Some(CommentTrouble::Unsure { .. })));
    // Signed out.
    s.send(Event::Accounts(vec![]));
    s.asked.clear();
    s.send(Event::Comment { old: false, line: 0 });
    assert_eq!((trouble(&s), s.asked.len()), (Some(CommentTrouble::NoAccount { address: address() }), 0));
}

#[test]
fn only_a_merge_request_takes_comments() {
    let mut s = Shell::reading(&[("a.rs", "1\n")], &[("a.rs", "2\n")]);
    s.send(Event::Comment { old: false, line: 0 });
    assert_eq!((s.view().open.unwrap().takes_comments, s.comment()), (false, None));
    let mut s = in_request(&[("a.rs", "1\n"), ("same.rs", "1\n")], &[("a.rs", "2\n"), ("same.rs", "1\n")]);
    s.send(Event::ShowAll(true));
    s.send(Event::Select("same.rs".into()));
    s.send(Event::Comment { old: false, line: 0 });
    assert_eq!((s.view().open.unwrap().takes_comments, s.comment()), (false, None));
}

/// A thread as GitLab gives it; `line`: old and new.
fn thread(id: &str, path: &str, line: (Option<u32>, Option<u32>), resolved: bool, notes: &[(u64, &str, &str)]) -> String {
    let position = serde_json::json!({ "base_sha": COMMIT, "start_sha": COMMIT, "head_sha": COMMIT, "old_path": path, "new_path": path, "position_type": "text", "old_line": line.0, "new_line": line.1 });
    let note = |(n, user, text): &(u64, &str, &str)| serde_json::json!({ "id": n, "type": "DiffNote", "body": text, "author": { "name": user.to_uppercase(), "username": user }, "created_at": "2026-12-01T10:00:00.000Z", "system": false, "resolvable": true, "resolved": resolved, "position": position });
    serde_json::json!({ "id": id, "individual_note": false, "notes": notes.iter().map(note).collect::<Vec<_>>() }).to_string()
}

impl Shell {
    /// GitLab answers the last question about threads.
    fn threads(&mut self, status: u16, threads: &[String]) {
        let mut r = self.pages.pop().expect("nobody asked for threads");
        let more = self.core.resolve(&mut r, WebAnswer { status, body: format!("[{}]", threads.join(",")).into(), ..WebAnswer::default() }).unwrap();
        self.run(more);
    }

    /// Those of the open file: line, whether it is an old one, what was said.
    fn said(&self) -> Vec<(u32, bool, Vec<String>)> {
        self.view().open.map(|o| o.threads).unwrap_or_default().iter().map(|t| (t.line, t.old, t.notes.iter().map(|n| n.text.clone()).collect())).collect()
    }

    /// Threads by files, as the list shows them.
    fn counted(&self) -> Vec<(String, u32, bool)> {
        self.view().rows.iter().filter(|r| r.threads > 0 || r.written).map(|r| (r.path.to_string(), r.threads, r.written)).collect()
    }
}

#[test]
fn threads_of_the_request_are_at_their_lines() {
    let mut s = in_request(&[("a.rs", "1\n2\n3\n"), ("b.rs", "1\n")], &[("a.rs", "1\ntwo\n3\n"), ("b.rs", "2\n")]);
    let system = r#"{"id":"s","notes":[{"id":1,"body":"added 1 commit","system":true}]}"#.to_string();
    let general = r#"{"id":"g","individual_note":true,"notes":[{"id":2,"body":"Nice","author":{"name":"Bea","username":"bea"},"created_at":"x","system":false,"resolvable":false}]}"#.to_string();
    let picture = thread("p", "a.rs", (None, None), false, &[(3, "bea", "a picture")]);
    s.threads(200, &[system, general, picture, thread("t2", "a.rs", (Some(3), Some(3)), true, &[(6, "bea", "done?"), (7, "ann", "done")]), thread("t1", "a.rs", (None, Some(2)), false, &[(5, "bea", "Why?")]), thread("t3", "b.rs", (None, Some(1)), false, &[(8, "bea", "b")]), thread("t4", "c.rs", (None, Some(1)), false, &[(9, "bea", "not here")])]);
    assert_eq!(s.said(), [(1, false, vec!["Why?".to_string()]), (2, false, vec!["done?".into(), "done".into()])]);
    let o = s.view().open.unwrap();
    assert_eq!((o.threads[0].is_unfolded, o.threads[1].is_unfolded, &*o.threads[0].notes[0].author, o.threads[0].notes[0].time), (true, false, "BEA", 1_796_119_200));
    // The picture and the line that is nowhere here are on the page; what
    // nobody can resolve isn't counted.
    assert_eq!(s.counted(), [(TALK.to_string(), 2, false), ("a.rs".into(), 1, false), ("b.rs".into(), 1, false)]);
    // Folded and unfolded.
    s.send(Event::ToggleThread("t1".into()));
    s.send(Event::ToggleThread("t2".into()));
    assert_eq!(s.view().open.unwrap().threads.iter().map(|t| t.is_unfolded).collect::<Vec<_>>(), [false, true]);
    // The agent writes above them: they go along with their lines.
    s.hold = true;
    s.write("a.rs", Some("0\n1\ntwo\n3\n"));
    s.release();
    s.send(Event::Select("b.rs".into()));
    assert_eq!(s.said(), [(0, false, vec!["b".to_string()])]);
}

#[test]
fn what_was_sent_stays_at_its_line() {
    let mut s = in_request(&[("a.rs", "1\n2\n3\n")], &[("a.rs", "1\ntwo\n3\n")]);
    s.threads(200, &[]);
    s.send(Event::Comment { old: false, line: 1 });
    s.answer("versions", 200, &versions());
    s.spotted(Ok((None, Some(2))));
    s.send(Event::TypeComment("Why?".into()));
    assert_eq!(s.counted(), [("a.rs".to_string(), 0, true)]);
    s.send(Event::SendComment { turning: false });
    // The answer has the thread: it is there before anything else is asked.
    let mine = thread("t1", "a.rs", (None, Some(2)), false, &[(5, "ann", "Why?")]);
    s.answer("discussions", 201, &mine);
    assert_eq!((s.said(), s.comment(), s.view().toast), (vec![(1, false, vec!["Why?".to_string()])], None, None));
    assert_eq!(s.counted(), [("a.rs".to_string(), 1, false)]);
    // Asked for at once, and what was asked before that doesn't count.
    assert_eq!(s.pages.len(), 1);
    s.threads(200, &[thread("t1", "a.rs", (None, Some(2)), false, &[(5, "ann", "Why?"), (6, "bea", "Because")])]);
    assert_eq!(s.said()[0].2, ["Why?", "Because"]);
    // An answer to it: the box is under the thread, and it needs no line.
    s.send(Event::Reply("t1".into()));
    let c = s.comment().unwrap();
    assert_eq!((c.reply.as_deref(), c.line, s.asked.len(), s.drafts()), (Some("t1"), 1, 0, vec![]));
    s.send(Event::TypeComment("I see".into()));
    // Another comment on that very line is another one.
    s.send(Event::Comment { old: false, line: 1 });
    assert_eq!((s.comment().unwrap().text, s.view().open.unwrap().threads[0].has_draft), (String::new(), true));
    s.send(Event::Reply("t1".into()));
    s.asked.clear();
    s.send(Event::SendComment { turning: false });
    s.send(Event::SendComment { turning: false });
    assert_eq!((s.asked.len(), &*s.asked[0].operation.path, s.posted()), (1, "projects/shop%2Fweb/merge_requests/1/discussions/t1/notes", vec![serde_json::json!({ "body": "I see" })]));
    s.answer("notes", 201, r#"{"id":7,"body":"I see","author":{"name":"ANN","username":"ann"},"created_at":"2026-12-01T11:00:00Z"}"#);
    assert_eq!((s.said()[0].2.len(), s.comment(), s.drafts()), (3, None, vec![]));
    // The thread was deleted meanwhile.
    s.send(Event::Reply("t1".into()));
    s.send(Event::TypeComment("too late".into()));
    s.send(Event::SendComment { turning: false });
    s.answer("notes", 404, r#"{"message":"404 Discussion Not Found"}"#);
    assert_eq!(s.comment().unwrap().trouble, Some(CommentTrouble::NoThread));
    s.threads(200, &[]);
    assert_eq!((s.said(), &*s.comment().unwrap().text), (vec![], "too late"));
}

#[test]
fn threads_are_asked_for_again_and_again() {
    let one = |text: &str| thread("t1", "a.rs", (None, Some(1)), false, &[(5, "bea", text)]);
    let mut s = in_request(&[("a.rs", "1\n")], &[("a.rs", "2\n")]);
    // A page that is full is followed by another.
    let full: Vec<String> = (0..100).map(|n| thread(&format!("x{n}"), "other.rs", (None, Some(1)), false, &[(n, "bea", "x")])).collect();
    assert!(s.pages[0].operation.path.ends_with("merge_requests/1/discussions?per_page=100&page=1"));
    s.threads(200, &full);
    assert!(s.pages[0].operation.path.ends_with("&page=2") && s.said().is_empty());
    s.threads(200, &[one("first")]);
    assert_eq!(s.said()[0].2, ["first"]);
    // In a while, once more; nobody asks twice at a time.
    s.wake();
    s.send(Event::Refresh);
    assert_eq!(s.pages.len(), 1);
    s.threads(200, &[one("second")]);
    assert_eq!(s.said()[0].2, ["second"]);
    // Nobody looks: nothing is asked till somebody does.
    s.send(Event::Watched(false));
    s.wake();
    assert!(s.pages.is_empty());
    s.send(Event::Watched(true));
    s.threads(502, &[]);
    // What is known stays, and the trouble is said once.
    let v = s.view();
    assert_eq!((s.said()[0].2.clone(), v.toast.map(|t| t.1), v.missing.is_some()), (vec!["second".to_string()], Some(Toast::NoThreads), true));
    let said = s.view().toast;
    s.wake();
    s.threads(502, &[]);
    assert_eq!(s.view().toast, said);
    s.wake();
    s.threads(200, &[]);
    assert_eq!((s.said(), s.view().missing), (vec![], None));
    // A token that isn't good isn't tried over and over.
    s.wake();
    s.threads(401, &[]);
    s.wake();
    assert!(s.pages.is_empty() && matches!(s.view().missing, Some(CommentTrouble::Denied { .. })));
    s.send(Event::Refresh);
    s.threads(200, &[]);
    // Signed out: nobody is asked; and signed in again.
    s.send(Event::Accounts(vec![]));
    assert!(s.pages.is_empty() && matches!(s.view().missing, Some(CommentTrouble::NoAccount { .. })));
    s.send(Event::Accounts(vec![Account { address: "https://g.test".into(), user: "ann".into() }]));
    s.threads(200, &[one("back")]);
    assert_eq!(s.said()[0].2, ["back"]);
    // Another repository has no threads, and asks for none.
    let mut s = Shell::reading(&[("a.rs", "1\n")], &[("a.rs", "2\n")]);
    s.send(Event::Refresh);
    assert!(s.pages.is_empty());
}

#[test]
fn a_comment_without_an_answer_is_found_among_the_threads() {
    let mut s = in_request(&[("a.rs", "1\n2\n")], &[("a.rs", "1\ntwo\n")]);
    // The same words were said before.
    let before = thread("t0", "a.rs", (None, Some(2)), false, &[(5, "ann", "Why?")]);
    s.threads(200, std::slice::from_ref(&before));
    s.send(Event::Comment { old: false, line: 1 });
    s.answer("versions", 200, &versions());
    s.spotted(Ok((None, Some(2))));
    s.send(Event::TypeComment("Why?".into()));
    s.send(Event::SendComment { turning: false });
    s.answer("discussions", 504, "");
    assert!(matches!(s.comment().unwrap().trouble, Some(CommentTrouble::Unsure { .. })));
    // It isn't there, nor is what somebody else said.
    s.threads(200, &[before.clone(), thread("t1", "a.rs", (None, Some(2)), false, &[(6, "bea", "Why?")])]);
    assert_eq!(s.comment().unwrap().text, "Why?");
    s.wake();
    s.threads(200, &[before, thread("t2", "a.rs", (None, Some(2)), false, &[(7, "ann", "Why?")])]);
    assert_eq!((s.comment(), s.drafts(), s.said().len()), (None, vec![], 2));
}

#[test]
fn a_thread_on_a_line_that_was_taken_away_shows_it_once() {
    let mut s = in_request(&[("a.rs", "1\n2\n3\n")], &[("a.rs", "1\n3\n")]);
    let old = |s: &Shell| s.view().open.unwrap().old.into_iter().collect::<Vec<_>>();
    assert!(old(&s).is_empty());
    let there = [thread("t1", "a.rs", (Some(2), None), false, &[(5, "bea", "Why not?")])];
    s.threads(200, &there);
    assert_eq!((old(&s), s.said()), (vec![0], vec![(1, true, vec!["Why not?".to_string()])]));
    // The user hides it, and it stays so.
    s.send(Event::ToggleOld(Some(0)));
    s.wake();
    s.threads(200, &[thread("t1", "a.rs", (Some(2), None), false, &[(5, "bea", "Why not?"), (6, "bea", "?")])]);
    assert!(old(&s).is_empty());
}

#[test]
fn an_answer_brings_a_read_file_back() {
    let one = |notes: &[(u64, &str, &str)]| thread("t1", "a.rs", (None, Some(1)), false, notes);
    let mut s = in_request(&[("a.rs", "1\n"), ("b.rs", "1\n")], &[("a.rs", "2\n"), ("b.rs", "2\n")]);
    // It was read before anybody knew what is said there: that isn't news.
    s.send(Event::SetRead { path: "a.rs".into(), part: None, read: true });
    s.send(Event::ShowRead(true));
    s.threads(200, &[one(&[(5, "ann", "Why?")])]);
    assert_eq!(s.rows(), ["a.rs +", "b.rs"]);
    // The user's own word, from somewhere else, isn't either.
    s.wake();
    s.threads(200, &[one(&[(5, "ann", "Why?"), (6, "ann", "I mean it")])]);
    assert_eq!(s.rows(), ["a.rs +", "b.rs"]);
    s.wake();
    s.threads(200, &[one(&[(5, "ann", "Why?"), (6, "ann", "I mean it"), (7, "bea", "Because")])]);
    assert_eq!(s.rows(), ["a.rs ?", "b.rs"]);
    // Read, and answered while the program was closed.
    s.send(Event::SetRead { path: "a.rs".into(), part: None, read: true });
    s.send(Event::Quitting);
    s.pages.clear();
    s.send(Event::Open { path: "/r".into(), range: None });
    s.threads(200, &[one(&[(5, "ann", "Why?"), (6, "ann", "I mean it"), (7, "bea", "Because")])]);
    assert_eq!(s.rows(), ["a.rs +", "b.rs"]);
    s.wake();
    s.threads(200, &[one(&[(5, "ann", "Why?"), (7, "bea", "Because"), (8, "bea", "Is it clear?")])]);
    assert_eq!(s.rows(), ["a.rs ?", "b.rs"]);
}

#[test]
fn a_thread_is_about_a_line_a_file_or_the_request() {
    let wire = |position: &str| format!(r#"[{{"id":"t","notes":[{{"id":4,"body":"x","author":null,"system":false,"position":{position}}}]}}]"#);
    let of = |kind: &str, more: &str| wire(&format!(r#"{{"position_type":"{kind}","base_sha":"{COMMIT}","start_sha":"{COMMIT}","head_sha":"{COMMIT}","old_path":"a.rs","new_path":"b.rs"{more}}}"#));
    let read = |body: &str| requests::read_threads(body.as_bytes()).map(|(n, t)| (n, t.into_iter().map(|t| t.spot.map(|s| (s.old_path, s.new_path, s.old_line, s.new_line)).ok_or(t.file)).collect::<Vec<_>>()));
    let at = |old, new| Some((1, vec![Ok(("a.rs".to_string(), "b.rs".to_string(), old, new))]));
    assert_eq!(read(&of("text", r#","old_line":3,"new_line":null"#)), at(Some(3), None));
    assert_eq!(read(&of("file", "")), at(None, None));
    // A picture, a line that isn't there, and a name git could take for
    // something else: only the file is known.
    for other in [of("image", r#","x":1"#), of("text", ""), of("text", r#","new_line":1"#).replace(COMMIT, "--output=x")] {
        assert_eq!(read(&other), Some((1, vec![Err(Some("b.rs".to_string()))])));
    }
    assert_eq!(read(&wire("null")), Some((1, vec![Err(None)])));
    // GitLab's own words are none of ours.
    assert_eq!(read(&wire("null").replace("\"system\":false", "\"system\":true")), Some((1, vec![])));
    assert_eq!((read("<html>"), read("[]")), (None, Some((0, vec![]))));
}

impl Shell {
    /// GitLab says who approved the request.
    fn approved(&mut self, status: u16, mine: bool, can: bool, by: &[&str]) {
        let mut r = self.approvals.pop().expect("nobody asked who approved it");
        let more = self.core.resolve(&mut r, WebAnswer { status, body: approval(mine, can, by).into(), ..WebAnswer::default() }).unwrap();
        self.run(more);
    }

    /// The last thing that was sent: how, where, what.
    fn sent(&self) -> (&'static str, &str, serde_json::Value) {
        let op = &self.asked.last().expect("nothing was sent").operation;
        (op.method.name(), op.path.strip_prefix("projects/shop%2Fweb/merge_requests/1/").unwrap(), op.body.as_ref().map(|b| serde_json::from_str(b).unwrap()).unwrap_or_default())
    }
}

fn approval(mine: bool, can: bool, by: &[&str]) -> String {
    let by: Vec<_> = by.iter().map(|u| serde_json::json!({ "user": { "username": u, "name": u.to_uppercase() } })).collect();
    serde_json::json!({ "user_has_approved": mine, "user_can_approve": can, "approved": false, "approved_by": by }).to_string()
}

#[test]
fn a_thread_is_resolved_and_opened_again() {
    let mut s = in_request(&[("a.rs", "1\n2\n")], &[("a.rs", "1\ntwo\n")]);
    let t = |resolved| thread("t1", "a.rs", (None, Some(2)), resolved, &[(5, "bea", "Why?")]);
    s.threads(200, &[t(false)]);
    let state = |s: &Shell| s.view().open.unwrap().threads.iter().map(|t| (t.is_resolved, t.is_unfolded, t.is_turning)).collect::<Vec<_>>();
    let resolve = |resolved| Event::Resolve { thread: "t1".into(), resolved };
    // Pressed twice it is sent once.
    s.send(resolve(true));
    s.send(resolve(true));
    assert_eq!((s.asked.len(), s.sent()), (1, ("PUT", "discussions/t1", serde_json::json!({ "resolved": true }))));
    assert_eq!(state(&s), [(false, true, true)]);
    s.answer("discussions/t1", 200, &t(true));
    // Folded, and not waiting any more; how it is at GitLab is asked at once.
    assert_eq!((state(&s), s.counted(), s.pages.len()), (vec![(true, false, false)], vec![], 1));
    s.threads(200, &[t(true)]);
    // Unfolded to be read, then opened again: it stays unfolded.
    s.send(Event::ToggleThread("t1".into()));
    s.send(resolve(false));
    s.answer("discussions/t1", 200, &t(false));
    assert_eq!(state(&s), [(false, true, false)]);
    s.threads(200, &[t(false)]);
    // GitLab doesn't let the user, and doesn't answer: it is as it was.
    for (status, body, trouble) in [
        (403, r#"{"message":"403 Forbidden"}"#, CommentTrouble::NotAllowed),
        (403, r#"{"error":"insufficient_scope"}"#, CommentTrouble::ReadOnly { address: "https://g.test".into() }),
        (404, r#"{"message":"404 Not found"}"#, CommentTrouble::NoThread),
        (504, "", CommentTrouble::Unreachable { address: "https://g.test".into(), why: "HTTP 504".into() }),
        (200, "<html>", CommentTrouble::Refused("HTTP 200".into())),
    ] {
        s.send(resolve(true));
        s.answer("discussions/t1", status, body);
        assert_eq!((state(&s), s.view().toast.map(|t| t.1), s.view().undone), (vec![(false, true, false)], Some(Toast::NotDone), Some(trouble)));
        s.threads(200, &[t(false)]);
    }
    // Somebody else resolved it, though the reader had folded it.
    s.send(Event::ToggleThread("t1".into()));
    s.wake();
    s.threads(200, &[t(true)]);
    assert_eq!(state(&s), [(true, false, false)]);
}

#[test]
fn an_answer_may_resolve_its_thread() {
    let mut s = in_request(&[("a.rs", "1\n2\n")], &[("a.rs", "1\ntwo\n")]);
    let t = |resolved| thread("t1", "a.rs", (None, Some(2)), resolved, &[(5, "bea", "Why?")]);
    s.threads(200, &[t(false)]);
    s.send(Event::Reply("t1".into()));
    s.send(Event::TypeComment("Done".into()));
    s.send(Event::SendComment { turning: true });
    // The thread waits till the answer is there.
    assert_eq!((s.asked.len(), s.sent().0, s.sent().1), (1, "POST", "discussions/t1/notes"));
    s.answer("notes", 201, r#"{"id":7,"body":"Done","author":{"name":"ANN","username":"ann"},"created_at":"2026-12-01T11:00:00Z"}"#);
    assert_eq!(s.sent(), ("PUT", "discussions/t1", serde_json::json!({ "resolved": true })));
    s.answer("discussions/t1", 200, &t(true));
    assert_eq!((s.said()[0].2.len(), s.view().open.unwrap().threads[0].is_resolved), (2, true));
    // One that didn't arrive resolves nothing.
    s.send(Event::Reply("t1".into()));
    s.send(Event::TypeComment("Or not".into()));
    s.send(Event::SendComment { turning: true });
    s.answer("notes", 500, "");
    assert!(s.asked.is_empty() && s.view().open.unwrap().threads[0].is_resolved);
}

#[test]
fn a_comment_of_ones_own_is_changed_or_deleted() {
    let mut s = in_request(&[("a.rs", "1\n2\n")], &[("a.rs", "1\ntwo\n")]);
    let t = |text| thread("t1", "a.rs", (None, Some(2)), false, &[(5, "bea", "Why?"), (6, "ann", text)]);
    s.threads(200, &[t("Becuase")]);
    let edit = || Event::Edit { thread: "t1".into(), note: 6 };
    s.send(edit());
    let c = s.comment().unwrap();
    assert_eq!((&*c.text, c.edits, c.line), ("Becuase", Some(6), 1));
    // Nothing is written yet: closed, it is gone.
    assert_eq!((s.drafts(), s.counted()), (vec![], vec![("a.rs".to_string(), 1, false)]));
    s.send(Event::CloseComment);
    s.send(edit());
    s.send(Event::TypeComment("Because".into()));
    assert_eq!((s.counted(), s.view().open.unwrap().threads[0].has_draft), (vec![("a.rs".to_string(), 1, true)], false));
    // An answer in the same thread is another text.
    s.send(Event::Reply("t1".into()));
    assert_eq!(s.comment().unwrap().text, "");
    s.send(edit());
    assert_eq!(s.comment().unwrap().text, "Because");
    s.send(Event::SendComment { turning: false });
    assert_eq!(s.sent(), ("PUT", "discussions/t1/notes/6", serde_json::json!({ "body": "Because" })));
    // Without an answer it is kept, till it is found there.
    s.answer("notes", 504, "");
    assert!(matches!(s.comment().unwrap().trouble, Some(CommentTrouble::Unsure { .. })));
    s.threads(200, &[t("Becuase")]);
    assert!(s.comment().is_some());
    s.wake();
    s.threads(200, &[t("Because")]);
    assert_eq!((s.comment(), s.said()[0].2.clone()), (None, vec!["Why?".to_string(), "Because".into()]));
    // Deleted: the box goes with it. Somebody else may have done it before.
    s.send(edit());
    s.send(Event::DeleteComment);
    s.send(Event::DeleteComment);
    assert_eq!((s.asked.len(), s.sent().0, s.sent().1, s.comment().unwrap().is_sending), (1, "DELETE", "discussions/t1/notes/6", true));
    s.answer("notes", 404, "");
    assert_eq!((s.comment(), s.said()[0].2.clone()), (None, vec!["Why?".to_string()]));
    // The last one takes the thread along.
    s.threads(200, &[thread("t2", "a.rs", (None, Some(1)), false, &[(9, "ann", "Oh")])]);
    s.send(Event::Edit { thread: "t2".into(), note: 9 });
    s.send(Event::DeleteComment);
    s.answer("notes", 204, "");
    assert_eq!((s.said(), s.counted()), (vec![], vec![]));
}

#[test]
fn what_was_read_is_approved() {
    let mut s = in_request(&[("a.rs", "1\n")], &[("a.rs", "2\n")]);
    let who = |s: &Shell| s.view().approval.map(|a| (a.is_mine, a.can_approve, a.others));
    // Not before it is known that the user may.
    s.send(Event::Approve(true));
    assert_eq!((who(&s), s.asked.len()), (None, 0));
    s.threads(200, &[]);
    s.approved(200, false, true, &["bea"]);
    assert_eq!(who(&s), Some((false, true, vec!["BEA".to_string()])));
    s.send(Event::Approve(true));
    s.send(Event::Approve(true));
    // The commit that is here, not whatever is there by now.
    assert_eq!((s.asked.len(), s.sent(), s.view().is_approving), (1, ("POST", "approve", serde_json::json!({ "sha": "h1" })), true));
    s.answer("approve", 201, &approval(true, false, &["bea", "ann"]));
    assert_eq!((who(&s), s.view().toast.map(|t| t.1), s.view().is_approving), (Some((true, false, vec!["BEA".to_string()])), Some(Toast::Approved), false));
    s.send(Event::Approve(false));
    s.answer("unapprove", 201, &approval(false, true, &["bea"]));
    assert_eq!((who(&s).unwrap().0, s.view().toast.map(|t| t.1)), (false, Some(Toast::NotApproved)));
    // Somebody pushed meanwhile; or the user has to give their password.
    for (status, trouble) in [(409, CommentTrouble::Newer), (401, CommentTrouble::NotAllowed)] {
        s.send(Event::Approve(true));
        s.answer("approve", status, r#"{"message":"no"}"#);
        assert_eq!((who(&s).unwrap().0, s.view().undone), (false, Some(trouble)));
    }
    // A GitLab that doesn't have it.
    s.threads(200, &[]);
    s.approved(404, false, false, &[]);
    assert_eq!(who(&s), None);
}

/// A thread about the whole request; one that isn't `open` can't be resolved.
fn remark(id: &str, open: bool, notes: &[(u64, &str, &str)]) -> String {
    let note = |(n, user, text): &(u64, &str, &str)| serde_json::json!({ "id": n, "type": null, "body": text, "author": { "name": user.to_uppercase(), "username": user }, "created_at": "2026-12-01T10:00:00.000Z", "system": false, "resolvable": open, "resolved": false });
    serde_json::json!({ "id": id, "individual_note": !open, "notes": notes.iter().map(note).collect::<Vec<_>>() }).to_string()
}

impl Shell {
    /// GitLab says what the request is.
    fn described(&mut self, title: &str, text: Option<&str>) {
        let mut r = self.abouts.pop().expect("nobody asked what it is");
        let body = serde_json::json!({ "iid": 1, "title": title, "description": text, "author": { "name": "Bea", "username": "bea" }, "created_at": "2026-12-01T10:00:00.000Z", "source_branch": "cards", "target_branch": "main" }).to_string();
        let more = self.core.resolve(&mut r, WebAnswer { status: 200, body: body.into(), ..WebAnswer::default() }).unwrap();
        self.run(more);
    }

    fn talk(&self) -> TalkView {
        let v = self.view();
        assert!(v.open.is_none());
        v.talk.expect("the page isn't open")
    }

    /// What is written on the page.
    fn remarks(&self) -> Vec<Vec<String>> {
        self.talk().threads.iter().map(|t| t.notes.iter().map(|n| n.text.clone()).collect()).collect()
    }

    /// The first row: whether it is picked, has news, threads, a draft.
    fn talk_row(&self) -> (bool, bool, u32, bool) {
        let v = self.view();
        assert_eq!((&*v.rows[0].path, v.rows.iter().filter(|r| r.path.is_empty()).count()), (TALK, 1));
        (v.rows[0].picked, v.rows[0].again, v.rows[0].threads, v.rows[0].written)
    }
}

#[test]
fn the_page_of_the_request_is_before_the_files() {
    let (main, disk) = ([("a.rs", "one\n"), ("b.rs", "one\n")], [("a.rs", "two\n"), ("b.rs", "two\n")]);
    let mut s = in_request(&main, &disk);
    // A review begins with the code, as ever.
    assert_eq!((s.at().0.as_str(), s.talk_row()), ("a.rs", (false, false, 0, false)));
    s.send(Event::StepFile { forward: false });
    assert_eq!(s.talk_row(), (true, false, 0, false));
    // Till GitLab says more, its name is known.
    assert_eq!((s.talk().is_known, s.talk().threads.len()), (false, 0));
    s.threads(200, &[]);
    s.described("Gift cards", None);
    assert_eq!((s.talk().is_known, s.talk().about.title.as_str(), s.talk().about.text.as_str()), (true, "Gift cards", ""));
    assert_eq!(s.view().request.unwrap().title, "Gift cards");
    // There is nothing before it, and after it comes the first file.
    s.send(Event::StepFile { forward: false });
    s.step(false, 0, 0);
    assert!(s.view().talk.is_some());
    s.step(true, 0, 0);
    assert_eq!((s.at().0.as_str(), s.view().talk), ("a.rs", None));
    s.send(Event::Back);
    assert!(s.view().talk.is_some());
    s.send(Event::StepFile { forward: true });
    s.send(Event::StepFile { forward: true });
    assert_eq!(s.at().0, "b.rs");
    s.send(Event::Back);
    assert_eq!(s.at().0, "a.rs");
    // The agent writes: nobody is taken away from the page.
    s.send(Event::Select(TALK.into()));
    s.write("a.rs", Some("three\n"));
    assert!(s.view().talk.is_some());
    // It isn't read or unread: Return goes on to what is left to read.
    s.send(Event::ReadAndNext);
    assert_eq!((s.at().0.as_str(), s.view().read), ("a.rs", 0));
    s.send(Event::ReadAndNext);
    s.send(Event::ReadAndNext);
    assert_eq!((s.view().read, s.view().rows.len()), (2, 1));
    // It is there the next time, too.
    s.send(Event::Select(TALK.into()));
    s.send(Event::Quitting);
    s.send(Event::Open { path: "/r".into(), range: None });
    assert!(s.view().talk.is_some());
    // Nor is it among the files that are found by a name.
    s.send(Event::Palette(PaletteInput::Files));
    assert!(s.view().palette.unwrap().rows.iter().all(|r| !matches!(r, PaletteRow::File { path, .. } if path.is_empty())));
}

#[test]
fn a_folder_without_a_request_has_no_page() {
    let mut s = Shell::reading(&[("a.rs", "one\n")], &[("a.rs", "two\n")]);
    s.send(Event::Select(TALK.into()));
    s.send(Event::StepFile { forward: false });
    assert_eq!((s.at().0.as_str(), s.rows()), ("a.rs", vec!["a.rs".to_string()]));
}

#[test]
fn what_is_said_about_the_whole_request_is_on_its_page() {
    let mut s = in_request(&[("a.rs", "one\n")], &[("a.rs", "two\n")]);
    let line = thread("l", "a.rs", (None, Some(1)), false, &[(3, "bea", "here")]);
    let (first, second) = (remark("r", false, &[(1, "bea", "Ready")]), remark("q", true, &[(2, "bea", "Why now?")]));
    s.threads(200, &[second.clone(), line.clone(), first.clone()]);
    s.described("Gift cards", Some("They pay."));
    // One can be resolved, so one waits; there is something new to read.
    assert_eq!((s.talk_row(), s.said().len()), ((false, true, 1, false), 1));
    s.send(Event::Select(TALK.into()));
    assert_eq!((s.remarks(), s.talk().about.text.as_str()), (vec![vec!["Ready".to_string()], vec!["Why now?".into()]], "They pay."));
    assert_eq!(s.talk_row(), (true, false, 1, false));

    // What is typed is kept while the reader is elsewhere.
    s.send(Event::Comment { old: false, line: 0 });
    s.send(Event::TypeComment("Looks good".into()));
    s.send(Event::StepFile { forward: true });
    assert_eq!((s.talk_row(), s.drafts(), s.comment()), ((false, false, 1, true), vec![], None));
    s.send(Event::Select(TALK.into()));
    assert_eq!((s.talk().comment, s.talk().has_draft), (None, true));
    s.send(Event::Comment { old: false, line: 0 });
    assert_eq!(s.talk().comment.unwrap().text, "Looks good");
    // It needs no line, so it is on its way at once.
    s.send(Event::SendComment { turning: false });
    assert_eq!(s.sent(), ("POST", "discussions", serde_json::json!({ "body": "Looks good" })));
    let mine = remark("m", true, &[(9, "ann", "Looks good")]);
    s.answer("discussions", 201, &mine);
    assert_eq!((s.remarks().len(), s.talk().comment, s.view().toast), (3, None, None));
    assert_eq!(s.talk_row(), (true, false, 2, false));

    // An answer, which resolves its thread.
    s.send(Event::Reply("q".into()));
    s.send(Event::TypeComment("Because of Christmas".into()));
    s.send(Event::SendComment { turning: true });
    assert_eq!(s.sent().1, "discussions/q/notes");
    s.answer("q/notes", 201, r#"{"id":10,"body":"Because of Christmas","author":{"name":"ANN","username":"ann"}}"#);
    assert_eq!((s.remarks()[1].len(), s.sent()), (2, ("PUT", "discussions/q", serde_json::json!({ "resolved": true }))));
    // A comment of the user's own is changed there.
    s.send(Event::Edit { thread: "m".into(), note: 9 });
    assert_eq!(s.talk().comment.map(|c| (c.text, c.edits)), Some(("Looks good".into(), Some(9))));
    // A thread of a file isn't there to be answered.
    s.send(Event::CloseComment);
    s.send(Event::Reply("l".into()));
    assert_eq!(s.talk().comment, None);

    // While nobody can see the page, an answer there is news.
    s.send(Event::Watched(false));
    s.wake();
    s.send(Event::Refresh);
    let more = remark("r", false, &[(1, "bea", "Ready"), (11, "bea", "Ready again")]);
    s.threads(200, &[more, second, mine, line]);
    assert!(s.talk_row().1);
    s.send(Event::Watched(true));
    assert!(!s.talk_row().1);
}

#[test]
fn a_description_that_is_not_to_be_had_is_no_empty_one() {
    let mut s = in_request(&[("a.rs", "one\n")], &[("a.rs", "two\n")]);
    s.send(Event::Select(TALK.into()));
    s.threads(200, &[]);
    let mut r = s.abouts.pop().unwrap();
    let more = s.core.resolve(&mut r, WebAnswer { status: 502, ..WebAnswer::default() }).unwrap();
    s.run(more);
    assert!(!s.talk().is_known && matches!(s.talk().trouble, Some(CommentTrouble::Unreachable { .. })));
    s.send(Event::Refresh);
    s.threads(200, &[]);
    s.described("Gift cards", Some("They pay."));
    assert_eq!((s.talk().is_known, s.talk().trouble), (true, None));
    // Once it is known it stays, whatever comes after.
    s.send(Event::Refresh);
    s.threads(500, &[]);
    assert_eq!((s.talk().is_known, s.talk().about.text), (true, "They pay.".to_string()));
}

#[test]
fn a_remark_without_an_answer_is_found_on_the_page() {
    let mut s = in_request(&[("a.rs", "one\n")], &[("a.rs", "two\n")]);
    s.threads(200, &[]);
    s.send(Event::Select(TALK.into()));
    s.send(Event::Comment { old: false, line: 0 });
    s.send(Event::TypeComment("Looks good".into()));
    s.send(Event::SendComment { turning: false });
    s.answer("discussions", 504, "");
    assert!(matches!(s.talk().comment.unwrap().trouble, Some(CommentTrouble::Unsure { .. })));
    // The same words on a line are another comment.
    s.threads(200, &[thread("l", "a.rs", (None, Some(1)), false, &[(8, "ann", "Looks good")])]);
    assert!(s.talk().comment.is_some());
    s.send(Event::Refresh);
    s.threads(200, &[remark("m", true, &[(9, "ann", "Looks good")])]);
    assert_eq!((s.talk().comment, s.remarks()), (None, vec![vec!["Looks good".to_string()]]));
}

#[test]
fn a_thread_whose_file_is_not_here_is_on_the_page() {
    let mut s = in_request(&[("a.rs", "one\n"), ("b.bin", "a\0b")], &[("a.rs", "two\n"), ("b.bin", "a\0c")]);
    let picture = thread("p", "logo.png", (None, Some(1)), false, &[(5, "bea", "Too big")]).replace("\"text\"", "\"image\"");
    s.threads(200, &[thread("g", "gone.rs", (None, Some(4)), false, &[(4, "bea", "Why?")]), picture, thread("b", "b.bin", (None, Some(1)), false, &[(6, "bea", "What is it?")])]);
    s.send(Event::Select(TALK.into()));
    let about: Vec<_> = s.talk().threads.into_iter().map(|t| t.file.unwrap()).collect();
    assert_eq!((about, s.talk_row().2), (vec!["gone.rs".to_string(), "logo.png".into(), "b.bin".into()], 3));
    // The file is back: so is the thread.
    s.disk.insert("gone.rs", "1\n2\n3\n4\n".into());
    s.send(Event::Refresh);
    assert_eq!((s.talk().threads.len(), s.counted()), (2, vec![(TALK.to_string(), 2, false), ("gone.rs".to_string(), 1, false)]));
}

#[test]
fn what_was_read_of_a_request_is_put_together() {
    let range = Range::new(Point::Branch("main".into()), Point::Now);
    let review = |read: &[(&str, u64)], again: &[&str]| saved::Review {
        read: read.iter().map(|(p, h)| (p.to_string(), *h)).collect(),
        again: again.iter().map(|p| p.to_string()).collect(),
        ..saved::Review::new(None, range.clone())
    };
    let put = |own: Option<saved::Review>, last: Option<saved::Review>, is_same: bool| {
        let mut here = saved::Saved { reviews: own.into_iter().collect(), ..Default::default() };
        here.take_over(saved::Saved { reviews: last.into_iter().collect(), ..Default::default() }, Some("cards".into()), range.clone(), is_same);
        let r = here.find(Some("cards"), Some(&range)).unwrap().clone();
        (r.read.into_iter().collect::<Vec<_>>(), r.again)
    };
    let own = || Some(saved::Review { branch: Some("cards".into()), ..review(&[("a", 1), ("b", 1)], &[]) });
    let last = || Some(review(&[("a", 2), ("c", 2)], &["b", "d"]));
    let all = |a| vec![("a".to_string(), a), ("b".to_string(), 1), ("c".to_string(), 2)];
    // The folder has a newer version: the last that was read is likelier it.
    assert_eq!(put(own(), last(), false), (all(2), vec!["d".to_string()]));
    // It is as it was: so are its own marks.
    assert_eq!(put(own(), last(), true), (all(1), vec!["d".to_string()]));
    assert_eq!(put(own(), None, false).0.len(), 2);
    assert_eq!(put(None, None, false), (vec![], vec![]));
}

// ----- going to places ------------------------------------------------------------

impl Shell {
    /// Answers the oldest search: `path:line` from 1, `-` for old text, and
    /// what stands there. It says what was asked for.
    fn found(&mut self, places: &[&str]) -> String {
        let mut r = self.seeking.remove(0);
        let (asked, out) = match &r.operation {
            GitOp::Find { query, changed, .. } => (format!("{query}{}", if *changed { " in what changed" } else { "" }), GitOutput::Found(Found { hits: hits(places), more: false })),
            GitOp::Define { at, unit, uses, .. } => {
                let sought = if *uses { Sought::Uses } else { Sought::Definitions };
                (format!("{}:{}:{unit}", at.path, at.line + 1), GitOutput::Defined(Defined { name: "pay".into(), sought, found: Found { hits: hits(places), more: false }, sure: places.len() as u32 }))
            }
            _ => unreachable!(),
        };
        let more = self.core.resolve(&mut r, out).unwrap();
        self.run(more);
        asked
    }

    fn define(&mut self, line: u32) {
        self.send(Event::Define { old: false, line, unit: 1, uses: false });
    }

    fn scroll(&mut self, top: u32) {
        let doc = self.view().open.unwrap().doc.unwrap().id;
        self.send(Event::Scrolled { doc, seen: Seen { top, bottom: top + 20, shift: 0.0 } });
    }

    /// What the palette has: files, and lines as `path:line`.
    fn choices(&self) -> Vec<String> {
        let rows = self.view().palette.expect("a palette").rows;
        rows.iter().map(|r| match r { PaletteRow::File { path, .. } => path.to_string(), PaletteRow::Line { hit, .. } => format!("{}:{}", hit.path, hit.line + 1), _ => "?".into() }).collect()
    }
}

fn hits(places: &[&str]) -> Vec<Hit> {
    places.iter().map(|p| {
        let (place, text) = p.split_once(' ').unwrap_or((p, ""));
        let (path, line) = place.trim_start_matches('-').split_once(':').unwrap();
        Hit { path: path.into(), old: place.starts_with('-'), line: line.parse::<u32>().unwrap() - 1, start: 0, len: text.len() as u32, text: text.into(), marks: vec![] }
    }).collect()
}

fn line(old: bool, line: u32, len: u32) -> Target {
    Target::Line { old, line, start: 0, len, to: line }
}

#[test]
fn a_name_leads_to_an_unchanged_file_and_back_to_the_same_place() {
    let mut s = Shell::reading(&[("a.rs", &lines(0..100)), ("lib/b.rs", &lines(0..50))], &[("a.rs", &edited(&[10, 50])), ("lib/b.rs", &lines(0..50))]);
    s.scroll(42);
    s.define(50);
    assert_eq!(s.found(&["lib/b.rs:31 line 30"]), "a.rs:51:1");
    assert_eq!(s.at(), ("lib/b.rs".into(), None, line(false, 30, 7)));
    // It isn't a changed file, but it can be seen where it is.
    assert_eq!((s.rows(), s.view().open.unwrap().status), (vec!["~lib".to_string(), "~lib/b.rs".into(), "a.rs".into()], None));
    s.scroll(20);
    // On from there, in the same file.
    s.define(31);
    s.found(&["lib/b.rs:3 line 2"]);
    assert_eq!(s.at().2, line(false, 2, 6));
    s.scroll(0);
    let place = |line| Target::Place { line, shift: 0.0 };
    s.send(Event::Back);
    assert_eq!((s.at().0, s.at().2), ("lib/b.rs".into(), place(20)));
    s.scroll(20);
    s.send(Event::Back);
    assert_eq!(s.at(), ("a.rs".into(), Some(1), place(42)));
    s.scroll(42);
    assert!(!s.view().can_go_back && s.view().can_go_on);
    // And on again; a new way ends that.
    s.send(Event::Forward);
    assert_eq!((s.at().0, s.at().2), ("lib/b.rs".into(), place(20)));
    s.send(Event::Forward);
    assert_eq!(s.at().2, place(0));
    s.scroll(0);
    s.send(Event::Back);
    s.send(Event::Select("a.rs".into()));
    assert!(!s.view().can_go_on);
}

#[test]
fn several_definitions_are_to_choose_from() {
    let mut s = Shell::reading(&[("a.rs", "1\n"), ("b.rs", "pay\n"), ("c.rs", "pay\n")], &[("a.rs", "2\n"), ("b.rs", "pay\n"), ("c.rs", "pay\n")]);
    s.define(0);
    s.found(&["b.rs:1 pay", "c.rs:1 pay"]);
    let p = s.view().palette.unwrap();
    assert_eq!((p.kind, p.sought, s.view().sought), (PaletteKind::Places, Sought::Definitions, "pay".into()));
    assert_eq!((s.choices(), s.at().0), (vec!["b.rs:1".to_string(), "c.rs:1".into()], "a.rs".into()));
    s.send(Event::Palette(PaletteInput::Query("C.r".into())));
    assert_eq!(s.choices(), ["c.rs:1"]);
    s.send(Event::Palette(PaletteInput::Choose(0)));
    assert_eq!((s.at().0, s.view().palette.is_none()), ("c.rs".into(), true));
    // Nothing but the place it was asked from.
    s.send(Event::Define { old: false, line: 0, unit: 0, uses: true });
    s.found(&["c.rs:1 pay"]);
    assert_eq!((s.view().toast.map(|t| t.1), s.at().0), (Some(Toast::NotUsed), "c.rs".into()));
}

#[test]
fn nobody_is_taken_away_by_an_answer_that_is_late() {
    let mut s = Shell::reading(&[("a.rs", "1\n"), ("b.rs", "1\n"), ("c.rs", "pay\n")], &[("a.rs", "2\n"), ("b.rs", "2\n"), ("c.rs", "pay\n")]);
    s.define(0);
    s.send(Event::StepFile { forward: true });
    s.found(&["c.rs:1 pay"]);
    assert_eq!(s.at().0, "b.rs");
    // Of two questions the last one counts.
    s.define(0);
    s.define(0);
    s.found(&["c.rs:1 pay"]);
    assert_eq!(s.at().0, "b.rs");
    s.found(&["c.rs:1 pay"]);
    assert_eq!(s.at().0, "c.rs");
}

#[test]
fn what_hides_the_place_is_unfolded() {
    let code = |n: u32| format!("fn a() {{\n{}}}\n{}", (0..60).map(|i| format!("    step({i});\n")).collect::<String>(), if n == 0 { "end\n" } else { "other\n" });
    let mut s = Shell::reading(&[("a.rs", &code(0)), ("b.rs", "x\nold\nz\n")], &[("a.rs", &code(1)), ("b.rs", "x\nnew\nz\n")]);
    s.send(Event::SetFold(true));
    s.define(62);
    s.found(&["a.rs:21     step(19);"]);
    assert_eq!((s.at().2, s.view().open.unwrap().gaps), (line(false, 20, 13), [0].into()));
    // A line near a change is seen already.
    s.send(Event::SetFold(true));
    s.define(0);
    s.found(&["a.rs:61     step(59);"]);
    assert_eq!((s.at().2, s.view().open.unwrap().gaps), (line(false, 60, 13), [].into()));
    s.send(Event::SetFold(false));
    s.send(Event::ToggleBlock { line: Some(0), seen: Seen::default() });
    assert_eq!(s.view().open.unwrap().closed.len(), 1);
    s.define(0);
    s.found(&["a.rs:21     step(19);"]);
    assert_eq!(s.view().open.unwrap().closed.len(), 0);
    // An old line is shown with its change; one that is still there is itself.
    s.define(0);
    s.found(&["-b.rs:2 old"]);
    assert_eq!((s.at().2, s.view().open.unwrap().old), (line(true, 1, 3), [0].into()));
    s.define(0);
    s.found(&["-b.rs:3 z"]);
    assert_eq!(s.at().2, line(false, 2, 1));
}

#[test]
fn a_line_is_found_again_after_the_agent_wrote_over_it() {
    let mut s = Shell::reading(&[("a.rs", "1\n"), ("b.rs", "1\npay\n")], &[("a.rs", "2\n"), ("b.rs", "1\npay\n")]);
    s.define(0);
    s.write("b.rs", Some("1\n2\n3\n4\npay\n"));
    s.define(0);
    s.seeking.remove(0);
    s.found(&["b.rs:2 pay"]);
    assert_eq!(s.at().2, line(false, 4, 3));
}

#[test]
fn words_are_looked_for_if_no_file_is_called_so() {
    let mut s = Shell::reading(&[("till.rs", "1\n"), ("docs/bank.md", "1\n")], &[("till.rs", "2\n"), ("docs/bank.md", "1\n")]);
    s.send(Event::Palette(PaletteInput::Files));
    s.send(Event::Palette(PaletteInput::Query("till".into())));
    assert_eq!((s.choices(), s.seeking.len()), (vec!["till.rs".to_string()], 0));
    s.send(Event::Palette(PaletteInput::Query("till x".into())));
    assert!(s.choices().is_empty() && s.view().palette.unwrap().is_seeking);
    s.send(Event::Palette(PaletteInput::Query("till xy".into())));
    // The answer to what was typed before is no answer.
    s.found(&["till.rs:1 2"]);
    assert!(s.choices().is_empty());
    assert_eq!(s.found(&["docs/bank.md:1 1"]), "till xy");
    assert_eq!((s.choices(), s.view().palette.unwrap().is_seeking), (vec!["docs/bank.md:1".to_string()], false));
    // The same words, but only in what changed.
    s.send(Event::Palette(PaletteInput::Scope { changed: true }));
    assert_eq!(s.found(&["till.rs:1 2"]), "till xy in what changed");
    assert_eq!(s.choices(), ["till.rs:1"]);
    s.send(Event::Palette(PaletteInput::Scope { changed: false }));
    s.found(&["docs/bank.md:1 1"]);
    s.send(Event::Palette(PaletteInput::Choose(0)));
    assert_eq!(s.at(), ("docs/bank.md".into(), None, line(false, 0, 1)));
}

#[test]
fn only_what_changed_is_looked_through_if_the_reader_says_so_and_that_is_kept() {
    let (main, disk) = ([("till.rs", "1\n"), ("tail.rs", "1\n")], [("till.rs", "2\n"), ("tail.rs", "1\n")]);
    let mut s = Shell::reading(&main, &disk);
    s.send(Event::Palette(PaletteInput::Files));
    s.send(Event::Palette(PaletteInput::Query("t.rs".into())));
    assert_eq!(s.choices().len(), 2);
    s.send(Event::Palette(PaletteInput::Scope { changed: true }));
    assert_eq!((s.choices(), s.view().palette.unwrap().only_changed), (vec!["till.rs".to_string()], true));
    s.send(Event::Palette(PaletteInput::Text(Some("pay".into()))));
    assert_eq!(s.found(&["till.rs:1 2"]), "pay in what changed");
    s.send(Event::Palette(PaletteInput::Scope { changed: false }));
    // What is there stays till the answer comes.
    assert_eq!(s.choices(), ["till.rs:1"]);
    assert_eq!(s.found(&[]), "pay");
    s.send(Event::Palette(PaletteInput::Scope { changed: true }));
    s.seeking.clear();
    s.send(Event::Palette(PaletteInput::Close));
    // The same words the next time.
    s.send(Event::Palette(PaletteInput::Text(None)));
    assert_eq!((s.found(&[]), s.view().palette.unwrap().query), ("pay in what changed".into(), "pay".into()));
    s.wake();
    let kept = std::mem::take(&mut s.kept);
    let mut s = Shell::new(&main, &disk);
    s.kept = kept;
    s.send(Event::Open { path: "/r".into(), range: None });
    s.send(Event::Palette(PaletteInput::Text(Some("pay".into()))));
    assert_eq!(s.found(&[]), "pay in what changed");
}
