//! The other side of the command `ravenglass`: the socket, and which of the
//! open reviews a question is about. The reviews answer themselves
//! (`ravenglass_runtime::ask`).

use std::io::BufReader;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use ravenglass_command::skill::{Places, State};
use ravenglass_command::wire;
use ravenglass_runtime::{VERSION, refusal};
use serde_json::{Value, json};

use crate::Core;

/// Whoever asks more at once waits till somebody is done.
const AT_ONCE: usize = 8;

/// The windows. Each of these is called on a thread of its own, and may wait
/// for the main one.
#[uniffi::export(with_foreign)]
pub trait CommandHost: Send + Sync {
    /// Those with a folder, the one in front first.
    fn reviews(&self) -> Vec<ReviewItem>;

    /// Opens the folder in a window, or shows the one that has it.
    fn show(&self, folder: String) -> Option<ReviewItem>;

    /// Something was shown in it: its window is to be seen, but what the user
    /// types goes on where it went.
    fn bring(&self, folder: String);
}

#[derive(uniffi::Record, Clone)]
pub struct ReviewItem {
    pub core: Arc<Core>,
    pub folder: String,
    /// What is selected in the code, as an address.
    pub selected: Option<String>,
    /// The keys the user presses go into some text.
    pub typing: bool,
}

#[derive(uniffi::Object)]
pub struct Commands {
    at: PathBuf,
    is_over: Arc<AtomicBool>,
}

struct Desk {
    host: Arc<dyn CommandHost>,
    busy: AtomicUsize,
}

/// `None`: another one of the app listens there, or the folder can't be
/// written to.
#[uniffi::export]
pub fn serve_commands(support: String, host: Arc<dyn CommandHost>) -> Option<Arc<Commands>> {
    let at = wire::socket(Path::new(&support));
    let listener = wire::listen(&at).map_err(|e| log::warn!("no commands: {e}")).ok()??;
    let is_over = Arc::new(AtomicBool::new(false));
    let desk = Arc::new(Desk { host, busy: AtomicUsize::new(0) });
    let over = is_over.clone();
    std::thread::Builder::new().name("ravenglass-commands".into()).spawn(move || listen(&listener, &desk, &over)).ok()?;
    Some(Arc::new(Commands { at, is_over }))
}

#[uniffi::export]
impl Commands {
    /// Nobody can ask any more. Call it before the program ends.
    pub fn stop(&self) {
        if !self.is_over.swap(true, Ordering::AcqRel) {
            // It waits for somebody: that is us.
            let _ = UnixStream::connect(&self.at);
            let _ = std::fs::remove_file(&self.at);
        }
    }
}

fn listen(listener: &UnixListener, desk: &Arc<Desk>, is_over: &AtomicBool) {
    for stream in listener.incoming() {
        if is_over.load(Ordering::Acquire) {
            return;
        }
        let Ok(stream) = stream else { continue };
        while desk.busy.load(Ordering::Acquire) >= AT_ONCE {
            std::thread::sleep(Duration::from_millis(5));
        }
        desk.busy.fetch_add(1, Ordering::AcqRel);
        let own = desk.clone();
        let started = std::thread::Builder::new().name("ravenglass-command".into()).spawn(move || {
            // One that fails is no reason to answer nobody any more.
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| own.serve(stream)));
            own.busy.fetch_sub(1, Ordering::AcqRel);
        });
        if started.is_err() {
            desk.busy.fetch_sub(1, Ordering::AcqRel);
        }
    }
}

impl Desk {
    fn serve(&self, stream: UnixStream) {
        if !wire::is_own(&stream) {
            return;
        }
        let _ = stream.set_read_timeout(Some(Duration::from_secs(20)));
        let Ok(mut to) = stream.try_clone() else { return };
        let mut from = BufReader::new(stream);
        loop {
            let answer = match wire::read(&mut from) {
                Ok(Some(q)) => self.answer(&q),
                Ok(None) => return,
                Err(e) if e.kind() == std::io::ErrorKind::InvalidData => {
                    let _ = wire::write(&mut to, &refusal("usage", &format!("This can't be read: {e}.")));
                    return;
                }
                Err(_) => return,
            };
            if wire::write(&mut to, &answer).is_err() {
                return;
            }
        }
    }

    fn answer(&self, q: &Value) -> Value {
        if q["v"].as_u64() != Some(VERSION) {
            return refusal("version", "The command and Ravenglass are of different versions: install the command anew from Ravenglass's menu.");
        }
        let (what, near) = (q["do"].as_str().unwrap_or_default(), q["in"].as_str());
        if what == "open" {
            let Some(folder) = q["folder"].as_str().filter(|f| f.starts_with('/')) else { return refusal("usage", "`folder` is missing.") };
            let Some(r) = self.host.show(folder.into()) else { return refusal("failed", "The window can't be opened.") };
            return ask(&r, q);
        }
        let all = self.host.reviews();
        if what == "status" && near.is_none() {
            let said: Vec<Value> = all.iter().map(|r| {
                let mut a = ask(r, q);
                if a["folder"].is_null() {
                    a["folder"] = r.folder.clone().into();
                }
                a
            }).collect();
            return json!({ "v": VERSION, "ok": true, "app": env!("CARGO_PKG_VERSION"), "reviews": said });
        }
        let Some(near) = near else { return refusal("usage", "`in` is missing.") };
        let Some(r) = of(&all, near) else {
            let mut a = refusal("no-review", &if all.is_empty() {
                "No review is open. `ravenglass open` opens the one of this folder.".to_string()
            } else {
                let open: Vec<String> = all.iter().map(|r| format!("`{}`", r.folder)).collect();
                format!("No review of `{near}` is open. `ravenglass open` opens it. Those that are open: {}; `--in` names one of them.", open.join(", "))
            });
            a["reviews"] = all.iter().map(|r| r.folder.clone()).collect();
            return a;
        };
        let answer = ask(r, q);
        if answer["ok"] == true && matches!(what, "show" | "guide set") {
            self.host.bring(r.folder.clone());
        }
        if what == "status" {
            return json!({ "v": VERSION, "ok": true, "app": env!("CARGO_PKG_VERSION"), "reviews": [answer] });
        }
        answer
    }
}

fn ask(r: &ReviewItem, q: &Value) -> Value {
    r.core.runtime.ask(q, r.selected.as_deref(), r.typing)
}

/// The review whose folder has this one in it; the closest, if one worktree
/// is inside of another.
fn of<'a>(all: &'a [ReviewItem], folder: &str) -> Option<&'a ReviewItem> {
    all.iter().filter(|r| !r.folder.is_empty() && Path::new(folder).starts_with(&r.folder)).max_by_key(|r| r.folder.len())
}

// ----- the skill -----------------------------------------------------------------------

#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkillState {
    /// Claude Code isn't on this Mac.
    NoClaude,
    Missing,
    Installed,
    /// It was written by another version, or its link leads nowhere.
    Old,
    /// There is another skill of its name.
    Another,
}

/// The skill for Claude Code: what is there, and what would be written.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct SkillItem {
    pub state: SkillState,
    pub skill: String,
    /// The link to the command, if there is a folder for it.
    pub link: Option<String>,
    /// Why it wasn't done.
    pub trouble: Option<String>,
}

#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkillAct {
    Look,
    Install,
    Remove,
}

/// `helper`: the command within the app. It touches the disk: not on the main
/// thread.
#[uniffi::export]
pub fn skill(act: SkillAct, helper: String) -> SkillItem {
    let Some(places) = Places::here(PathBuf::from(helper)) else {
        return SkillItem { state: SkillState::NoClaude, skill: String::new(), link: None, trouble: None };
    };
    let (status, trouble) = match act {
        SkillAct::Look => (places.status(), None),
        SkillAct::Install => places.install().map_or_else(|e| (places.status(), Some(e.to_string())), |s| (s, None)),
        SkillAct::Remove => places.remove().map_or_else(|e| (places.status(), Some(e.to_string())), |s| (s, None)),
    };
    let state = match status.state {
        State::NoClaude => SkillState::NoClaude,
        State::Missing => SkillState::Missing,
        State::Installed => SkillState::Installed,
        State::Old => SkillState::Old,
        State::Another => SkillState::Another,
    };
    let text = |p: &Path| p.to_string_lossy().into_owned();
    SkillItem { state, skill: text(&status.skill), link: status.link.as_deref().map(text), trouble }
}
