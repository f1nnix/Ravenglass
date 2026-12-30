//! What is shown of a file: its lines, what changed in them, their colours.
//!
//! Pure functions on text, no I/O. The runtime's workers build a [`Doc`] of
//! every changed file; the core reads its hunks, the shell draws its lines.
//!
//! Places inside a line are UTF-16 code units (`NSString`'s), places of
//! lines in the text are UTF-8 bytes.

pub mod blocks;
pub mod diff;
pub mod doc;
pub mod highlight;
mod languages;
pub mod lines;
pub mod search;

pub use blocks::Block;
pub use diff::{GONE, Hunk, map_lines, map_numbers};
pub use doc::{Doc, Facts, Kind, MAX_TEXT, Note, Side, content_hash};
pub use lines::{Line, Span, Spans, Text};
