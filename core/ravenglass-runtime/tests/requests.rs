//! Merge requests: a server that is a bare repository beside, and answers
//! as GitLab gives them.

mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use common::*;
use parking_lot::Mutex;
use ravenglass_app::*;
use ravenglass_runtime::{Runtime, Ui};

/// Nobody is there, and git hears so at once.
const AT: &str = "https://127.0.0.1:1";

/// Answers by the beginning of what is asked, the longest one that fits;
/// anything else isn't there. What was sent to it is kept.
#[derive(Default)]
struct GitLab(Mutex<BTreeMap<String, (u16, String)>>, Mutex<Vec<String>>);

struct Shell(Arc<GitLab>, String);

impl Ui for Shell {
    fn render(&self) {}

    fn web(&self, op: &WebOp) -> WebAnswer {
        assert_eq!(op.address, self.1);
        self.0.1.lock().extend(op.body.clone());
        let (status, body) = self.0.0.lock().iter().rev().find(|a| op.path.starts_with(a.0)).map_or((404, "{}".into()), |a| a.1.clone());
        WebAnswer { status, body: body.into(), ..WebAnswer::default() }
    }
}

/// `~/dev/server.git`, the project; `author`, where the request is written;
/// `web`, the user's copy.
struct World {
    web: Repository,
    dev: PathBuf,
    gitlab: Arc<GitLab>,
    /// Where the server is.
    address: String,
}

impl World {
    fn new() -> World {
        let web = Repository::new(&[("a.rs", "1\n2\n3\n"), ("b.rs", "1\n")]);
        let dev = web.at.parent().unwrap().to_path_buf();
        run(&dev, &["clone", "-q", "--bare", "repo", "server.git"]);
        run(&dev, &["clone", "-q", "server.git", "author"]);
        web.git(&format!("remote add origin {AT}/shop/web.git"));
        web.git(&format!("config url.{}.insteadOf {AT}/shop/web.git", dev.join("server.git").display()));
        let w = World { web, dev, gitlab: Arc::default(), address: AT.into() };
        run(&w.author(), &["switch", "-qc", "cards"]);
        w.push("cards", "a.rs", "1\ntwo\n3\n");
        w.say("projects/shop%2Fweb/merge_requests/1", 200, &json("opened", ""));
        w.say("projects/shop%2Fweb/merge_requests?", 200, &format!("[{}]", json("opened", "")));
        w.say("merge_requests?", 200, "[]");
        w
    }

    /// The server is a folder on this Mac, which git can fetch from, and the
    /// user has no copy of the project.
    fn far() -> World {
        let mut w = World::new();
        w.address = format!("file://{}/site", w.dev.display());
        std::fs::create_dir_all(w.dev.join("site/shop")).unwrap();
        std::fs::rename(w.dev.join("server.git"), w.dev.join("site/shop/web.git")).unwrap();
        run(&w.author(), &["remote", "set-url", "origin", &format!("{}/shop/web.git", w.address)]);
        w.web.git("remote remove origin");
        w.say("merge_requests?", 200, &format!("[{}]", json("opened", "")));
        w
    }

    fn author(&self) -> PathBuf {
        self.dev.join("author")
    }

    fn say(&self, path: &str, status: u16, body: &str) {
        self.gitlab.0.lock().insert(path.into(), (status, body.into()));
    }

    /// The author writes, commits and pushes; the request has it.
    fn push(&self, what: &str, path: &str, text: &str) -> String {
        std::fs::write(self.author().join(path), text).unwrap();
        run(&self.author(), &["add", "-A"]);
        run(&self.author(), &["commit", "-qm", what]);
        self.publish()
    }

    fn publish(&self) -> String {
        run(&self.author(), &["push", "-qf", "origin", "HEAD:refs/heads/cards", "HEAD:refs/merge-requests/1/head"]);
        run(&self.author(), &["rev-parse", "HEAD"])
    }

    fn made(&self) -> PathBuf {
        self.dev.join("repo.worktrees/mr-1")
    }

    fn open(&self, at: &Path) -> App {
        let support = self.dev.join("support");
        let runtime = Runtime::start(support.clone(), Arc::new(Shell(self.gitlab.clone(), self.address.clone())));
        runtime.send(Event::Accounts(vec![Account { address: self.address.clone(), user: "ann".into() }]));
        runtime.send(Event::Open { path: at.to_str().unwrap().into(), range: None });
        let app = App { runtime, support };
        app.until("the folder", |v| v.repo.is_some() && !v.loading);
        app
    }

    /// Opens the palette, picks the only request, and is asked where its
    /// project is.
    fn ask(&self, app: &App) {
        app.runtime.send(Event::Palette(PaletteInput::Requests { folders: vec![] }));
        app.until("the list", |v| v.palette.as_ref().is_some_and(|p| p.rows.len() == 1) && !v.asking);
        app.runtime.send(Event::Palette(PaletteInput::Choose(0)));
        app.until("the question", |v| matches!(v.trouble, Some(HubTrouble::NoCopy { why: None, .. })) && v.getting.is_none());
    }

    /// The same, and has it fetched.
    fn fetch(&self, app: &App) -> PathBuf {
        self.ask(app);
        app.runtime.send(Event::GetCopy);
        app.until("the project", |v| v.placed.is_some() && v.palette.is_none()).placed.unwrap().1.into()
    }

    /// Opens the palette, picks the only request, and waits for the folder.
    fn get(&self, app: &App) -> PathBuf {
        let before = app.runtime.view().placed.map(|p| p.0);
        app.runtime.send(Event::Palette(PaletteInput::Requests { folders: vec![] }));
        app.until("the list", |v| v.palette.as_ref().is_some_and(|p| p.rows.len() == 1) && !v.asking);
        app.runtime.send(Event::Palette(PaletteInput::Choose(0)));
        app.until("the folder of the request", |v| v.placed.as_ref().map(|p| p.0) != before && v.palette.is_none()).placed.unwrap().1.into()
    }
}

fn json(state: &str, base: &str) -> String {
    format!(r#"{{"iid":1,"title":"Gift cards","state":"{state}","source_branch":"cards","target_branch":"main","source_project_id":3,"target_project_id":3,"author":{{"name":"Ann"}},"references":{{"full":"shop/web!1"}},"updated_at":"2026-12-01T10:00:00Z","diff_refs":{{"base_sha":"{base}"}}}}"#)
}

fn changes(v: &ViewModel) -> Vec<String> {
    v.rows.iter().filter(|r| !r.folder && !r.path.is_empty()).map(|r| r.path.to_string()).collect()
}

#[test]
fn a_request_is_read_in_a_folder_of_its_own() {
    let w = World::new();
    // The user is in the middle of something, and main has gone on.
    w.web.git("switch -qc mine");
    w.web.write("b.rs", "mine\n");
    run(&w.author(), &["switch", "-q", "main"]);
    std::fs::write(w.author().join("theirs.rs"), "x\n").unwrap();
    run(&w.author(), &["add", "-A"]);
    run(&w.author(), &["commit", "-qm", "theirs"]);
    run(&w.author(), &["push", "-q", "origin", "main"]);
    // Nothing that is in a repository is run.
    let hook = w.web.at.join(".git/hooks/post-checkout");
    std::fs::write(&hook, format!("#!/bin/sh\ntouch {}\n", w.dev.join("hooked").display())).unwrap();
    std::fs::set_permissions(&hook, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let state = || ["status --porcelain", "for-each-ref refs/heads", "rev-parse --abbrev-ref HEAD", "config --local --list"].map(|a| w.web.git(a));
    let before = state();

    let app = w.open(&w.web.at);
    let at = w.get(&app);
    assert_eq!(at, w.made());
    assert_eq!(state(), before);
    assert!(!w.dev.join("hooked").exists() && !w.web.at.join(".git/FETCH_HEAD").exists());
    assert_eq!(run(&at, &["rev-parse", "--abbrev-ref", "HEAD"]), "HEAD");

    // Another window opens it: straight to the reading, from where it parted
    // with main, and it is known what it is.
    let there = w.open(&at);
    let v = there.until("the review", |v| v.phase == Phase::Review && v.open.is_some());
    assert_eq!((changes(&v), v.range.unwrap().from), (vec!["a.rs".to_string()], Point::Branch("refs/remotes/origin/main".into())));
    assert_eq!(v.request.map(|r| (r.number, r.title)), Some((1, "Gift cards".into())));
}

#[test]
fn a_newer_version_comes_unless_something_would_be_lost() {
    let w = World::new();
    let app = w.open(&w.web.at);
    let at = w.get(&app);
    let head = || run(&at, &["rev-parse", "HEAD"]);
    let there = w.open(&at);
    let latest = |toast: Toast| {
        let before = there.runtime.view().toast.map(|t| t.0);
        there.runtime.send(Event::GetLatest);
        there.until("a word about it", |v| v.toast.is_some_and(|t| Some(t.0) != before && t.1 == toast) && v.palette.is_none());
    };
    latest(Toast::Latest);
    let second = w.push("more", "a.rs", "1\ntwo\nthree\n");
    latest(Toast::Moved);
    assert_eq!(head(), second);
    // The author wrote it all anew.
    run(&w.author(), &["commit", "-q", "--amend", "-m", "anew"]);
    let third = w.publish();
    latest(Toast::Moved);
    assert_eq!(head(), third);
    // Something of the user's is there.
    std::fs::write(at.join("b.rs"), "mine\n").unwrap();
    let fourth = w.push("and more", "a.rs", "4\n");
    latest(Toast::Kept);
    assert_eq!((head(), std::fs::read_to_string(at.join("b.rs")).unwrap()), (third.clone(), "mine\n".into()));
    run(&at, &["commit", "-qam", "mine"]);
    latest(Toast::Kept);
    run(&at, &["checkout", "-q", "--detach", &third]);
    assert_eq!(w.get(&app), at);
    assert_eq!(head(), fourth);
}

#[test]
fn a_worktree_with_its_branch_is_the_one_to_read() {
    let w = World::new();
    w.web.git("fetch -q origin cards");
    w.web.git("worktree add -q -b cards ../agent FETCH_HEAD");
    let app = w.open(&w.web.at);
    assert_eq!(w.get(&app), w.dev.join("agent"));
    assert!(!w.made().exists());
    // It has an older version: the request gets a folder of its own.
    w.push("more", "a.rs", "5\n");
    assert_eq!(w.get(&app), w.made());
}

/// The request changes three files; two of them are read, and then the author
/// changes one of these.
fn half_read(w: &World, there: &App) {
    // Nobody has written there.
    w.say("projects/shop%2Fweb/merge_requests/1/discussions", 200, "[]");
    there.until("the review", |v| v.phase == Phase::Review && v.open.is_some() && v.changed == 3 && !v.loading);
    for path in ["a.rs", "c.rs"] {
        there.runtime.send(Event::SetRead { path: path.into(), part: None, read: true });
    }
    there.until("two are read", |v| v.read == 2);
    w.push("more", "a.rs", "1\ntwo\nthree\n");
}

fn left(v: &ViewModel) -> Vec<(String, bool)> {
    v.rows.iter().filter(|r| !r.folder && !r.path.is_empty()).map(|r| (r.path.to_string(), r.again)).collect()
}

#[test]
fn what_was_read_stays_read_in_the_latest_version() {
    let w = World::new();
    w.push("two more", "c.rs", "c\n");
    w.push("and more", "d.rs", "d\n");
    let changed = [("a.rs".to_string(), true), ("d.rs".to_string(), false)];

    // In the folder of the request itself.
    let app = w.open(&w.web.at);
    let there = w.open(&w.get(&app));
    half_read(&w, &there);
    // Somebody works on its branch meanwhile, and has the latest version.
    w.web.git("fetch -q origin cards");
    w.web.git("worktree add -q -b cards ../agent FETCH_HEAD");
    there.runtime.send(Event::GetLatest);
    there.until("the latest", |v| v.toast.is_some_and(|t| t.1 == Toast::Moved) && v.palette.is_none());
    let v = there.until("one is to be read again", |v| v.read == 1 && !v.loading);
    assert_eq!((left(&v), v.placed), (changed.to_vec(), None));
}

#[test]
fn what_was_read_goes_along_into_another_folder() {
    let w = World::new();
    w.push("two more", "c.rs", "c\n");
    w.push("and more", "d.rs", "d\n");
    // The branch is in a worktree of the user's, which is never moved.
    w.web.git("fetch -q origin cards");
    w.web.git("worktree add -q -b cards ../agent FETCH_HEAD");
    let app = w.open(&w.web.at);
    let at = w.get(&app);
    assert_eq!(at, w.dev.join("agent"));
    let there = w.open(&at);
    half_read(&w, &there);
    there.runtime.send(Event::Comment { old: false, line: 1 });
    there.runtime.send(Event::TypeComment("Why two?".into()));
    there.runtime.send(Event::GetLatest);
    let (_, to, here) = there.until("another folder", |v| v.placed.is_some() && v.palette.is_none()).placed.unwrap();
    assert_eq!((PathBuf::from(&to), here), (w.made(), true));
    // The same window goes on there, at the same file, with what was typed.
    there.runtime.send(Event::Follow);
    let v = there.until("the review", |v| v.repo.as_ref().is_some_and(|r| r.root == to) && v.phase == Phase::Review && v.open.as_ref().is_some_and(|o| o.doc.is_some() && !o.drafts.is_empty()) && !v.loading);
    assert_eq!((left(&v), v.toast.map(|t| t.1)), (vec![("a.rs".to_string(), true), ("d.rs".to_string(), false)], Some(Toast::Moved)));
    assert_eq!(v.open.map(|o| (o.path.to_string(), o.drafts)), Some(("a.rs".into(), vec![(false, 1)])));
    // The user's worktree is as it was, and what was typed isn't there twice.
    assert_eq!(run(&at, &["rev-parse", "--abbrev-ref", "HEAD"]), "cards");
    let v = w.open(&at).until("the old one", |v| v.phase == Phase::Review && v.open.as_ref().is_some_and(|o| o.doc.is_some()) && !v.loading);
    assert_eq!((v.read, v.open.map(|o| o.drafts.len())), (2, Some(0)));
}

#[test]
fn a_request_chosen_from_the_list_remembers_what_was_read() {
    let w = World::new();
    w.push("two more", "c.rs", "c\n");
    w.push("and more", "d.rs", "d\n");
    w.web.git("fetch -q origin cards");
    w.web.git("worktree add -q -b cards ../agent FETCH_HEAD");
    let app = w.open(&w.web.at);
    let there = w.open(&w.get(&app));
    half_read(&w, &there);
    // That window is closed. The request is chosen anew in another one, and
    // is in another folder by now.
    there.runtime.shutdown();
    let to = w.get(&app);
    assert_eq!((to.clone(), app.runtime.view().placed.unwrap().2), (w.made(), false));
    let v = w.open(&to).until("the review", |v| v.phase == Phase::Review && v.open.is_some() && !v.loading);
    assert_eq!(left(&v), [("a.rs".to_string(), true), ("d.rs".to_string(), false)]);
}

#[test]
fn a_folder_that_was_thrown_away_is_made_again() {
    let w = World::new();
    std::fs::create_dir_all(w.made()).unwrap();
    std::fs::write(w.made().join("notes"), "mine\n").unwrap();
    let app = w.open(&w.web.at);
    let at = w.get(&app);
    assert_eq!(at, w.dev.join("repo.worktrees/mr-1-2"));
    std::fs::remove_dir_all(&at).unwrap();
    assert_eq!(w.get(&app), at);
    assert!(at.join("a.rs").exists() && w.made().join("notes").exists());
}

#[test]
fn the_user_says_where_the_copy_is() {
    let w = World::new();
    let other = Repository::new(&[("x", "x\n")]);
    w.say("merge_requests?", 200, &format!("[{}]", json("opened", "")));
    let app = w.open(&other.at);
    app.runtime.send(Event::Palette(PaletteInput::Requests { folders: vec![] }));
    app.until("the list", |v| v.palette.as_ref().is_some_and(|p| p.rows.len() == 1));
    app.runtime.send(Event::Palette(PaletteInput::Choose(0)));
    app.until("no copy", |v| matches!(v.trouble, Some(HubTrouble::NoCopy { .. })) && v.getting.is_none());
    app.runtime.send(Event::GetIn(other.at.to_str().unwrap().into()));
    app.until("another project", |v| matches!(v.trouble, Some(HubTrouble::Another { .. })));
    app.runtime.send(Event::GetIn(w.web.at.to_str().unwrap().into()));
    app.until("the folder", |v| v.placed.is_some());
    // Once it is known, nobody is asked.
    app.runtime.send(Event::Palette(PaletteInput::Requests { folders: vec![w.web.at.to_str().unwrap().into()] }));
    app.until("the list", |v| v.palette.as_ref().is_some_and(|p| p.rows.len() == 1));
    let before = app.runtime.view().placed;
    app.runtime.send(Event::Palette(PaletteInput::Choose(0)));
    app.until("the folder again", |v| v.placed != before);
}

#[test]
fn without_a_copy_the_project_is_fetched() {
    let w = World::far();
    let other = Repository::new(&[("x", "x\n")]);
    // There is no way over ssh: port 1 is nobody's.
    w.say("projects/shop%2Fweb", 200, r#"{"ssh_url_to_repo":"ssh://git@127.0.0.1:1/shop/web.git"}"#);
    w.say("projects/shop%2Fweb/merge_requests/1", 200, &json("opened", ""));
    let app = w.open(&other.at);
    let at = w.fetch(&app);
    let own = at.parent().unwrap().parent().unwrap().join("web");
    assert!(at.starts_with(app.support.join("projects")) && at.ends_with("shop/web.worktrees/mr-1"), "{at:?}");
    assert!(!std::fs::read_to_string(own.join(".git/config")).unwrap().contains("ssh://"));
    let there = w.open(&at);
    let v = there.until("the review", |v| v.phase == Phase::Review && v.open.is_some());
    assert_eq!((changes(&v), v.range.unwrap().from), (vec!["a.rs".to_string()], Point::Branch("refs/remotes/origin/main".into())));
    // A newer version comes into it as into any other, and it is found again.
    let second = w.push("more", "a.rs", "1\ntwo\nthree\n");
    there.runtime.send(Event::GetLatest);
    there.until("the latest", |v| v.toast.is_some_and(|t| t.1 == Toast::Moved) && v.palette.is_none());
    assert_eq!(run(&at, &["rev-parse", "HEAD"]), second);
    assert_eq!(w.get(&app), at);
}

#[test]
fn half_a_project_is_thrown_away() {
    let w = World::far();
    let other = Repository::new(&[("x", "x\n")]);
    let own = w.dev.join("support/projects").join(w.address.trim_start_matches("file:///").replace('/', "-")).join("shop/web");
    let server = w.dev.join("site/shop/web.git");
    let head = run(&server, &["rev-parse", "refs/merge-requests/1/head"]);
    run(&server, &["update-ref", "-d", "refs/merge-requests/1/head"]);
    let app = w.open(&other.at);
    w.ask(&app);
    app.runtime.send(Event::GetCopy);
    let v = app.until("not fetched", |v| matches!(v.trouble, Some(HubTrouble::NoCopy { why: Some(_), .. })) && v.getting.is_none());
    assert!(matches!(v.trouble, Some(HubTrouble::NoCopy { why: Some(why), .. }) if why.contains("merge-requests/1/head")) && !v.copying);
    assert!(!own.exists());
    // It was being fetched when the program was stopped: that is no copy.
    std::fs::create_dir_all(&own).unwrap();
    run(&own, &["init", "-q"]);
    run(&own, &["remote", "add", "origin", &format!("{}/shop/web.git", w.address)]);
    run(&server, &["update-ref", "refs/merge-requests/1/head", &head]);
    assert_eq!(w.fetch(&app), own.with_file_name("web.worktrees/mr-1"));
}

#[test]
fn a_merged_request_is_read_from_its_beginning() {
    let w = World::new();
    let base = w.web.git("rev-parse main");
    run(&w.author(), &["push", "-q", "origin", "HEAD:main"]);
    run(&w.author(), &["push", "-q", "origin", ":cards"]);
    w.say("projects/shop%2Fweb/merge_requests/1", 200, &json("merged", &base));
    w.say("projects/shop%2Fweb/merge_requests?", 200, "[]");
    let app = w.open(&w.web.at);
    app.runtime.send(Event::Palette(PaletteInput::Requests { folders: vec![] }));
    app.until("no requests", |v| v.palette.is_some() && !v.asking);
    app.runtime.send(Event::Palette(PaletteInput::Query(format!("{AT}/shop/web/-/merge_requests/1/diffs"))));
    app.until("the one", |v| v.palette.as_ref().is_some_and(|p| p.rows.len() == 1));
    app.runtime.send(Event::Palette(PaletteInput::Choose(0)));
    let at = app.until("the folder", |v| v.placed.is_some()).placed.unwrap().1;
    let v = w.open(Path::new(&at)).until("the review", |v| v.phase == Phase::Review && v.open.is_some());
    assert_eq!((changes(&v), v.range.unwrap().from), (vec!["a.rs".to_string()], Point::Rev(base)));
}

#[test]
fn trouble_is_said() {
    let w = World::new();
    let app = w.open(&w.web.at);
    let ask = || app.runtime.send(Event::Palette(PaletteInput::Requests { folders: vec![] }));
    w.say("merge_requests?", 401, "{}");
    ask();
    let v = app.until("denied", |v| matches!(v.trouble, Some(HubTrouble::Denied { .. })) && !v.asking);
    // What did answer is there.
    assert_eq!(v.palette.unwrap().rows.len(), 1);
    w.say("merge_requests?", 200, "<html>");
    ask();
    app.until("not GitLab", |v| matches!(v.trouble, Some(HubTrouble::Unreachable { .. })));
    // A branch's name that git could take for something else.
    w.say("merge_requests?", 200, "[]");
    w.say("projects/shop%2Fweb/merge_requests/1", 200, &json("opened", "").replace("\"main\"", "\"main:refs/heads/main\""));
    ask();
    app.until("the list", |v| v.palette.as_ref().is_some_and(|p| p.rows.len() == 1) && !v.asking);
    app.runtime.send(Event::Palette(PaletteInput::Choose(0)));
    app.until("no", |v| matches!(v.trouble, Some(HubTrouble::Failed(_))) && v.getting.is_none());
    assert!(!w.made().exists());
    app.runtime.send(Event::Accounts(vec![]));
    app.until("nobody", |v| v.trouble == Some(HubTrouble::NoAccount));
}

/// The numbers of a line on the screen, old and new.
fn spot(at: &Path, versions: &[Version], file: &Change, old: bool, line: u32) -> Result<(Option<u32>, Option<u32>, String), SpotError> {
    let git = ravenglass_runtime::git::Git::open(at.to_str().unwrap()).unwrap().0;
    let doc = git.load(&Wanted { path: file.path.clone(), change: Some(file.clone()), before: None }).doc;
    let s = git.spot(versions, &Where { path: file.path.clone(), old_path: file.old_path.clone(), old, line, doc })?;
    Ok((s.old_line, s.new_line, format!("{} {}", s.old_path, s.new_path)))
}

#[test]
fn a_line_on_the_screen_is_found_in_the_request() {
    let r = Repository::new(&[("a.rs", "1\n2\n3\n4\n5\n6\n"), ("gone.rs", "x\ny\n"), ("same.rs", "1\n"), ("was.rs", "a\nb\nc\nd\n")]);
    let base = r.git("rev-parse HEAD");
    r.git("switch -qc cards");
    r.git("rm -q gone.rs");
    r.git("mv was.rs now.rs");
    let head = r.commit("cards", &[("a.rs", "1\ntwo\nmore\n3\n5\n6\n"), ("new.rs", "n\n"), ("now.rs", "a\nb\nC\nd\n")]);
    let version = |head: &str| Version { head: head.into(), base: base.clone(), start: base.clone() };
    let versions = [version(&"f".repeat(40)), version(&head), version(&base)];
    // Settings that would number the lines otherwise.
    r.git("config diff.interHunkContext 9");
    r.git("config diff.algorithm patience");
    let of = |path: &str, old: bool, line: u32| {
        let list = r.list(Point::Rev(base.clone()), Point::Now);
        let file = list.changes.iter().find(|c| *c.path == *path).expect("a changed file").clone();
        spot(&r.at, &versions, &file, old, line)
    };
    let a = |old, new| Ok((old, new, "a.rs a.rs".to_string()));
    assert_eq!([0, 1, 2, 3, 4, 5].map(|l| of("a.rs", false, l)), [a(Some(1), Some(1)), a(None, Some(2)), a(None, Some(3)), a(Some(3), Some(4)), a(Some(5), Some(5)), a(Some(6), Some(6))]);
    assert_eq!([1, 3, 4].map(|l| of("a.rs", true, l)), [a(Some(2), None), a(Some(4), None), a(Some(5), Some(5))]);
    assert_eq!(of("new.rs", false, 0), Ok((None, Some(1), "new.rs new.rs".into())));
    assert_eq!(of("gone.rs", true, 1), Ok((Some(2), None, "gone.rs gone.rs".into())));
    assert_eq!((of("now.rs", false, 2), of("now.rs", false, 3)), (Ok((None, Some(3), "was.rs now.rs".into())), Ok((Some(4), Some(4), "was.rs now.rs".into()))));
    // Something of the user's own over it: their lines aren't in the request,
    // the others are where they were.
    r.write("a.rs", "0\n1\ntwo\nmore\nmine\n3\n5\n6\n");
    r.write("same.rs", "2\n");
    r.commit("mine", &[]);
    r.write("other.rs", "o\n");
    assert_eq!((of("a.rs", false, 2), of("a.rs", false, 7)), (a(None, Some(2)), a(Some(6), Some(6))));
    for (path, line) in [("a.rs", 0), ("a.rs", 4), ("same.rs", 0), ("other.rs", 0)] {
        assert_eq!(of(path, false, line), Err(SpotError::NotThere), "{path} {line}");
    }
    let list = r.list(Point::Rev(base.clone()), Point::Now);
    assert_eq!(spot(&r.at, &versions[..1], &list.changes[0], false, 0), Err(SpotError::NoVersion));
}

#[test]
fn a_comment_is_sent_from_the_folder_of_the_request() {
    let w = World::new();
    let app = w.open(&w.web.at);
    let at = w.get(&app);
    let (head, base) = (run(&at, &["rev-parse", "HEAD"]), w.web.git("rev-parse main"));
    w.say("projects/shop%2Fweb/merge_requests/1/versions", 200, &format!(r#"[{{"id":1,"head_commit_sha":"{head}","base_commit_sha":"{base}","start_commit_sha":"{base}"}}]"#));
    w.say("projects/shop%2Fweb/merge_requests/1/discussions", 201, "{}");
    let there = w.open(&at);
    there.until("the review", |v| v.open.as_ref().is_some_and(|o| o.takes_comments));
    there.runtime.send(Event::Comment { old: false, line: 1 });
    there.runtime.send(Event::TypeComment("Why?".into()));
    there.runtime.send(Event::SendComment { turning: false });
    there.until("it is sent", |v| v.toast.is_some_and(|t| t.1 == Toast::Commented) && v.open.as_ref().is_some_and(|o| o.comment.is_none()));
    let sent = w.gitlab.1.lock().clone();
    assert_eq!(sent.len(), 1);
    // It is there from now on, at its line, whoever wrote it.
    let position = format!(r#"{{"base_sha":"{base}","start_sha":"{base}","head_sha":"{head}","old_path":"a.rs","new_path":"a.rs","position_type":"text","old_line":null,"new_line":2}}"#);
    let note = |id: u32, user: &str, text: &str| format!(r#"{{"id":{id},"body":"{text}","author":{{"name":"{user}","username":"{user}"}},"created_at":"2026-12-01T10:00:00Z","system":false,"resolvable":true,"resolved":false,"position":{position}}}"#);
    w.say("projects/shop%2Fweb/merge_requests/1/discussions", 200, &format!(r#"[{{"id":"t1","notes":[{},{}]}}]"#, note(1, "ann", "Why?"), note(2, "bea", "Because")));
    there.runtime.send(Event::Refresh);
    let v = there.until("the thread", |v| v.open.as_ref().is_some_and(|o| !o.threads.is_empty()));
    let t = &v.open.unwrap().threads[0];
    assert_eq!((t.old, t.line, t.moved, t.notes.len(), &*t.notes[1].text), (false, 1, false, 2, "Because"));
    assert!(sent[0].contains(r#""new_line":2"#) && sent[0].contains(&head) && !sent[0].contains("old_line"), "{sent:?}");
}

#[test]
fn a_thread_is_at_its_line_whatever_was_written_since() {
    let r = Repository::new(&[("a.rs", "1\n2\n3\n4\n5\n6\n"), ("gone.rs", "x\ny\n"), ("was.rs", "a\nb\nc\nd\n")]);
    let base = r.git("rev-parse HEAD");
    r.git("switch -qc cards");
    r.git("rm -q gone.rs");
    r.git("mv was.rs now.rs");
    let first = r.commit("first", &[("a.rs", "1\ntwo\nmore\n3\n5\n6\n"), ("now.rs", "a\nb\nC\nd\n")]);
    r.commit("second", &[("a.rs", "0\n1\ntwo!\nmore\n3\n5\n6\n")]);
    r.write("a.rs", "0\n00\n1\ntwo!\nmore\n3\n5\n6\n");
    let git = ravenglass_runtime::git::Git::open(r.at.to_str().unwrap()).unwrap().0;
    let list = r.list(Point::Rev(base.clone()), Point::Now);
    let seat = |head: &str, paths: (&str, &str), old_line: Option<u32>, new_line: Option<u32>| {
        let change = list.changes.iter().find(|c| *c.path == *paths.1).expect("a changed file").clone();
        let doc = git.load(&Wanted { path: change.path.clone(), change: Some(change), before: None }).doc;
        let version = Version { head: head.into(), base: base.clone(), start: base.clone() };
        let s = git.seats(&doc, &[Spot { version, old_path: paths.0.into(), new_path: paths.1.into(), old_line, new_line }])[0];
        (s.old, s.line, s.moved)
    };
    let a = |old, new| seat(&first, ("a.rs", "a.rs"), old, new);
    // "3" and "more" are lower now; "two" was written anew in its place.
    assert_eq!([a(Some(3), Some(4)), a(None, Some(3)), a(None, Some(2))], [(false, 5, false), (false, 4, false), (false, 3, true)]);
    // Taken away: at the old line; and one that is there after all.
    assert_eq!([a(Some(4), None), a(Some(2), None), a(Some(5), None)], [(true, 3, false), (true, 1, false), (false, 6, false)]);
    assert_eq!(seat(&first, ("was.rs", "now.rs"), None, Some(3)), (false, 2, false));
    assert_eq!(seat(&first, ("gone.rs", "gone.rs"), Some(2), None), (true, 1, false));
    // A version that isn't here, a line there never was, and a whole file.
    let nobody = "f".repeat(40);
    assert_eq!([seat(&nobody, ("a.rs", "a.rs"), None, Some(2)), seat(&nobody, ("a.rs", "a.rs"), None, Some(99)), a(None, Some(99)), a(None, None)], [(false, 1, true), (false, 7, true), (false, 7, true), (false, 0, false)]);
    // Said of a file that was deleted later.
    assert_eq!(seat(&first, ("gone.rs", "gone.rs"), None, Some(1)), (true, 0, true));
}
