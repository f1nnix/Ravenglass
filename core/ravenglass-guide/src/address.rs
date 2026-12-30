//! One way to name a place, the same in commands, blocks and links.

use std::fmt;

/// Lines of the text as it is now, or of the old one, from 0; `to` is the
/// line after the last. They are written from 1, with the last one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Lines {
    pub old: bool,
    pub from: u32,
    pub to: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Address {
    /// From the repository's folder on, without a `/` at the end.
    pub path: String,
    /// It is everything in this folder.
    pub folder: bool,
    pub lines: Option<Lines>,
    /// Something defined there: `Order.total`.
    pub name: Option<String>,
}

/// What `guide get` writes in place of lines that were deleted: with their
/// old numbers it would name other code, and nobody would see it.
const GONE: &str = ":gone";

/// The file of an address whose lines are gone.
pub fn gone(address: &str) -> Option<&str> {
    address.trim().strip_suffix(GONE)
}

impl Address {
    /// For lines in this file that aren't there any more.
    pub fn gone(&self) -> String {
        format!("{}{GONE}", self.path)
    }

    pub fn file(path: &str) -> Address {
        Address { path: path.into(), folder: false, lines: None, name: None }
    }

    pub fn lines(path: &str, old: bool, from: u32, to: u32) -> Address {
        Address { lines: Some(Lines { old, from, to }), ..Address::file(path) }
    }

    /// `None`: it isn't one.
    pub fn parse(text: &str) -> Option<Address> {
        let text = text.trim();
        if gone(text).is_some() {
            return None;
        }
        let (mut rest, mut lines, mut name) = (text, None, None);
        if let Some((path, tail)) = text.rsplit_once('#').filter(|(_, t)| !t.is_empty() && !t.contains('/')) {
            // As links at GitHub and GitLab have it.
            match range(tail.strip_prefix('L').unwrap_or("").replace("-L", "-").as_str()) {
                Some((from, to)) => lines = Some(Lines { old: false, from, to }),
                None => name = Some(tail.to_string()),
            }
            rest = path;
        }
        if let Some((path, r)) = rest.rsplit_once(':').and_then(|(p, t)| Some((p, range(t)?))).filter(|_| lines.is_none()) {
            let (path, old) = path.strip_suffix(":old").map_or((path, false), |p| (p, true));
            (rest, lines) = (path, Some(Lines { old, from: r.0, to: r.1 }));
        }
        let folder = rest.ends_with('/');
        let path = rest.trim_start_matches("./").trim_end_matches('/');
        let is_path = !path.is_empty() && !path.starts_with('/') && !path.contains(['\n', '\0']) && !path.split('/').any(|p| p.is_empty() || p == "." || p == "..") && !path.contains("://");
        (is_path && !(folder && (lines.is_some() || name.is_some()))).then(|| Address { path: path.into(), folder, lines, name })
    }
}

/// `12`, `12-40`
fn range(text: &str) -> Option<(u32, u32)> {
    let number = |t: &str| t.bytes().all(|b| b.is_ascii_digit()).then(|| t.parse::<u32>().ok()).flatten().filter(|n| *n > 0);
    let (a, b) = text.split_once('-').unwrap_or((text, text));
    let (a, b) = (number(a)?, number(b)?);
    (a <= b).then_some((a - 1, b))
}

impl fmt::Display for Lines {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        if self.old {
            f.write_str("old:")?;
        }
        write!(f, "{}", self.from + 1)?;
        if self.to > self.from + 1 { write!(f, "-{}", self.to) } else { Ok(()) }
    }
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.path)?;
        if self.folder {
            f.write_str("/")?;
        }
        if let Some(l) = self.lines {
            write!(f, ":{l}")?;
        }
        self.name.as_ref().map_or(Ok(()), |n| write!(f, "#{n}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_address_is_read_and_written_the_same() {
        for a in ["src/order.rs", "src/orders/", "src/order.rs:12", "src/order.rs:12-40", "src/order.rs:old:12-40", "src/order.rs#Order.total", "model.rs:136-183", "a.rs:3#total", "with space/a b.txt:1"] {
            assert_eq!(Address::parse(a).map(|a| a.to_string()).as_deref(), Some(a), "{a}");
        }
        let lines = Address::parse("a.rs:old:12-40").and_then(|a| a.lines);
        assert_eq!(lines, Some(Lines { old: true, from: 11, to: 40 }));
    }

    #[test]
    fn what_means_the_same_is_read_too() {
        let same = |a: &str| Address::parse(a).map(|a| a.to_string()).unwrap_or_default();
        assert_eq!(same("./src/a.rs"), "src/a.rs");
        assert_eq!(same("src/a.rs#L12-L40"), "src/a.rs:12-40");
        assert_eq!(same("src/a.rs#L12"), "src/a.rs:12");
        assert_eq!(same("src/a.rs:12-12"), "src/a.rs:12");
        assert_eq!(same("src/a.rs#Long"), "src/a.rs#Long");
    }

    #[test]
    fn what_leads_out_of_the_repository_is_none() {
        for a in ["", "/etc/passwd", "../a.rs", "a/../../b", "https://example.com/a", "src/:12", "src/#name", "a//b", "./"] {
            assert_eq!(Address::parse(a), None, "{a}");
        }
        // No such lines: a file with an odd name, which won't be found.
        assert_eq!(Address::parse("a.rs:40-12").and_then(|a| a.lines), None);
        assert_eq!(Address::parse("a.rs:0").and_then(|a| a.lines), None);
    }
}
