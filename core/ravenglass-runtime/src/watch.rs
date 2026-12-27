//! Hearing that the folder changed.
//!
//! Only that: what changed is then asked of git, so events that were lost,
//! joined or late do no harm. Files git ignores (a build writes thousands)
//! and git's own bookkeeping are not listened to.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use notify::{EventKind, RecursiveMode, Watcher as _};

use crate::Msg;
use crate::git::Git;

/// A burst of writes ends when nothing came for this long, or it has
/// lasted for that long.
const QUIET: Duration = Duration::from_millis(50);
const LONGEST: Duration = Duration::from_millis(300);

/// Dropping it ends the watch.
pub(crate) struct Watching {
    _watcher: notify::RecommendedWatcher,
}

pub(crate) fn start(git: &Arc<Git>, inbox: Sender<Msg>) -> Option<Watching> {
    let (tell, heard) = mpsc::channel();
    let known = git.clone();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        let news = match &event {
            Ok(e) if matches!(e.kind, EventKind::Access(_)) => false,
            Ok(e) => e.need_rescan() || e.paths.is_empty() || e.paths.iter().any(|p| matters(&known, p)),
            Err(_) => true,
        };
        if news {
            let _ = tell.send(());
        }
    })
    .map_err(|e| log::error!("cannot watch: {e}"))
    .ok()?;
    let mut places: Vec<&PathBuf> = vec![&git.root];
    if !git.common_dir.starts_with(&git.root) {
        places.push(&git.common_dir);
    }
    if !places.iter().any(|p| git.git_dir.starts_with(p)) {
        places.push(&git.git_dir);
    }
    for place in places {
        watcher.watch(place, RecursiveMode::Recursive).map_err(|e| log::error!("cannot watch {}: {e}", place.display())).ok()?;
    }
    std::thread::Builder::new().name("ravenglass-watch".into()).spawn(move || gather(&heard, &inbox)).ok()?;
    Some(Watching { _watcher: watcher })
}

fn gather(heard: &Receiver<()>, inbox: &Sender<Msg>) {
    while heard.recv().is_ok() {
        let first = Instant::now();
        while first.elapsed() < LONGEST && heard.recv_timeout(QUIET).is_ok() {}
        if inbox.send(Msg::Task(Box::new(|rt| rt.changed()))).is_err() {
            break;
        }
    }
}

fn matters(git: &Git, path: &Path) -> bool {
    for dir in [&git.git_dir, &git.common_dir] {
        if let Ok(inside) = path.strip_prefix(dir) {
            let name = inside.to_string_lossy();
            return !name.ends_with(".lock") && (matches!(&*name, "HEAD" | "index" | "MERGE_HEAD" | "packed-refs") || name.starts_with("refs/"));
        }
    }
    let Ok(inside) = path.strip_prefix(&git.root) else { return false };
    // Another repository inside ours, or its folder.
    if inside.components().any(|c| c.as_os_str() == ".git") || path.file_name().is_some_and(|n| n == ".DS_Store") {
        return false;
    }
    !git.ignored.read().iter().any(|i| path.starts_with(i))
}
