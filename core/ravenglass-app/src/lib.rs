//! Ravenglass's Crux core: one window, which is one review of one folder.
//!
//! All state is in [`Model`], every change to it happens in `update`, in
//! answer to an [`Event`]. The core touches no file and no clock: it asks
//! through [`Effect`]s ([`ops`]) and hears the answers as `Event::Shell`.
//! What the shell draws is [`ViewModel`].
//!
//! * [`ops`]: what the core asks of the runtime: git, the watcher, the store;
//! * [`tree`]: the folder's files as a tree, and the rows of it that are seen;
//! * [`model`]: the review: opening, listing, loading, reading, marks;
//! * [`points`]: from what to what: the two lists to choose from;
//! * [`saved`]: what is kept until the next time;
//! * [`fuzzy`]: finding by a few letters.

pub mod fuzzy;
pub mod model;
pub mod ops;
pub mod points;
pub mod saved;
pub mod tree;
pub mod view;

use crux_core::macros::effect;
use crux_core::render::{RenderOperation, render};
use crux_core::{App, Command};

pub use model::{Model, Phase, Reveal, Seen, Target, Toast};
pub use ops::*;
pub use points::{PointKind, PointRow};
pub use tree::{Row, Tree};
pub use view::{OpenView, PaletteRow, PaletteView, TreeRow, ViewModel};

pub use ravenglass_text;

#[effect]
pub enum Effect {
    Render(RenderOperation),
    Git(GitOp),
    Watch(WatchOp),
    Store(StoreOp),
    Time(TimeOp),
}

pub type Cmd = Command<Effect, Event>;

/// Something the user did, or an answer of the runtime.
#[derive(Debug)]
pub enum Event {
    /// Review this folder; `range`: this instead of what is kept or proposed.
    Open { path: String, range: Option<Range> },
    /// The proposal is right: read.
    Begin,
    SetRange(Range),
    /// The program is in front again: look at the folder.
    Refresh,
    Quitting,

    /// Read this file (from the tree, the palette).
    Select(String),
    /// To the next change or the one before; `seen` is on the screen now.
    Step { forward: bool, seen: Seen },
    /// To the next changed file or the one before.
    StepFile { forward: bool },
    /// To the file that was open before this one.
    Back,
    /// The user scrolled the open document `doc`.
    Scrolled { doc: u64, seen: Seen },

    /// Show or hide the old code of a change (`None`: of the current one).
    ToggleOld(Option<u32>),
    /// The same for every change of the file.
    ToggleOldAll,
    /// Only what changed, or whole files.
    SetFold(bool),
    /// Show the lines folded before change `n`.
    OpenGap(u32),
    ShowAll(bool),
    ToggleFolder(String),

    SetRead { path: String, read: bool },
    /// The open file is read: on to the next one that isn't.
    ReadAndNext,

    Palette(PaletteInput),
    Shell(Box<Reply>),
}

#[derive(Debug)]
pub enum PaletteInput {
    /// Find a file.
    Files,
    /// Choose from what to what.
    Points,
    Query(String),
    /// Point number `n` of the list as it is now.
    Choose(u32),
    /// From the second point back to the first.
    Back,
    Close,
}

/// An answer, with what is needed to tell whether it still matters.
#[derive(Debug)]
pub enum Reply {
    Opened { serial: u64, result: Result<Repo, OpenError> },
    Repo { serial: u64, repo: Repo },
    Kept { serial: u64, text: Option<String> },
    Listed { serial: u64, range: Range, result: Result<Box<Listing>, ListError> },
    Loaded { serial: u64, file: Wanted, loaded: Loaded },
    Points { serial: u64, points: Points },
    Resolved { query: String, commit: Option<Commit> },
    Changed,
    Slept(Nap),
}

/// What a wait was for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nap {
    Save,
    List,
}

#[derive(Default)]
pub struct Ravenglass;

impl App for Ravenglass {
    type Event = Event;
    type Model = Model;
    type ViewModel = ViewModel;
    type Effect = Effect;

    fn update(&self, event: Event, model: &mut Model) -> Cmd {
        let mut out = Out::default();
        model.update(event, &mut out);
        out.0.push(render());
        Command::all(out.0)
    }

    fn view(&self, model: &Model) -> ViewModel {
        view::view(model)
    }
}

/// The commands an update collects.
#[derive(Default)]
pub struct Out(Vec<Cmd>);

impl Out {
    pub fn git(&mut self, op: GitOp, reply: impl FnOnce(GitOutput) -> Option<Reply> + Send + 'static) {
        self.0.push(Command::request_from_shell(op).then_send(move |out| {
            // An answer of another kind would be a mistake of the runtime.
            reply(out).map_or(Event::Shell(Box::new(Reply::Changed)), |r| Event::Shell(Box::new(r)))
        }));
    }

    pub fn watch(&mut self, op: WatchOp) {
        self.0.push(Command::stream_from_shell(op).then_send(|()| Event::Shell(Box::new(Reply::Changed))));
    }

    pub fn load(&mut self, serial: u64, root: String) {
        self.0.push(Command::request_from_shell(StoreOp::Load { root }).then_send(move |text| Event::Shell(Box::new(Reply::Kept { serial, text }))));
    }

    pub fn save(&mut self, root: String, text: String) {
        self.0.push(Command::notify_shell(StoreOp::Save { root, text }).into());
    }

    pub fn sleep(&mut self, ms: u64, nap: Nap) {
        self.0.push(Command::request_from_shell(TimeOp { ms }).then_send(move |()| Event::Shell(Box::new(Reply::Slept(nap)))));
    }
}

#[cfg(test)]
mod tests;
