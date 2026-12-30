//! Where a name in code is defined, as far as the code itself says.
//!
//! No compiler and no index: the files where the name is written are found by
//! their text ([`may_define`]), only those are parsed ([`definitions`]), and
//! what is known about the place it was asked from ([`look`]) says which of
//! the definitions is the one meant ([`rank`]). It can't know everything a
//! compiler does. When several fit as well, the reader is shown them all.
//!
//! Pure functions on text, no I/O. Places are UTF-8 bytes.

mod define;
mod languages;
mod look;
mod part;
mod plain;
mod rank;

use std::ops::Range;

pub use languages::Lang;
pub use look::{Syntax, Use, look};
pub use plain::may_define;
pub use rank::{CLEAR, rank};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Function,
    Type,
    Module,
    /// A constant or a variable that is seen from other files.
    Value,
    /// Of a type.
    Field,
    /// Of an enum.
    Case,
    Macro,
    /// Seen only in `Definition::scope`.
    Local,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Definition {
    /// The name itself.
    pub start: usize,
    pub end: usize,
    pub kind: Kind,
    /// The type or the module it is in.
    pub within: Option<String>,
    /// It isn't only promised, as in a protocol or a header.
    pub has_body: bool,
    /// Where a local name is seen, and from where on.
    pub scope: Option<Range<usize>>,
    pub from: usize,
    /// Types that are named where a variable or a field is declared.
    pub types: Vec<String>,
    /// It is only set: `self.total = 1`.
    pub(crate) is_set: bool,
}

/// Everything called `name` in `text` that is seen from other files.
pub fn definitions(lang: Lang, text: &str, name: &str) -> Vec<Definition> {
    let places: Vec<usize> = define::places(text.as_bytes(), name).filter(|at| plain::may_be_defined(lang, text.as_bytes(), at)).map(|at| at.start).collect();
    if places.is_empty() {
        return vec![];
    }
    let mut found = define::Parsed::only(lang, text, &places).definitions(name);
    found.retain(|d| d.kind != Kind::Local);
    found
}

#[cfg(test)]
mod tests;
