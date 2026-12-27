//! From what the comparison begins, so that only this branch's work is in it.
//!
//! If main was merged into the branch, its commits came in after the point
//! the reader chose, and they aren't the branch's work. So the beginning is
//! not that point but the point with main as it was last taken in: for the
//! whole branch, simply that state of main; for a later point, the two
//! merged, which git does in memory.

use std::collections::HashMap;

use ravenglass_app::{ListError, Point};

use crate::git::Git;

/// What the main branch may be called, and the one people branch from
/// where main only gets releases.
const MAIN: [&str; 3] = ["main", "master", "trunk"];
const DEVELOP: [&str; 3] = ["develop", "development", "dev"];

/// Where a branch and main were last one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Fork {
    /// `main`, or `origin/main` for main itself.
    pub name: String,
    /// The commit.
    pub base: String,
    /// The tree to compare with: the commit, or several merged.
    pub tree: String,
}

/// The beginning of a comparison.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Base {
    pub tree: String,
    /// The commit it is said to begin at.
    pub commit: Option<String>,
    pub main: Option<String>,
    /// Commits that aren't counted as the range's.
    pub without: Vec<String>,
}

impl Git {
    /// The revision(s) the second point stands for. During a merge that
    /// isn't committed yet there are two.
    fn tips(&self, to: &Point) -> Vec<String> {
        match to {
            Point::Now if self.git_dir.join("MERGE_HEAD").is_file() => vec!["HEAD".into(), "MERGE_HEAD".into()],
            Point::Commit(id) | Point::Rev(id) | Point::Branch(id) | Point::Before(id) => vec![id.clone()],
            Point::Now | Point::Head | Point::Fork => vec!["HEAD".into()],
        }
    }

    pub(crate) fn merge_bases(&self, a: &str, tips: &[String]) -> Vec<String> {
        let mut args = vec!["merge-base", "--all", a];
        args.extend(tips.iter().map(String::as_str));
        self.ask(&args).map(|s| s.lines().map(str::to_string).collect()).unwrap_or_default()
    }

    fn is_ancestor(&self, a: &str, b: &str) -> bool {
        a == b || self.is(&["merge-base", "--is-ancestor", a, b])
    }

    /// Where the branch of `to` left main, or last took it in.
    pub(crate) fn fork(&self, to: &Point) -> Option<Fork> {
        let tips = self.tips(to);
        let branch = match to {
            Point::Branch(full) => Some(full.clone()),
            Point::Now | Point::Head | Point::Fork => self.branch(),
            _ => None,
        };
        let short = branch.as_deref().and_then(|b| b.strip_prefix("refs/heads/")).unwrap_or_default().to_string();
        let mut patterns = Vec::new();
        for name in MAIN.iter().chain(&DEVELOP) {
            patterns.push(format!("refs/heads/{name}"));
            patterns.push(format!("refs/remotes/*/{name}"));
        }
        let mut args = vec!["for-each-ref", "--format=%(refname)%00%(symref)", "refs/remotes/*/HEAD"];
        args.extend(patterns.iter().map(String::as_str));
        let refs = self.ask(&args).unwrap_or_default();
        let mut known: Vec<String> = Vec::new();
        let mut mains: Vec<String> = MAIN.iter().map(|m| m.to_string()).collect();
        for line in refs.lines() {
            let (name, alias) = line.split_once('\0').unwrap_or((line, ""));
            // `origin/HEAD` says which branch is the main one there.
            let name = if alias.is_empty() { name } else { alias };
            if !alias.is_empty()
                && let Some(m) = bare(alias)
            {
                mains.push(m.to_string());
                let local = format!("refs/heads/{m}");
                if self.is(&["show-ref", "--verify", "--quiet", &local]) {
                    known.push(local);
                }
            }
            known.push(name.to_string());
        }
        known.sort();
        known.dedup();
        let is_main = |n: &str| mains.iter().any(|m| m == n);
        if is_main(&short) || DEVELOP.contains(&&*short) {
            // Main itself: what isn't in the one it is pushed to.
            known.retain(|k| k.starts_with("refs/remotes/") && bare(k) == Some(&short));
        } else {
            known.retain(|k| Some(k) != branch.as_ref());
        }
        let bases: Vec<(String, Vec<String>)> = std::thread::scope(|s| {
            let asked: Vec<_> = known.iter().map(|k| (k, s.spawn(|| self.merge_bases(k, &tips)))).collect();
            asked.into_iter().filter_map(|(k, t)| Some((k.clone(), t.join().ok().filter(|b| !b.is_empty())?))).collect()
        });
        // The closest one: a main that wasn't pulled for long has an old base.
        let mut far: HashMap<&str, u64> = HashMap::new();
        for (_, b) in &bases {
            if !far.contains_key(&*b[0]) {
                let mut args = vec!["rev-list".to_string(), "--count".into()];
                args.extend(tips.iter().cloned());
                args.push(format!("^{}", b[0]));
                let count = self.ask(&args.iter().map(String::as_str).collect::<Vec<_>>()).ok().and_then(|n| n.parse().ok());
                far.insert(&b[0], count.unwrap_or(u64::MAX));
            }
        }
        let closest = |develop: bool| {
            let of_kind = |k: &str| bare(k).is_some_and(is_main) != develop;
            bases.iter().filter(|(k, _)| of_kind(k)).min_by_key(|(k, b)| (far[&*b[0]], !k.starts_with("refs/heads/")))
        };
        let (main, develop) = (closest(false), closest(true));
        let found = match (main, develop) {
            (Some(m), Some(d)) if far[&*d.1[0]] < far[&*m.1[0]] && self.left(&d.0, &d.1[0]) => d,
            (Some(m), _) => m,
            (None, d) => d?,
        };
        let name = if is_main(&short) || DEVELOP.contains(&&*short) { found.0.strip_prefix("refs/remotes/") } else { bare(&found.0) };
        let tree = match &found.1[..] {
            // They were merged both ways: what both had is what was common.
            [a, b, ..] => self.merged(a, b),
            _ => found.1[0].clone(),
        };
        Some(Fork { name: name.unwrap_or(&found.0).to_string(), base: found.1[0].clone(), tree })
    }

    /// Whether a branch was begun at this commit of `develop`; the other way
    /// for it to be common is that the branch was merged there to be tried.
    fn left(&self, develop: &str, at: &str) -> bool {
        self.ask(&["rev-list", "--first-parent", "--max-count=20000", develop]).is_ok_and(|s| s.lines().any(|l| l == at))
    }

    /// The tree of two commits merged; where they disagree, `b`'s.
    fn merged(&self, a: &str, b: &str) -> String {
        for extra in [&["-X", "theirs"][..], &[]] {
            // Without the ban, `a` alone: a few strange lines are better than
            // a repository that was written to.
            let Some(mut c) = self.command_without_writing() else { break };
            c.args(["merge-tree", "--write-tree", "--no-messages", "--allow-unrelated-histories"]).args(extra).args([a, b]);
            // 1: with conflicts, but there is a tree.
            if let Ok(out) = c.output().map_err(|e| log::warn!("{e}"))
                && matches!(out.status.code(), Some(0 | 1))
                && let Some(tree) = String::from_utf8_lossy(&out.stdout).lines().next().filter(|t| t.len() >= 40)
            {
                return tree.to_string();
            }
        }
        a.to_string()
    }

    /// The tree of nothing.
    fn nothing(&self) -> String {
        self.ask(&["hash-object", "-t", "tree", "/dev/null"]).unwrap_or_else(|_| "4b825dc642cb6eb9a060e54bf8d69288fbee4904".into())
    }

    pub(crate) fn base(&self, from: &Point, to: &Point) -> Result<Base, ListError> {
        let gone = || ListError::NoPoint(from.clone());
        let id = |rev: &str| self.id(rev).ok_or_else(gone);
        let whole = |f: Fork| Base { tree: f.tree, commit: Some(f.base.clone()), main: Some(f.name), without: vec![f.base] };
        if *to != Point::Now {
            let tip = &self.tips(to)[0];
            self.id(tip).ok_or_else(|| ListError::NoPoint(to.clone()))?;
        }
        match from {
            Point::Fork => self.fork(to).map(whole).ok_or(ListError::NoFork),
            Point::Head | Point::Now => {
                let Some(head) = self.id("HEAD") else {
                    // Nothing is committed yet: every file is new.
                    return Ok(Base { tree: self.nothing(), commit: None, main: None, without: vec![] });
                };
                // Main being merged right now isn't this branch's work.
                let fork = if self.tips(to).len() > 1 { self.fork(to) } else { None };
                Ok(self.without_main(head, fork))
            }
            Point::Before(rev) => {
                let commit = id(rev)?;
                let fork = self.fork(to);
                match self.id(&format!("{commit}^")) {
                    None => Ok(Base { tree: self.nothing(), commit: Some(commit), main: fork.map(|f| f.name), without: vec![] }),
                    // The reader asks for commits of main itself.
                    Some(parent) if fork.as_ref().is_some_and(|f| self.is_ancestor(&commit, &f.base)) => Ok(exactly(parent, fork)),
                    Some(parent) => Ok(self.without_main(parent, fork)),
                }
            }
            Point::Commit(rev) | Point::Rev(rev) => {
                let commit = id(rev)?;
                let fork = self.fork(to);
                if fork.as_ref().is_some_and(|f| self.is_ancestor(&commit, &f.base)) {
                    return Ok(exactly(commit, fork));
                }
                Ok(self.without_main(commit, fork))
            }
            Point::Branch(full) => {
                let other = id(full)?;
                let parted = self.merge_bases(&other, &self.tips(to)).into_iter().next().unwrap_or(other);
                Ok(self.without_main(parted, self.fork(to)))
            }
        }
    }

    /// `commit`, with what main brought in since.
    fn without_main(&self, commit: String, fork: Option<Fork>) -> Base {
        let Some(fork) = fork else { return exactly(commit, None) };
        if self.is_ancestor(&fork.base, &commit) {
            return exactly(commit, Some(fork));
        }
        let tree = if self.is_ancestor(&commit, &fork.base) { fork.tree } else { self.merged(&commit, &fork.base) };
        Base { tree, commit: Some(commit.clone()), main: Some(fork.name), without: vec![commit, fork.base] }
    }
}

fn exactly(commit: String, fork: Option<Fork>) -> Base {
    Base { tree: commit.clone(), commit: Some(commit.clone()), main: fork.map(|f| f.name), without: vec![commit] }
}

/// `main` of `refs/heads/main` and `refs/remotes/origin/main`.
fn bare(full: &str) -> Option<&str> {
    full.strip_prefix("refs/heads/").or_else(|| full.strip_prefix("refs/remotes/").and_then(|r| r.split_once('/')).map(|r| r.1))
}
