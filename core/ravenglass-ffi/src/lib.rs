//! Ravenglass's core for the AppKit shell.
//!
//! The shell starts a [`Core`] for each window, sends [`Input`]s (never
//! waits), and when its [`CoreHost`] hears `changed()` takes a [`Snapshot`]. The
//! snapshot is small whatever the folder holds; what is big is fetched when
//! its version moves: the tree's rows, the palette's rows, and the open
//! [`Document`], whose lines come packed as numbers ([`packed`]) so that
//! thousands of them cross in one copy.
//!
//! Nothing is decided here: every decision is in `ravenglass-app`.

uniffi::setup_scaffolding!();

pub mod command;
pub mod document;
pub mod input;
pub mod packed;
pub mod snapshot;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use parking_lot::Mutex;
use ravenglass_app::{Guided, PaletteRow, TreeRow, WebAnswer, WebOp};
use ravenglass_runtime::{Runtime, Ui};

use crate::document::Document;
use crate::input::Input;
use crate::snapshot::{GuideItem, PaletteItem, Snapshot};

/// The shell's side.
#[uniffi::export(with_foreign)]
pub trait CoreHost: Send + Sync {
    /// Take a new snapshot. Called on the core's thread: hop to the main one
    /// and return. The next call comes only after `snapshot()`.
    fn changed(&self);

    /// Asks GitLab for `<address>/api/v4/<path>` with the token of the
    /// account there, and waits for the answer; all but a
    /// `GET` change something there, and are sent once, with `body`, JSON. Called on a thread of its own. The token stays on the
    /// shell's side.
    fn web(&self, address: String, method: String, path: String, body: Option<String>) -> WebReply;
}

#[derive(uniffi::Record, Clone, Debug)]
pub struct WebReply {
    /// 0: there was no answer, `trouble` says why.
    pub status: u16,
    pub body: Vec<u8>,
    pub trouble: Option<String>,
    /// There was no way to the server: nothing has reached it.
    pub never_left: bool,
}

struct HostUi {
    host: Arc<dyn CoreHost>,
    pending: Arc<AtomicBool>,
}

impl Ui for HostUi {
    fn render(&self) {
        if !self.pending.swap(true, Ordering::AcqRel) {
            self.host.changed();
        }
    }

    fn web(&self, op: &WebOp) -> WebAnswer {
        let r = self.host.web(op.address.clone(), op.method.name().into(), op.path.clone(), op.body.clone());
        WebAnswer { status: r.status, body: r.body, trouble: r.trouble, never_left: r.never_left }
    }
}

#[derive(uniffi::Object)]
pub struct Core {
    runtime: Runtime,
    pending: Arc<AtomicBool>,
    held: Mutex<Held>,
}

/// What the last snapshot was made of.
#[derive(Default)]
struct Held {
    rows: (u64, Arc<Vec<TreeRow>>),
    palette: (u64, Arc<Vec<PaletteRow>>),
    document: Option<Arc<Document>>,
    guide: (u64, Option<Arc<Guided>>),
}

#[uniffi::export]
impl Core {
    /// `support`: the folder where the reviews are kept, and the projects
    /// the program fetched.
    #[uniffi::constructor]
    pub fn start(host: Arc<dyn CoreHost>, support: String) -> Arc<Core> {
        static LOG: std::sync::Once = std::sync::Once::new();
        LOG.call_once(|| {
            let _ = env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).try_init();
        });
        let pending = Arc::new(AtomicBool::new(false));
        let runtime = Runtime::start(PathBuf::from(support), Arc::new(HostUi { host, pending: pending.clone() }));
        Arc::new(Core { runtime, pending, held: Mutex::default() })
    }

    pub fn send(&self, input: Input) {
        self.runtime.send(input.into());
    }

    pub fn snapshot(&self) -> Snapshot {
        self.pending.store(false, Ordering::Release);
        let view = self.runtime.view();
        let mut held = self.held.lock();
        // The core makes the rows anew more often than they change.
        if !Arc::ptr_eq(&held.rows.1, &view.rows) {
            let same = *held.rows.1 == *view.rows;
            held.rows = (held.rows.0 + u64::from(!same), view.rows.clone());
        }
        let rows = view.palette.as_ref().map(|p| p.rows.clone()).unwrap_or_default();
        if !Arc::ptr_eq(&held.palette.1, &rows) {
            held.palette = (held.palette.0 + 1, rows);
        }
        let doc = view.open.as_ref().and_then(|o| o.doc.clone());
        if held.document.as_ref().map(|d| d.0.id) != doc.as_ref().map(|d| d.id) {
            held.document = doc.map(|d| Arc::new(Document(d)));
        }
        if held.guide.1.as_ref().map(Arc::as_ptr) != view.guided.as_ref().map(Arc::as_ptr) {
            held.guide = (held.guide.0 + 1, view.guided.clone());
        }
        Snapshot::new(&view, held.rows.0, held.palette.0, held.guide.0, held.document.clone())
    }

    /// The guide as of the last snapshot.
    pub fn guide(&self) -> GuideItem {
        self.held.lock().guide.1.as_deref().map(Into::into).unwrap_or_default()
    }

    /// The tree as of the last snapshot ([`packed::rows`]).
    pub fn rows(&self) -> Vec<u8> {
        packed::rows(&self.held.lock().rows.1)
    }

    /// The palette's rows as of the last snapshot.
    pub fn palette_rows(&self) -> Vec<PaletteItem> {
        self.held.lock().palette.1.iter().map(PaletteItem::from).collect()
    }

    /// Writes the review down and stops. Call it once, before the program ends.
    pub fn shutdown(&self) {
        self.runtime.shutdown();
    }
}
