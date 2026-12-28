//! Puts a merge request into a folder of its own.
//!
//! This is the one place where a repository is written to, because the user
//! asked for this very thing: the request's commits are fetched, with the
//! branch it goes to, and a worktree is added beside the repository. No
//! branch of the user's, no file of another worktree and no setting is
//! touched, and nothing that came with the request is run: hooks are off.

use std::collections::BTreeSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use ravenglass_app::requests::remote_for;
use ravenglass_app::{PlaceError, Placed, PlacedState, Remote, Request};

use crate::git::{Failed, Git, program, text};

/// Fetching may take long, but not for ever: a server may just not answer.
const PATIENCE: Duration = Duration::from_secs(300);

/// Git that may write, in the folder `at`.
struct Writer<'a> {
    program: &'a Path,
    at: PathBuf,
}

impl Writer<'_> {
    fn ask(&self, args: &[&str]) -> Result<String, Failed> {
        let mut c = Command::new(self.program);
        c.args(["-c", "core.hooksPath=/dev/null", "-c", "core.fsmonitor=false", "-c", "core.quotePath=false", "-c", "submodule.recurse=false", "-C"]).arg(&self.at).args(args);
        for (key, _) in std::env::vars_os() {
            if key.to_string_lossy().starts_with("GIT_") {
                c.env_remove(key);
            }
        }
        // A program from the Finder has a short PATH, without what git calls
        // for large files and for passwords.
        let path = std::env::var("PATH").unwrap_or_default();
        c.env("PATH", format!("{path}:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin"));
        // Nobody would see a question.
        c.env("GIT_TERMINAL_PROMPT", "0").env("SSH_ASKPASS_REQUIRE", "never").env("LC_ALL", "C");
        let mut child = c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| Failed(e.to_string()))?;
        let read = |from: Option<Box<dyn Read + Send>>| {
            std::thread::spawn(move || {
                let mut all = Vec::new();
                let _ = from.map(|mut f| f.read_to_end(&mut all));
                all
            })
        };
        let said = read(child.stdout.take().map(|s| Box::new(s) as _));
        let complained = read(child.stderr.take().map(|s| Box::new(s) as _));
        let begun = Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if begun.elapsed() < PATIENCE => std::thread::sleep(Duration::from_millis(5)),
                Ok(None) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(Failed("The server didn’t answer".into()));
                }
                Err(e) => return Err(Failed(e.to_string())),
            }
        };
        if status.success() { Ok(text(&said.join().unwrap_or_default())) } else { Err(Failed(text(&complained.join().unwrap_or_default()))) }
    }
}

/// A line of `git worktree list`.
#[derive(Debug, Default)]
struct Tree {
    path: PathBuf,
    head: String,
    branch: Option<String>,
}

fn trees(said: &str) -> Vec<Tree> {
    let mut out: Vec<Tree> = Vec::new();
    for line in said.split('\0') {
        let (key, value) = line.split_once(' ').unwrap_or((line, ""));
        match (key, out.last_mut()) {
            ("worktree", _) => out.push(Tree { path: value.into(), ..Tree::default() }),
            ("HEAD", Some(t)) => t.head = value.into(),
            ("branch", Some(t)) => t.branch = value.strip_prefix("refs/heads/").map(str::to_string),
            _ => {}
        }
    }
    out
}

/// It can be a part of a branch's name, and means nothing else to git.
fn is_name(s: &str) -> bool {
    !s.is_empty() && !s.contains("..") && !s.contains(|c: char| c.is_control() || " ~^:?*[\\".contains(c))
}

impl Git {
    /// Every address the remotes are known by.
    pub fn remotes(&self) -> Vec<Remote> {
        let mut out: Vec<Remote> = Vec::new();
        let mut add = |name: &str, url: &str| {
            let r = Remote { name: name.into(), url: url.into() };
            if !out.contains(&r) {
                out.push(r);
            }
        };
        // As it is written, and as git reads it (`url.….insteadOf`).
        for line in self.ask(&["config", "--get-regexp", r"^remote\..*\.url$"]).unwrap_or_default().lines() {
            if let Some((key, url)) = line.split_once(' ') {
                add(key.strip_prefix("remote.").and_then(|k| k.strip_suffix(".url")).unwrap_or(key), url);
            }
        }
        for line in self.ask(&["remote", "-v"]).unwrap_or_default().lines() {
            if let Some((name, url)) = line.split_once('\t') {
                add(name, url.trim_end_matches(" (fetch)").trim_end_matches(" (push)"));
            }
        }
        for r in out.clone() {
            if let Some(url) = behind_alias(&r.url) {
                out.push(Remote { url, ..r });
            }
        }
        out
    }
}

/// `git@work:shop/web.git`, where `work` is a name from the user's ssh
/// settings, with the real host in its place.
fn behind_alias(url: &str) -> Option<String> {
    let (user, rest) = url.split_once('@').filter(|_| !url.contains("://")).unwrap_or(("git", url));
    let (host, path) = rest.split_once(':')?;
    if host.is_empty() || host.contains(['.', '/']) || host.starts_with('-') || path.starts_with("//") {
        return None;
    }
    let out = Command::new("/usr/bin/ssh").args(["-G", host]).stdin(Stdio::null()).output().ok()?;
    let real = text(&out.stdout).lines().find_map(|l| l.strip_prefix("hostname ").map(str::to_string)).filter(|h| h != host)?;
    Some(format!("{user}@{real}:{path}"))
}

/// The first folder that is a copy of the request's project, and the remote
/// that is the project.
fn copy_of(request: &Request, folders: &[String], beside: bool) -> Option<(Git, Remote)> {
    let look = |folder: &Path| {
        let (git, _) = Git::open(folder.to_str()?).ok()?;
        let remote = remote_for(&git.remotes(), request)?.clone();
        Some((git, remote))
    };
    if let Some(found) = folders.iter().find_map(|f| look(Path::new(f))) {
        return Some(found);
    }
    // People keep their projects side by side. In the home folder itself the
    // system would ask about each of the user's documents.
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let parents: BTreeSet<&Path> = folders.iter().filter_map(|f| Path::new(f).parent()).filter(|p| Some(*p) != home.as_deref() && p.parent().is_some()).collect();
    let near = parents.into_iter().filter(|_| beside).filter_map(|p| std::fs::read_dir(p).ok()).flat_map(|d| d.flatten().take(300).map(|e| e.path()));
    near.filter(|p| p.join(".git").exists() && !folders.iter().any(|f| Path::new(f) == p)).find_map(|p| look(&p))
}

pub(crate) fn place(request: &Request, folders: &[String], beside: bool) -> Result<Placed, PlaceError> {
    let (git, remote) = copy_of(request, folders, beside).ok_or(PlaceError::NoCopy)?;
    put(&git, &remote, request).map_err(|e| PlaceError::Failed(e.0))
}

fn put(git: &Git, remote: &Remote, request: &Request) -> Result<Placed, Failed> {
    let program = program().ok_or_else(|| Failed("no git".into()))?;
    let writer = Writer { program, at: git.root.clone() };
    let (name, n) = (&remote.name, request.number);
    if !is_name(&request.target) || !is_name(name) {
        return Err(Failed(format!("{} is not a name of a branch", request.target)));
    }
    let target = format!("refs/remotes/{name}/{}", request.target);
    // Not among the remote's branches: there `fetch --prune` would drop it.
    let head = format!("refs/ravenglass/{name}/{n}");
    let before = git.id(&head);
    let fetch = |refs: &[String]| {
        let mut args = vec!["fetch", "--quiet", "--no-tags", "--no-write-fetch-head", "--no-auto-maintenance", "--no-recurse-submodules", "--end-of-options", name];
        args.extend(refs.iter().map(String::as_str));
        writer.ask(&args)
    };
    let of_target = format!("+refs/heads/{}:{target}", request.target);
    let of_head = format!("+refs/merge-requests/{n}/head:{head}");
    if request.is_open {
        fetch(&[of_target, of_head])?;
    } else {
        // The branch it was merged into may be gone since.
        fetch(&[of_head])?;
        let _ = fetch(&[of_target]);
    }
    let latest = git.id(&head).ok_or_else(|| Failed(format!("{head} is not here")))?;
    let placed = |root: &Path, branch: Option<String>, state| {
        let root = std::fs::canonicalize(root).unwrap_or_else(|_| root.into()).to_string_lossy().into_owned();
        Placed { root, branch, target: target.clone(), state }
    };
    let has = |new: &str, old: &str| git.is(&["merge-base", "--is-ancestor", old, new]);

    let all = trees(&writer.ask(&["worktree", "list", "--porcelain", "-z"])?);
    // Its branch is worked on in a worktree: that is the folder to read.
    let work = all.iter().skip(1).find(|t| t.branch.is_some() && t.branch == request.source && t.path.is_dir() && has(&t.head, &latest));
    if let Some(t) = work {
        return Ok(placed(&t.path, t.branch.clone(), PlacedState::Same));
    }

    let main = if git.common_dir.file_name().is_some_and(|f| f == ".git") { git.common_dir.parent().unwrap_or(&git.common_dir) } else { &git.common_dir };
    let mut home = main.as_os_str().to_owned();
    home.push(".worktrees");
    let short = if name == "origin" { format!("mr-{n}") } else { format!("mr-{}-{n}", name.replace('/', "-")) };
    let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.into());
    let mut at = Path::new(&home).join(&short);
    for i in 2..100 {
        match all.iter().find(|t| real(&t.path) == real(&at)) {
            Some(t) if t.path.is_dir() => return renew(git, program, t, &latest, before.as_deref()).map(|state| placed(&t.path, t.branch.clone(), state)),
            // The folder was thrown away, git still remembers it.
            Some(_) => break,
            None if !at.exists() => break,
            // Something else is called so.
            None => at = Path::new(&home).join(format!("{short}-{i}")),
        }
    }
    let to = at.to_str().ok_or_else(|| Failed("the folder has a strange name".into()))?;
    writer.ask(&["worktree", "add", "--quiet", "--force", "--detach", to, &latest])?;
    Ok(placed(&at, None, PlacedState::Made))
}

/// Brings our folder to the latest version, unless there is something in it
/// that would be lost from sight: changed files, or commits of its own.
fn renew(git: &Git, program: &Path, t: &Tree, latest: &str, before: Option<&str>) -> Result<PlacedState, Failed> {
    if t.head == latest || git.is(&["merge-base", "--is-ancestor", latest, &t.head]) {
        return Ok(PlacedState::Same);
    }
    let there = Writer { program, at: t.path.clone() };
    let is_ours = before == Some(&*t.head) || git.is(&["merge-base", "--is-ancestor", &t.head, latest]);
    let is_clean = there.ask(&["--no-optional-locks", "status", "--porcelain", "--untracked-files=no"])?.is_empty();
    if t.branch.is_some() || !is_ours || !is_clean {
        return Ok(PlacedState::Kept);
    }
    // A new file of the user's in the way: git says so and does nothing.
    Ok(there.ask(&["checkout", "--quiet", "--detach", latest]).map_or(PlacedState::Kept, |_| PlacedState::Moved))
}
