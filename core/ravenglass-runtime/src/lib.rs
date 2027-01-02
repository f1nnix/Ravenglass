//! Carries out what the core asks for: git, files, the watcher, the store.
//!
//! One thread, `ravenglass-core`, owns every call that changes the core, so
//! events and answers are applied in one order. Everything that takes time
//! runs on a few workers, which only send their answers back.

mod ask;
pub mod blobs;
mod find;
pub mod git;
mod list;
mod place;
mod range;
mod spot;
mod store;
mod texts;
mod watch;

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crux_core::{App, Core, Request};
use parking_lot::Mutex;
use ravenglass_app::{Effect, Event, GitOp, GitOutput, ListError, OpenError, PlaceError, Points, Ravenglass, SpotError, StoreOp, TimeOp, ViewModel, WatchOp, WebAnswer, WebOp};

use crate::ask::Outside;
use crate::git::Git;
use crate::store::Store;
use crate::watch::Watching;

pub use ask::{VERSION, refusal};

/// The core has something new to draw. Called on the core's thread: hop to
/// the interface's and return.
pub trait Ui: Send + Sync + 'static {
    fn render(&self);

    /// Asks GitLab, and waits for the answer. Called on a thread of its own.
    fn web(&self, op: &WebOp) -> WebAnswer {
        WebAnswer { trouble: Some(format!("nobody asks {}", op.address)), ..WebAnswer::default() }
    }
}

type Task = Box<dyn FnOnce(&mut Rt) + Send>;
type Job = Box<dyn FnOnce() + Send>;

pub(crate) enum Msg {
    Event(Event),
    Task(Task),
    Stop,
}

/// Loads are at most eight at a time, so two workers are always left for
/// the listing.
const WORKERS: usize = 10;

pub struct Runtime {
    core: Arc<Core<Ravenglass>>,
    inbox: Sender<Msg>,
    thread: Mutex<Option<JoinHandle<()>>>,
    outside: Arc<Outside>,
}

impl Runtime {
    /// `support`: the folder where reviews are kept, and the projects the
    /// program fetched.
    pub fn start(support: PathBuf, ui: Arc<dyn Ui>) -> Runtime {
        let core = Arc::new(Core::<Ravenglass>::new());
        let (inbox, messages) = mpsc::channel();
        let (jobs, waiting) = mpsc::channel::<Job>();
        let waiting = Arc::new(Mutex::new(waiting));
        for _ in 0..WORKERS {
            let waiting = waiting.clone();
            spawn("ravenglass-worker", libc::qos_class_t::QOS_CLASS_USER_INITIATED, move || {
                loop {
                    let job = waiting.lock().recv();
                    let Ok(job) = job else { break };
                    if catch_unwind(AssertUnwindSafe(job)).is_err() {
                        log::error!("a worker panicked");
                    }
                }
            });
        }
        let outside = Arc::new(Outside::default());
        let rt = Rt { core: core.clone(), outside: outside.clone(), ui, inbox: inbox.clone(), jobs, store: Store::new(support.clone()), support, git: None, watch: None, sleeping: Vec::new(), render: false };
        let thread = spawn("ravenglass-core", libc::qos_class_t::QOS_CLASS_USER_INTERACTIVE, move || rt.run(&messages));
        Runtime { core, inbox, thread: Mutex::new(thread), outside }
    }

    /// Hands an event to the core; returns at once.
    pub fn send(&self, event: Event) {
        let _ = self.inbox.send(Msg::Event(event));
    }

    pub fn view(&self) -> ViewModel {
        self.core.view()
    }

    /// Writes down what is to be kept and stops.
    pub fn shutdown(&self) {
        let Some(thread) = self.thread.lock().take() else { return };
        self.send(Event::Quitting);
        let _ = self.inbox.send(Msg::Stop);
        let _ = thread.join();
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn spawn(name: &str, class: libc::qos_class_t, body: impl FnOnce() + Send + 'static) -> Option<JoinHandle<()>> {
    let thread = std::thread::Builder::new().name(name.into()).spawn(move || {
        // The reader waits for it: not behind what runs in the background.
        unsafe { libc::pthread_set_qos_class_self_np(class, 0) };
        body();
    });
    thread.map_err(|e| log::error!("no thread: {e}")).ok()
}

/// What the core's thread owns.
pub(crate) struct Rt {
    core: Arc<Core<Ravenglass>>,
    outside: Arc<Outside>,
    ui: Arc<dyn Ui>,
    inbox: Sender<Msg>,
    jobs: Sender<Job>,
    store: Store,
    support: PathBuf,
    git: Option<Arc<Git>>,
    watch: Option<(Request<WatchOp>, Option<Watching>)>,
    sleeping: Vec<(Instant, Request<TimeOp>)>,
    render: bool,
}

impl Rt {
    fn run(mut self, messages: &Receiver<Msg>) {
        loop {
            let due = self.sleeping.iter().map(|s| s.0).min();
            // Texts nobody asks about any more.
            let idle = self.git.as_ref().and_then(|g| g.texts.until());
            if idle.is_some_and(|i| i <= Instant::now()) {
                self.git.iter().for_each(|g| g.forget());
            }
            let wait = due.into_iter().chain(idle).min().map_or(Duration::from_secs(3600), |d| d.saturating_duration_since(Instant::now()));
            let mut next = match messages.recv_timeout(wait) {
                Ok(m) => Some(m),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            // One picture for all that is waiting.
            for _ in 0..64 {
                match next.take() {
                    Some(Msg::Event(e)) => self.guard(|rt| {
                        let effects = rt.core.process_event(e);
                        rt.carry_out(effects);
                    }),
                    Some(Msg::Task(t)) => self.guard(t),
                    Some(Msg::Stop) => return,
                    None => break,
                }
                next = messages.try_recv().ok();
            }
            if let Some(m) = next {
                let _ = self.inbox.send(m);
            }
            self.guard(Rt::wake);
            if std::mem::take(&mut self.render) {
                self.guard(|rt| rt.ui.render());
            }
        }
    }

    /// A panic would end this thread in silence: the window would stay and
    /// answer nothing. If the core's state went with it, nothing can bring it
    /// back, so the program ends and leaves a report; what was kept is on the
    /// disk. After any other panic it goes on.
    fn guard(&mut self, work: impl FnOnce(&mut Rt)) {
        let Err(panic) = catch_unwind(AssertUnwindSafe(|| work(self))) else { return };
        if is_lost(&self.core, &*panic) {
            log::error!("the core panicked and its state is lost; ending the program");
            std::process::abort();
        }
        log::error!("the core's thread caught a panic: {}", words(&*panic));
    }

    fn wake(&mut self) {
        let now = Instant::now();
        while let Some(i) = self.sleeping.iter().position(|s| s.0 <= now) {
            let mut request = self.sleeping.swap_remove(i).1;
            let effects = self.core.resolve(&mut request, ()).unwrap_or_default();
            self.carry_out(effects);
        }
    }

    fn carry_out(&mut self, effects: Vec<Effect>) {
        for effect in effects {
            match effect {
                Effect::Render(_) => self.render = true,
                Effect::Git(request) => self.git(request),
                Effect::Watch(request) => {
                    let watching = self.git.as_ref().and_then(|g| watch::start(g, self.inbox.clone()));
                    self.watch = Some((request, watching));
                }
                Effect::Store(mut request) => {
                    let out = match &request.operation {
                        StoreOp::Load { root } => self.store.load(root),
                        StoreOp::Save { root, text } => {
                            self.store.save(root, text);
                            None
                        }
                    };
                    // A save is told, not asked: it takes no answer.
                    if matches!(request.operation, StoreOp::Load { .. }) {
                        let more = self.core.resolve(&mut request, out).unwrap_or_default();
                        self.carry_out(more);
                    }
                }
                Effect::Web(mut request) => {
                    let (ui, inbox) = (self.ui.clone(), self.inbox.clone());
                    // It may wait long for the network: not on a worker.
                    spawn("ravenglass-web", libc::qos_class_t::QOS_CLASS_USER_INITIATED, move || {
                        let answer = ui.web(&request.operation);
                        let _ = inbox.send(Msg::Task(Box::new(move |rt| {
                            let effects = rt.core.resolve(&mut request, answer).unwrap_or_default();
                            rt.carry_out(effects);
                        })));
                    });
                }
                Effect::Time(request) => {
                    let at = Instant::now() + Duration::from_millis(request.operation.ms);
                    self.sleeping.push((at, request));
                }
            }
        }
    }

    fn git(&mut self, mut request: Request<GitOp>) {
        let (git, support) = (self.git.clone(), self.support.clone());
        let inbox = self.inbox.clone();
        let op = request.operation.clone();
        let waits = matches!(op, GitOp::Place { .. } | GitOp::Copy { .. });
        if let (GitOp::Find { round, .. } | GitOp::Define { round, .. }, Some(git)) = (&op, &git) {
            git.newer(*round);
        }
        let job: Job = Box::new(move || {
            let (out, opened) = catch_unwind(AssertUnwindSafe(|| perform(op.clone(), git, &support))).unwrap_or_else(|_| (failed(&op), None));
            let _ = inbox.send(Msg::Task(Box::new(move |rt| {
                if opened.is_some() {
                    rt.watch = None;
                    *rt.outside.git.lock() = opened.clone();
                    rt.git = opened;
                }
                let effects = rt.core.resolve(&mut request, out).unwrap_or_default();
                rt.carry_out(effects);
            })));
        });
        if waits {
            spawn("ravenglass-place", libc::qos_class_t::QOS_CLASS_USER_INITIATED, job);
        } else {
            let _ = self.jobs.send(job);
        }
    }

    /// The folder changed.
    pub(crate) fn changed(&mut self) {
        let Some((mut request, watching)) = self.watch.take() else { return };
        let effects = self.core.resolve(&mut request, ()).unwrap_or_default();
        self.watch = Some((request, watching));
        self.carry_out(effects);
    }
}

/// Whether a panic left the core locked for good: in an update (then it can't
/// be drawn either) or in what goes on after an answer, which only the next
/// call finds out. Everything asked of it from then on would panic too.
fn is_lost<A: App>(core: &Core<A>, panic: &(dyn Any + Send)) -> bool {
    words(panic).contains("poisoned") || catch_unwind(AssertUnwindSafe(|| drop(core.view()))).is_err()
}

/// What a panic says.
fn words(panic: &(dyn Any + Send)) -> &str {
    panic.downcast_ref::<&str>().copied().or_else(|| panic.downcast_ref::<String>().map(String::as_str)).unwrap_or("(nothing)")
}

fn perform(op: GitOp, git: Option<Arc<Git>>, support: &Path) -> (GitOutput, Option<Arc<Git>>) {
    if let GitOp::Open { path } = &op {
        return match Git::open(path) {
            Ok((git, repo)) => (GitOutput::Opened(Ok(repo)), Some(Arc::new(git))),
            Err(e) => (GitOutput::Opened(Err(e)), None),
        };
    }
    // These have a repository of their own.
    match &op {
        GitOp::Place { request, folders } => return (GitOutput::Placed(place::place(request, folders, support)), None),
        GitOp::Copy { request, ssh } => return (GitOutput::Placed(place::copy(request, ssh.as_deref(), support)), None),
        _ => {}
    }
    let Some(git) = git else { return (failed(&op), None) };
    let out = match op {
        GitOp::Open { .. } | GitOp::Place { .. } | GitOp::Copy { .. } => failed(&op),
        GitOp::Repo => GitOutput::Repo(git.repo()),
        GitOp::List { range } => GitOutput::Listed(git.list(&range).map(Box::new)),
        GitOp::Load { file } => GitOutput::Loaded(Box::new(git.load(&file))),
        GitOp::Points => GitOutput::Points(git.points()),
        GitOp::Resolve { rev } => GitOutput::Resolved(git.commit(&rev)),
        GitOp::Remotes => GitOutput::Remotes(git.remotes()),
        GitOp::Spot { versions, at } => GitOutput::Spot(git.spot(&versions, &at)),
        GitOp::Seats { doc, spots } => GitOutput::Seats(git.seats(&doc, &spots)),
        GitOp::Warm { files, open } => {
            git.warm(&files, open.as_ref());
            GitOutput::Warmed
        }
        GitOp::Find { round, files, query, changed } => GitOutput::Found(git.find(round, &files, &query, changed)),
        GitOp::Define { round, files, at, unit, uses } => GitOutput::Defined(git.define(round, &files, &at, unit, uses)),
    };
    (out, None)
}

fn failed(op: &GitOp) -> GitOutput {
    let why = "Ravenglass failed".to_string();
    match op {
        GitOp::Open { .. } => GitOutput::Opened(Err(OpenError::Failed(why))),
        GitOp::Repo => GitOutput::Repo(ravenglass_app::Repo::default()),
        GitOp::List { .. } => GitOutput::Listed(Err(ListError::Failed(why))),
        GitOp::Load { .. } => GitOutput::Loaded(Box::new(ravenglass_app::Loaded { doc: Arc::new(ravenglass_text::Doc::missing(why)), map: None })),
        GitOp::Points => GitOutput::Points(Points::default()),
        GitOp::Resolve { .. } => GitOutput::Resolved(None),
        GitOp::Remotes => GitOutput::Remotes(vec![]),
        GitOp::Place { .. } | GitOp::Copy { .. } => GitOutput::Placed(Err(PlaceError::Failed(why))),
        GitOp::Spot { .. } => GitOutput::Spot(Err(SpotError::Failed(why))),
        GitOp::Seats { .. } => GitOutput::Seats(Vec::new()),
        GitOp::Warm { .. } => GitOutput::Warmed,
        GitOp::Find { .. } => GitOutput::Found(ravenglass_app::Found::default()),
        GitOp::Define { .. } => GitOutput::Defined(ravenglass_app::Defined::default()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crux_core::Command;
    use crux_core::render::{RenderOperation, render};

    /// Breaks when it is told to.
    #[derive(Default)]
    struct Fragile;

    enum Drawn {
        Render(#[allow(dead_code)] Request<RenderOperation>),
    }

    impl From<Request<RenderOperation>> for Drawn {
        fn from(r: Request<RenderOperation>) -> Drawn {
            Drawn::Render(r)
        }
    }

    impl crux_core::Effect for Drawn {}

    impl App for Fragile {
        type Event = bool;
        type Model = u32;
        type ViewModel = u32;
        type Effect = Drawn;

        fn update(&self, breaks: bool, model: &mut u32) -> Command<Drawn, bool> {
            assert!(!breaks, "a mistake in the core");
            *model += 1;
            render()
        }

        fn view(&self, model: &u32) -> u32 {
            *model
        }
    }

    fn panic_of(f: impl FnOnce()) -> Box<dyn Any + Send> {
        catch_unwind(AssertUnwindSafe(f)).expect_err("it panics")
    }

    #[test]
    fn a_panic_in_the_core_loses_it_and_another_does_not() {
        let core = Core::<Fragile>::new();
        let _ = core.process_event(false);
        let other = panic_of(|| panic!("a mistake beside it"));
        assert!(!is_lost(&core, &*other));
        assert_eq!(core.view(), 1);
        // After an answer: the next call says it.
        assert!(is_lost(&core, &*panic_of(|| panic!("Capability runtime lock was poisoned: {}", 1))));
        let own = panic_of(|| drop(core.process_event(true)));
        assert!(is_lost(&core, &*own));
    }

    struct Nobody;

    impl Ui for Nobody {
        fn render(&self) {}
    }

    #[test]
    fn the_cores_thread_goes_on_after_a_panic() {
        let support = std::env::temp_dir().join(format!("ravenglass-guard-{}", std::process::id()));
        let runtime = Runtime::start(support.clone(), Arc::new(Nobody));
        let (say, hear) = mpsc::channel();
        let _ = runtime.inbox.send(Msg::Task(Box::new(|_| panic!("a mistake in a task"))));
        let _ = runtime.inbox.send(Msg::Task(Box::new(move |_| say.send(()).unwrap())));
        assert_eq!(hear.recv_timeout(Duration::from_secs(10)), Ok(()));
        runtime.shutdown();
        let _ = std::fs::remove_dir_all(support);
    }
}
