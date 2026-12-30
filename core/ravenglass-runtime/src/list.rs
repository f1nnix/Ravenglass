//! What changed between two points, and reading one file of it.

use std::collections::{HashMap, HashSet};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::sync::Arc;

use ravenglass_app::{Blob, Change, ListError, Listing, Loaded, Point, Range, Source, Status, Tree, Wanted};
use ravenglass_text::{Doc, map_lines};

use crate::git::{Answer, Elsewhere, Failed, Git};

pub(crate) const LINK: u32 = 0o120000;
pub(crate) const MODULE: u32 = 0o160000;

impl From<Failed> for ListError {
    fn from(f: Failed) -> ListError {
        ListError::Failed(f.0)
    }
}

fn names(bytes: &[u8]) -> impl Iterator<Item = String> {
    bytes.split(|b| *b == 0).filter(|n| !n.is_empty()).map(|n| String::from_utf8_lossy(n).into_owned())
}

impl Git {
    pub fn list(&self, range: &Range) -> Result<Listing, ListError> {
        let base = self.base(&range.from, &range.to)?;
        let target = match &range.to {
            Point::Now => None,
            Point::Commit(r) | Point::Rev(r) | Point::Branch(r) | Point::Before(r) => Some(r.as_str()),
            Point::Head | Point::Fork => Some("HEAD"),
        };
        let mut diff = vec!["diff", "--raw", "-z", "-M", "--no-abbrev", "--no-ext-diff", "--no-textconv", "--no-relative", "--ignore-submodules=dirty", &base.tree];
        diff.extend(target);
        diff.push("--");
        let (raw, others, all, lost_files, repo, commits, about) = std::thread::scope(|s| {
            let raw = s.spawn(|| if target.is_none() { self.bytes_without_writing(&diff) } else { self.bytes(&diff) });
            let others = s.spawn(|| if target.is_none() { self.bytes(&["ls-files", "-o", "--exclude-standard", "-z"]) } else { Ok(vec![]) });
            let all = s.spawn(|| match target {
                None => self.bytes(&["ls-files", "-z"]),
                Some(t) => self.bytes(&["ls-tree", "-r", "-z", "--name-only", "--full-tree", t]),
            });
            // Git still knows them, but they aren't there.
            let gone = s.spawn(|| if target.is_none() { self.bytes(&["ls-files", "-d", "-z"]) } else { Ok(vec![]) });
            let ignored = s.spawn(|| {
                if target.is_none()
                    && let Ok(found) = self.bytes(&["ls-files", "-o", "-i", "--exclude-standard", "--directory", "-z"])
                {
                    *self.ignored.write() = names(&found).map(|n| self.root.join(n.trim_end_matches('/'))).collect();
                }
            });
            let differ = s.spawn(|| {
                // By the commit itself: a branch may be another one tomorrow,
                // and what was read by its name is kept.
                let at = target.map(|t| self.ask(&["rev-parse", "--verify", "-q", &format!("{t}^{{commit}}")]).unwrap_or_else(|_| t.to_string()));
                let names = at.as_ref().map(|t| self.bytes_without_writing(&["diff", "--name-only", "-z", "--no-renames", "--no-ext-diff", "--no-relative", "--ignore-submodules=all", t, "--"]));
                let files = names.and_then(Result::ok).map(|n| self::names(&n).collect()).unwrap_or_default();
                *self.elsewhere.write() = Elsewhere { at, files: Arc::new(files) };
            });
            let commits = s.spawn(|| {
                let mut args = vec!["rev-list".to_string(), "--count".into(), "--first-parent".into(), "--no-merges".into(), target.unwrap_or("HEAD").into()];
                args.extend(base.without.iter().map(|w| format!("^{w}")));
                self.ask(&args.iter().map(String::as_str).collect::<Vec<_>>()).ok().and_then(|n| n.parse().ok()).unwrap_or(0)
            });
            let about = s.spawn(|| self.commit(base.commit.as_deref()?));
            let repo = self.repo();
            let _ = (ignored.join(), differ.join());
            let lost = || Err(Failed("a thread was lost".into()));
            (raw.join().unwrap_or_else(|_| lost()), others.join().unwrap_or_else(|_| lost()), all.join().unwrap_or_else(|_| lost()), gone.join().unwrap_or_else(|_| lost()), repo, commits.join().unwrap_or(0), about.join().ok().flatten())
        });
        let mut changes = self.changes(&raw?, &base.tree, target.is_none())?;
        let others: Vec<String> = names(&others?)
            // A folder is another repository, of a tool that works in ours.
            .filter(|n| !n.ends_with('/') && !n.ends_with(".DS_Store"))
            .collect();
        self.add_others(&mut changes, &others);
        let all = all?;
        let gone: HashSet<String> = names(&lost_files?).collect();
        let paths: Vec<String> = names(&all).filter(|p| !gone.contains(p)).chain(others).collect();
        let (tree, changes) = Tree::build(&paths.iter().map(String::as_str).collect::<Vec<_>>(), changes);
        Ok(Listing { repo, main: base.main, base: about, commits, changes: Arc::new(changes), tree: Arc::new(tree) })
    }

    /// Reads `git diff --raw -z`.
    pub(crate) fn changes(&self, raw: &[u8], tree: &str, now: bool) -> Answer<Vec<Change>> {
        let mut out: Vec<Change> = Vec::new();
        let mut unmerged = Vec::new();
        let mut parts = raw.split(|b| *b == 0).map(|p| String::from_utf8_lossy(p));
        while let Some(head) = parts.next().filter(|h| !h.is_empty()) {
            let fields: Vec<&str> = head.trim_start_matches(':').split(' ').collect();
            let [old_mode, new_mode, old_id, new_id, status] = fields[..] else { return Err(Failed(format!("git diff said: {head}"))) };
            let Some(path) = parts.next().map(|p| p.into_owned()) else { break };
            let (path, old_path) = if status.starts_with(['R', 'C']) { (parts.next().map(|p| p.into_owned()).unwrap_or_default(), Some(path)) } else { (path, None) };
            let mode = |m: &str| u32::from_str_radix(m, 8).unwrap_or(0);
            let object = |id: &str, m: &str| (mode(m) != 0).then(|| Blob { mode: mode(m), source: Source::Object(id.into()) });
            if status.starts_with('U') {
                unmerged.push(path);
                continue;
            }
            let old = object(old_id, old_mode);
            // On the disk a file may differ from what git last saw of it.
            let new = if now && mode(new_mode) != MODULE { self.on_disk(&path) } else { object(new_id, new_mode) };
            let status = match (status.as_bytes()[0], &new) {
                (b'A', _) => Status::Added,
                (b'D', _) | (_, None) => Status::Deleted,
                (b'R', _) => Status::Renamed,
                _ => Status::Modified,
            };
            out.push(Change { path: path.as_str().into(), old_path: old_path.map(|p| p.as_str().into()), status, old, new });
        }
        // Files with conflicts: compared with what they were, like the rest.
        for path in unmerged {
            if out.iter().any(|c| *c.path == *path) {
                continue;
            }
            let old = self.in_tree(tree, &path);
            let new = self.on_disk(&path);
            let status = match (&old, &new) {
                (None, None) => continue,
                (None, _) => Status::Added,
                (_, None) => Status::Deleted,
                _ => Status::Modified,
            };
            out.push(Change { path: path.as_str().into(), old_path: None, status, old, new });
        }
        Ok(out)
    }

    fn on_disk(&self, path: &str) -> Option<Blob> {
        let m = std::fs::symlink_metadata(self.root.join(path)).ok()?;
        if m.is_dir() {
            return None;
        }
        let mode = if m.is_symlink() { LINK } else if m.mode() & 0o111 != 0 { 0o100755 } else { 0o100644 };
        Some(Blob { mode, source: Source::File { modified: i128::from(m.mtime()) * 1_000_000_000 + i128::from(m.mtime_nsec()), size: m.len(), inode: m.ino() } })
    }

    fn in_tree(&self, tree: &str, path: &str) -> Option<Blob> {
        let said = self.ask(&["ls-tree", "-z", "--full-tree", tree, "--", path]).ok()?;
        let mut head = said.split('\t').next()?.split(' ');
        let mode = u32::from_str_radix(head.next()?, 8).ok()?;
        Some(Blob { mode, source: Source::Object(head.nth(1)?.into()) })
    }

    /// Files git doesn't know yet are new; one of them may be a file that
    /// went missing, under another name.
    fn add_others(&self, changes: &mut Vec<Change>, others: &[String]) {
        let mut at: HashMap<Arc<str>, usize> = changes.iter().enumerate().map(|(i, c)| (c.path.clone(), i)).collect();
        for path in others {
            let Some(new) = self.on_disk(path) else { continue };
            if let Some(c) = at.get(path.as_str()).map(|i| &mut changes[*i]) {
                // Taken out of git, but it is still there.
                c.status = Status::Modified;
                c.new = Some(new);
                continue;
            }
            at.insert(path.as_str().into(), changes.len());
            changes.push(Change { path: path.as_str().into(), old_path: None, status: Status::Added, old: None, new: Some(new) });
        }
        let fits = |b: &Option<Blob>| b.as_ref().is_some_and(|b| b.mode & 0o170000 == 0o100000);
        let gone: Vec<usize> = (0..changes.len()).filter(|i| changes[*i].status == Status::Deleted && fits(&changes[*i].old)).collect();
        let come: Vec<usize> = (0..changes.len())
            .filter(|i| changes[*i].status == Status::Added && matches!(&changes[*i].new, Some(Blob { source: Source::File { size, .. }, .. }) if (1..MAX_COMPARED).contains(size)) && fits(&changes[*i].new))
            .collect();
        if gone.is_empty() || come.is_empty() || gone.len() * come.len() > 4000 {
            return;
        }
        let read = |b: &Option<Blob>, p: &str| b.as_ref().and_then(|b| self.read(b, p).ok()).map(|t| Shape::of(&t));
        let before: Vec<_> = gone.iter().map(|i| read(&changes[*i].old, &changes[*i].path)).collect();
        let after: Vec<_> = come.iter().map(|i| read(&changes[*i].new, &changes[*i].path)).collect();
        let mut pairs = Vec::new();
        for (a, x) in before.iter().enumerate() {
            for (b, y) in after.iter().enumerate() {
                if let (Some(x), Some(y)) = (x, y) {
                    let alike = x.alike(y);
                    if alike >= 0.5 {
                        pairs.push((alike, gone[a], come[b]));
                    }
                }
            }
        }
        pairs.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut used = HashSet::new();
        for (_, from, to) in pairs {
            if used.contains(&from) || used.contains(&to) {
                continue;
            }
            used.extend([from, to]);
            let (path, old) = (changes[from].path.clone(), changes[from].old.clone());
            let c = &mut changes[to];
            (c.status, c.old_path, c.old) = (Status::Renamed, Some(path), old);
        }
        let mut i = 0;
        changes.retain(|c| {
            i += 1;
            !(c.status == Status::Deleted && used.contains(&(i - 1)))
        });
    }

    // ----- one file ------------------------------------------------------------

    /// A file that didn't change, as it is at the second point.
    pub(crate) fn read_as_it_is(&self, path: &str) -> Answer<Vec<u8>> {
        let id = self.elsewhere.read().id(path);
        match id {
            Some(id) => self.blobs.read(self, &id),
            None => self.read_disk(path),
        }
    }

    pub(crate) fn read(&self, blob: &Blob, path: &str) -> Answer<Vec<u8>> {
        match &blob.source {
            Source::Object(id) => self.blobs.read(self, id),
            Source::File { .. } => self.read_disk(path),
        }
    }

    fn read_disk(&self, path: &str) -> Answer<Vec<u8>> {
        let full: PathBuf = self.root.join(path);
        let is_link = std::fs::symlink_metadata(&full).is_ok_and(|m| m.is_symlink());
        let read = if is_link { std::fs::read_link(&full).map(|t| t.as_os_str().as_bytes().to_vec()) } else { std::fs::read(&full) };
        read.map_err(|e| Failed(e.to_string()))
    }

    pub fn load(&self, file: &Wanted) -> Loaded {
        let doc = Arc::new(self.doc(file).unwrap_or_else(|f| Doc::missing(f.0)));
        let map = file.before.as_ref().map(|b| map_lines(&b.new.text, &doc.new.text));
        Loaded { doc, map }
    }

    fn doc(&self, file: &Wanted) -> Answer<Doc> {
        let Some(change) = &file.change else {
            if self.root.join(&*file.path).is_dir() {
                return Ok(Doc::submodule(None, None));
            }
            return self.read_as_it_is(&file.path).map(|b| Doc::plain(&file.path, &b));
        };
        self.compared(change, |old_path, old, new| Doc::changed(&change.path, old_path, old, new))
    }

    /// Only the two texts and what differs, for those who don't look at them.
    pub(crate) fn bare(&self, change: &Change) -> Doc {
        self.compared(change, |_, old, new| Doc::bare(old, new)).unwrap_or_else(|f| Doc::missing(f.0))
    }

    fn compared(&self, change: &Change, make: impl Fn(&str, Option<&[u8]>, Option<&[u8]>) -> Doc) -> Answer<Doc> {
        let is_module = |b: &Option<Blob>| b.as_ref().is_some_and(|b| b.mode == MODULE);
        if is_module(&change.old) || is_module(&change.new) {
            let at = |b: &Option<Blob>| match b.as_ref().map(|b| &b.source) {
                Some(Source::Object(id)) if id.bytes().all(|b| b == b'0') => self.ask(&["-C", &change.path, "rev-parse", "HEAD"]).ok(),
                Some(Source::Object(id)) => Some(id.clone()),
                _ => None,
            };
            return Ok(Doc::submodule(at(&change.old), at(&change.new)));
        }
        let old_path = change.old_path.as_deref().unwrap_or(&change.path);
        let old = change.old.as_ref().map(|b| self.read(b, old_path)).transpose()?;
        let new = change.new.as_ref().map(|b| self.read(b, &change.path)).transpose()?;
        Ok(make(old_path, old.as_deref(), new.as_deref()))
    }
}

/// Files larger than this aren't compared to find a new name.
const MAX_COMPARED: u64 = 512 << 10;

/// The lines of a file, to tell how much two files have in common.
struct Shape {
    lines: HashMap<u64, u32>,
    size: usize,
}

impl Shape {
    fn of(bytes: &[u8]) -> Shape {
        let mut lines = HashMap::new();
        for line in bytes.split(|b| *b == b'\n') {
            *lines.entry(ravenglass_text::content_hash(Some(line)).rotate_left(16) & !0xFFFF | (line.len() as u64 + 1).min(0xFFFF)).or_insert(0) += 1;
        }
        Shape { lines, size: bytes.len() + 1 }
    }

    /// From 0 to 1: the part of the larger one that is in both.
    fn alike(&self, other: &Shape) -> f64 {
        let common: u64 = self.lines.iter().map(|(l, n)| (l & 0xFFFF) * u64::from(*n.min(other.lines.get(l).unwrap_or(&0)))).sum();
        common as f64 / self.size.max(other.size) as f64
    }
}
