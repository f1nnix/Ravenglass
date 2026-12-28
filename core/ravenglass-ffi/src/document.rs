//! The open file.

use std::sync::Arc;

use memchr::memmem;
use ravenglass_text::{Doc, Kind, Note, Side, Text, map_lines};

use crate::packed;

#[derive(uniffi::Object)]
pub struct Document(pub(crate) Arc<Doc>);

#[derive(uniffi::Enum, Clone, Debug, PartialEq, Eq)]
pub enum DocumentKind {
    Text,
    Binary { old: Option<u64>, new: Option<u64> },
    Large { size: u64 },
    Submodule { old: Option<String>, new: Option<String> },
    Missing { message: String },
}

/// Why a changed file may have no changed lines.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocumentNote {
    None,
    LineBreaks,
    SameText,
}

/// The matches given at most.
const MATCHES: usize = 20_000;

#[uniffi::export]
impl Document {
    pub fn id(&self) -> u64 {
        self.0.id
    }

    pub fn kind(&self) -> DocumentKind {
        match self.0.kind.clone() {
            Kind::Text => DocumentKind::Text,
            Kind::Binary { old, new } => DocumentKind::Binary { old, new },
            Kind::Large { size } => DocumentKind::Large { size },
            Kind::Submodule { old, new } => DocumentKind::Submodule { old, new },
            Kind::Missing(message) => DocumentKind::Missing { message },
        }
    }

    pub fn note(&self) -> DocumentNote {
        match self.0.note {
            Note::None => DocumentNote::None,
            Note::LineBreaks => DocumentNote::LineBreaks,
            Note::SameText => DocumentNote::SameText,
        }
    }

    pub fn text(&self, old: bool) -> Vec<u8> {
        self.side(old).text.as_str().as_bytes().to_vec()
    }

    /// [`packed::lines`]
    pub fn lines(&self, old: bool) -> Vec<u8> {
        packed::lines(&self.side(old).text)
    }

    /// [`packed::spans`]; the kinds are `TokenKind`'s.
    pub fn colours(&self, old: bool) -> Vec<u8> {
        packed::spans(&self.side(old).colours)
    }

    /// [`packed::spans`]: the words that differ from the other side.
    pub fn words(&self, old: bool) -> Vec<u8> {
        packed::spans(&self.side(old).words)
    }

    /// [`packed::hunks`]
    pub fn changes(&self) -> Vec<u8> {
        packed::hunks(&self.0.hunks)
    }

    /// [`packed::blocks`]
    pub fn blocks(&self, old: bool) -> Vec<u8> {
        packed::blocks(&self.side(old).blocks)
    }

    /// The line that says where a line is: its function, class, heading.
    pub fn scope(&self, line: u32) -> Option<u32> {
        self.0.new.text.scope(line as usize).map(|l| l as u32)
    }

    /// For each line of an earlier version, its number here; `u32::MAX`: gone.
    pub fn lines_from(&self, earlier: &Document) -> Vec<u8> {
        packed::numbers(&map_lines(&earlier.0.new.text, &self.0.new.text))
    }

    /// Where `query` is, not minding capitals: line, start and length in
    /// UTF-16 units.
    pub fn find(&self, query: &str) -> Vec<u8> {
        packed::numbers(&find(&self.0.new.text, query))
    }
}

impl Document {
    fn side(&self, old: bool) -> &Side {
        if old { &self.0.old } else { &self.0.new }
    }
}

fn find(text: &Text, query: &str) -> Vec<u32> {
    // A letter that takes another number of bytes when it is small would
    // move what comes after it.
    let small = |s: &str| -> String {
        s.chars()
            .map(|c| {
                let mut l = c.to_lowercase();
                match (l.next(), l.next()) {
                    (Some(x), None) if x.len_utf8() == c.len_utf8() => x,
                    _ => c,
                }
            })
            .collect()
    };
    let query = small(query);
    if query.is_empty() {
        return Vec::new();
    }
    let finder = memmem::Finder::new(query.as_bytes());
    let mut out = Vec::new();
    for (n, line) in text.iter().enumerate() {
        let line = small(line);
        for at in finder.find_iter(line.as_bytes()) {
            let units = |s: &str| s.encode_utf16().count() as u32;
            out.extend([n as u32, units(&line[..at]), units(&query)]);
        }
        if out.len() >= MATCHES * 3 {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_in_any_case_and_language() {
        let text = Text::new("let Привет = 1;\n𝄞 привет, ПРИВЕТ\nİ İx".into());
        assert_eq!(find(&text, "привет"), [0, 4, 6, 1, 3, 6, 1, 11, 6]);
        assert_eq!(find(&text, "x"), [2, 3, 1]);
        assert!(find(&text, "").is_empty());
    }
}
