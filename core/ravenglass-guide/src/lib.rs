//! A guide leads through a change: an agent cut it into blocks, in the order
//! to read them, and wrote a few words on each. See `docs/guides.md`.
//!
//! Pure functions on text, no I/O:
//!
//! * [`address`]: one way to name a place: a file, a folder, lines, a name;
//! * [`guide`]: the text of a guide, read;
//! * [`sort`]: which block each changed line is in: always exactly one;
//! * [`follow`]: the same lines in a text that was changed since;
//! * [`check`]: what is wrong with a guide, and what it leaves out.

pub mod address;
pub mod check;
pub mod follow;
pub mod guide;
pub mod sort;

pub use address::{Address, Lines};
pub use check::{Changed, Report, Sum, check};
pub use guide::{Block, Guide, Named, Remark, RemarkKind, Role, Trouble};
pub use sort::{Claims, Part, Plan, Sorted, sort};
