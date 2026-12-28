//! From what to what: one question, asked twice.

use crate::fuzzy;
use crate::ops::{Commit, Point, Points};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointKind {
    /// Where the branch left main; `name` is main's.
    Fork,
    /// The last commit.
    Head,
    Now,
    /// A commit; as the first point it is seen too, with the `count - 1`
    /// after it.
    Commit,
    Branch,
    /// A branch in another folder; `detail` is the folder.
    Folder,
    Tag,
    /// What was typed.
    Rev,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PointRow {
    pub kind: PointKind,
    pub name: String,
    pub detail: String,
    pub time: i64,
    pub count: u32,
    pub point: Point,
}

fn row(kind: PointKind, name: &str, point: Point) -> PointRow {
    PointRow { kind, name: name.into(), detail: String::new(), time: 0, count: 0, point }
}

/// The rows for a first point, or for a second one after `from`.
pub fn rows(points: &Points, from: Option<&Point>, query: &str, typed: Option<&Commit>) -> Vec<PointRow> {
    let mut all = Vec::new();
    let first = from.is_none();
    if first {
        if let Some(main) = &points.main {
            all.push(PointRow { count: points.own as u32, ..row(PointKind::Fork, main, Point::Fork) });
        }
    } else {
        all.push(row(PointKind::Now, "", Point::Now));
    }
    if !points.commits.is_empty() {
        all.push(row(PointKind::Head, &points.commits[0].subject, Point::Head));
    }
    // After the first point there are only the commits that came later.
    let later = match from {
        Some(Point::Before(id) | Point::Commit(id)) => points.commits.iter().position(|c| c.id == *id).map(|i| i + matches!(from, Some(Point::Before(_))) as usize),
        Some(Point::Fork) => Some(points.own),
        Some(Point::Head) => Some(0),
        _ => None,
    };
    // As a second point the newest of them is the last commit, said already.
    for (i, c) in points.commits.iter().enumerate().take(later.unwrap_or(points.commits.len())).skip(!first as usize) {
        let point = if first { Point::Before(c.id.clone()) } else { Point::Commit(c.id.clone()) };
        all.push(PointRow { detail: c.id.chars().take(7).collect(), time: c.time, count: i as u32 + 1, ..row(PointKind::Commit, &c.subject, point) });
    }
    for b in &points.branches {
        match &b.folder {
            Some(folder) if !first => all.push(PointRow { detail: folder.clone(), time: b.time, ..row(PointKind::Folder, &b.name, Point::Branch(b.full.clone())) }),
            _ if b.current => {}
            _ => all.push(PointRow { time: b.time, ..row(PointKind::Branch, &b.name, Point::Branch(b.full.clone())) }),
        }
    }
    for (name, time) in &points.tags {
        all.push(PointRow { time: *time, ..row(PointKind::Tag, name, Point::Rev(format!("refs/tags/{name}"))) });
    }
    let query = query.trim();
    if query.is_empty() {
        return all;
    }
    let key = |r: &PointRow| if r.kind == PointKind::Commit { format!("{} {}", r.name, r.detail) } else { r.name.clone() };
    let keys: Vec<String> = all.iter().map(key).collect();
    let mut found = fuzzy::best(query, keys.iter().map(String::as_str).zip(all), 200);
    // A branch or a tag that is called so is what is meant, not its commit.
    let is_named = found.iter().any(|r| r.name == query && r.kind != PointKind::Commit);
    if let Some(c) = typed.filter(|_| !is_named).filter(|c| !found.iter().any(|r| matches!(&r.point, Point::Before(id) | Point::Commit(id) if *id == c.id))) {
        found.insert(0, PointRow { detail: c.id.chars().take(7).collect(), time: c.time, ..row(PointKind::Rev, &c.subject, Point::Rev(c.id.clone())) });
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::Branch;

    fn points() -> Points {
        let commit = |id: &str, s: &str| Commit { id: id.into(), subject: s.into(), ..Commit::default() };
        let branch = |n: &str, current, folder: Option<&str>| Branch { full: format!("refs/heads/{n}"), name: n.into(), current, folder: folder.map(Into::into), ..Branch::default() };
        Points { main: Some("main".into()), commits: vec![commit("c3", "third"), commit("c2", "second"), commit("c1", "first")], own: 2, branches: vec![branch("fix", true, None), branch("other", false, Some("/w/other")), branch("main", false, None)], tags: vec![("v1".into(), 0)] }
    }

    #[test]
    fn the_first_list_begins_with_the_whole_branch() {
        let r = rows(&points(), None, "", None);
        assert_eq!(r.iter().map(|r| r.kind).collect::<Vec<_>>()[..3], [PointKind::Fork, PointKind::Head, PointKind::Commit]);
        assert_eq!((r[0].count, &r[3].point, r[3].count), (2, &Point::Before("c2".into()), 2));
        assert!(!r.iter().any(|r| r.name == "fix"));
    }

    #[test]
    fn the_second_list_has_only_what_came_later() {
        let r = rows(&points(), Some(&Point::Before("c2".into())), "", None);
        assert_eq!(r[0].point, Point::Now);
        let commits: Vec<_> = r.iter().filter(|r| r.kind == PointKind::Commit).map(|r| r.point.clone()).collect();
        assert_eq!(commits, [Point::Commit("c2".into())]);
        assert!(r.iter().any(|r| r.kind == PointKind::Folder && r.detail == "/w/other"));
    }

    #[test]
    fn what_was_typed_is_found_and_offered() {
        assert_eq!(rows(&points(), None, "sec", None)[0].name, "second");
        let typed = Commit { id: "abcdef123".into(), subject: "far away".into(), ..Commit::default() };
        assert_eq!(rows(&points(), None, "abcdef", Some(&typed))[0].point, Point::Rev("abcdef123".into()));
        assert_eq!(rows(&points(), None, "other", Some(&typed))[0].point, Point::Branch("refs/heads/other".into()));
    }
}
