//! The folder's files as a tree.
//!
//! It is built once per listing, of every file there is, so that a file has
//! the same place and depth whether all files are shown or only the changed.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use crate::ops::{Change, Status};

#[derive(Clone, Debug)]
pub struct Node {
    /// A folder that holds only another folder is one with it: `src/app`.
    pub name: Arc<str>,
    pub path: Arc<str>,
    pub parent: Option<u32>,
    pub depth: u16,
    /// `None`: a file.
    pub children: Option<Vec<u32>>,
    /// A file's index in the listing's changes.
    pub change: Option<u32>,
    /// Something in this folder changed.
    pub changed: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Tree {
    /// Folders before what is in them, in the order they are shown.
    pub nodes: Vec<Node>,
    pub top: Vec<u32>,
    /// Every file, by its path.
    by_path: HashMap<Arc<str>, u32>,
    pub files: u32,
}

/// A row that is seen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub node: u32,
    /// Of a folder: its rows are shown.
    pub open: bool,
}

#[derive(Default)]
struct Folder<'a> {
    folders: BTreeMap<&'a str, Folder<'a>>,
    files: Vec<(&'a str, &'a str)>,
}

impl Tree {
    /// From every path there is (any order, repeated or not) and the changes;
    /// returns the changes in the tree's order.
    pub fn build(all: &[&str], changes: Vec<Change>) -> (Tree, Vec<Change>) {
        let mut root = Folder::default();
        let mut paths: Vec<&str> = all.iter().copied().chain(changes.iter().map(|c| &*c.path)).collect();
        paths.sort_unstable();
        paths.dedup();
        for path in &paths {
            let mut at = &mut root;
            let mut rest = *path;
            while let Some((folder, tail)) = rest.split_once('/') {
                at = at.folders.entry(folder).or_default();
                rest = tail;
            }
            at.files.push((rest, path));
        }
        let index: HashMap<&str, usize> = changes.iter().enumerate().map(|(i, c)| (&*c.path, i)).collect();
        let mut tree = Tree { nodes: Vec::with_capacity(paths.len() * 5 / 4), by_path: HashMap::with_capacity(paths.len()), files: paths.len() as u32, ..Tree::default() };
        let mut order = Vec::with_capacity(changes.len());
        tree.top = tree.add(&root, "", None, 0, &index, &mut order);
        let mut slots: Vec<Option<Change>> = Vec::new();
        drop(index);
        slots.extend(changes.into_iter().map(Some));
        let sorted = order.into_iter().filter_map(|i| slots[i].take()).collect();
        (tree, sorted)
    }

    fn add(&mut self, folder: &Folder, at: &str, parent: Option<u32>, depth: u16, index: &HashMap<&str, usize>, order: &mut Vec<usize>) -> Vec<u32> {
        let mut out = Vec::with_capacity(folder.folders.len() + folder.files.len());
        let mut folders: Vec<_> = folder.folders.iter().collect();
        folders.sort_by(|a, b| natural(a.0, b.0));
        for (name, inner) in folders {
            let (mut name, mut inner) = (name.to_string(), inner);
            while inner.files.is_empty() && inner.folders.len() == 1 {
                let Some((next, deeper)) = inner.folders.iter().next() else { break };
                name = format!("{name}/{next}");
                inner = deeper;
            }
            let path = if at.is_empty() { name.clone() } else { format!("{at}/{name}") };
            let id = self.nodes.len() as u32;
            self.nodes.push(Node { name: name.into(), path: path.as_str().into(), parent, depth, children: None, change: None, changed: false });
            let children = self.add(inner, &path, Some(id), depth + 1, index, order);
            let changed = children.iter().any(|c| self.nodes[*c as usize].changed);
            let node = &mut self.nodes[id as usize];
            node.children = Some(children);
            node.changed = changed;
            out.push(id);
        }
        let mut files: Vec<_> = folder.files.iter().collect();
        files.sort_by(|a, b| natural(a.0, b.0));
        for (name, path) in files {
            let id = self.nodes.len() as u32;
            let change = index.get(path).map(|i| {
                order.push(*i);
                order.len() as u32 - 1
            });
            let path: Arc<str> = (*path).into();
            self.by_path.insert(path.clone(), id);
            self.nodes.push(Node { name: (*name).into(), path, parent, depth, children: None, change, changed: change.is_some() });
            out.push(id);
        }
        out
    }

    pub fn find(&self, path: &str) -> Option<u32> {
        self.by_path.get(path).copied()
    }

    /// A folder by its path; a file that is gone may have had the same.
    pub fn folder(&self, path: &str) -> Option<u32> {
        self.nodes.iter().position(|n| n.children.is_some() && *n.path == *path).map(|i| i as u32)
    }

    /// Paths of the files, in the tree's order.
    pub fn paths(&self) -> impl Iterator<Item = &Arc<str>> {
        self.nodes.iter().filter(|n| n.children.is_none()).map(|n| &n.path)
    }

    /// The folders a node is in, the closest first.
    pub fn folders_of(&self, node: u32) -> impl Iterator<Item = u32> {
        std::iter::successors(self.nodes[node as usize].parent, |n| self.nodes[*n as usize].parent)
    }

    /// The rows seen: the changed files but those that `hides` names, and
    /// the others if `all`; one of them that is `open` never goes away under
    /// the reader. A folder is there for what is seen in it. Folders with
    /// changes are open and the others closed, unless `folders` says otherwise.
    pub fn rows(&self, all: bool, open: Option<&str>, folders: &BTreeMap<String, bool>, hides: impl Fn(&Node) -> bool) -> Vec<Row> {
        let open = open.and_then(|p| self.find(p));
        let keep: Vec<u32> = open.map(|n| self.folders_of(n).chain([n]).collect()).unwrap_or_default();
        let shows = |id: u32| {
            let node = &self.nodes[id as usize];
            if node.change.is_some() { !hides(node) } else { all || node.changed || keep.contains(&id) }
        };
        let is_open = |id: u32| {
            let node = &self.nodes[id as usize];
            folders.get(&*node.path).copied().unwrap_or(node.changed || keep.contains(&id))
        };
        let mut out = Vec::new();
        self.list(&self.top, &shows, &is_open, &mut out);
        out
    }

    fn list(&self, ids: &[u32], shows: &dyn Fn(u32) -> bool, is_open: &dyn Fn(u32) -> bool, out: &mut Vec<Row>) {
        for &id in ids.iter().filter(|id| shows(**id)) {
            match &self.nodes[id as usize].children {
                None => out.push(Row { node: id, open: false }),
                Some(inner) if is_open(id) => {
                    let at = out.len();
                    out.push(Row { node: id, open: true });
                    self.list(inner, shows, is_open, out);
                    // Nothing is seen in it: it isn't either.
                    if out.len() == at + 1 {
                        out.pop();
                    }
                }
                Some(inner) if self.has_any(inner, shows) => out.push(Row { node: id, open: false }),
                Some(_) => {}
            }
        }
    }

    fn has_any(&self, ids: &[u32], shows: &dyn Fn(u32) -> bool) -> bool {
        ids.iter().any(|id| shows(*id) && self.nodes[*id as usize].children.as_ref().is_none_or(|inner| self.has_any(inner, shows)))
    }
}

/// The first letters of a status, for tests and logs.
impl Status {
    pub fn letter(self) -> char {
        match self {
            Status::Added => 'A',
            Status::Modified => 'M',
            Status::Deleted => 'D',
            Status::Renamed => 'R',
        }
    }
}

/// Letters without regard to case, numbers by their value.
pub fn natural(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (Some(p), Some(q)) if p.is_ascii_digit() && q.is_ascii_digit() => {
                let number = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut n = 0u64;
                    while let Some(d) = it.next_if(char::is_ascii_digit) {
                        n = n.saturating_mul(10).saturating_add(d as u64 - 48);
                    }
                    n
                };
                match number(&mut x).cmp(&number(&mut y)) {
                    Ordering::Equal => {}
                    o => return o,
                }
            }
            (Some(p), Some(q)) => {
                match p.to_lowercase().cmp(q.to_lowercase()) {
                    Ordering::Equal => {}
                    o => return o,
                }
                x.next();
                y.next();
            }
            (None, None) => return a.cmp(b),
            (p, _) => return if p.is_none() { Ordering::Less } else { Ordering::Greater },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(path: &str) -> Change {
        Change { path: path.into(), old_path: None, status: Status::Modified, old: None, new: None }
    }

    fn shown(t: &Tree, rows: &[Row]) -> Vec<String> {
        rows.iter().map(|r| { let n = &t.nodes[r.node as usize]; format!("{}{}{}", " ".repeat(n.depth as usize), n.name, if n.children.is_some() { "/" } else { "" }) }).collect()
    }

    #[test]
    fn the_same_file_has_the_same_depth_in_both_views() {
        let all = ["README.md", "core/src/a.rs", "core/src/b10.rs", "core/src/b9.rs", "docs/one/two/x.md", "core/Cargo.toml"];
        let (t, sorted) = Tree::build(&all, vec![change("README.md"), change("core/src/b10.rs"), change("core/src/b9.rs")]);
        assert_eq!(sorted.iter().map(|c| &*c.path).collect::<Vec<_>>(), ["core/src/b9.rs", "core/src/b10.rs", "README.md"]);
        let few = t.rows(false, None, &BTreeMap::new(), |_| false);
        assert_eq!(shown(&t, &few), ["core/", " src/", "  b9.rs", "  b10.rs", "README.md"]);
        let every = t.rows(true, None, &BTreeMap::new(), |_| false);
        assert_eq!(shown(&t, &every), ["core/", " src/", "  a.rs", "  b9.rs", "  b10.rs", " Cargo.toml", "docs/one/two/", "README.md"]);
        assert_eq!(t.files, 6);
    }

    #[test]
    fn the_open_file_is_shown_though_it_did_not_change() {
        let (t, _) = Tree::build(&["a/b.rs", "a/c.rs", "z.rs"], vec![change("z.rs")]);
        assert_eq!(shown(&t, &t.rows(false, Some("a/c.rs"), &BTreeMap::new(), |_| false)), ["a/", " c.rs", "z.rs"]);
    }

    #[test]
    fn a_folder_closes_and_opens() {
        let (t, _) = Tree::build(&["a/b.rs"], vec![change("a/b.rs")]);
        assert_eq!(shown(&t, &t.rows(false, None, &BTreeMap::from([("a".into(), false)]), |_| false)), ["a/"]);
    }

    #[test]
    fn a_hidden_file_takes_the_folders_with_it_that_have_nothing_else() {
        let all = ["a/b/c/one.rs", "a/b/c/still.rs", "a/b/d/two.rs", "a/three.rs", "z.rs"];
        let (t, _) = Tree::build(&all, ["a/b/c/one.rs", "a/b/d/two.rs", "a/three.rs", "z.rs"].map(change).into());
        let but = |all, open, folders: &[(&str, bool)], hidden: &[&str]| shown(&t, &t.rows(all, open, &folders.iter().map(|(p, o)| (p.to_string(), *o)).collect(), |n| hidden.contains(&&*n.path)));
        assert_eq!(but(false, None, &[], &["a/b/c/one.rs"]), ["a/", " b/", "  d/", "   two.rs", " three.rs", "z.rs"]);
        assert_eq!(but(false, None, &[], &["a/b/c/one.rs", "a/b/d/two.rs"]), ["a/", " three.rs", "z.rs"]);
        // Closed folders too, and the file that is open.
        assert_eq!(but(false, Some("a/b/d/two.rs"), &[("a/b", false)], &["a/b/c/one.rs", "a/b/d/two.rs"]), ["a/", " three.rs", "z.rs"]);
        assert_eq!(but(false, None, &[("a", false)], &["a/b/c/one.rs", "a/b/d/two.rs", "a/three.rs"]), ["z.rs"]);
        // With all files a folder stays for those that didn't change.
        assert_eq!(but(true, None, &[], &["a/b/c/one.rs", "a/b/d/two.rs", "a/three.rs", "z.rs"]), ["a/", " b/", "  c/", "   still.rs"]);
        assert_eq!(but(false, None, &[], &["a/b/c/one.rs", "a/b/d/two.rs", "a/three.rs", "z.rs"]), [""; 0]);
    }
}
