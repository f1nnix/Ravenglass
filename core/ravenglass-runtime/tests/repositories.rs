//! Real repositories, made for each test, through the running core.

mod common;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use common::*;
use ravenglass_app::*;
use ravenglass_runtime::git::Git;

const TEN: &str = "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n";

#[test]
fn a_branch_has_its_commits_and_what_is_not_committed() {
    let r = Repository::new(&[("a.rs", TEN), ("b.rs", TEN), ("c.rs", TEN), (".gitignore", "build/\n")]);
    r.git("switch -q -c fix");
    r.commit("one", &[("a.rs", "changed\n")]);
    r.write("b.rs", "changed too\n");
    r.write("new/n.rs", "new\n");
    r.write("build/x.o", "x\n");
    r.write(".DS_Store", "x");
    std::fs::remove_file(r.at.join("c.rs")).unwrap();
    let l = r.list(Point::Fork, Point::Now);
    assert_eq!(said(&l), ["A new/n.rs", "M a.rs", "M b.rs", "D c.rs"]);
    assert_eq!((l.main.as_deref(), l.commits, l.repo.branch.as_deref()), (Some("main"), 1, Some("fix")));
    assert_eq!(r.changes(Point::Head, Point::Now), ["A new/n.rs", "M b.rs", "D c.rs"]);
    assert_eq!(r.changes(Point::Fork, Point::Head), ["M a.rs"]);
}

#[test]
fn main_going_on_is_not_seen() {
    let r = Repository::new(&[("a.rs", TEN), ("m.rs", TEN)]);
    r.git("switch -q -c fix");
    r.commit("mine", &[("a.rs", "mine\n")]);
    r.git("switch -q main");
    r.commit("theirs", &[("m.rs", "theirs\n"), ("m2.rs", "theirs\n")]);
    r.git("switch -q fix");
    assert_eq!(r.changes(Point::Fork, Point::Now), ["M a.rs"]);
}

#[test]
fn main_merged_into_the_branch_is_not_seen_from_any_point() {
    let r = Repository::new(&[("a.rs", TEN), ("b.rs", TEN), ("m.rs", TEN)]);
    r.git("switch -q -c fix");
    let first = r.commit("mine 1", &[("a.rs", "mine\n")]);
    let second = r.commit("mine 2", &[("b.rs", "mine\n")]);
    r.git("switch -q main");
    // Another place of a file that is the branch's too.
    r.commit("theirs", &[("m.rs", "theirs\n"), ("m2.rs", "theirs\n"), ("c.rs", "theirs\n")]);
    r.git("switch -q fix");
    r.git("merge -q --no-edit main");
    r.commit("mine 3", &[("c.rs", "theirs\nand mine\n")]);
    assert_eq!(r.changes(Point::Fork, Point::Now), ["M a.rs", "M b.rs", "M c.rs"]);
    assert_eq!(r.changes(Point::Before(first), Point::Now), ["M a.rs", "M b.rs", "M c.rs"]);
    assert_eq!(r.changes(Point::Before(second.clone()), Point::Now), ["M b.rs", "M c.rs"]);
    assert_eq!(r.changes(Point::Commit(second), Point::Now), ["M c.rs"]);
}

#[test]
fn main_being_merged_right_now_is_not_seen() {
    let r = Repository::new(&[("a.rs", TEN), ("m.rs", TEN)]);
    r.git("switch -q -c fix");
    r.commit("mine", &[("a.rs", "mine\n")]);
    r.git("switch -q main");
    r.commit("theirs", &[("a.rs", "theirs\n"), ("m.rs", "theirs\n")]);
    r.git("switch -q fix");
    r.git("merge --no-edit main");
    assert!(r.at.join(".git/MERGE_HEAD").exists());
    assert_eq!(r.changes(Point::Fork, Point::Now), ["M a.rs"]);
    assert_eq!(r.changes(Point::Head, Point::Now), ["M a.rs"]);
}

#[test]
fn an_old_local_main_does_not_bring_strangers_in() {
    let r = Repository::new(&[("a.rs", TEN)]);
    r.git("clone -q . ../up");
    let up = r.at.parent().unwrap().join("up");
    run(&r.at, &["remote", "add", "origin", up.to_str().unwrap()]);
    std::fs::write(up.join("theirs.rs"), "x\n").unwrap();
    run(&up, &["add", "-A"]);
    run(&up, &["commit", "-q", "-m", "theirs"]);
    r.git("fetch -q origin");
    r.git("switch -q --no-track -c fix origin/main");
    r.commit("mine", &[("a.rs", "mine\n")]);
    assert_eq!(r.changes(Point::Fork, Point::Now), ["M a.rs"]);
    // On main itself: what wasn't pushed.
    r.git("switch -q main");
    r.git("reset -q --hard origin/main");
    r.commit("not pushed", &[("n.rs", "x\n")]);
    let l = r.list(Point::Fork, Point::Now);
    assert_eq!((said(&l), l.main.as_deref()), (vec!["A n.rs".to_string()], Some("origin/main")));
}

#[test]
fn a_branch_from_develop_is_compared_with_develop() {
    let r = Repository::new(&[("a.rs", TEN)]);
    r.git("switch -q -c develop");
    r.commit("theirs", &[("d.rs", "x\n")]);
    r.git("switch -q -c fix");
    r.commit("mine", &[("a.rs", "mine\n")]);
    assert_eq!(r.changes(Point::Fork, Point::Now), ["M a.rs"]);
    // Merged there to be tried, it is still this branch's work.
    r.git("switch -q -c other main");
    r.commit("other", &[("o.rs", "x\n")]);
    r.git("switch -q develop");
    r.git("merge -q --no-edit other");
    r.git("switch -q other");
    r.write("o.rs", "y\n");
    assert_eq!(r.changes(Point::Fork, Point::Now), ["A o.rs"]);
}

#[test]
fn a_moved_file_is_one_file() {
    let r = Repository::new(&[("old/a.rs", TEN), ("b.rs", TEN)]);
    r.git("switch -q -c fix");
    r.write("new/a.rs", &TEN.replace('5', "five"));
    std::fs::remove_file(r.at.join("old/a.rs")).unwrap();
    let l = r.list(Point::Fork, Point::Now);
    assert_eq!(said(&l), ["R new/a.rs < old/a.rs"]);
    // Git doesn't know yet that it isn't there under the old name.
    assert_eq!(l.tree.paths().map(|p| p.to_string()).collect::<Vec<_>>(), ["new/a.rs", "b.rs"]);
    r.commit("moved", &[]);
    assert_eq!(r.changes(Point::Fork, Point::Now), ["R new/a.rs < old/a.rs"]);
}

#[test]
fn a_new_repository_and_strange_names() {
    let keep = tempfile::tempdir().unwrap();
    let r = Repository { at: keep.path().canonicalize().unwrap(), _keep: keep };
    r.git("init -q -b main");
    r.write("пробел и \"кавычки\".rs", "x\n");
    assert_eq!(r.changes(Point::Head, Point::Now), ["A пробел и \"кавычки\".rs"]);
    assert_eq!(Git::open("/").err(), Some(OpenError::NotARepository));
    assert_eq!(Git::open("/no/such").err(), Some(OpenError::NoFolder));
}

#[test]
fn another_worktree_is_a_folder_of_its_own() {
    let r = Repository::new(&[("a.rs", TEN)]);
    r.git("worktree add -q -b agent .claude/worktrees/agent");
    let there = r.at.join(".claude/worktrees/agent");
    std::fs::write(there.join("a.rs"), "agent\n").unwrap();
    // It isn't among the files of the first one.
    assert_eq!(r.changes(Point::Head, Point::Now), [] as [&str; 0]);
    let (git, repo) = Git::open(there.to_str().unwrap()).unwrap();
    assert_eq!((repo.branch.as_deref(), said(&git.list(&Range::new(Point::Fork, Point::Now)).unwrap())), (Some("agent"), vec!["M a.rs".to_string()]));
    let points = Git::open(r.at.to_str().unwrap()).unwrap().0.points();
    assert_eq!(points.branches.iter().find(|b| b.name == "agent").unwrap().folder.as_deref(), there.to_str());
}

// ----- the running core ------------------------------------------------------------

fn line(v: &ViewModel, n: usize) -> Option<String> {
    Some(v.open.as_ref()?.doc.as_ref()?.new.text.line(n).to_string())
}

/// Every file under `.git` with its content.
fn inside(at: &Path) -> Vec<(PathBuf, Vec<u8>, std::time::SystemTime)> {
    let mut out = vec![];
    let mut left = vec![at.join(".git")];
    while let Some(dir) = left.pop() {
        out.push((dir.clone(), vec![], dir.metadata().unwrap().modified().unwrap()));
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() { left.push(p) } else { out.push((p.clone(), std::fs::read(&p).unwrap(), p.metadata().unwrap().modified().unwrap())) }
        }
    }
    out.sort();
    out
}

/// Git here looks at whole seconds, so a time has to be far from another.
fn an_hour_ago(r: &Repository, path: &str) {
    let then = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    std::fs::File::options().write(true).open(r.at.join(path)).unwrap().set_modified(then).unwrap();
}

#[test]
fn a_file_with_only_a_new_time_is_not_a_change_and_git_is_not_told() {
    let r = Repository::new(&[("a.rs", TEN), ("b.rs", TEN), ("c.rs", TEN)]);
    r.write("a.rs", "changed\n");
    r.write("b.rs", TEN);
    an_hour_ago(&r, "b.rs");
    // Of another worktree git has the index elsewhere.
    r.git("worktree add -q -b agent ../agent");
    let there = Repository { _keep: tempfile::tempdir().unwrap(), at: r.at.parent().unwrap().join("agent") };
    there.write("c.rs", TEN);
    an_hour_ago(&there, "c.rs");
    // Nobody's hook hears of it either.
    let hook = r.at.join(".git/hooks/post-index-change");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    std::fs::write(&hook, format!("#!/bin/sh\ntouch {}\n", r.at.parent().unwrap().join("hooked").display())).unwrap();
    std::fs::set_permissions(&hook, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let before = inside(&r.at);
    assert_eq!(r.changes(Point::Head, Point::Now), ["M a.rs"]);
    assert_eq!(there.changes(Point::Head, Point::Now), [] as [&str; 0]);
    assert!(inside(&r.at) == before, "the repository was written to");
    assert!(!r.at.parent().unwrap().join("hooked").exists());
}

#[test]
fn a_change_as_old_as_the_index_is_seen() {
    let r = Repository::new(&[("a.rs", "1\n")]);
    r.git("config core.trustctime false");
    an_hour_ago(&r, "a.rs");
    r.git("add a.rs");
    r.git("update-index --refresh");
    // As long as it was, and of the same second: only the time of the index
    // tells git that it has to look into the file.
    r.write("a.rs", "2\n");
    an_hour_ago(&r, "a.rs");
    an_hour_ago(&r, ".git/index");
    assert_eq!(r.changes(Point::Head, Point::Now), ["M a.rs"]);
}

#[test]
fn a_review_follows_the_agent_and_touches_nothing() {
    let r = Repository::new(&[("a.rs", TEN), ("b.rs", TEN), ("m.rs", TEN), (".gitignore", "build/\n")]);
    r.git("switch -q -c fix");
    let first = r.commit("mine", &[("a.rs", &TEN.replace('5', "five"))]);
    r.git("switch -q main");
    r.commit("theirs", &[("m.rs", "theirs\n")]);
    r.git("switch -q fix");
    r.git("merge -q --no-edit main");
    // A file whose time git hasn't seen: it would like to refresh its index.
    r.write("m.rs", "theirs\n");
    an_hour_ago(&r, "m.rs");
    let before = inside(&r.at);
    let app = App::open(&r);
    app.until("a proposal", |v| v.phase == Phase::Proposal && v.changed == 1 && !v.loading);
    app.runtime.send(Event::Begin);
    app.until("the first file", |v| line(v, 4).as_deref() == Some("five"));
    app.runtime.send(Event::SetRead { path: "a.rs".into(), part: None, read: true });
    // The agent writes, and the list and the text follow by themselves.
    r.write("b.rs", "agent\n");
    app.until("another file", |v| v.changed == 2 && v.read == 1);
    r.write("a.rs", &TEN.replace('5', "FIVE"));
    app.until("a new text, not read", |v| line(v, 4).as_deref() == Some("FIVE") && v.read == 0 && v.rows.iter().any(|r| r.again));
    // A point after which main was merged needs a merged tree.
    app.runtime.send(Event::SetRange(Range::new(Point::Commit(first), Point::Now)));
    app.until("another range", |v| v.range.as_ref().is_some_and(|r| matches!(r.from, Point::Commit(_))) && v.changed == 2 && !v.loading);
    app.runtime.shutdown();
    let after = inside(&r.at);
    let odd: Vec<_> = before.iter().filter(|b| !after.contains(b)).chain(after.iter().filter(|a| !before.contains(a))).map(|f| (&f.0, f.1.len(), f.2)).collect();
    assert!(odd.is_empty(), "the repository was written to: {odd:#?}");
    assert_eq!(std::fs::read_dir(app.support.join("reviews")).unwrap().count(), 1);
    // The next time it goes on.
    let app = App::open(&r);
    app.until("the same review", |v| v.phase == Phase::Review && line(v, 4).is_some());
}

#[test]
fn what_git_ignores_is_not_listened_to() {
    let r = Repository::new(&[("a.rs", TEN), (".gitignore", "build/\n")]);
    r.write("build/x", "0");
    r.git("switch -q -c fix");
    r.write("a.rs", "1\n");
    let app = App::open(&r);
    app.until("a proposal", |v| v.changed == 1 && !v.loading);
    // Events from before the watch began may still come.
    std::thread::sleep(Duration::from_millis(400));
    let start = Instant::now();
    let mut busy = 0;
    while start.elapsed() < Duration::from_millis(600) {
        r.write("build/x", &busy.to_string());
        if app.runtime.view().loading {
            busy += 1;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(busy, 0);
}

#[test]
fn a_branch_that_is_being_rebased_is_still_that_branch() {
    let r = Repository::new(&[("a.rs", "1\n")]);
    r.git("switch -qc fix");
    r.commit("ours", &[("a.rs", "2\n")]);
    r.git("switch -q main");
    r.commit("theirs", &[("a.rs", "3\n")]);
    r.git("switch -q fix");
    // It stops at the conflict, beside the branch.
    r.git("rebase -q main");
    assert_eq!(r.git("rev-parse --abbrev-ref HEAD"), "HEAD");
    assert_eq!(r.list(Point::Head, Point::Now).repo.branch.as_deref(), Some("fix"));
}
