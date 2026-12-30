//! Answers in words. An agent reads them too: they are shorter than JSON.

use std::fmt::Write;
use std::path::Path;

use ravenglass_command::skill::{State, Status};
use serde_json::Value;

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}

fn n(v: &Value, k: &str) -> u64 {
    v[k].as_u64().unwrap_or(0)
}

fn all<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    v[k].as_array().map_or(&[], |a| a)
}

/// `1 file`, `3 files`
fn count(n: u64, what: &str) -> String {
    if n == 1 { format!("1 {what}") } else { format!("{n} {what}s") }
}

/// `+3 −1`
fn sizes(v: &Value) -> String {
    let some = |n: u64, sign: char| (n > 0).then(|| format!("{sign}{n}"));
    [some(n(v, "added"), '+'), some(n(v, "removed"), '−')].into_iter().flatten().collect::<Vec<_>>().join(" ")
}

pub fn of(a: &Value, what: &str) -> String {
    if a["ok"] != true {
        let mut out = format!("{}\n", s(a, "say"));
        troubles(&mut out, a, "errors");
        return out;
    }
    match what {
        "status" => status(a),
        "open" => review(a),
        "changes" => changes(a),
        "show" => format!("{}\n", s(a, "at")),
        "find" => hits(a, "Nothing has these words."),
        "define" | "uses" => match s(a, "found") {
            "nothing" => format!("`{}` isn't in these files.\n", s(a, "name")),
            "uses" if what == "define" => format!("`{}` isn't defined in these files. It is used here:\n{}", s(a, "name"), hits(a, "")),
            _ => hits(a, ""),
        },
        "guide check" => guide(a, "The guide is good."),
        "guide set" => guide(a, "The guide is in Ravenglass."),
        "guide get" => kept(a),
        "guide clear" => "The guide is gone.\n".into(),
        _ => format!("{a}\n"),
    }
}

fn troubles(out: &mut String, a: &Value, k: &str) {
    for t in all(a, k) {
        match n(t, "line") {
            0 => _ = writeln!(out, "  {}", s(t, "say")),
            line => _ = writeln!(out, "  line {line}: {}", s(t, "say")),
        }
    }
}

fn status(a: &Value) -> String {
    let reviews = all(a, "reviews");
    if reviews.is_empty() {
        return "No review is open. `ravenglass open <folder>` opens one.\n".into();
    }
    reviews.iter().map(review).collect::<Vec<_>>().join("\n")
}

fn review(r: &Value) -> String {
    let mut out = format!("{}\n", s(r, "folder"));
    if r["say"].is_string() {
        let _ = writeln!(out, "  {}", s(r, "say"));
        return out;
    }
    let mut line = |name: &str, text: String| if !text.is_empty() { let _ = writeln!(out, "  {name:<10}{text}"); };
    line("branch", s(r, "branch").into());
    if r["request"].is_object() {
        line("request", format!("!{} {} ({})", n(&r["request"], "number"), s(&r["request"], "title"), s(&r["request"], "link")));
    }
    let from = match s(&r["range"], "from") {
        "fork" => format!("where the branch left {}", r["range"]["main"].as_str().unwrap_or("main")),
        from => from.into(),
    };
    let to = if s(&r["range"], "to") == "now" { "the files as they are" } else { s(&r["range"], "to") };
    line("compared", format!("from {from} to {to}"));
    line("changed", format!("{}, {}; {} read", count(n(r, "files"), "file"), sizes(r), n(r, "read")));
    line("reader at", s(r, "at").into());
    line("change", s(r, "change").into());
    line("selected", s(r, "selected").into());
    if r["guide"].is_object() {
        line("guide", s(&r["guide"], "title").into());
        for b in all(&r["guide"], "blocks") {
            let number = b["number"].as_u64().map_or("-".into(), |n| n.to_string());
            let left = if n(b, "left") == 0 { "read".into() } else { format!("{} of {} lines left", n(b, "left"), n(b, "lines")) };
            let other = if b["changed"] == true { ", changed since it was written" } else { "" };
            line("", format!("{number:>2} {}: {left}{other}", s(b, "title")));
        }
    }
    out
}

fn changes(a: &Value) -> String {
    let files = all(a, "files");
    let sum = |k: &str| files.iter().map(|f| n(f, k)).sum::<u64>();
    let mut out = format!("{}, +{} −{}, version {}\n", count(files.len() as u64, "file"), sum("added"), sum("removed"), s(a, "version"));
    for f in files {
        let more = [f["old_path"].as_str().map(|p| format!("was {p}")), f["kind"].as_str().map(Into::into)].into_iter().flatten().collect::<Vec<_>>().join(", ");
        let _ = writeln!(out, "\n{} {}  {}{}", s(f, "status"), s(f, "path"), sizes(f), if more.is_empty() { String::new() } else { format!("  ({more})") });
        for c in all(f, "changes") {
            let _ = write!(out, "  {}  {}", s(c, "at"), sizes(c));
            if let Some(o) = c["old"].as_str() {
                let _ = write!(out, "  {}", o.rsplit_once(":old:").map_or(o.into(), |p| format!("old:{}", p.1)));
            }
            if let Some(i) = c["in"].as_str() {
                let _ = write!(out, "  in {i}");
            }
            out.push('\n');
            c["text"].as_str().into_iter().flat_map(str::lines).for_each(|l| _ = writeln!(out, "    {l}"));
        }
    }
    out
}

fn hits(a: &Value, none: &str) -> String {
    let hits = all(a, "hits");
    if hits.is_empty() {
        return format!("{none}\n");
    }
    let mut out: String = hits.iter().map(|h| if s(h, "at") == s(h, "text") { format!("{}\n", s(h, "at")) } else { format!("{}  {}\n", s(h, "at"), s(h, "text")) }).collect();
    if a["more"] == true {
        out.push_str("There are more.\n");
    }
    out
}

fn guide(a: &Value, done: &str) -> String {
    let mut out = format!("{done}\n");
    for b in all(a, "blocks") {
        let number = b["number"].as_u64().map_or("-".into(), |n| n.to_string());
        let _ = writeln!(out, "  {number:>2} {}: {}, {}", s(b, "title"), count(n(b, "files"), "file"), sizes(b));
    }
    if !all(a, "warnings").is_empty() {
        out.push_str("To look at:\n");
        troubles(&mut out, a, "warnings");
    }
    out
}

/// The guide itself goes to a file as it is; what is said about it is on the
/// lines before, as notes that Markdown doesn't show.
fn kept(a: &Value) -> String {
    let mut out = format!("<!-- version {} -->\n", s(a, "version"));
    for b in all(a, "changed") {
        let _ = writeln!(out, "<!-- changed since it was written: {} {} -->", n(b, "number"), s(b, "title"));
    }
    let left: Vec<&str> = all(a, "left").iter().filter_map(Value::as_str).collect();
    if !left.is_empty() {
        let _ = writeln!(out, "<!-- in no block: {} -->", left.join(" "));
    }
    for e in all(a, "errors") {
        let _ = writeln!(out, "<!-- {} -->", s(e, "say"));
    }
    out + s(a, "text")
}

pub fn skill(st: &Status, claude: &Path) -> String {
    let link = st.link.as_ref().map(|l| l.display().to_string());
    let skill = st.skill.display();
    match st.state {
        State::NoClaude => format!("Claude Code isn't here: there is no {}.\n", claude.display()),
        State::Missing => format!("The skill isn't installed. `ravenglass skill install` writes\n  {skill}\n{}", link.map(|l| format!("  {l}, a link to this command\n")).unwrap_or_default()),
        State::Installed => format!("The skill is installed:\n  {skill}\n{}", link.map(|l| format!("  {l}\n")).unwrap_or_else(|| "There is no folder to put a link to the command in; the skill says where it is.\n".into())),
        State::Old => format!("The skill is of another version, or its link leads nowhere: `ravenglass skill install` renews it.\n  {skill}\n"),
        State::Another => format!("This skill isn't Ravenglass's, or was changed since, so it stays as it is: {skill}\n"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn answers_are_said_in_words() {
        let a = json!({ "ok": true, "version": "abc", "files": [{ "path": "a.rs", "status": "renamed", "old_path": "b.rs", "added": 3, "removed": 1, "changes": [{ "at": "a.rs:4-6", "old": "a.rs:old:4", "added": 3, "removed": 1, "in": "fn a() {", "text": " x\n+y\n" }] }] });
        assert_eq!(of(&a, "changes"), "1 file, +3 −1, version abc\n\nrenamed a.rs  +3 −1  (was b.rs)\n  a.rs:4-6  +3 −1  old:4  in fn a() {\n     x\n    +y\n");
        let no = json!({ "ok": false, "say": "The guide has an error.", "errors": [{ "line": 3, "say": "There is no `x`." }] });
        assert_eq!(of(&no, "guide set"), "The guide has an error.\n  line 3: There is no `x`.\n");
        let g = json!({ "ok": true, "version": "abc", "text": "# A\n", "left": ["b.rs", "c.rs:1"], "changed": [{ "number": 2, "title": "B" }] });
        assert_eq!(of(&g, "guide get"), "<!-- version abc -->\n<!-- changed since it was written: 2 B -->\n<!-- in no block: b.rs c.rs:1 -->\n# A\n");
        assert_eq!(of(&json!({ "ok": true, "reviews": [] }), "status"), "No review is open. `ravenglass open <folder>` opens one.\n");
    }
}
