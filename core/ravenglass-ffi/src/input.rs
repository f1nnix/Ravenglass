//! What the user did.

use ravenglass_app::{Account, Event, PaletteInput, Seen};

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
    /// Without a path: the page of the merge request.
    Select { path: String },
    /// What this block of the guide has of the file.
    SelectPart { path: String, part: u32 },
    Step { forward: bool, sight: Sight },
    StepFile { forward: bool },
    Back,
    Forward,
    /// The key for following names went down.
    Warm,
    /// `unit`: of the line, UTF-16. `uses`: where it is used.
    Define { old: bool, line: u32, unit: u32, uses: bool },
    Scrolled { document: u64, sight: Sight },
    ToggleOld { change: Option<u32> },
    ToggleOldAll,
    SetFold { fold: bool },
    SetWrap { wrap: bool },
    OpenGap { change: u32 },
    /// Changes that are the business of other blocks.
    OpenAside { from: u32, to: u32 },
    ToggleBlock { line: Option<u32>, sight: Sight },
    ToggleBlocks,
    ShowLine { line: u32 },
    ShowAll { all: bool },
    ShowRead { read: bool },
    ToggleFolder { path: String },
    ToggleFolders,
    /// `part`: only what this block has of it.
    SetRead { path: String, part: Option<u32>, read: bool },
    SetFolderRead { path: String, read: bool },
    ReadAndNext,
    /// The list goes by the files, though there is a guide.
    ByFiles { by_files: bool },
    ClearGuide,
    /// A link of the guide, by its number.
    FollowLink { place: u32 },
    /// The guide stands beside the open file, or doesn't.
    Beside { on: bool },
    /// By the ids that remarks have among the threads.
    Dismiss { remark: String },
    Discuss { remark: String },
    PaletteFiles,
    /// Without words: those of the last time.
    PaletteText { text: Option<String> },
    PaletteScope { changed: bool },
    PalettePoints,
    PaletteRequests { folders: Vec<String> },
    PaletteQuery { text: String },
    PaletteChoose { row: u32 },
    PaletteBack,
    PaletteClose,
    Accounts { accounts: Vec<AccountItem> },
    GetIn { folder: String },
    GetCopy,
    GetLatest,
    /// On that page it is about the whole request.
    Comment { old: bool, line: u32 },
    TypeComment { text: String },
    SendComment { turning: bool },
    DeleteComment,
    CloseComment,
    Reply { thread: String },
    Edit { thread: String, note: u64 },
    Resolve { thread: String, resolved: bool },
    /// Open `placed` in this window.
    Follow,
    /// To the window that has it already.
    CatchUp,
    Approve { yes: bool },
    ToggleThread { thread: String },
    Watched { seen: bool },
}

/// An account at GitLab, without its token.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct AccountItem {
    pub address: String,
    pub user: String,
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
            I::SelectPart { path, part } => Event::SelectPart { path, part },
            I::Step { forward, sight } => Event::Step { forward, seen: sight.into() },
            I::StepFile { forward } => Event::StepFile { forward },
            I::Back => Event::Back,
            I::Forward => Event::Forward,
            I::Warm => Event::Warm,
            I::Define { old, line, unit, uses } => Event::Define { old, line, unit, uses },
            I::Scrolled { document, sight } => Event::Scrolled { doc: document, seen: sight.into() },
            I::ToggleOld { change } => Event::ToggleOld(change),
            I::ToggleOldAll => Event::ToggleOldAll,
            I::SetFold { fold } => Event::SetFold(fold),
            I::SetWrap { wrap } => Event::SetWrap(wrap),
            I::OpenGap { change } => Event::OpenGap(change),
            I::OpenAside { from, to } => Event::OpenAside { from, to },
            I::ToggleBlock { line, sight } => Event::ToggleBlock { line, seen: sight.into() },
            I::ToggleBlocks => Event::ToggleBlocks,
            I::ShowLine { line } => Event::ShowLine(line),
            I::ShowAll { all } => Event::ShowAll(all),
            I::ShowRead { read } => Event::ShowRead(read),
            I::ToggleFolder { path } => Event::ToggleFolder(path),
            I::ToggleFolders => Event::ToggleFolders,
            I::SetRead { path, part, read } => Event::SetRead { path, part, read },
            I::SetFolderRead { path, read } => Event::SetFolderRead { path, read },
            I::ReadAndNext => Event::ReadAndNext,
            I::ByFiles { by_files } => Event::ByFiles(by_files),
            I::ClearGuide => Event::ClearGuide,
            I::FollowLink { place } => Event::FollowLink(place),
            I::Beside { on } => Event::Beside(on),
            I::Dismiss { remark } => Event::Dismiss(remark),
            I::Discuss { remark } => Event::Discuss(remark),
            I::PaletteFiles => Event::Palette(PaletteInput::Files),
            I::PaletteText { text } => Event::Palette(PaletteInput::Text(text)),
            I::PaletteScope { changed } => Event::Palette(PaletteInput::Scope { changed }),
            I::PalettePoints => Event::Palette(PaletteInput::Points),
            I::PaletteRequests { folders } => Event::Palette(PaletteInput::Requests { folders }),
            I::PaletteQuery { text } => Event::Palette(PaletteInput::Query(text)),
            I::PaletteChoose { row } => Event::Palette(PaletteInput::Choose(row)),
            I::PaletteBack => Event::Palette(PaletteInput::Back),
            I::PaletteClose => Event::Palette(PaletteInput::Close),
            I::Accounts { accounts } => Event::Accounts(accounts.into_iter().map(|a| Account { address: a.address, user: a.user }).collect()),
            I::GetIn { folder } => Event::GetIn(folder),
            I::GetCopy => Event::GetCopy,
            I::GetLatest => Event::GetLatest,
            I::Comment { old, line } => Event::Comment { old, line },
            I::TypeComment { text } => Event::TypeComment(text),
            I::SendComment { turning } => Event::SendComment { turning },
            I::DeleteComment => Event::DeleteComment,
            I::Edit { thread, note } => Event::Edit { thread, note },
            I::Resolve { thread, resolved } => Event::Resolve { thread, resolved },
            I::Follow => Event::Follow,
            I::CatchUp => Event::CatchUp,
            I::Approve { yes } => Event::Approve(yes),
            I::CloseComment => Event::CloseComment,
            I::Reply { thread } => Event::Reply(thread),
            I::ToggleThread { thread } => Event::ToggleThread(thread),
            I::Watched { seen } => Event::Watched(seen),
        }
    }
}
