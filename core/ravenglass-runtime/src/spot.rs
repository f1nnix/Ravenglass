//! Which line of a merge request a line on the screen is.
//!
//! What the user reads may differ from the request: the folder can have
//! changes of its own, or an older version. So the line is found in the
//! text of the version that is here, and numbered by git's own comparison,
//! the one GitLab has too: it takes a line only by the numbers it knows.
//!
//! A thread goes the other way: from the line of its version to the text that
//! is on the screen.

use std::collections::HashMap;
use std::ops::Range;

use ravenglass_app::{Blob, Seat, Source, Spot, SpotError, Version, Where};
use ravenglass_text::{Doc, GONE, Text, map_lines};

use crate::git::{Answer, Failed, Git};

impl From<Failed> for SpotError {
    fn from(f: Failed) -> SpotError {
        SpotError::Failed(f.0)
    }
}

/// Lines of the old text and the new ones in their place, from 0.
type Hunk = (Range<u32>, Range<u32>);

impl Git {
    pub fn spot(&self, versions: &[Version], at: &Where) -> Result<Spot, SpotError> {
        let head = self.id("HEAD").ok_or(SpotError::NoVersion)?;
        // The user may have committed something on top of it.
        let here = |v: &&Version| self.is(&["merge-base", "--is-ancestor", &v.head, &head]);
        let version = versions.iter().find(|v| v.head == head).or_else(|| versions.iter().find(here)).ok_or(SpotError::NoVersion)?;
        // GitLab takes files for one that was renamed when this much is the same.
        let raw = self.bytes(&["diff-tree", "-r", "-z", "--raw", "--no-abbrev", "--find-renames=30%", &version.base, &version.head])?;
        let changes = self.changes(&raw, &version.base, false)?;
        let was = at.old_path.as_deref().unwrap_or(&at.path);
        let change = changes
            .iter()
            .find(|c| c.path == at.path)
            .or_else(|| changes.iter().find(|c| at.old && c.old_path.as_deref().unwrap_or(&c.path) == was))
            .ok_or(SpotError::NotThere)?;
        let (old, new) = (self.text_of(&change.old)?, self.text_of(&change.new)?);
        let hunks = self.hunks(&change.old, &change.new, &old, &new)?;
        let find = |shown: &Text, there: &Text| map_lines(shown, there).get(at.line as usize).copied().filter(|l| *l != GONE).ok_or(SpotError::NotThere);
        let (old_line, new_line) = if at.old {
            let line = find(&at.doc.old.text, &old)?;
            (Some(line), across(line, hunks.iter().map(|h| (&h.0, &h.1))))
        } else {
            let line = find(&at.doc.new.text, &new)?;
            (across(line, hunks.iter().map(|h| (&h.1, &h.0))), Some(line))
        };
        let old_path = change.old_path.as_deref().unwrap_or(&change.path);
        Ok(Spot { version: version.clone(), old_path: old_path.into(), new_path: change.path.to_string(), old_line: old_line.map(|l| l + 1), new_line: new_line.map(|l| l + 1) })
    }

    /// The lines of `doc` that these lines of the request are now.
    pub fn seats(&self, doc: &Doc, spots: &[Spot]) -> Vec<Seat> {
        // Many threads are of one version.
        let mut maps: HashMap<(bool, &str, &str), Option<Vec<u32>>> = HashMap::new();
        spots.iter().map(|s| self.seat(doc, s, &mut maps)).collect()
    }

    fn seat<'a>(&self, doc: &Doc, s: &'a Spot, maps: &mut HashMap<(bool, &'a str, &'a str), Option<Vec<u32>>>) -> Seat {
        let (is_old, line) = match (s.new_line, s.old_line) {
            (Some(l), _) => (false, l - 1),
            (None, Some(l)) => (true, l - 1),
            (None, None) => return Seat { old: doc.new.text.is_empty(), line: 0, moved: false },
        };
        let shown = if is_old { &doc.old.text } else { &doc.new.text };
        if shown.is_empty() {
            // The file was deleted since, or is a new one here.
            let other = if is_old { &doc.new.text } else { &doc.old.text };
            return Seat { old: !is_old, line: line.min((other.len() as u32).saturating_sub(1)), moved: true };
        }
        let (commit, path) = if is_old { (&*s.version.base, &*s.old_path) } else { (&*s.version.head, &*s.new_path) };
        let map = maps.entry((is_old, commit, path)).or_insert_with(|| self.text_at(commit, path).map(|t| map_lines(&t, shown)));
        let last = shown.len() as u32 - 1;
        let (line, moved) = match map.as_ref().filter(|m| (line as usize) < m.len()) {
            Some(m) => land(m, line, last),
            // That version isn't here: the number is all that is known.
            None => (line.min(last), true),
        };
        // An old line that is still there is one of the new text.
        match is_old.then(|| across(line, doc.hunks.iter().map(|h| (&h.old, &h.new)))).flatten() {
            Some(new) => Seat { old: false, line: new, moved },
            None => Seat { old: is_old, line, moved },
        }
    }

    fn text_at(&self, commit: &str, path: &str) -> Option<Text> {
        // The names go to git one in a line.
        if path.contains('\n') {
            return None;
        }
        Text::read(&self.blobs.read(self, &format!("{commit}:{path}")).ok()?)
    }

    fn text_of(&self, blob: &Option<Blob>) -> Result<Text, SpotError> {
        let Some(Blob { source: Source::Object(id), .. }) = blob else { return Ok(Text::default()) };
        Text::read(&self.blobs.read(self, id)?).ok_or(SpotError::NotThere)
    }

    fn hunks(&self, old: &Option<Blob>, new: &Option<Blob>, a: &Text, b: &Text) -> Answer<Vec<Hunk>> {
        let (Some(Blob { source: Source::Object(x), .. }), Some(Blob { source: Source::Object(y), .. })) = (old, new) else {
            return Ok(vec![(0..a.len() as u32, 0..b.len() as u32)]);
        };
        // The user's settings may ask for another comparison.
        let said = self.bytes(&["diff", "--no-ext-diff", "--no-textconv", "--no-color", "--diff-algorithm=myers", "--indent-heuristic", "--inter-hunk-context=0", "-U0", x, y])?;
        Ok(String::from_utf8_lossy(&said).lines().filter_map(hunk).collect())
    }
}

/// `@@ -12,3 +14 @@`: three lines from the 12th have become the 14th.
fn hunk(line: &str) -> Option<Hunk> {
    let (old, rest) = line.strip_prefix("@@ -")?.split_once(" +")?;
    let range = |s: &str| {
        let (from, count) = s.split_once(',').unwrap_or((s, "1"));
        let (from, count): (u32, u32) = (from.parse().ok()?, count.parse().ok()?);
        // Of no lines it names the one before them.
        let from = if count == 0 { from } else { from.checked_sub(1)? };
        Some(from..from + count)
    };
    Some((range(old)?, range(rest.split_once(" @@")?.0)?))
}

/// Where a line is now; if it isn't there, the one that is in its place, or
/// the one above it.
fn land(map: &[u32], line: u32, last: u32) -> (u32, bool) {
    let at = line as usize;
    if map[at] != GONE {
        return (map[at], false);
    }
    let above = (0..at).rev().find(|l| map[*l] != GONE);
    let below = map[at..].iter().copied().find(|l| *l != GONE).unwrap_or(last + 1);
    // Between the two something else may be written.
    let (from, away) = above.map_or((0, at), |a| (map[a] + 1, at - a - 1));
    let line = if from < below { (from + away as u32).min(below - 1) } else { from.saturating_sub(1) };
    (line.min(last), true)
}

/// The same line in the other text, `None` if it isn't in that one.
fn across<'a>(line: u32, hunks: impl Iterator<Item = (&'a Range<u32>, &'a Range<u32>)>) -> Option<u32> {
    let mut shift = 0;
    for (here, there) in hunks {
        if line < here.start {
            break;
        }
        if line < here.end {
            return None;
        }
        shift = i64::from(there.end) - i64::from(here.end);
    }
    u32::try_from(i64::from(line) + shift).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_that_was_rewritten_is_the_one_in_its_place() {
        // 0 1 [2 3] 4 → 0 1 [x] 4; then the two are only gone.
        let map = [0, 1, GONE, GONE, 3];
        assert_eq!([0, 1, 2, 3, 4].map(|l| land(&map, l, 3)), [(0, false), (1, false), (2, true), (2, true), (3, false)]);
        let map = [0, 1, GONE, GONE, 2];
        assert_eq!([2, 3].map(|l| land(&map, l, 2)), [(1, true), (1, true)]);
        // All of it is new; and its beginning went.
        assert_eq!([0, 1, 2].map(|l| land(&[GONE; 3], l, 1)), [(0, true), (1, true), (1, true)]);
        assert_eq!(land(&[GONE, 0], 0, 0), (0, true));
    }

    #[test]
    fn a_line_is_numbered_on_both_sides() {
        let read: Vec<Hunk> = ["@@ -2 +2,2 @@ fn a()", "@@ -5,2 +5,0 @@", "@@ -9,0 +9,3 @@", "+@@ -1 +1 @@"].into_iter().filter_map(hunk).collect();
        assert_eq!(read, [(1..2, 1..3), (4..6, 5..5), (9..9, 8..11)]);
        let to_new = |l| across(l, read.iter().map(|h| (&h.0, &h.1)));
        let to_old = |l| across(l, read.iter().map(|h| (&h.1, &h.0)));
        assert_eq!([0, 1, 2, 4, 6, 8, 9].map(to_new), [Some(0), None, Some(3), None, Some(5), Some(7), Some(11)]);
        assert_eq!([0, 1, 3, 5, 6, 8, 11].map(to_old), [Some(0), None, Some(2), Some(6), Some(7), None, Some(9)]);
    }
}
