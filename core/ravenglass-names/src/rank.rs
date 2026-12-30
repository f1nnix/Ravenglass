//! Which of the definitions is meant.

use crate::{Definition, Kind, Use};

/// By so much the first has to be better than the second to be the one meant.
pub const CLEAR: i32 = 50;

fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// A file is a module: `place::copy` is in `place.rs`, `till.Open` in the
/// folder `till`.
fn is_module(path: &str, of: &str) -> bool {
    let mut parts = path.rsplit('/');
    let name = parts.next().unwrap_or(path);
    same(name.split('.').next().unwrap_or(name), of) || parts.next().is_some_and(|f| same(f, of))
}

impl Use {
    /// What the name is said to belong to, by all that is known.
    pub fn owners(&self) -> Vec<&str> {
        if self.is_own { self.within.iter().map(String::as_str).collect() } else { self.of.iter().chain(&self.types).map(String::as_str).collect() }
    }

    /// The definition is of one of them.
    pub fn is_of(&self, path: &str, d: &Definition) -> bool {
        self.owners().iter().any(|o| match &d.within {
            Some(w) => same(w, o),
            None => is_module(path, o),
        })
    }
}

/// How well each definition fits the use of its name in the file `here`.
/// Everything is a guess, so nothing is left out.
pub fn rank(u: &Use, here: &str, found: &[(&str, &Definition)]) -> Vec<i32> {
    let is_test = |p: &str| p.split(['/', '.', '_', '-']).any(|w| matches!(w.to_ascii_lowercase().as_str(), "test" | "tests" | "spec" | "specs" | "mock" | "mocks" | "fixtures" | "testing"));
    let is_foreign = |p: &str| p.split('/').any(|w| matches!(w, "vendor" | "node_modules" | "third_party" | "third-party" | "generated" | "dist" | "Pods" | "external"));
    fn folder(p: &str) -> &str {
        p.rfind('/').map_or("", |i| &p[..i])
    }
    let from_test = is_test(here);
    let table = u.lang.table();

    let one = |path: &str, d: &Definition| {
        let mut n = 0;
        let within = d.within.as_deref();
        let is_beside = |own: &[String]| within.is_some_and(|w| own.iter().any(|o| same(o, w)));

        if u.is_own {
            n += if within.is_some_and(|w| u.within.first().is_some_and(|o| same(o, w))) { 300 } else if is_beside(&u.within) { 200 } else { 0 };
        } else if let Some(of) = &u.of {
            if within.is_some_and(|w| same(w, of)) {
                n += 300;
            } else if is_beside(&u.types) {
                n += 280;
            } else if within.is_none() && is_module(path, of) {
                n += 250;
            } else if within.is_some_and(|w| w.len() > 3 && of.len() > 3 && (w.to_lowercase().ends_with(&of.to_lowercase()) || of.to_lowercase().ends_with(&w.to_lowercase()))) {
                // A variable is often called like its type: `card` is a `BankCard`.
                n += 120;
            }
        } else if u.is_member {
            n += if is_beside(&u.types) { 280 } else { 0 };
        } else {
            n += if path == here { 120 } else { 0 };
            if table.bare && is_beside(&u.within) {
                n += 150;
            } else if within.is_some() && !matches!(d.kind, Kind::Type | Kind::Module | Kind::Macro) && !(d.kind == Kind::Case && u.is_type) {
                // Its owner would have to be named.
                n -= if table.bare { 60 } else { 200 };
            }
        }
        if u.is_member && within.is_none() && matches!(d.kind, Kind::Function | Kind::Value) && !u.of.as_ref().is_some_and(|of| is_module(path, of)) {
            n -= 150;
        }

        n += match d.kind {
            Kind::Macro if u.is_macro => 200,
            _ if u.is_macro => -200,
            Kind::Function if u.is_call => 60,
            Kind::Type if u.is_type => 60,
            Kind::Case | Kind::Macro if u.is_call => 40,
            Kind::Field | Kind::Case | Kind::Value if !u.is_call => 40,
            Kind::Function if !u.is_type => 20,
            _ => 0,
        };
        let parts = path.split(['/', '.']).filter(|p| u.from.iter().any(|w| same(w, p))).count() as i32;
        n += (parts * 60).min(180);
        n += if d.has_body { 60 } else { 0 };
        if folder(path) == folder(here) {
            n += 30;
        } else {
            n += (path.split('/').zip(here.split('/')).take_while(|(a, b)| a == b).count() as i32 * 5).min(25);
        }
        if is_test(path) && !from_test {
            n -= 60;
        }
        if is_foreign(path) {
            n -= 80;
        }
        n
    };
    found.iter().map(|(path, d)| one(path, d)).collect()
}
