//! What the user did.

use ravenglass_app::{Event, PaletteInput, Seen};

/// What of the open file is on the screen: lines, and how much of the first
/// one is hidden, in points.
#[derive(uniffi::Record, Clone, Copy, Debug)]
pub struct Sight {
    pub top: u32,
    pub bottom: u32,
    pub shift: f32,
}

/// See [`ravenglass_app::Event`].
#[derive(uniffi::Enum, Clone, Debug)]
pub enum Input {
    Open { path: String },
    Begin,
    Refresh,
    Select { path: String },
    Step { forward: bool, sight: Sight },
    StepFile { forward: bool },
    Back,
    Scrolled { document: u64, sight: Sight },
    ToggleOld { change: Option<u32> },
    ToggleOldAll,
    SetFold { fold: bool },
    OpenGap { change: u32 },
    ShowAll { all: bool },
    ToggleFolder { path: String },
    SetRead { path: String, read: bool },
    ReadAndNext,
    PaletteFiles,
    PalettePoints,
    PaletteQuery { text: String },
    PaletteChoose { row: u32 },
    PaletteBack,
    PaletteClose,
}

impl From<Sight> for Seen {
    fn from(s: Sight) -> Seen {
        Seen { top: s.top, bottom: s.bottom, shift: s.shift }
    }
}

impl From<Input> for Event {
    fn from(input: Input) -> Event {
        use Input as I;
        match input {
            I::Open { path } => Event::Open { path, range: None },
            I::Begin => Event::Begin,
            I::Refresh => Event::Refresh,
            I::Select { path } => Event::Select(path),
            I::Step { forward, sight } => Event::Step { forward, seen: sight.into() },
            I::StepFile { forward } => Event::StepFile { forward },
            I::Back => Event::Back,
            I::Scrolled { document, sight } => Event::Scrolled { doc: document, seen: sight.into() },
            I::ToggleOld { change } => Event::ToggleOld(change),
            I::ToggleOldAll => Event::ToggleOldAll,
            I::SetFold { fold } => Event::SetFold(fold),
            I::OpenGap { change } => Event::OpenGap(change),
            I::ShowAll { all } => Event::ShowAll(all),
            I::ToggleFolder { path } => Event::ToggleFolder(path),
            I::SetRead { path, read } => Event::SetRead { path, read },
            I::ReadAndNext => Event::ReadAndNext,
            I::PaletteFiles => Event::Palette(PaletteInput::Files),
            I::PalettePoints => Event::Palette(PaletteInput::Points),
            I::PaletteQuery { text } => Event::Palette(PaletteInput::Query(text)),
            I::PaletteChoose { row } => Event::Palette(PaletteInput::Choose(row)),
            I::PaletteBack => Event::Palette(PaletteInput::Back),
            I::PaletteClose => Event::Palette(PaletteInput::Close),
        }
    }
}
