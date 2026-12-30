//! Many small things as one run of bytes: 32-bit numbers, little-endian,
//! which Swift reads in place.

use ravenglass_app::TreeRow;
use ravenglass_text::{Block, Hunk, Spans, Text};

fn put(out: &mut Vec<u8>, numbers: &[u32]) {
    for n in numbers {
        out.extend_from_slice(&n.to_le_bytes());
    }
}

/// The number of rows; for each: where its path is in the text at the end
/// (start, length in bytes), the length of the name (the path's end), depth,
/// added, removed, flags (1 folder, 2 open, 4 changed, 8 read, 16 again,
/// 32 picked, 64 a comment isn't sent, 128 a glance is enough) with the status
/// from bit 8 (0 none, 1 added, 2 modified, 3 deleted, 4 renamed), threads, the
/// block of the guide from 1 (0 none); then the text, UTF-8.
/// One without a path is the page of the merge request; `/` is that of the
/// guide, and `/` with a number a block, whose name is in the guide.
pub fn rows(rows: &[TreeRow]) -> Vec<u8> {
    let mut out = Vec::with_capacity(4 + rows.len() * 36 + rows.iter().map(|r| r.path.len()).sum::<usize>());
    put(&mut out, &[rows.len() as u32]);
    let mut at = 0;
    for r in rows {
        let flag = |on: bool, bit: u32| if on { bit } else { 0 };
        let status = r.status.map_or(0, |s| s as u32 + 1);
        let flags = flag(r.folder, 1) | flag(r.open, 2) | flag(r.changed, 4) | flag(r.read, 8) | flag(r.again, 16) | flag(r.picked, 32) | flag(r.written, 64) | flag(r.skim, 128) | status << 8;
        put(&mut out, &[at, r.path.len() as u32, r.name.len() as u32, r.depth.into(), r.added, r.removed, flags, r.threads, r.block.map_or(0, |b| b + 1)]);
        at += r.path.len() as u32;
    }
    for r in rows {
        out.extend_from_slice(r.path.as_bytes());
    }
    out
}

/// For each line: start, end (bytes, without the line break), width in cells.
pub fn lines(text: &Text) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() * 12);
    for l in text.lines() {
        put(&mut out, &[l.start, l.end, l.cols]);
    }
    out
}

/// The number of lines + 1 (0: nothing is marked); where each line's marks
/// begin; then for each mark: start, length (UTF-16 units), kind.
pub fn spans(spans: &Spans) -> Vec<u8> {
    let mut out = Vec::with_capacity(4 + spans.firsts.len() * 4 + spans.items.len() * 12);
    put(&mut out, &[spans.firsts.len() as u32]);
    put(&mut out, &spans.firsts);
    for s in &spans.items {
        put(&mut out, &[s.start, s.len, s.kind.into()]);
    }
    out
}

/// For each change: old lines from, to, new lines from, to.
pub fn hunks(hunks: &[Hunk]) -> Vec<u8> {
    let mut out = Vec::with_capacity(hunks.len() * 16);
    for h in hunks {
        put(&mut out, &[h.old.start, h.old.end, h.new.start, h.new.end]);
    }
    out
}

/// For each block that can be folded: its first line, the line after its
/// last, the cells before its first line's text.
pub fn blocks(blocks: &[Block]) -> Vec<u8> {
    let mut out = Vec::with_capacity(blocks.len() * 12);
    for b in blocks {
        put(&mut out, &[b.head, b.end, b.indent]);
    }
    out
}

pub fn numbers(numbers: &[u32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(numbers.len() * 4);
    put(&mut out, numbers);
    out
}
