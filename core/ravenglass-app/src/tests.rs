//! Journeys through the core with a small shell in memory: a folder is two
//! maps of texts, git is a comparison of them.

use std::collections::BTreeMap;
use std::sync::Arc;

use crux_core::{Core, Request};
use ravenglass_text::{Doc, map_lines};

use crate::view::TreeRow;
use crate::*;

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
}

fn files(list: &[(&'static str, &str)]) -> Files {
    list.iter().map(|(p, t)| (*p, t.to_string())).collect()
}

fn id(text: &str) -> String {
    format!("{:x}", ravenglass_text::content_hash(Some(text.as_bytes())))
}

impl Shell {
    fn new(main: &[(&'static str, &str)], disk: &[(&'static str, &str)]) -> Shell {
        Shell { core: Core::new(), branch: Some("fix"), has_main: true, main: files(main), head: files(main), disk: files(disk), kept: BTreeMap::new(), watch: None, sleeping: vec![], hold: false, held: vec![], listed: vec![] }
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
                Effect::Git(r) => self.git(r),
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
            GitOp::Resolve { .. } => GitOutput::Resolved(None),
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

    fn view(&self) -> ViewModel {
        self.core.view()
    }

    fn rows(&self) -> Vec<String> {
        self.view().rows.iter().map(|r: &TreeRow| format!("{}{}{}", if r.changed { "" } else { "~" }, r.path, if r.read { " +" } else if r.again { " ?" } else { "" })).collect()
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
fn steps_faster_than_the_screen_go_one_by_one() {
    let mut s = Shell::reading(&[("a.rs", &lines(0..100))], &[("a.rs", &edited(&[5, 40, 60, 80]))]);
    // The screen still shows the first lines at every press.
    for i in 1..4 {
        s.step(true, 0, 20);
        assert_eq!(s.at().1, Some(i));
    }
}
