//! The texts of the files, kept from one question to the next.
//!
//! To read thousands of files takes ten times longer than to ask whether they
//! are the same, and a hundred times longer than to look through them. So
//! what was read is kept while the reader goes on asking, and before each
//! answer every file is looked at: an agent may be writing them.

use std::collections::HashMap;
use std::fs::{File, Metadata, OpenOptions};
use std::io::Read;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use parking_lot::{Mutex, RwLock};
use ravenglass_names::{Lang, Syntax};
use ravenglass_text::{Doc, MAX_TEXT};

pub(crate) type Text = Arc<Vec<u8>>;

/// What is kept at most, in bytes. The rest is read each time.
const ROOM: usize = 160 << 20;
/// Nobody asked anything for so long: the memory is given back.
const IDLE: Duration = Duration::from_secs(120);

/// Tells one state of a file from another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Stamp {
    /// Its place on the disk, its size, and when it was written and changed.
    Disk([i64; 7]),
    /// Git's name for the content: it is the same for ever.
    Object(Arc<str>),
}

impl Stamp {
    fn of(m: &Metadata) -> Stamp {
        Stamp::Disk([m.dev() as i64, m.ino() as i64, m.size() as i64, m.mtime(), m.mtime_nsec(), m.ctime(), m.ctime_nsec()])
    }
}

/// `text` is `None` if there is nothing in it to look through: a picture, a
/// link, too much of it.
#[derive(Clone)]
pub(crate) struct Kept {
    stamp: Stamp,
    pub text: Option<Text>,
}

#[derive(Default)]
struct Shelf {
    files: HashMap<Arc<str>, Kept>,
    size: usize,
}

/// An open file, parsed; `syntax` is waited for by whoever comes second.
struct Open {
    doc: Arc<Doc>,
    old: bool,
    syntax: Arc<OnceLock<Syntax>>,
}

/// Files that are kept parsed: the one that is read, and where it came from.
const PARSED: usize = 3;

#[derive(Default)]
pub(crate) struct Texts {
    shelf: RwLock<Shelf>,
    parsed: Mutex<Vec<Open>>,
    asked: Mutex<Option<Instant>>,
}

impl Texts {
    /// What is kept of these files, in their order.
    pub fn kept<'a>(&self, paths: impl Iterator<Item = &'a Arc<str>>) -> Vec<Option<Kept>> {
        let shelf = self.shelf.read();
        paths.map(|p| shelf.files.get(p).cloned()).collect()
    }

    pub fn keep(&self, new: Vec<(Arc<str>, Kept)>) {
        if new.is_empty() {
            return;
        }
        let mut shelf = self.shelf.write();
        let size = |k: &Kept| k.text.as_ref().map_or(0, |t| t.capacity());
        for (path, kept) in new {
            if let Some(old) = shelf.files.remove(&path) {
                shelf.size -= size(&old);
            }
            if shelf.size + size(&kept) <= ROOM {
                shelf.size += size(&kept);
                shelf.files.insert(path, kept);
            }
        }
    }

    pub fn syntax(&self, lang: Lang, doc: &Arc<Doc>, old: bool) -> Syntax {
        let syntax = {
            let mut parsed = self.parsed.lock();
            let known = parsed.iter().position(|p| Arc::ptr_eq(&p.doc, doc) && p.old == old);
            let open = known.map(|i| parsed.remove(i)).unwrap_or_else(|| Open { doc: doc.clone(), old, syntax: Arc::default() });
            let syntax = open.syntax.clone();
            parsed.insert(0, open);
            parsed.truncate(PARSED);
            syntax
        };
        syntax.get_or_init(|| Syntax::of(lang, if old { &doc.old } else { &doc.new }.text.as_str())).clone()
    }

    pub fn is_empty(&self) -> bool {
        self.shelf.read().files.is_empty()
    }

    /// Everything was looked at a moment ago.
    pub fn is_fresh(&self) -> bool {
        !self.is_empty() && self.asked.lock().is_some_and(|a| a.elapsed() < Duration::from_secs(2))
    }

    pub fn asked(&self) {
        *self.asked.lock() = Some(Instant::now());
    }

    /// When what is kept isn't needed any more, unless somebody asks.
    pub fn until(&self) -> Option<Instant> {
        self.asked.lock().map(|a| a + IDLE)
    }

    pub fn clear(&self) {
        *self.asked.lock() = None;
        self.parsed.lock().clear();
        *self.shelf.write() = Shelf::default();
    }
}

impl Kept {
    /// The file as it is now: what was kept, if that is the same. The second
    /// answer says that it isn't.
    pub fn of_disk(before: Option<Kept>, path: &Path) -> (Option<Text>, Option<Kept>) {
        if let Some(k) = before {
            match std::fs::symlink_metadata(path) {
                Ok(m) if Stamp::of(&m) == k.stamp => return (k.text, None),
                Err(_) => return (None, None),
                _ => {}
            }
        }
        // A link isn't followed: it may lead out of the folder.
        let Ok(mut f) = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path) else { return (None, None) };
        // Before it is read: if somebody writes meanwhile, it is read anew.
        let Ok(about) = f.metadata() else { return (None, None) };
        let text = Kept::read(&mut f, &about).map(Arc::new);
        (text.clone(), Some(Kept { stamp: Stamp::of(&about), text }))
    }

    fn read(f: &mut File, about: &Metadata) -> Option<Vec<u8>> {
        if !about.is_file() || about.len() > MAX_TEXT as u64 {
            return None;
        }
        let mut bytes = Vec::with_capacity(about.len() as usize + 1);
        f.read_to_end(&mut bytes).ok()?;
        text_of(bytes)
    }

    /// Of what git keeps; `read` asks it.
    pub fn of_object(before: Option<Kept>, id: &str, read: impl FnOnce() -> Option<Vec<u8>>) -> (Option<Text>, Option<Kept>) {
        if let Some(k) = before
            && matches!(&k.stamp, Stamp::Object(o) if **o == *id)
        {
            return (k.text, None);
        }
        let Some(bytes) = read() else { return (None, None) };
        let text = text_of(bytes).map(Arc::new);
        (text.clone(), Some(Kept { stamp: Stamp::Object(id.into()), text }))
    }
}

fn text_of(bytes: Vec<u8>) -> Option<Vec<u8>> {
    let bytes = match bytes[..] {
        [0xFF, 0xFE, ..] | [0xFE, 0xFF, ..] => ravenglass_text::Text::read(&bytes)?.as_str().as_bytes().to_vec(),
        _ => bytes,
    };
    let is_text = bytes.len() <= MAX_TEXT && memchr::memchr(0, &bytes[..bytes.len().min(8000)]).is_none();
    is_text.then_some(bytes)
}
