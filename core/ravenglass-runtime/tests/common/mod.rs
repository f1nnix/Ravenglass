//! Repositories made for a test, and the core running over them.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ravenglass_app::*;
use ravenglass_runtime::git::Git;
use ravenglass_runtime::{Runtime, Ui};
use tempfile::TempDir;

pub struct Repository {
    pub _keep: TempDir,
    pub at: PathBuf,
}

impl Repository {
    /// `main` with a commit of `files`.
    pub fn new(files: &[(&str, &str)]) -> Repository {
        let keep = tempfile::tempdir().unwrap();
        let at = keep.path().canonicalize().unwrap().join("repo");
        std::fs::create_dir(&at).unwrap();
        let r = Repository { _keep: keep, at };
        r.git("init -q -b main");
        r.commit("begin", files);
        r
    }

    pub fn git(&self, args: &str) -> String {
        run(&self.at, &args.split(' ').collect::<Vec<_>>())
    }

    pub fn write(&self, path: &str, text: &str) {
        let p = self.at.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    pub fn commit(&self, what: &str, files: &[(&str, &str)]) -> String {
        for (p, t) in files {
            self.write(p, t);
        }
        self.git("add -A");
        run(&self.at, &["commit", "-q", "--allow-empty", "-m", what]);
        self.git("rev-parse HEAD")
    }

    pub fn list(&self, from: Point, to: Point) -> Listing {
        Git::open(self.at.to_str().unwrap()).unwrap().0.list(&Range::new(from, to)).unwrap()
    }

    /// `M a.rs`, `R b.rs < a.rs`
    pub fn changes(&self, from: Point, to: Point) -> Vec<String> {
        said(&self.list(from, to))
    }
}

pub fn said(l: &Listing) -> Vec<String> {
    l.changes.iter().map(|c| format!("{} {}{}", c.status.letter(), c.path, c.old_path.as_ref().map(|o| format!(" < {o}")).unwrap_or_default())).collect()
}

pub fn run(at: &Path, args: &[&str]) -> String {
    // After a commit git looks after its files in the background, and its lock
    // would be taken for something the app wrote.
    let out = Command::new("git")
        .args(["-c", "maintenance.auto=false"])
        .args(["-c", "user.name=T", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false", "-c", "protocol.file.allow=always"])
        .args(args)
        .current_dir(at)
        .output()
        .unwrap();
    assert!(out.status.success() || matches!(args[0], "merge" | "rebase"), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

pub struct Quiet;
impl Ui for Quiet {
    fn render(&self) {}
}

pub struct App {
    pub runtime: Runtime,
    pub support: PathBuf,
}

impl App {
    pub fn open(r: &Repository) -> App {
        let support = r.at.parent().unwrap().join("support");
        let runtime = Runtime::start(support.clone(), Arc::new(Quiet));
        runtime.send(Event::Open { path: r.at.to_str().unwrap().into(), range: None });
        App { runtime, support }
    }

    pub fn until(&self, what: &str, is: impl Fn(&ViewModel) -> bool) -> ViewModel {
        let start = Instant::now();
        loop {
            let v = self.runtime.view();
            if is(&v) {
                return v;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "never: {what}; it is {v:?}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}
