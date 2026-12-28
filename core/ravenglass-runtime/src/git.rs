//! Asking git, so that it never writes. ([`crate::place`] is what writes.)
//!
//! An agent works in the same repository, so every command runs without
//! optional locks (git would refresh the index), without the file system
//! monitor (git would start one), without fetching what a partial clone
//! lacks, and with a folder of our own for new objects: the one thing that
//! is made at all, a merged tree ([`crate::range`]), goes there.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};

use parking_lot::RwLock;
use ravenglass_app::{Branch, Commit, OpenError, Points, Repo};

use crate::blobs::Blobs;

pub struct Git {
    program: PathBuf,
    pub root: PathBuf,
    pub git_dir: PathBuf,
    pub common_dir: PathBuf,
    objects: PathBuf,
    scratch: Scratch,
    pub(crate) blobs: Blobs,
    /// Folders and files git ignores, as of the last listing: the watcher
    /// doesn't listen to them.
    pub(crate) ignored: RwLock<Vec<PathBuf>>,
}

/// A folder that is removed when it isn't needed.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Scratch {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!("ravenglass-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        let path = std::env::temp_dir().join(name);
        let _ = std::fs::create_dir_all(&path);
        Scratch(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The git to use. Apple's `/usr/bin/git` only looks for the real one, which
/// takes longer than most of our questions, so that one comes last.
pub(crate) fn program() -> Option<&'static PathBuf> {
    static FOUND: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOUND
        .get_or_init(|| {
            let known = ["/opt/homebrew/bin/git", "/usr/local/bin/git", "/var/db/xcode_select_link/usr/bin/git", "/Library/Developer/CommandLineTools/usr/bin/git"].map(PathBuf::from);
            let path = std::env::var_os("PATH").unwrap_or_default();
            let on_path = std::env::split_paths(&path).map(|d| d.join("git")).filter(|p| p != Path::new("/usr/bin/git"));
            let found = known.into_iter().chain(on_path).find(|p| p.is_file());
            found.or_else(|| Command::new("/usr/bin/git").arg("--version").output().ok().filter(|o| o.status.success()).map(|_| "/usr/bin/git".into()))
        })
        .as_ref()
}

fn command(program: &Path, at: &Path) -> Command {
    with_options(Command::new(program), at)
}

fn with_options(mut c: Command, at: &Path) -> Command {
    c.args(["--no-optional-locks", "-c", "core.fsmonitor=false", "-c", "core.quotePath=false", "-c", "log.showSignature=false", "-C"]).arg(at);
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_") {
            c.env_remove(key);
        }
    }
    c.env("GIT_OPTIONAL_LOCKS", "0").env("GIT_NO_LAZY_FETCH", "1").env("GIT_TERMINAL_PROMPT", "0").env("LC_ALL", "C");
    c.stdin(Stdio::null());
    c
}

/// What git said when it couldn't.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failed(pub String);

pub type Answer<T> = Result<T, Failed>;

pub(crate) fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).trim_end_matches('\n').to_string()
}

pub(crate) const COMMIT: &str = "--format=%H%x00%s%x00%an%x00%ct";

pub(crate) fn commit(line: &str) -> Option<Commit> {
    let mut parts = line.split('\0').map(str::to_string);
    Some(Commit { id: parts.next().filter(|i| !i.is_empty())?, subject: parts.next()?, author: parts.next()?, time: parts.next()?.trim().parse().ok()? })
}

impl Git {
    pub fn open(path: &str) -> Result<(Git, Repo), OpenError> {
        let program = program().ok_or(OpenError::NoGit)?;
        let mut at = std::fs::canonicalize(path).map_err(|_| OpenError::NoFolder)?;
        if at.is_file() {
            at.pop();
        }
        let out = command(program, &at)
            .args(["rev-parse", "--path-format=absolute", "--show-toplevel", "--git-dir", "--git-common-dir", "--git-path", "objects"])
            .output()
            .map_err(|e| OpenError::Failed(e.to_string()))?;
        if !out.status.success() {
            let said = text(&out.stderr);
            return Err(if said.contains("not a git repository") || said.contains("must be run in a work tree") { OpenError::NotARepository } else { OpenError::Failed(said) });
        }
        let said = text(&out.stdout);
        let mut lines = said.lines().map(PathBuf::from);
        let mut next = || lines.next().ok_or_else(|| OpenError::Failed(said.clone()));
        let (root, git_dir, common_dir, objects) = (next()?, next()?, next()?, next()?);
        let git = Git { program: program.clone(), root, git_dir, common_dir, objects, scratch: Scratch::new(), blobs: Blobs::default(), ignored: RwLock::default() };
        let repo = git.repo();
        Ok((git, repo))
    }

    pub(crate) fn command(&self) -> Command {
        self.prepared(command(&self.program, &self.root))
    }

    /// For the one command that makes objects. If one of them is already in
    /// the repository, git renews the time of its file there, even though it
    /// is asked to write elsewhere. So the system doesn't let it.
    /// `None`: there is nothing to forbid it with.
    pub(crate) fn command_without_writing(&self) -> Option<Command> {
        const FORBID: &str = r#"(version 1)(allow default)(deny file-write* (subpath (param "A")) (subpath (param "B")) (subpath (param "C")))"#;
        let sandbox = Path::new("/usr/bin/sandbox-exec");
        if !sandbox.is_file() {
            return None;
        }
        let mut c = Command::new(sandbox);
        for (name, path) in [("A", &self.root), ("B", &self.git_dir), ("C", &self.common_dir)] {
            let real = std::fs::canonicalize(path).ok()?;
            c.arg("-D").arg(format!("{name}={}", real.to_str()?));
        }
        c.args(["-p", FORBID]).arg(&self.program);
        Some(self.prepared(with_options(c, &self.root)))
    }

    fn prepared(&self, mut c: Command) -> Command {
        // The list is split at colons unless a path is in quotes.
        let objects = self.objects.to_string_lossy();
        let quoted = if objects.contains([':', '"', '\\']) { format!("\"{}\"", objects.replace('\\', "\\\\").replace('"', "\\\"")) } else { objects.into_owned() };
        c.env("GIT_OBJECT_DIRECTORY", &self.scratch.0).env("GIT_ALTERNATE_OBJECT_DIRECTORIES", quoted);
        c
    }

    pub(crate) fn bytes(&self, args: &[&str]) -> Answer<Vec<u8>> {
        let out = self.command().args(args).output().map_err(|e| Failed(e.to_string()))?;
        if out.status.success() { Ok(out.stdout) } else { Err(Failed(text(&out.stderr))) }
    }

    pub(crate) fn ask(&self, args: &[&str]) -> Answer<String> {
        self.bytes(args).map(|b| text(&b))
    }

    /// The exit code answers.
    pub(crate) fn is(&self, args: &[&str]) -> bool {
        self.command().args(args).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
    }

    /// The commit a revision names.
    pub(crate) fn id(&self, rev: &str) -> Option<String> {
        self.ask(&["rev-parse", "--verify", "--quiet", "--end-of-options", &format!("{rev}^{{commit}}")]).ok().filter(|i| !i.is_empty())
    }

    pub fn commit(&self, rev: &str) -> Option<Commit> {
        let id = self.id(rev)?;
        commit(&self.ask(&["log", "-1", COMMIT, &id]).ok()?)
    }

    /// The full name of the branch checked out, `None` if there is none.
    pub(crate) fn branch(&self) -> Option<String> {
        // While it is rebased git stands beside it.
        let rebased = || ["rebase-merge", "rebase-apply"].iter().find_map(|d| std::fs::read_to_string(self.git_dir.join(d).join("head-name")).ok());
        self.ask(&["symbolic-ref", "--quiet", "HEAD"]).ok().or_else(|| rebased().map(|n| n.trim().to_string()).filter(|n| n.starts_with("refs/heads/")))
    }

    pub fn repo(&self) -> Repo {
        let (branch, head) = std::thread::scope(|s| {
            let head = s.spawn(|| self.id("HEAD"));
            (self.branch(), head.join().ok().flatten())
        });
        Repo {
            root: self.root.to_string_lossy().into_owned(),
            name: self.root.file_name().map_or_else(|| "/".into(), |n| n.to_string_lossy().into_owned()),
            branch: branch.map(|b| b.strip_prefix("refs/heads/").unwrap_or(&b).to_string()),
            head,
        }
    }

    pub fn points(&self) -> Points {
        std::thread::scope(|s| {
            let commits = s.spawn(|| self.ask(&["log", "--first-parent", "--no-merges", "-n", "300", COMMIT, "HEAD"]).unwrap_or_default().lines().filter_map(commit).collect::<Vec<_>>());
            let tags = s.spawn(|| {
                let said = self.ask(&["for-each-ref", "--sort=-creatordate", "--count=100", "--format=%(refname:strip=2)%00%(creatordate:unix)", "refs/tags"]).unwrap_or_default();
                said.lines().filter_map(|l| l.split_once('\0')).map(|(n, t)| (n.to_string(), t.parse().unwrap_or(0))).collect()
            });
            let branches = s.spawn(|| self.branches());
            let fork = self.fork(&ravenglass_app::Point::Now);
            let own = fork.as_ref().and_then(|f| self.ask(&["rev-list", "--first-parent", "--no-merges", "--count", "HEAD", &format!("^{}", f.base)]).ok()?.parse().ok()).unwrap_or(0);
            Points { main: fork.map(|f| f.name), own, commits: commits.join().unwrap_or_default(), branches: branches.join().unwrap_or_default(), tags: tags.join().unwrap_or_default() }
        })
    }

    fn branches(&self) -> Vec<Branch> {
        let format = "--format=%(refname)%00%(refname:short)%00%(committerdate:unix)%00%(HEAD)%00%(worktreepath)%00%(symref)";
        let said = self.ask(&["for-each-ref", "--sort=-committerdate", "--count=400", format, "refs/heads", "refs/remotes"]).unwrap_or_default();
        let branch = |line: &str| {
            let p: Vec<&str> = line.split('\0').collect();
            let [full, name, time, head, folder, alias] = p[..] else { return None };
            if !alias.is_empty() {
                return None;
            }
            let folder = (!folder.is_empty() && Path::new(folder) != self.root).then(|| folder.to_string());
            Some(Branch { full: full.into(), name: name.into(), time: time.parse().unwrap_or(0), current: head == "*", folder })
        };
        said.lines().filter_map(branch).collect()
    }
}
