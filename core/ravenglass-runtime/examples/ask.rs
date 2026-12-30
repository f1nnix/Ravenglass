//! Asks a repository where a name is defined, or for some words, and how
//! long that takes: the first time, and when the texts are known.
//!
//!     cargo run --release --example ask -- ~/dev/some-repository src/main.rs:12:8
//!     cargo run --release --example ask -- ~/dev/some-repository "open folder"

use std::sync::Arc;
use std::time::Instant;

use ravenglass_app::{Point, Range, Wanted, Where};
use ravenglass_runtime::git::Git;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [folder, asked @ ..] = &args[..] else { panic!("a folder, and what to ask") };
    let git = Git::open(folder).expect("a repository").0;
    let files = Arc::new(git.list(&Range::new(Point::Head, Point::Now)).expect("a list"));
    for (n, what) in asked.iter().enumerate() {
        let parts: Vec<&str> = what.rsplitn(3, ':').collect();
        if let [unit, line, path] = parts[..]
            && let (Ok(unit), Ok(line)) = (unit.parse::<u32>(), line.parse::<u32>())
        {
            let doc = git.load(&Wanted { path: path.into(), change: None, before: None }).doc;
            let at = Where { path: path.into(), old_path: None, old: false, line: line - 1, doc };
            let (found, times) = timed(&git, || git.define(n as u64 + 1, &files, &at, unit - 1, false));
            println!("{what} {} {:?} {times}, {} found, {} sure", found.name, found.sought, found.found.hits.len(), found.sure);
            for h in found.found.hits.iter().take(5) {
                println!("    {}:{} {}", h.path, h.line + 1, h.text);
            }
        } else {
            let (found, times) = timed(&git, || git.find(n as u64 + 1, &files, what, false));
            println!("{what}: {times}, {} found{}", found.hits.len(), if found.more { " and more" } else { "" });
            for h in found.hits.iter().take(3) {
                println!("    {}:{} {}", h.path, h.line + 1, h.text);
            }
        }
    }
}

fn timed<T>(git: &Git, ask: impl Fn() -> T) -> (T, String) {
    let time = || {
        let start = Instant::now();
        let answer = ask();
        (answer, start.elapsed().as_secs_f64() * 1000.0)
    };
    git.forget();
    let first = time().1;
    let mut again: Vec<(T, f64)> = (0..9).map(|_| time()).collect();
    again.sort_by(|a, b| a.1.total_cmp(&b.1));
    let (answer, middle) = again.swap_remove(4);
    (answer, format!("{first:.1} ms, then {middle:.1} ms"))
}
