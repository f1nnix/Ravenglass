//! Looking for words and for definitions, in real repositories.

mod common;

use std::sync::Arc;

use common::*;
use ravenglass_app::*;
use ravenglass_runtime::git::Git;

struct Asked {
    git: Git,
    files: Arc<Listing>,
}

impl Asked {
    fn of(r: &Repository, from: Point, to: Point) -> Asked {
        let git = Git::open(r.at.to_str().unwrap()).unwrap().0;
        let files = Arc::new(git.list(&Range::new(from, to)).unwrap());
        Asked { git, files }
    }

    fn find(&self, query: &str, changed: bool) -> Vec<String> {
        said(&self.git.find(1, &self.files, query, changed).hits)
    }

    /// From the first place in a file that has `what`; `‸` in it is the click.
    fn define(&self, path: &str, old: bool, what: &str) -> (Sought, Vec<String>) {
        let change = self.files.changes.iter().find(|c| &*c.path == path).cloned();
        let doc = self.git.load(&Wanted { path: path.into(), change, before: None }).doc;
        let text = if old { &doc.old.text } else { &doc.new.text };
        let at = text.as_str().find(&what.replace('‸', "")).expect("not in the text") + what.find('‸').unwrap();
        let line = text.lines().partition_point(|l| (l.end as usize) < at);
        let unit = text.as_str()[text.lines()[line].start as usize..at].encode_utf16().count() as u32;
        let d = self.git.define(1, &self.files, &Where { path: path.into(), old_path: None, old, line: line as u32, doc: doc.clone() }, unit, false);
        (d.sought, said(&d.found.hits[..(d.sure as usize).min(d.found.hits.len())]))
    }
}

/// `path:line what was found`; `-` for old text.
fn said(hits: &[Hit]) -> Vec<String> {
    hits.iter()
        .map(|h| {
            let text: Vec<u16> = h.text.encode_utf16().collect();
            let mark = h.marks.first().map(|m| String::from_utf16_lossy(&text[m.0 as usize..(m.0 + m.1) as usize])).unwrap_or_default();
            format!("{}{}:{} {mark}", if h.old { "-" } else { "" }, h.path, h.line + 1).trim_end().to_string()
        })
        .collect()
}

fn shop() -> Repository {
    let r = Repository::new(&[
        ("src/till.rs", "use crate::order::Order;\n\nfn pay(order: &Order) {\n    order.total();\n    old_rule();\n}\n"),
        ("src/order.rs", "pub struct Order;\n\nimpl Order {\n    pub fn total(&self) -> u32 {\n        0\n    }\n}\n"),
        ("src/basket.rs", "pub struct Basket;\n\nimpl Basket {\n    pub fn total(&self) -> u32 {\n        1\n    }\n}\n"),
        ("src/gone.rs", "pub fn old_rule() {}\n"),
        ("docs/how.md", "Look at `src/order.rs` for the total.\n"),
        ("target/x.rs", "pub fn total() {}\n"),
        (".gitignore", "target/\n"),
    ]);
    std::fs::write(r.at.join("src/till.rs"), "use crate::order::Order;\n\nfn pay(order: &Order) {\n    order.total();\n    new_rule();\n}\n\nfn new_rule() {}\n").unwrap();
    std::fs::remove_file(r.at.join("src/gone.rs")).unwrap();
    r
}

#[test]
fn words_are_found_in_the_changed_files_first_or_only_there() {
    let r = shop();
    let a = Asked::of(&r, Point::Head, Point::Now);
    assert_eq!(a.find("total", false), ["src/till.rs:4 total", "docs/how.md:1 total", "src/basket.rs:4 total", "src/order.rs:4 total"]);
    assert_eq!(a.find("total", true), ["src/till.rs:4 total"]);
    // What is gone is found in what it was.
    assert_eq!(a.find("old_rule", false), ["-src/gone.rs:1 old_rule"]);
    // As it is remembered, not as it is written.
    assert_eq!(a.find("newrule", false), ["src/till.rs:5 new_rule", "src/till.rs:8 new_rule"]);
    assert_eq!(a.find("nowhere at all", false), Vec::<String>::new());
}

#[test]
fn a_name_leads_to_its_definition_in_any_file() {
    let r = shop();
    let a = Asked::of(&r, Point::Head, Point::Now);
    let one = |s: &str| (Sought::Definitions, vec![s.to_string()]);
    assert_eq!(a.define("src/till.rs", false, "order.to‸tal"), one("src/order.rs:4 total"));
    assert_eq!(a.define("src/till.rs", false, "&Or‸der"), one("src/order.rs:1 Order"));
    assert_eq!(a.define("src/till.rs", false, "    or‸der."), one("src/till.rs:3 order"));
    assert_eq!(a.define("src/till.rs", false, "    new‸_rule"), one("src/till.rs:8 new_rule"));
    // From old code to what it called then.
    assert_eq!(a.define("src/till.rs", true, "    old‸_rule"), one("-src/gone.rs:1 old_rule"));
    // The path of a file is a way there.
    assert_eq!(a.define("docs/how.md", false, "src/or‸der"), one("src/order.rs:1"));
    // A definition leads to where it is used.
    assert_eq!(a.define("src/till.rs", false, "fn new‸_rule"), (Sought::Uses, vec!["src/till.rs:5 new_rule".into(), "src/till.rs:8 new_rule".into()]));
    // Nobody here defines it.
    r.write("src/till.rs", "fn pay() {\n    println!(\"{}\", Vec::new());\n}\n");
    let a = Asked::of(&r, Point::Head, Point::Now);
    assert_eq!(a.define("src/till.rs", false, "Vec::n‸ew"), (Sought::NotDefined, vec!["src/till.rs:2 Vec::new".into()]));
}

#[test]
fn a_range_that_ends_at_a_commit_is_searched_as_it_was_then() {
    let r = Repository::new(&[("a.rs", "fn one() {}\n"), ("b.rs", "fn two() {}\n")]);
    let first = r.commit("first", &[("a.rs", "fn one() {\n    two();\n}\n")]);
    r.commit("second", &[("b.rs", "// moved\n\nfn two() {}\n")]);
    r.write("b.rs", "// moved\n\n// again\n\nfn two() {}\n");
    let a = Asked::of(&r, Point::Before(first.clone()), Point::Commit(first));
    assert_eq!(a.define("a.rs", false, "t‸wo"), (Sought::Definitions, vec!["b.rs:1 two".into()]));
    assert_eq!(a.find("two", false), ["a.rs:2 two", "b.rs:1 two"]);
    assert_eq!(a.find("again", false), Vec::<String>::new());
    // And it is shown so too.
    let doc = a.git.load(&Wanted { path: "b.rs".into(), change: None, before: None }).doc;
    assert_eq!(doc.new.text.as_str(), "fn two() {}\n");
}

#[test]
fn a_link_out_of_the_folder_is_not_followed() {
    let r = Repository::new(&[("a.rs", "fn one() {}\n")]);
    std::fs::write(r.at.parent().unwrap().join("secret.txt"), "needle\n").unwrap();
    std::os::unix::fs::symlink("../secret.txt", r.at.join("link.txt")).unwrap();
    r.git("add link.txt");
    r.git("commit -q -m link");
    assert_eq!(Asked::of(&r, Point::Head, Point::Now).find("needle", false), Vec::<String>::new());
}

#[test]
fn a_later_search_stops_the_one_before() {
    let r = shop();
    let a = Asked::of(&r, Point::Head, Point::Now);
    assert_eq!(a.git.find(5, &a.files, "total", false).hits.len(), 4);
    a.git.newer(6);
    assert_eq!(a.git.find(5, &a.files, "total", false), Found::default());
}

/// Texts are kept from one question to the next, but an agent writes on.
#[test]
fn what_was_written_since_the_last_question_is_found() {
    let r = shop();
    let a = Asked::of(&r, Point::Head, Point::Now);
    a.git.warm(&a.files, None);
    assert_eq!(a.find("basket", false), ["src/basket.rs:1 Basket", "src/basket.rs:3 Basket"]);
    // As long as it was before, and at once.
    r.write("src/basket.rs", "pub struct Casket;\n\nimpl Casket {\n    pub fn total(&self) -> u32 {\n        1\n    }\n}\n");
    assert_eq!(a.find("basket", false), Vec::<String>::new());
    assert_eq!(a.find("casket", false).len(), 2);
    // Another file in its place, as editors save.
    std::fs::write(r.at.join("new.rs"), "pub struct Gasket;\n").unwrap();
    std::fs::rename(r.at.join("new.rs"), r.at.join("src/basket.rs")).unwrap();
    assert_eq!(a.find("gasket", false), ["src/basket.rs:1 Gasket"]);
    // No text any more, then none at all, then there again.
    std::fs::write(r.at.join("src/basket.rs"), b"Gasket\0\x01").unwrap();
    assert_eq!(a.find("gasket", false), Vec::<String>::new());
    std::fs::remove_file(r.at.join("src/basket.rs")).unwrap();
    assert_eq!(a.find("gasket", false), Vec::<String>::new());
    r.write("src/basket.rs", "pub struct Gasket;\n");
    assert_eq!(a.find("gasket", false).len(), 1);
    a.git.forget();
    assert_eq!(a.find("gasket", false).len(), 1);
}

/// The same path is asked about in its old text and in its new one.
#[test]
fn old_and_new_text_are_kept_apart() {
    let r = shop();
    let a = Asked::of(&r, Point::Head, Point::Now);
    for _ in 0..2 {
        assert_eq!(a.define("src/till.rs", true, "    old‸_rule").1, ["-src/gone.rs:1 old_rule"]);
        assert_eq!(a.define("src/till.rs", false, "    new‸_rule").1, ["src/till.rs:8 new_rule"]);
        assert_eq!(a.find("new_rule", false).len(), 2);
    }
}

#[test]
fn a_written_path_leads_to_its_own_file() {
    let r = Repository::new(&[
        (".gitignore", "x\n"),
        ("index.ts", "import './/';\nimport '///';\n"),
        ("src/index.ts", "export const a = 1;\n"),
        ("src/a/index.ts", "export const a = 2;\n"),
        ("src/a/b/x.ts", "import '../..';\nimport '..';\nimport '../../../';\n// See ../../index.ts.\n"),
    ]);
    r.git("checkout -q -b fix");
    let a = Asked::of(&r, Point::Head, Point::Now);
    let to = |path: &str, what: &str| a.define(path, false, what).1;
    assert_eq!(to("src/a/b/x.ts", "'.‸./..'"), ["src/index.ts:1"]);
    assert_eq!(to("src/a/b/x.ts", "'../‸../../'"), ["index.ts:1"]);
    assert_eq!(to("src/a/b/x.ts", "See ../‸../index"), ["src/index.ts:1"]);
    assert_eq!(to("index.ts", "'.‸//'"), [""; 0]);
    assert_eq!(to("index.ts", "'/‸//'"), [""; 0]);
}
