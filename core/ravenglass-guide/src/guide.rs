//! The text of a guide: Markdown, where `##` begins a block, and two kinds of
//! fences have a meaning: `changes` names what of the change the block has,
//! `remark` is what the agent has to say about a place.

use std::collections::HashMap;
use std::ops::Range;

use ravenglass_text::content_hash;

use crate::address::{Address, gone};

/// More than this isn't read.
pub const MAX_TEXT: usize = 1 << 20;
const MAX_BLOCKS: usize = 300;
const MAX_PLACES: usize = 10_000;
/// Characters of a title.
const MAX_TITLE: usize = 160;
/// What a link to a place becomes in the texts, with its number after it.
pub const LINK: &str = "guide:";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Guide {
    /// As the agent wrote it.
    pub source: String,
    pub title: String,
    /// Markdown before the first block.
    pub intro: String,
    pub blocks: Vec<Block>,
    pub remarks: Vec<Remark>,
    /// Every place that is named, in the order of the text. In the texts a
    /// link to one is `guide:` and its number here.
    pub places: Vec<Named>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Block {
    pub title: String,
    /// Markdown.
    pub text: String,
    /// The agent thinks that a glance is enough.
    pub skim: bool,
    /// Of the source, from 1.
    pub line: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RemarkKind {
    Problem,
    Question,
    Note,
}

impl RemarkKind {
    pub fn name(self) -> &'static str {
        match self {
            RemarkKind::Problem => "problem",
            RemarkKind::Question => "question",
            RemarkKind::Note => "note",
        }
    }

    fn of(word: &str) -> Option<RemarkKind> {
        [RemarkKind::Problem, RemarkKind::Question, RemarkKind::Note].into_iter().find(|k| k.name().eq_ignore_ascii_case(word))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Remark {
    /// The same for the same words about the same file.
    pub id: u64,
    pub kind: RemarkKind,
    /// Its number among `Guide::places`.
    pub place: u32,
    /// Markdown.
    pub text: String,
    pub block: Option<u32>,
}

/// A place, and where in the source it is named.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    pub address: Address,
    pub role: Role,
    pub at: Range<usize>,
    pub line: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// It is what this block has.
    Changes(u32),
    Remark(u32),
    Link,
}

/// What is wrong, for the one who wrote it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trouble {
    /// Of the source, from 1.
    pub line: u32,
    pub say: String,
}

/// A fence that is open.
struct Fence {
    mark: char,
    long: usize,
    line: u32,
    what: Inside,
}

#[derive(Clone, Copy, PartialEq)]
enum Inside {
    Code,
    Changes,
    /// Its address is wrong: nothing of it is kept.
    Lost,
    Remark,
}

struct Reader {
    guide: Guide,
    fence: Option<Fence>,
    troubles: Vec<Trouble>,
}

impl Guide {
    pub fn parse(source: &str) -> Result<Guide, Vec<Trouble>> {
        let refuse = |say: String| Err(vec![Trouble { line: 1, say }]);
        if source.len() > MAX_TEXT {
            return refuse(format!("The guide is {} KB. The most is {} KB.", source.len() / 1024, MAX_TEXT / 1024));
        }
        let mut r = Reader { guide: Guide { source: source.into(), ..Guide::default() }, fence: None, troubles: Vec::new() };
        let mut at = 0;
        for (n, line) in source.split_inclusive('\n').enumerate() {
            r.line(at, line.trim_end_matches(['\n', '\r']), n as u32 + 1);
            at += line.len();
        }
        r.end()
    }

    /// The source with other addresses in the same places; where there is
    /// none, it stays as it is.
    pub fn rewritten(&self, addresses: &[Option<String>]) -> String {
        let mut out = String::with_capacity(self.source.len() + 256);
        let mut at = 0;
        for (p, new) in self.places.iter().zip(addresses) {
            let Some(new) = new.as_ref().filter(|n| **n != p.address.to_string()) else { continue };
            out.push_str(&self.source[at..p.at.start]);
            out.push_str(new);
            at = p.at.end;
        }
        out.push_str(&self.source[at..]);
        out
    }

    /// The words of a block for places where there is only a line.
    pub fn title_of(&self, block: u32) -> Option<&str> {
        self.blocks.get(block as usize).map(|b| &*b.title)
    }
}

impl Reader {
    fn say(&mut self, line: u32, say: impl Into<String>) {
        self.troubles.push(Trouble { line, say: say.into() });
    }

    /// The lines that an address was of were deleted.
    fn lost(&mut self, line: u32, address: &str) {
        let path = gone(address).unwrap_or_default();
        self.say(line, format!("`{address}`: the lines of `{path}` that this was about aren't there any more. Take it out, or name others."));
    }

    /// Where the words of this line go.
    fn text(&mut self) -> &mut String {
        if matches!(&self.fence, Some(f) if f.what == Inside::Remark)
            && let Some(r) = self.guide.remarks.last_mut()
        {
            return &mut r.text;
        }
        self.guide.blocks.last_mut().map_or(&mut self.guide.intro, |b| &mut b.text)
    }

    fn line(&mut self, at: usize, line: &str, n: u32) {
        let bare = line.trim_start();
        let indent = line.len() - bare.len();
        let mark = bare.chars().next().filter(|c| matches!(c, '`' | '~'));
        let long = mark.map_or(0, |m| bare.chars().take_while(|c| *c == m).count());
        if let Some(f) = &self.fence {
            let what = f.what;
            if Some(f.mark) == mark && long >= f.long && bare[long..].trim().is_empty() {
                self.fence = None;
                if what == Inside::Code {
                    self.push(line);
                }
                return;
            }
            match what {
                Inside::Changes => self.changes(at + indent, bare.trim_end(), n),
                Inside::Remark => self.words(at, line, n),
                Inside::Code => self.push(line),
                Inside::Lost => {}
            }
            return;
        }
        if let (Some(mark), true, true) = (mark, long >= 3, indent < 4) {
            let info = bare[long..].trim();
            // `code` written with three marks in one line.
            if mark == '~' || !info.contains('`') {
                return self.open(at + indent + long, line, &bare[long..], Fence { mark, long, line: n, what: Inside::Code });
            }
        }
        if indent < 4 {
            // A note to whoever writes: `guide get` begins with some.
            if bare.starts_with("<!--") && bare.trim_end().ends_with("-->") {
                return;
            }
            if let Some(title) = bare.strip_prefix("## ") {
                self.guide.blocks.push(Block { title: plain(title), line: n, ..Block::default() });
                return;
            }
            if let Some(title) = bare.strip_prefix("# ").filter(|_| self.guide.title.is_empty() && self.guide.blocks.is_empty()) {
                self.guide.title = plain(title);
                return;
            }
        }
        self.words(at, line, n);
    }

    /// `at`: of what comes after the marks.
    fn open(&mut self, at: usize, line: &str, info: &str, mut fence: Fence) {
        let n = fence.line;
        let mut words = info.split_whitespace();
        match words.next().map(str::to_ascii_lowercase).as_deref() {
            Some("changes") => {
                fence.what = Inside::Changes;
                let more: Vec<&str> = words.collect();
                match self.guide.blocks.last_mut() {
                    Some(b) => b.skim |= more.contains(&"skim"),
                    None => self.say(n, "`changes` stands before the first block. A block begins with `## Its title`."),
                }
                if let Some(odd) = more.iter().find(|w| **w != "skim") {
                    self.say(n, format!("`changes {odd}`: only `changes` and `changes skim` have a meaning."));
                }
            }
            Some("remark") => {
                let kind = words.next().and_then(RemarkKind::of);
                // The address is all that is left: it may have spaces.
                let kind_at = kind.map(|k| info.to_ascii_lowercase().find(k.name()).unwrap_or(0) + k.name().len());
                let rest = kind_at.map_or("", |k| &info[k..]);
                let named = rest.trim();
                fence.what = match (kind, Address::parse(named).filter(|a| !a.folder)) {
                    (Some(kind), Some(address)) => {
                        let start = at + kind_at.unwrap_or(0) + (rest.len() - rest.trim_start().len());
                        let (place, own) = (self.guide.places.len() as u32, self.guide.remarks.len() as u32);
                        self.guide.places.push(Named { address, role: Role::Remark(own), at: start..start + named.len(), line: n });
                        let block = (self.guide.blocks.len() as u32).checked_sub(1);
                        self.guide.remarks.push(Remark { id: 0, kind, place, text: String::new(), block });
                        Inside::Remark
                    }
                    _ if gone(named).is_some() => {
                        self.lost(n, named);
                        Inside::Lost
                    }
                    _ => {
                        self.say(n, "A remark begins with ```` ```remark problem src/a.rs:12-14 ````: `problem`, `question` or `note`, and an address of a file or of lines in it.");
                        Inside::Lost
                    }
                };
            }
            _ => self.push(line),
        }
        self.fence = Some(fence);
    }

    fn push(&mut self, line: &str) {
        let text = self.text();
        text.push_str(line);
        text.push('\n');
    }

    /// One address of what a block has.
    fn changes(&mut self, mut at: usize, line: &str, n: u32) {
        let mut line = line;
        if let Some(rest) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            at += line.len() - rest.trim_start().len();
            line = rest.trim_start();
        }
        if let Some(inner) = line.strip_prefix('`').and_then(|l| l.strip_suffix('`')) {
            (at, line) = (at + 1, inner);
        }
        if line.is_empty() {
            return;
        }
        let Some(block) = (self.guide.blocks.len() as u32).checked_sub(1) else { return };
        match Address::parse(line) {
            Some(address) => self.guide.places.push(Named { address, role: Role::Changes(block), at: at..at + line.len(), line: n }),
            None if gone(line).is_some() => self.lost(n, line),
            None => self.say(n, format!("`{line}` isn't an address. One address in a line: `src/a.rs`, `src/orders/`, `src/a.rs:12-40`, `src/a.rs:old:12-40` or `src/a.rs#name`.")),
        }
    }

    /// Text, where links to places get their numbers.
    fn words(&mut self, at: usize, line: &str, n: u32) {
        let mut out = String::with_capacity(line.len());
        let mut done = 0;
        for r in destinations(line) {
            let there = &line[r.clone()];
            if there.is_empty() || there.starts_with(['#', '?']) || there.contains("://") || there.starts_with("mailto:") {
                continue;
            }
            match Address::parse(there) {
                Some(address) => {
                    out.push_str(&line[done..r.start]);
                    out.push_str(&format!("{LINK}{}", self.guide.places.len()));
                    done = r.end;
                    self.guide.places.push(Named { address, role: Role::Link, at: at + r.start..at + r.end, line: n });
                }
                None if gone(there).is_some() => self.lost(n, there),
                None => self.say(n, format!("The link to `{there}` leads nowhere: it is neither an address in this repository nor a link to a web page.")),
            }
        }
        out.push_str(&line[done..]);
        self.push(&out);
    }

    fn end(mut self) -> Result<Guide, Vec<Trouble>> {
        if let Some(f) = self.fence.take().filter(|f| f.what != Inside::Code) {
            self.say(f.line, "What begins here with ``` isn't closed.");
        }
        if self.guide.blocks.is_empty() {
            self.say(1, "There are no blocks. A block begins with `## Its title` and has a ```` ```changes ```` with addresses.");
        }
        if self.guide.blocks.len() > MAX_BLOCKS || self.guide.places.len() > MAX_PLACES {
            self.say(1, format!("It has {} blocks and {} addresses. The most is {MAX_BLOCKS} and {MAX_PLACES}.", self.guide.blocks.len(), self.guide.places.len()));
        }
        let is_empty = |b: usize| !self.guide.places.iter().any(|p| p.role == Role::Changes(b as u32));
        let empty: Vec<(u32, String)> = self.guide.blocks.iter().enumerate().filter(|(i, _)| is_empty(*i)).map(|(_, b)| (b.line, b.title.clone())).collect();
        for (line, title) in empty {
            self.say(line, format!("The block “{title}” has no ```` ```changes ````. Words about all of the change go before the first `##`."));
        }
        let guide = &mut self.guide;
        for t in guide.blocks.iter_mut().map(|b| &mut b.text).chain([&mut guide.intro]).chain(guide.remarks.iter_mut().map(|r| &mut r.text)) {
            *t = t.trim_matches('\n').to_string();
        }
        let wordless: Vec<u32> = guide.remarks.iter().filter(|r| r.text.trim().is_empty()).map(|r| guide.places[r.place as usize].line).collect();
        let mut same: HashMap<u64, u32> = HashMap::new();
        for r in &mut guide.remarks {
            let about = &guide.places[r.place as usize].address.path;
            let words = format!("{}\n{about}\n{}", r.kind.name(), without_numbers(&r.text));
            r.id = content_hash(Some(words.as_bytes()));
            // The same may be said of several places in a file.
            let before = same.entry(r.id).or_default();
            if *before > 0 {
                r.id = content_hash(Some(format!("{words}\n{before}").as_bytes()));
            }
            *before += 1;
        }
        for line in wordless {
            self.say(line, "The remark says nothing.");
        }
        self.troubles.sort_by_key(|t| t.line);
        if self.troubles.is_empty() { Ok(self.guide) } else { Err(self.troubles) }
    }
}

/// Words for a place that knows nothing of these addresses: of a link to one
/// only its text is left.
pub fn without_links(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let end = format!("]({LINK}");
    while let Some(i) = rest.find(&end) {
        let close = rest[i..].find(')').map_or(rest.len(), |c| i + c + 1);
        let (before, words) = rest[..i].rsplit_once('[').unwrap_or((&rest[..i], ""));
        out.push_str(before);
        out.push_str(words);
        rest = &rest[close..];
    }
    out + rest
}

/// The numbers of links change with what stands before them.
fn without_numbers(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut parts = text.split(LINK);
    out.push_str(parts.next().unwrap_or(""));
    for p in parts {
        out.push_str(LINK);
        out.push_str(p.trim_start_matches(|c: char| c.is_ascii_digit()));
    }
    out
}

/// A heading without what is for the eye only, and without a number of its
/// own: the list has numbers.
fn plain(title: &str) -> String {
    let title: String = title.trim().trim_end_matches('#').trim().chars().filter(|c| !matches!(c, '`' | '*') && !c.is_control()).take(MAX_TITLE).collect();
    let rest = title.trim_start_matches(|c: char| c.is_ascii_digit());
    let is_number = rest.len() < title.len() && rest.starts_with(['.', ')']) && rest[1..].starts_with(' ');
    if is_number { rest[1..].trim().to_string() } else { title }
}

/// Where the links of a line lead: `](there)`, `](<there>)`, `[a]: there`.
fn destinations(line: &str) -> Vec<Range<usize>> {
    let bytes = line.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    let start = line.len() - line.trim_start().len();
    if bytes.get(start) == Some(&b'[')
        && let Some(end) = line.find("]: ")
        && !line[start + 1..end].contains(['[', ']'])
    {
        out.extend(destination(line, end + 3, false));
        return out;
    }
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            // Code: to as many marks as it began with.
            b'`' => {
                let long = bytes[i..].iter().take_while(|b| **b == b'`').count();
                let mut k = i + long;
                loop {
                    let Some(next) = memchr(b'`', bytes, k) else { k = i + long; break };
                    let n = bytes[next..].iter().take_while(|b| **b == b'`').count();
                    k = next + n;
                    if n == long {
                        break;
                    }
                }
                i = k;
            }
            b']' if bytes.get(i + 1) == Some(&b'(') => {
                let d = destination(line, i + 2, true);
                i = d.as_ref().map_or(i + 2, |d| d.end);
                out.extend(d);
            }
            _ => i += 1,
        }
    }
    out
}

fn memchr(b: u8, bytes: &[u8], from: usize) -> Option<usize> {
    bytes[from.min(bytes.len())..].iter().position(|x| *x == b).map(|i| from + i)
}

fn destination(line: &str, from: usize, closes: bool) -> Option<Range<usize>> {
    let bytes = line.as_bytes();
    let from = from + bytes.get(from..)?.iter().take_while(|b| **b == b' ').count();
    if bytes.get(from) == Some(&b'<') {
        return Some(from + 1..memchr(b'>', bytes, from)?);
    }
    let mut deep = 0;
    let mut end = from;
    while let Some(b) = bytes.get(end) {
        match b {
            b' ' | b'\t' => break,
            b'(' => deep += 1,
            b')' if deep == 0 && closes => break,
            b')' => deep -= 1,
            _ => {}
        }
        end += 1;
    }
    // Without its end it is no link; before that may be only a title.
    let after = bytes[end..].iter().find(|b| !matches!(b, b' ' | b'\t'));
    let is_link = matches!(after, Some(b')' | b'"' | b'\'' | b'(')) && memchr(b')', bytes, end).is_some();
    (!closes || is_link).then_some(from..end)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GUIDE: &str = "\
# Search, and `going` to a definition

Two ways. See [the model](core/model.rs) and [Zed](https://zed.dev/a:1).

## 1. Going there, and back

```changes
core/seek.rs
- core/model.rs:10-20
```

Every place that is left is remembered [before the next
one is shown](core/model.rs:12-13 \"here\"), not `[a](b.rs)`.

```remark question core/model.rs:15
Is **that** near enough? See [this](core/seek.rs#Seek.go).
```

```rust
## not a block
[no](link.rs)
```

## Carried over

```changes skim
`core/ffi/`
core/Cargo.lock
```
";

    #[test]
    fn a_guide_is_read() {
        let g = Guide::parse(GUIDE).unwrap();
        assert_eq!(g.title, "Search, and going to a definition");
        assert_eq!(g.intro, "Two ways. See [the model](guide:0) and [Zed](https://zed.dev/a:1).");
        assert_eq!(g.blocks.iter().map(|b| (&*b.title, b.skim)).collect::<Vec<_>>(), [("Going there, and back", false), ("Carried over", true)]);
        assert_eq!(g.blocks[0].text, "Every place that is left is remembered [before the next\none is shown](guide:3 \"here\"), not `[a](b.rs)`.\n\n\n```rust\n## not a block\n[no](link.rs)\n```");
        let places: Vec<_> = g.places.iter().map(|p| (p.address.to_string(), p.role, p.line)).collect();
        let is = |a: &str, r, l| (a.to_string(), r, l);
        assert_eq!(places, [
            is("core/model.rs", Role::Link, 3),
            is("core/seek.rs", Role::Changes(0), 8),
            is("core/model.rs:10-20", Role::Changes(0), 9),
            is("core/model.rs:12-13", Role::Link, 13),
            is("core/model.rs:15", Role::Remark(0), 15),
            is("core/seek.rs#Seek.go", Role::Link, 16),
            is("core/ffi/", Role::Changes(1), 27),
            is("core/Cargo.lock", Role::Changes(1), 28),
        ]);
        let r = &g.remarks[0];
        assert_eq!((r.kind, r.place, r.block, &*r.text), (RemarkKind::Question, 4, Some(0), "Is **that** near enough? See [this](guide:5)."));
    }

    #[test]
    fn addresses_are_written_anew_in_their_places() {
        let g = Guide::parse(GUIDE).unwrap();
        for p in &g.places {
            assert_eq!(GUIDE[p.at.clone()], p.address.to_string());
        }
        assert_eq!(g.rewritten(&vec![None; g.places.len()]), GUIDE);
        let new: Vec<_> = g.places.iter().map(|p| p.address.lines.map(|l| Address::lines(&p.address.path, l.old, l.from + 5, l.to + 5).to_string())).collect();
        let text = g.rewritten(&new);
        assert_eq!(text, GUIDE.replace("rs:10-20", "rs:15-25").replace("rs:12-13", "rs:17-18").replace("rs:15\n", "rs:20\n"));
        // The remark is the same one, wherever its line is.
        assert_eq!(Guide::parse(&text).unwrap().remarks[0].id, g.remarks[0].id);
    }

    #[test]
    fn lines_that_are_gone_have_to_be_looked_at() {
        let g = Guide::parse(GUIDE).unwrap();
        let text = g.rewritten(&g.places.iter().map(|p| p.address.lines.map(|_| p.address.gone())).collect::<Vec<_>>());
        let wrong = Guide::parse(&text).unwrap_err();
        assert_eq!(wrong.iter().map(|t| t.line).collect::<Vec<_>>(), [9, 13, 15]);
        assert!(wrong.iter().all(|t| t.say.starts_with("`core/model.rs:gone`: the lines of `core/model.rs`")), "{wrong:?}");
    }

    #[test]
    fn the_same_words_at_two_places_are_two_remarks() {
        let at = |a: u32, b: u32| Guide::parse(&format!("## A\n```remark problem a.rs:{a}\nThe error is dropped.\n```\n```remark problem a.rs:{b}\nThe error is dropped.\n```\n```changes\na.rs\n```\n")).unwrap().remarks.iter().map(|r| r.id).collect::<Vec<_>>();
        let ids = at(2, 5);
        assert_ne!(ids[0], ids[1]);
        assert_eq!(at(12, 15), ids);
    }

    #[test]
    fn what_is_wrong_is_said_with_its_line() {
        let wrong = |t: &str| Guide::parse(t).unwrap_err().into_iter().map(|t| (t.line, t.say)).collect::<Vec<_>>();
        let has = |t: &str, line: u32, words: &str| {
            let all = wrong(t);
            assert!(all.iter().any(|(l, s)| *l == line && s.contains(words)), "{t:?}: {all:?}");
        };
        has("Only words", 1, "no blocks");
        has("```changes\na.rs\n```\n## A\n```changes\na.rs\n```", 1, "before the first block");
        has("## A\nwords", 1, "“A” has no");
        has("## A\n```changes\n/etc/passwd\n```", 3, "isn't an address");
        has("## A\n```changes\na.rs\n", 2, "isn't closed");
        has("## A\n```changes all\na.rs\n```", 2, "`changes all`");
        has("## A\n```changes\na.rs\n```\n```remark bug a.rs:1\nx\n```", 5, "A remark begins with");
        has("## A\n```changes\na.rs\n```\n```remark note src/\nx\n```", 5, "A remark begins with");
        has("## A\n```changes\na.rs\n```\n```remark note a.rs\n\n```", 5, "says nothing");
        has("## A\n[x](../secret)\n```changes\na.rs\n```", 2, "leads nowhere");
        assert!(wrong(&"x".repeat(MAX_TEXT + 1))[0].1.contains("KB"));
    }

    #[test]
    fn notes_to_the_writer_are_not_shown() {
        let g = Guide::parse("<!-- version abc -->\n<!-- in no block: a.rs -->\n# T\n\nIt is so.\n\n## B\n```changes\na.rs\n```\n").unwrap();
        assert_eq!((&*g.title, &*g.intro), ("T", "It is so."));
    }

    #[test]
    fn of_a_link_to_a_place_its_words_are_left() {
        assert_eq!(without_links("See [this](guide:12) and [that one](guide:3 \"x\"), not [Zed](https://zed.dev)."), "See this and that one, not [Zed](https://zed.dev).");
    }

    #[test]
    fn links_are_found_where_they_are() {
        let all = |t: &str| destinations(t).into_iter().map(|r| t[r].to_string()).collect::<Vec<_>>();
        assert_eq!(all("[a](x.rs) [b](<y z.rs:1>) ![c](p.png)"), ["x.rs", "y z.rs:1", "p.png"]);
        assert_eq!(all("[a](x(1).rs:2 'title')"), ["x(1).rs:2"]);
        assert_eq!(all("`[a](x)` ``[b](`y`)`` [c](z)"), ["z"]);
        assert_eq!(all("[a]: x.rs:1-2"), ["x.rs:1-2"]);
        assert_eq!(all("a](b \\](c) `open [d](e)"), ["e"]);
    }
}
