//! Commands from outside, in real repositories.

mod common;

use common::*;
use ravenglass_app::*;
use serde_json::{Value, json};

fn shop() -> Repository {
    let r = Repository::new(&[
        ("src/till.rs", "use crate::order::Order;\n\nfn pay(order: &Order) {\n    order.total();\n}\n"),
        ("src/order.rs", "pub struct Order;\n\nimpl Order {\n    pub fn total(&self) -> u32 {\n        0\n    }\n\n    pub fn name(&self) {}\n}\n"),
        ("src/gone.rs", "fn one() {}\nfn two() {}\n"),
        ("docs/how.md", "Look at `src/order.rs`.\n"),
    ]);
    r.git("checkout -q -b fix");
    r.write("src/order.rs", "pub struct Order;\n\nimpl Order {\n    /// All of it.\n    pub fn total(&self) -> u32 {\n        self.sum()\n    }\n\n    pub fn name(&self) {}\n\n    fn sum(&self) -> u32 {\n        1\n    }\n}\n");
    std::fs::remove_file(r.at.join("src/gone.rs")).unwrap();
    r.write("src/new.rs", "pub fn fresh() {}\n");
    r
}

const GUIDE: &str = "# The sum\n\nSee [the total](src/order.rs#Order.total).\n\n## Counting\n\nIt is counted now.\n\n```changes\nsrc/order.rs\n```\n\n```remark question src/order.rs#sum\nWhy one?\n```\n\n## The rest\n\n```changes skim\nsrc/\n```\n";

fn ask(a: &App, q: Value) -> Value {
    a.runtime.ask(&q, None, false)
}

fn ok(a: &App, q: Value) -> Value {
    let r = ask(a, q);
    assert_eq!(r["ok"], true, "{r}");
    r
}

fn refused(a: &App, q: Value) -> (String, String) {
    let r = ask(a, q);
    assert_eq!(r["ok"], false, "{r}");
    (r["code"].as_str().unwrap().into(), r["say"].as_str().unwrap().into())
}

fn at(r: &Value) -> Vec<&str> {
    r["hits"].as_array().unwrap().iter().map(|h| h["at"].as_str().unwrap()).collect()
}

#[test]
fn the_changes_have_addresses() {
    let r = shop();
    let a = App::open(&r);
    let c = ok(&a, json!({ "do": "changes", "text": true }));
    let files = c["files"].as_array().unwrap();
    let said: Vec<String> = files.iter().map(|f| format!("{} {} {}", f["status"].as_str().unwrap(), f["path"].as_str().unwrap(), f["changes"].as_array().unwrap().iter().map(|h| h["at"].as_str().unwrap()).collect::<Vec<_>>().join(" "))).collect();
    assert_eq!(said, ["deleted src/gone.rs src/gone.rs:old:1-2", "added src/new.rs src/new.rs:1", "changed src/order.rs src/order.rs:4 src/order.rs:6 src/order.rs:10-13"]);
    let second = &files[2]["changes"][1];
    assert_eq!((second["old"].as_str(), second["in"].as_str()), (Some("src/order.rs:old:5"), Some("pub fn total(&self) -> u32 {")));
    assert_eq!(second["text"], "     pub fn total(&self) -> u32 {\n-        0\n+        self.sum()\n     }\n \n     pub fn name(&self) {}\n");
    assert_eq!(ok(&a, json!({ "do": "changes", "at": "src/new.rs" }))["files"].as_array().unwrap().len(), 1);
    // The same code has the same name; other code another.
    let v = c["version"].clone();
    assert_eq!(ok(&a, json!({ "do": "changes" }))["version"], v);
    r.write("src/new.rs", "pub fn fresher() {}\n");
    assert_ne!(ok(&a, json!({ "do": "changes" }))["version"], v);
    let (code, say) = refused(&a, json!({ "do": "guide set", "text": GUIDE, "version": v }));
    assert!(code == "stale" && say.contains("`src/new.rs`") && !say.contains("order.rs"), "{say}");
}

#[test]
fn places_are_shown_and_found() {
    let r = shop();
    let a = App::open(&r);
    assert_eq!(ok(&a, json!({ "do": "show", "at": "src/order.rs#Order.total" }))["at"], "src/order.rs:5");
    let v = a.until("there", |v| v.open.as_ref().is_some_and(|o| o.doc.is_some()));
    assert_eq!((&*v.open.unwrap().path, v.reveal.target), ("src/order.rs", Target::Line { old: false, line: 4, start: 0, len: 0, to: 5 }));
    assert_eq!(ok(&a, json!({ "do": "show", "at": "src" }))["at"], "src/");
    // A file that was made just now.
    r.write("src/late.rs", "fn late() {}\n");
    ok(&a, json!({ "do": "show", "at": "src/late.rs:1" }));
    a.until("late", |v| v.open.as_ref().is_some_and(|o| &*o.path == "src/late.rs" && o.doc.is_some()));

    for (q, code, has) in [
        ("order.rs", "nowhere", "Is it `src/order.rs`?"),
        ("src/order.rs:99", "nowhere", "14 lines"),
        ("src/order.rs#nothing", "nowhere", "isn't defined"),
        ("src/gone.rs:1", "nowhere", "`src/gone.rs:old:1`"),
        ("../x", "usage", "isn't an address"),
    ] {
        let (c, say) = refused(&a, json!({ "do": "show", "at": q }));
        assert!(c == code && say.contains(has), "{q}: {c} {say}");
    }

    assert_eq!(at(&ok(&a, json!({ "do": "find", "words": "total" })))[..2], ["src/order.rs:5", "src/till.rs:4"]);
    assert_eq!(at(&ok(&a, json!({ "do": "find", "words": "total", "changed": true }))), ["src/order.rs:5"]);
    let d = ok(&a, json!({ "do": "define", "at": "src/till.rs:4#total" }));
    assert_eq!((at(&d), d["found"].as_str()), (vec!["src/order.rs:5"], Some("definitions")));
    assert_eq!(at(&ok(&a, json!({ "do": "define", "at": "Order.total" }))), ["src/order.rs:5"]);
    assert_eq!(ok(&a, json!({ "do": "define", "at": "Till.total" }))["found"], "nothing");
    assert_eq!(at(&ok(&a, json!({ "do": "uses", "at": "src/order.rs#total" }))), ["src/order.rs:5", "src/till.rs:4"]);
    assert_eq!(at(&ok(&a, json!({ "do": "uses", "at": "sum" }))), ["src/order.rs:6", "src/order.rs:11"]);
    assert_eq!(refused(&a, json!({ "do": "delete everything" })).0, "usage");
}

#[test]
fn a_guide_is_checked_shown_and_taken_back() {
    let r = shop();
    let a = App::open(&r);
    assert_eq!(refused(&a, json!({ "do": "guide get" })).0, "no-guide");
    let c = ok(&a, json!({ "do": "guide check", "text": GUIDE }));
    assert_eq!(c["blocks"], json!([{ "number": 1, "title": "Counting", "files": 1, "added": 6, "removed": 1 }, { "number": 2, "title": "The rest", "files": 2, "added": 1, "removed": 2 }]));
    assert_eq!((&c["warnings"], &c["left"]), (&json!([]), &json!([])));
    assert!(a.runtime.view().guided.is_none());

    let bad = ask(&a, json!({ "do": "guide set", "text": GUIDE.replace("src/\n", "src/order.rs\nsrc/none.rs\n") }));
    assert_eq!((bad["code"].as_str(), bad["errors"].as_array().unwrap().len()), (Some("guide"), 2), "{bad}");

    ok(&a, json!({ "do": "guide set", "text": GUIDE }));
    let v = a.until("the guide", |v| v.guiding && v.blocks.iter().map(|b| b.files).eq([1, 2, 0]));
    assert!(!v.blocks[0].is_other, "nothing has changed since");
    a.runtime.send(Event::FollowLink(0));
    a.until("the total", |v| matches!(v.reveal.target, Target::Line { line: 4, to: 5, .. }));
    let v = a.until("the file", |v| v.open.as_ref().is_some_and(|o| o.threads.len() == 1));
    assert_eq!(v.open.unwrap().threads[0].line, 10);

    // The code goes on; the addresses of the guide go with it.
    let s = ok(&a, json!({ "do": "status" }));
    assert_eq!((s["guide"]["blocks"][0]["left"].as_u64(), s["files"].as_u64(), s["at"].as_str()), (Some(7), Some(3), Some("src/order.rs:4")));
    let lines = GUIDE.replace("src/order.rs\n```", "src/order.rs:4-6\n```");
    let s = ok(&a, json!({ "do": "guide set", "text": lines }));
    assert_eq!(s["left"], json!([]), "the folder has the rest of it");
    let old = std::fs::read_to_string(r.at.join("src/order.rs")).unwrap();
    r.write("src/order.rs", &format!("// new\n// too\n{old}"));
    r.write("docs/how.md", "Look.\n");
    let g = ok(&a, json!({ "do": "guide get" }));
    assert!(g["text"].as_str().unwrap().contains("```changes\nsrc/order.rs:6-8\n```"), "{g}");
    assert_eq!(g["left"], json!(["docs/how.md"]));
    ok(&a, json!({ "do": "guide clear" }));
    a.until("no guide", |v| v.guided.is_none());
}

#[test]
fn another_comparison_is_asked_for() {
    let r = shop();
    r.commit("all of it", &[]);
    let a = App::open(&r);
    let s = ok(&a, json!({ "do": "open", "from": "main" }));
    assert_eq!((s["range"]["from"].as_str(), s["files"].as_u64()), (Some("main"), Some(3)));
    assert_eq!(ok(&a, json!({ "do": "open", "from": "HEAD" }))["files"], 0);
    assert_eq!(ok(&a, json!({ "do": "open", "from": "HEAD~1", "to": "HEAD" }))["files"], 3);
    assert_eq!(refused(&a, json!({ "do": "open", "from": "nobody" })).0, "range");
    assert_eq!(refused(&a, json!({ "do": "open", "from": "--output=x" })).0, "range");
}
