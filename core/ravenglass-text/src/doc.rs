//! A file as it is read: both its texts, what changed, the colours.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::blocks::{Block, blocks};
use crate::diff::{self, Hunk};
use crate::highlight::{HighlightState, TokenKind, highlight_line_utf16};
use crate::languages::language;
use crate::lines::{Span, Spans, Text};

/// What there is to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    /// Not text; the sizes before and after, `None` where there is no file.
    Binary { old: Option<u64>, new: Option<u64> },
    /// Text, but too much of it.
    Large { size: u64 },
    /// Another repository at a commit.
    Submodule { old: Option<String>, new: Option<String> },
    /// It couldn't be read: why.
    Missing(String),
}

/// Why a changed file may have no changed lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Note {
    #[default]
    None,
    /// Only the line breaks differ.
    LineBreaks,
    /// Both texts are the same: the name or the permissions changed.
    SameText,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Side {
    pub text: Text,
    /// Kinds are [`TokenKind`]'s numbers.
    pub colours: Spans,
    /// The words that differ from the other side.
    pub words: Spans,
    pub blocks: Vec<Block>,
}

/// What the list says of a file, and how a later version is told from it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    /// Of the content the reader sees ([`content_hash`]).
    pub hash: u64,
    pub added: u32,
    pub removed: u32,
}

#[derive(Clone, Debug)]
pub struct Doc {
    /// Different for every document made while the program runs.
    pub id: u64,
    pub kind: Kind,
    pub note: Note,
    /// Shared with the same document cut otherwise.
    pub old: Arc<Side>,
    pub new: Arc<Side>,
    pub hunks: Vec<Hunk>,
    pub facts: Facts,
}

/// Bytes of a text that is still worth showing.
pub const MAX_TEXT: usize = 12 << 20;
/// Texts longer than this, and lines longer than that, have no colours.
const MAX_COLOURED: usize = 2 << 20;
const MAX_COLOURED_LINE: usize = 4000;

/// The hash of a file that isn't there.
const NOTHING: u64 = 1;

/// Tells one content from another (FNV-1a). Kept on disk with the marks of
/// what was read, so it mustn't change between versions of the program.
pub fn content_hash(bytes: Option<&[u8]>) -> u64 {
    let Some(bytes) = bytes else { return NOTHING };
    let mut h = 0xcbf2_9ce4_8422_2325u64 ^ (bytes.len() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let (words, rest) = bytes.as_chunks::<8>();
    for w in words {
        h = (h ^ u64::from_le_bytes(*w)).wrapping_mul(0x0100_0000_01B3);
        h ^= h >> 32;
    }
    for b in rest {
        h = (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01B3);
    }
    h
}

impl Doc {
    fn empty(kind: Kind) -> Doc {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Doc { id: NEXT.fetch_add(1, Ordering::Relaxed), kind, note: Note::None, old: Arc::default(), new: Arc::default(), hunks: Vec::new(), facts: Facts::default() }
    }

    pub fn submodule(old: Option<String>, new: Option<String>) -> Doc {
        let hash = content_hash(new.as_deref().map(str::as_bytes));
        Doc { facts: Facts { hash, added: 0, removed: 0 }, ..Doc::empty(Kind::Submodule { old, new }) }
    }

    pub fn missing(why: String) -> Doc {
        Doc::empty(Kind::Missing(why))
    }

    /// A file that didn't change.
    pub fn plain(path: &str, bytes: &[u8]) -> Doc {
        let facts = Facts { hash: content_hash(Some(bytes)), ..Facts::default() };
        let size = Some(bytes.len() as u64);
        if bytes.len() > MAX_TEXT {
            return Doc { facts, ..Doc::empty(Kind::Large { size: bytes.len() as u64 }) };
        }
        let Some(text) = decode(bytes) else { return Doc { facts, ..Doc::empty(Kind::Binary { old: size, new: size }) } };
        Doc { new: Arc::new(side(path, Text::new(text))), facts, ..Doc::empty(Kind::Text) }
    }

    /// The same with its changes cut otherwise.
    pub fn cut(&self, hunks: Vec<Hunk>) -> Doc {
        Doc { id: Doc::empty(Kind::Text).id, hunks, ..self.clone() }
    }

    /// The changes as they were before they were cut: two that weren't have
    /// a line between them.
    pub fn whole_hunks(&self) -> Vec<Hunk> {
        let mut out: Vec<Hunk> = Vec::with_capacity(self.hunks.len());
        for h in &self.hunks {
            match out.last_mut() {
                Some(l) if l.new.end == h.new.start && l.old.end == h.old.start => (l.new.end, l.old.end) = (h.new.end, h.old.end),
                _ => out.push(h.clone()),
            }
        }
        out
    }

    /// Only the texts of a file that changed, and what differs: nothing that
    /// is there to be looked at. It is made in a fraction of the time.
    pub fn bare(old: Option<&[u8]>, new: Option<&[u8]>) -> Doc {
        Doc::made(old, new, |_, text| Side { text, ..Side::default() }, |_, _, _| Default::default())
    }

    /// A file that changed. `None`: there was none, there is none any more.
    pub fn changed(path: &str, old_path: &str, old: Option<&[u8]>, new: Option<&[u8]>) -> Doc {
        Doc::made(old, new, |is_old, text| side(if is_old { old_path } else { path }, text), diff::words)
    }

    fn made(old: Option<&[u8]>, new: Option<&[u8]>, side: impl Fn(bool, Text) -> Side, words: impl Fn(&Text, &Text, &[Hunk]) -> (Spans, Spans)) -> Doc {
        let hash = content_hash(new);
        let size = |b: Option<&[u8]>| b.map(|b| b.len() as u64);
        let facts = Facts { hash, ..Facts::default() };
        let most = old.map_or(0, <[u8]>::len).max(new.map_or(0, <[u8]>::len));
        if most > MAX_TEXT {
            return Doc { facts, ..Doc::empty(Kind::Large { size: most as u64 }) };
        }
        let (Some(a), Some(b)) = (decode(old.unwrap_or_default()), decode(new.unwrap_or_default())) else {
            return Doc { facts, ..Doc::empty(Kind::Binary { old: size(old), new: size(new) }) };
        };
        let (a, b) = (Text::new(a), Text::new(b));
        let hunks = diff::hunks(&a, &b);
        let (before, after) = words(&a, &b, &hunks);
        let count = |f: fn(&Hunk) -> usize| hunks.iter().map(f).sum::<usize>() as u32;
        let facts = Facts { hash, added: count(|h| h.new.len()), removed: count(|h| h.old.len()) };
        let note = match hunks.is_empty() {
            true if old.is_some() && new.is_some() => if old == new { Note::SameText } else { Note::LineBreaks },
            _ => Note::None,
        };
        // The old text is shown only where it changed.
        let old = if facts.removed == 0 { Side { text: a, ..Side::default() } } else { Side { words: before, ..side(true, a) } };
        Doc { note, old: Arc::new(old), new: Arc::new(Side { words: after, ..side(false, b) }), hunks, facts, ..Doc::empty(Kind::Text) }
    }

    /// Roughly how much memory it takes.
    pub fn weight(&self) -> usize {
        let side = |s: &Side| s.text.as_str().len() + (s.text.len() + s.colours.items.len() + s.words.items.len()) * 12 + (s.colours.firsts.len() + s.blocks.len() * 3) * 4;
        side(&self.old) + side(&self.new)
    }
}

/// The text of a file, `None` if it isn't text. Git's rule: a zero among
/// the first bytes; a file that says it is UTF-16 is let through.
pub(crate) fn decode(bytes: &[u8]) -> Option<String> {
    let wide = |rest: &[u8], unit: fn([u8; 2]) -> u16| String::from_utf16_lossy(&rest.as_chunks::<2>().0.iter().map(|b| unit(*b)).collect::<Vec<_>>());
    match bytes {
        [0xFF, 0xFE, rest @ ..] => return Some(wide(rest, u16::from_le_bytes)),
        [0xFE, 0xFF, rest @ ..] => return Some(wide(rest, u16::from_be_bytes)),
        _ => {}
    }
    if memchr::memchr(0, &bytes[..bytes.len().min(8000)]).is_some() || bytes.starts_with(b"version https://git-lfs.github.com/spec/") {
        return None;
    }
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    Some(String::from_utf8_lossy(bytes).into_owned())
}

fn side(path: &str, text: Text) -> Side {
    let (colours, blocks) = (colours(path, &text), blocks(&text));
    Side { text, colours, words: Spans::default(), blocks }
}

fn colours(path: &str, text: &Text) -> Spans {
    let Some(lang) = language(path, text.line(0)) else { return Spans::default() };
    if text.as_str().len() > MAX_COLOURED {
        return Spans::default();
    }
    let mut state = HighlightState::default();
    let mut firsts = Vec::with_capacity(text.len() + 1);
    let mut items = Vec::with_capacity(text.len() * 6);
    let mut units: Vec<u16> = Vec::with_capacity(256);
    for line in text.iter() {
        firsts.push(items.len() as u32);
        if line.len() > MAX_COLOURED_LINE {
            continue;
        }
        units.clear();
        if line.is_ascii() {
            units.extend(line.bytes().map(u16::from));
        } else {
            units.extend(line.encode_utf16());
        }
        for t in highlight_line_utf16(&units, lang, &mut state) {
            // Signs are the text's colour or nearly so, and there are many.
            let kind = match t.kind {
                TokenKind::Operator | TokenKind::Punctuation => continue,
                k => k as u8,
            };
            items.push(Span { start: t.range.start as u32, len: t.range.len() as u32, kind });
        }
    }
    firsts.push(items.len() as u32);
    Spans { firsts, items }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_file_has_its_hunks_and_facts() {
        let d = Doc::changed("a.rs", "a.rs", Some(b"fn a() {}\nfn b() {}\n"), Some(b"fn a() {}\nfn c() {}\n// x\n"));
        assert_eq!((d.hunks.len(), d.facts.added, d.facts.removed), (1, 2, 1));
        assert_eq!(d.new.colours.of(2)[0].kind, TokenKind::Comment as u8);
        assert_ne!(d.id, Doc::plain("a", b"").id);
    }

    #[test]
    fn changes_are_cut_and_put_together_again() {
        let d = Doc::changed("a.rs", "a.rs", Some(b"1\n2\n3\n"), Some(b"1\nb\nc\n3\nd\n"));
        let cut = d.cut(vec![Hunk { old: 1..2, new: 1..2 }, Hunk { old: 2..2, new: 2..3 }, Hunk { old: 3..3, new: 4..5 }]);
        assert_ne!(cut.id, d.id);
        assert!(Arc::ptr_eq(&cut.new, &d.new));
        assert_eq!(cut.whole_hunks(), d.hunks);
        let bare = Doc::bare(Some(b"1\n2\n3\n"), Some(b"1\nb\nc\n3\nd\n"));
        assert_eq!((&bare.hunks, bare.facts, &bare.new.text), (&d.hunks, d.facts, &d.new.text));
    }

    #[test]
    fn long_comments_that_begin_as_short_ones() {
        let d = Doc::plain("a.lua", b"--[[ one\ntwo ]] local a = 1 -- three\n-- four\nlocal b\n");
        let kinds = |line| d.new.colours.of(line).iter().map(|c| c.kind).collect::<Vec<_>>();
        let (comment, keyword) = (TokenKind::Comment as u8, TokenKind::Keyword as u8);
        assert_eq!((kinds(0), kinds(2), kinds(3)), (vec![comment], vec![comment], vec![keyword]));
        assert_eq!((kinds(1)[0], kinds(1)[1], kinds(1).last().copied()), (comment, keyword, Some(comment)));
    }

    #[test]
    fn what_has_no_changed_lines_says_why() {
        let note = |a: &[u8], b: &[u8]| Doc::changed("a", "b", Some(a), Some(b)).note;
        assert_eq!(note(b"a\nb\n", b"a\r\nb\r\n"), Note::LineBreaks);
        assert_eq!(note(b"a\n", b"a\n"), Note::SameText);
        assert_eq!(note(b"a\n", b"b\n"), Note::None);
    }

    #[test]
    fn new_deleted_and_binary_files() {
        let d = Doc::changed("a", "a", None, Some(b"1\n2\n"));
        assert_eq!((d.hunks.len(), d.facts.added), (1, 2));
        let d = Doc::changed("a", "a", Some(b"1\n2\n"), None);
        assert_eq!((d.facts.removed, d.facts.hash), (2, content_hash(None)));
        let d = Doc::changed("a", "a", Some(b"\0\x01"), None);
        assert_eq!(d.kind, Kind::Binary { old: Some(2), new: None });
    }
}
