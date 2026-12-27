//! How long opening, listing and loading take: `cargo run --release --example speed -- folder`
use ravenglass_app::*;
use ravenglass_runtime::git::Git;
use std::time::Instant;
fn main() {
    for path in std::env::args().skip(1) {
        let t = Instant::now();
        let (git, repo) = match Git::open(&path) { Ok(g) => g, Err(e) => { println!("{path}: {e:?}"); continue } };
        let opened = t.elapsed();
        println!("{} ({:?}): open {opened:.1?}", repo.name, repo.branch);
        for (from, name) in [(Point::Fork, "branch"), (Point::Head, "not committed"), (Point::Before("HEAD~4".into()), "last 5")] {
            let t = Instant::now();
            match git.list(&Range::new(from, Point::Now)) {
                Err(e) => println!("  {name}: {e:?} {:.1?}", t.elapsed()),
                Ok(l) => {
                    let took = t.elapsed();
                    let mut worst = (std::time::Duration::ZERO, String::new());
                    let t = Instant::now();
                    let mut hunks = 0;
                    for c in l.changes.iter() {
                        let one = Instant::now();
                        let d = git.load(&Wanted { path: c.path.clone(), change: Some(c.clone()), before: None });
                        hunks += d.doc.hunks.len();
                        if one.elapsed() > worst.0 { worst = (one.elapsed(), c.path.to_string()) }
                    }
                    println!("  {name}: {took:.1?}; main {:?}, {} commits, {} changed, {hunks} hunks; all loaded in {:.1?}, slowest {:.1?} {}", l.main, l.commits, l.changes.len(), t.elapsed(), worst.0, worst.1);
                }
            }
        }
        let t = Instant::now();
        let p = git.points();
        println!("  points {:.1?}: {} commits ({} own), {} branches", t.elapsed(), p.commits.len(), p.own, p.branches.len());
    }
}
