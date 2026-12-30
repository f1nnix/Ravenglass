//! `ravenglass`: asks the app and says what it answered. It decides nothing
//! itself. See `HELP`.

mod words;

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::{Duration, Instant};

use ravenglass_command::skill::{self, Places, State};
use ravenglass_command::wire;
use serde_json::{Value, json};

const HELP: &str = "\
Shows places in a review that is open in Ravenglass, and gives it a guide.

  ravenglass open [folder] [--from A] [--to B]   open a review of this folder
  ravenglass status                    what is open, and where the reader is
  ravenglass changes [address] [--text]          what changed, with addresses
  ravenglass show <address>            go there
  ravenglass find <words> [--changed]  lines with these words
  ravenglass define <address or name>  where it is defined: src/a.rs:12#total
  ravenglass uses <address or name>    where it is used
  ravenglass guide check <file or ->   check a guide
  ravenglass guide set <file or -> [--version V]   check it and show it
  ravenglass guide get                 the guide, with its addresses as of now
  ravenglass guide clear               take it away
  ravenglass skill install|remove|status|print     the skill for Claude Code

Addresses: src/a.rs, src/orders/, src/a.rs:12-40, src/a.rs:old:12-40,
src/a.rs#Order.total. A, B: a branch, tag or commit; fork (where the branch
began), HEAD, now (the files as they are).

  --in <folder>   the review of that folder, not of this one
  --json          the answer as JSON

It ends with 0 if it is done, 1 if it was refused, 2 if it was called wrongly,
3 if Ravenglass isn't running.
";

/// Called wrongly.
struct Wrong(String);

#[derive(Default)]
struct Given {
    words: Vec<String>,
    json: bool,
    text: bool,
    changed: bool,
    folder: Option<String>,
    from: Option<String>,
    to: Option<String>,
    version: Option<String>,
}

fn read(args: impl Iterator<Item = String>) -> Result<Given, Wrong> {
    let (mut g, mut args) = (Given::default(), args);
    while let Some(a) = args.next() {
        let (name, inline) = a.split_once('=').filter(|_| a.starts_with("--")).map_or((a.as_str(), None), |(n, v)| (n, Some(v.to_string())));
        let mut value = || inline.clone().or_else(|| args.next()).filter(|v| !v.is_empty()).map(Some).ok_or_else(|| Wrong(format!("`{name}` of what?")));
        match name {
            "--json" => g.json = true,
            "--text" => g.text = true,
            "--changed" => g.changed = true,
            "--in" => g.folder = value()?,
            "--from" => g.from = value()?,
            "--to" => g.to = value()?,
            "--version" => g.version = value()?,
            "--" => g.words.extend(args.by_ref()),
            _ if a.starts_with("--") => return Err(Wrong(format!("There is no `{name}`."))),
            _ => g.words.push(a),
        }
    }
    Ok(g)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None | Some("help" | "--help" | "-h") => {
            print!("{HELP}");
            return ExitCode::SUCCESS;
        }
        Some("--version") if args.len() == 1 => {
            println!("ravenglass {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        _ if args.iter().any(|a| a == "--help" || a == "-h") => {
            print!("{HELP}");
            return ExitCode::SUCCESS;
        }
        _ => {}
    }
    match read(args.into_iter()).and_then(run) {
        Ok(code) => ExitCode::from(code),
        Err(Wrong(why)) => {
            eprintln!("{why}\n`ravenglass help` says how it is used.");
            ExitCode::from(2)
        }
    }
}

fn run(g: Given) -> Result<u8, Wrong> {
    let words: Vec<&str> = g.words.iter().map(String::as_str).collect();
    let one = |what: &str, rest: &[&str]| match rest {
        [w] => Ok(w.to_string()),
        _ => Err(Wrong(format!("One {what} is needed."))),
    };
    let mut q = match words[..] {
        ["skill", ref rest @ ..] => return skill(&one("of install, remove, status, print", rest)?, g.json),
        ["open", ref rest @ ..] => {
            if rest.first().is_some_and(|r| r.contains("://") || r.starts_with('!')) {
                return Err(Wrong("A merge request is opened in Ravenglass itself: “Open a Merge Request…” in the menu File.".into()));
            }
            let folder = if rest.is_empty() { ".".into() } else { one("folder", rest)? };
            json!({ "do": "open", "folder": real(&folder)?, "from": g.from, "to": g.to })
        }
        ["status"] => json!({ "do": "status" }),
        ["changes", ref rest @ ..] => json!({ "do": "changes", "at": if rest.is_empty() { None } else { Some(one("address", rest)?) }, "text": g.text }),
        ["show", ref rest @ ..] => json!({ "do": "show", "at": one("address", rest)? }),
        ["find", ref rest @ ..] if !rest.is_empty() => json!({ "do": "find", "words": rest.join(" "), "changed": g.changed }),
        [what @ ("define" | "uses"), ref rest @ ..] => json!({ "do": what, "at": one("address or name", rest)? }),
        ["guide", what @ ("check" | "set"), ref rest @ ..] => json!({ "do": format!("guide {what}"), "text": text(&one("file", rest)?)?, "version": g.version }),
        ["guide", what @ ("get" | "clear")] => json!({ "do": format!("guide {what}") }),
        [] => return Err(Wrong("What is to be done?".into())),
        _ => return Err(Wrong(format!("There is no `ravenglass {}`.", words.join(" ")))),
    };
    q["v"] = 1.into();
    match &g.folder {
        Some(f) => q["in"] = real(f)?.into(),
        // The status is of all that are open.
        None if q["do"] != "status" && q["do"] != "open" => q["in"] = real(".")?.into(),
        None => {}
    }
    let support = wire::support().ok_or_else(|| Wrong("There is no home folder.".into()))?;
    let at = wire::socket(&support);
    let answer = match wire::ask(&at, &q) {
        Ok(None) if q["do"] == "open" => { start(&at); wire::ask(&at, &q) }
        a => a,
    };
    let answer = match answer {
        Ok(Some(a)) => a,
        Ok(None) => {
            say(&json!({ "v": 1, "ok": false, "code": "not-running", "say": "Ravenglass isn't running. `ravenglass open` starts it." }), &q, g.json);
            return Ok(3);
        }
        Err(e) => json!({ "v": 1, "ok": false, "code": "failed", "say": format!("Ravenglass didn't answer: {e}.") }),
    };
    say(&answer, &q, g.json);
    Ok(u8::from(answer["ok"] != true))
}

fn say(answer: &Value, question: &Value, json: bool) {
    let is_done = answer["ok"] == true;
    let text = if json { format!("{answer}\n") } else { words::of(answer, question["do"].as_str().unwrap_or_default()) };
    // Whoever reads it may have had enough.
    use std::io::Write;
    let _ = if is_done || json { std::io::stdout().write_all(text.as_bytes()) } else { std::io::stderr().write_all(text.as_bytes()) };
}

fn real(folder: &str) -> Result<String, Wrong> {
    let at = std::fs::canonicalize(folder).map_err(|e| Wrong(format!("`{folder}`: {e}.")))?;
    at.into_os_string().into_string().map_err(|_| Wrong(format!("`{folder}` has a name that isn't text.")))
}

fn text(file: &str) -> Result<String, Wrong> {
    if file != "-" {
        return std::fs::read_to_string(file).map_err(|e| Wrong(format!("`{file}`: {e}.")));
    }
    let mut all = String::new();
    std::io::stdin().read_to_string(&mut all).map_err(|e| Wrong(format!("There is no text: {e}.")))?;
    Ok(all)
}

// ----- the app ----------------------------------------------------------------------

/// This very file, not the link that led here.
fn helper() -> Option<PathBuf> {
    std::fs::canonicalize(std::env::current_exe().ok()?).ok()
}

/// Starts the app this command belongs to and waits till it listens.
fn start(at: &Path) {
    let app = helper().and_then(|h| h.ancestors().find(|a| a.extension().is_some_and(|e| e == "app")).map(Path::to_path_buf));
    let mut c = Command::new("/usr/bin/open");
    // What the user is typing in goes on having the keyboard.
    c.arg("-g");
    if let Some(s) = std::env::var_os("RAVENGLASS_SUPPORT") {
        let mut set = std::ffi::OsString::from("RAVENGLASS_SUPPORT=");
        set.push(s);
        c.arg("--env").arg(set);
    }
    match app {
        Some(a) => c.arg("-a").arg(a),
        None => c.args(["-a", "Ravenglass"]),
    };
    if !c.status().is_ok_and(|s| s.success()) {
        return;
    }
    let began = Instant::now();
    while began.elapsed() < Duration::from_secs(20) && !std::os::unix::net::UnixStream::connect(at).is_ok() {
        std::thread::sleep(Duration::from_millis(50));
    }
}

// ----- the skill ----------------------------------------------------------------------

fn skill(what: &str, json: bool) -> Result<u8, Wrong> {
    if what == "print" {
        print!("{}", skill::WORDS);
        return Ok(0);
    }
    let places = helper().and_then(Places::here).ok_or_else(|| Wrong("There is no home folder.".into()))?;
    let done = match what {
        "status" => Ok(places.status()),
        "install" => places.install(),
        "remove" => places.remove(),
        _ => return Err(Wrong(format!("There is no `ravenglass skill {what}`."))),
    };
    match done {
        Ok(s) => {
            let state = match s.state {
                State::NoClaude => "no-claude",
                State::Missing => "missing",
                State::Installed => "installed",
                State::Old => "old",
                State::Another => "another",
            };
            let link = s.link.as_ref().map(|l| l.display().to_string());
            if json {
                println!("{}", json!({ "ok": true, "state": state, "skill": s.skill.display().to_string(), "link": link }));
            } else {
                print!("{}", words::skill(&s, &places.claude));
            }
            Ok(0)
        }
        Err(e) => {
            if json { println!("{}", json!({ "ok": false, "say": e.to_string() })) } else { eprintln!("{e}.") }
            Ok(1)
        }
    }
}
