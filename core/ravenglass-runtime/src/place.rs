//! Puts a merge request into a folder of its own.
//!
//! This is the one place where a repository is written to, because the user
//! asked for this very thing: the request's commits are fetched, with the
//! branch it goes to, and a worktree is added beside the repository. No
//! branch of the user's, no file of another worktree and no setting is
//! touched, and nothing that came with the request is run: hooks are off.
//!
//! If the user has no copy of the project and wants it fetched, a repository
//! of the program's own is made for it, in the program's folder.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use ravenglass_app::requests::remote_for;
use ravenglass_app::{PlaceError, Placed, PlacedState, Remote, Request};

use crate::git::{Failed, Git, program, text};

/// Fetching may take long, but not for ever: a server may just not answer.
const PATIENCE: Duration = Duration::from_secs(300);
/// The same for a whole project, with all its history.
const PATIENCE_FOR_ALL: Duration = Duration::from_secs(3600);
/// Whether a server lets git in is known soon.
const PATIENCE_FOR_A_WORD: Duration = Duration::from_secs(20);

/// Git that may write, in the folder `at`.
struct Writer<'a> {
    program: &'a Path,
    at: PathBuf,
    patience: Duration,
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
                Ok(None) if begun.elapsed() < self.patience => std::thread::sleep(Duration::from_millis(5)),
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

/// One at a time for a project: the second finds what the first has brought.
fn turn(request: &Request) -> Arc<Mutex<()>> {
    static ALL: Mutex<BTreeMap<String, Arc<Mutex<()>>>> = Mutex::new(BTreeMap::new());
    ALL.lock().entry(format!("{}/{}", request.address, request.project).to_lowercase()).or_default().clone()
}

/// Where the program keeps its own copy of the request's project. `None`:
/// the names are not ones to make folders of.
fn own(request: &Request, support: &Path) -> Option<PathBuf> {
    let site = request.address.split_once("://")?.1.replace([':', '/'], "-");
    let site = site.trim_matches(['-', '.']);
    let is_good = |part: &str| !part.is_empty() && !part.starts_with('.') && !part.contains(|c: char| c.is_control());
    (is_good(site) && request.project.split('/').all(is_good)).then(|| support.join("projects").join(site).join(&request.project))
}

/// The first of the folders that is a copy of the request's project, or the
/// program's own copy; and the remote that is the project. Nothing else is
/// looked at: the user is asked instead.
fn copy_of(request: &Request, folders: &[String], support: &Path) -> Option<(Git, Remote)> {
    let look = |folder: &Path| {
        let (git, _) = Git::open(folder.to_str()?).ok()?;
        let remote = remote_for(&git.remotes(), request)?.clone();
        Some((git, remote))
    };
    folders.iter().find_map(|f| look(Path::new(f))).or_else(|| {
        let at = own(request, support).filter(|at| at.join(".git").is_dir())?;
        // One that never came whole is as good as none.
        look(&at).filter(|(git, _)| git.ask(&["for-each-ref", "--count=1", "refs/ravenglass"]).is_ok_and(|s| !s.is_empty()))
    })
}

pub(crate) fn place(request: &Request, folders: &[String], support: &Path) -> Result<Placed, PlaceError> {
    let turn = turn(request);
    let _turn = turn.lock();
    let (git, remote) = copy_of(request, folders, support).ok_or(PlaceError::NoCopy)?;
    put(&git, &remote, request, PATIENCE).map_err(|e| PlaceError::Failed(e.0))
}

/// Puts a request into a copy of its project that is made for it, for the
/// user has none. Git gets in as it does for the user: over ssh if it can,
/// or else over https.
pub(crate) fn copy(request: &Request, ssh: Option<&str>, support: &Path) -> Result<Placed, PlaceError> {
    let turn = turn(request);
    let _turn = turn.lock();
    let failed = |e: Failed| PlaceError::Failed(e.0);
    // Another window may have brought it meanwhile.
    if let Some((git, remote)) = copy_of(request, &[], support) {
        return put(&git, &remote, request, PATIENCE).map_err(failed);
    }
    let at = own(request, support).ok_or_else(|| PlaceError::Failed(format!("{} is not a name of a project", request.project)))?;
    std::fs::create_dir_all(&at).map_err(|e| PlaceError::Failed(e.to_string()))?;
    let made = make(&at, request, ssh).and_then(|(git, remote)| put(&git, &remote, request, PATIENCE_FOR_ALL));
    if made.is_err() {
        // Half a project is of no use, and may be large.
        let _ = std::fs::remove_dir_all(&at);
    }
    made.map_err(failed)
}

/// An empty repository that knows where its project is.
fn make(at: &Path, request: &Request, ssh: Option<&str>) -> Result<(Git, Remote), Failed> {
    let program = program().ok_or_else(|| Failed("no git".into()))?;
    let url = format!("{}/{}.git", request.address, request.project);
    let writer = |patience| Writer { program, at: at.into(), patience };
    let head = format!("refs/merge-requests/{}/head", request.number);
    // The remote has the address the project is known by; the way there is
    // a setting beside it.
    let instead = |way: &str| format!("url.{way}.insteadOf");
    let mut said = Vec::new();
    let mut ways = ssh.map(Some).into_iter().chain([None]);
    let way = ways.find(|way| {
        let setting = way.map(|w| format!("{}={url}", instead(w)));
        let mut args: Vec<&str> = setting.iter().flat_map(|s| ["-c", s]).collect();
        args.extend(["ls-remote", "--quiet", "--end-of-options", &url, &head]);
        writer(PATIENCE_FOR_A_WORD).ask(&args).map_err(|e| said.push(reason(&e.0))).is_ok()
    });
    let way = way.ok_or_else(|| Failed(said.join("\n")))?;
    let writer = writer(PATIENCE);
    writer.ask(&["init", "--quiet", "--template="])?;
    writer.ask(&["config", "remote.origin.url", &url])?;
    writer.ask(&["config", "remote.origin.fetch", "+refs/heads/*:refs/remotes/origin/*"])?;
    if let Some(way) = way {
        writer.ask(&["config", &instead(way), &url])?;
    }
    let (git, _) = Git::open(at.to_str().ok_or_else(|| Failed("the folder has a strange name".into()))?).map_err(|e| Failed(format!("{e:?}")))?;
    Ok((git, Remote { name: "origin".into(), url }))
}

/// The line that says why git wasn't let in, of the many it says.
fn reason(said: &str) -> String {
    const NOTHING: [&str; 5] = ["Warning:", "**", "fatal: Could not read from remote", "Please make sure", "and the repository exists"];
    let line = said.lines().map(str::trim).find(|l| !l.is_empty() && !NOTHING.iter().any(|n| l.starts_with(n))).unwrap_or(said);
    line.strip_prefix("fatal: ").unwrap_or(line).to_string()
}

fn put(git: &Git, remote: &Remote, request: &Request, patience: Duration) -> Result<Placed, Failed> {
    let program = program().ok_or_else(|| Failed("no git".into()))?;
    let writer = Writer { program, at: git.root.clone(), patience };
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
    let main = if git.common_dir.file_name().is_some_and(|f| f == ".git") { git.common_dir.parent().unwrap_or(&git.common_dir) } else { &git.common_dir };
    let mut home = main.as_os_str().to_owned();
    home.push(".worktrees");
    let short = if name == "origin" { format!("mr-{n}") } else { format!("mr-{}-{n}", name.replace('/', "-")) };
    let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.into());
    // The folder we made for it is the one that is read: it goes on there,
    // whoever else has the latest version.
    let is_made_for_it = |p: &Path| {
        let called = p.file_name().unwrap_or_default().to_string_lossy();
        p.parent() == Some(&real(Path::new(&home))) && called.strip_prefix(&short).is_some_and(|rest| rest.is_empty() || rest.strip_prefix('-').is_some_and(|i| i.parse::<u32>().is_ok()))
    };
    if let Some(t) = all.iter().find(|t| t.branch.is_none() && real(&t.path) == real(&git.root) && is_made_for_it(&real(&t.path))) {
        return renew(git, program, t, &latest, before.as_deref()).map(|state| placed(&t.path, None, state));
    }

    // Its branch is worked on in a worktree: that is the folder to read.
    let work = all.iter().skip(1).find(|t| t.branch.is_some() && t.branch == request.source && t.path.is_dir() && has(&t.head, &latest));
    if let Some(t) = work {
        return Ok(placed(&t.path, t.branch.clone(), PlacedState::Same));
    }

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
    let there = Writer { program, at: t.path.clone(), patience: PATIENCE };
    let is_ours = before == Some(&*t.head) || git.is(&["merge-base", "--is-ancestor", &t.head, latest]);
    let is_clean = there.ask(&["--no-optional-locks", "status", "--porcelain", "--untracked-files=no"])?.is_empty();
    if t.branch.is_some() || !is_ours || !is_clean {
        return Ok(PlacedState::Kept);
    }
    // A new file of the user's in the way: git says so and does nothing.
    Ok(there.ask(&["checkout", "--quiet", "--detach", latest]).map_or(PlacedState::Kept, |_| PlacedState::Moved))
}
