//! Finding lines by a few words, straight in the bytes of a file.

use memchr::{memchr_iter, memchr2_iter, memmem, memrchr};

/// A line that has what is looked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// From 0.
    pub line: u32,
    /// The first thing found, in UTF-16 units of the whole line.
    pub start: u32,
    pub len: u32,
    /// The line without the space around it, or the part of a long one.
    pub text: String,
    /// What was found in `text`: where it begins, and how long it is.
    pub marks: Vec<(u32, u32)>,
}

/// What a line has to have.
#[derive(Clone, Debug)]
pub struct Words {
    /// The first one is looked for, the others only in its line.
    words: Vec<Word>,
}

#[derive(Clone, Debug)]
struct Word {
    /// In small letters, unless `exact`.
    text: String,
    how: How,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum How {
    AnyCase,
    Exact,
    /// Not a part of a longer name.
    Whole,
    /// `openfolder` is `open_folder` too.
    Loose,
}

/// Characters of a line that are shown.
const SHOWN: usize = 240;

impl Words {
    /// All words of a query, in any order. A capital letter means itself.
    /// `None`: that is too little to look for.
    pub fn of(query: &str) -> Option<Words> {
        let is_long = |w: &str| w.len() > 1;
        if !query.split_whitespace().any(is_long) {
            return None;
        }
        let mut words: Vec<Word> = query.split_whitespace().map(|w| Word { text: w.into(), how: if w.chars().any(char::is_uppercase) { How::Exact } else { How::AnyCase } }).collect();
        words.sort_by_key(|w| std::cmp::Reverse(w.text.len()));
        Some(Words { words })
    }

    /// The same letters in the same order, whatever joins them: for when
    /// nothing has the words themselves.
    pub fn loose(query: &str) -> Option<Words> {
        let text: String = query.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
        (text.len() > 3 && text.is_ascii()).then(|| Words { words: vec![Word { text, how: How::Loose }] })
    }

    /// A name, wherever it is written.
    pub fn name(name: &str) -> Words {
        Words { words: vec![Word { text: name.into(), how: How::Whole }] }
    }

    /// The first `most` lines that have all of it.
    pub fn find(&self, bytes: &[u8], most: usize) -> Vec<Line> {
        let mut out = Vec::new();
        let Some((first, others)) = self.words.split_first() else { return out };
        let (mut line, mut counted) = (0, 0);
        first.each(bytes, &mut |at, len| {
            let start = memrchr(b'\n', &bytes[..at]).map_or(0, |i| i + 1);
            let end = memchr::memchr(b'\n', &bytes[at..]).map_or(bytes.len(), |i| at + i);
            let whole = &bytes[start..end];
            let mut marks = vec![(at - start, len)];
            for w in others {
                let mut found = None;
                w.each(whole, &mut |at, len| {
                    found = Some((at, len));
                    None
                });
                match found {
                    Some(m) => marks.push(m),
                    None => return Some(end),
                }
            }
            // The same word again further on.
            first.each(&whole[at - start + len..], &mut |more, len| {
                marks.push((at - start + marks[0].1 + more, len));
                (marks.len() < 12).then_some(more + len)
            });
            line += memchr_iter(b'\n', &bytes[counted..start]).count() as u32;
            counted = start;
            out.push(shown(line, whole, marks, start == 0 && bytes.starts_with(b"\xEF\xBB\xBF")));
            (out.len() < most).then_some(end)
        });
        out
    }
}

impl Word {
    /// Tells of every place, with its length in bytes. The answer is where
    /// to go on from; `None`: that was enough.
    fn each(&self, bytes: &[u8], tell: &mut dyn FnMut(usize, usize) -> Option<usize>) {
        let word = self.text.as_bytes();
        let mut from = 0;
        let mut said = |at: usize, len: usize| {
            if at < from {
                return true;
            }
            match tell(at, len) {
                Some(next) => {
                    from = next;
                    true
                }
                None => false,
            }
        };
        match self.how {
            How::Exact => {
                for at in memmem::find_iter(bytes, word) {
                    if !said(at, word.len()) {
                        return;
                    }
                }
            }
            How::Whole => {
                let is_letter = |b: Option<&u8>| b.is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b >= 0x80);
                let (begins, ends) = (is_letter(word.first()), is_letter(word.last()));
                for at in memmem::find_iter(bytes, word) {
                    let is_part = begins && is_letter(at.checked_sub(1).and_then(|i| bytes.get(i))) || ends && is_letter(bytes.get(at + word.len()));
                    if !is_part && !said(at, word.len()) {
                        return;
                    }
                }
            }
            How::AnyCase if word.is_ascii() => {
                let rare = rarest(word);
                let (a, b) = (word[rare], word[rare].to_ascii_uppercase());
                for i in memchr2_iter(a, b, bytes) {
                    let Some(at) = i.checked_sub(rare) else { continue };
                    if bytes.get(at..at + word.len()).is_some_and(|x| x.eq_ignore_ascii_case(word)) && !said(at, word.len()) {
                        return;
                    }
                }
            }
            // Letters that aren't of English: as they are, like a name, and all capital.
            How::AnyCase => {
                let mut first = self.text.chars();
                let name: String = first.next().into_iter().flat_map(char::to_uppercase).chain(first).collect();
                let mut found: Vec<(usize, usize)> = [self.text.clone(), name, self.text.to_uppercase()].iter().flat_map(|w| memmem::find_iter(bytes, w.as_bytes()).map(|at| (at, w.len())).collect::<Vec<_>>()).collect();
                found.sort_unstable();
                found.dedup();
                for (at, len) in found {
                    if !said(at, len) {
                        return;
                    }
                }
            }
            How::Loose => {
                for at in memchr2_iter(word[0], word[0].to_ascii_uppercase(), bytes) {
                    let mut i = at;
                    let is_there = word.iter().all(|w| {
                        while i > at && matches!(bytes.get(i), Some(b'_' | b'-' | b' ' | b'.' | b'/')) {
                            i += 1;
                        }
                        let fits = bytes.get(i).is_some_and(|b| b.eq_ignore_ascii_case(w));
                        i += 1;
                        fits
                    });
                    if is_there && !said(at, i - at) {
                        return;
                    }
                }
            }
        }
    }
}

/// The letter that is seen the least in code: the fewer places to look at.
fn rarest(word: &[u8]) -> usize {
    const COMMON: &[u8] = b" etaroisnlcudpmfhgbyv_wk.,()0123xqjz";
    let weight = |b: &u8| COMMON.iter().position(|c| c == b).unwrap_or(COMMON.len());
    (0..word.len()).max_by_key(|i| weight(&word[*i])).unwrap_or(0)
}

/// `marks`: bytes of the line, the first one is what was looked for.
fn shown(line: u32, whole: &[u8], mut marks: Vec<(usize, usize)>, has_mark: bool) -> Line {
    marks.sort_unstable();
    let units = |b: &[u8]| String::from_utf8_lossy(b).encode_utf16().count() as u32;
    let (first, len) = marks[0];
    let begin = if has_mark { 3 } else { 0 };
    let start = units(&whole[begin.min(first)..first]);
    let len = units(&whole[first..first + len]);

    let blank = whole.iter().skip(begin).take_while(|b| b.is_ascii_whitespace()).count() + begin;
    // Of a long line only what is around the first place.
    let is_inside = |i: usize| whole.get(i).is_some_and(|b| b & 0xC0 == 0x80);
    let mut from = if first > blank + SHOWN / 2 { first - SHOWN / 4 } else { blank.min(first) };
    while is_inside(from) {
        from += 1;
    }
    let mut to = whole.len().min(from + SHOWN);
    while is_inside(to) {
        to -= 1;
    }
    let part = &whole[from..to.max(from)];
    let text = String::from_utf8_lossy(part).trim_end().replace('\t', " ");
    let most = text.encode_utf16().count() as u32;
    let marks = marks.into_iter().filter(|(a, n)| *a >= from && a + n <= to).map(|(a, n)| (units(&whole[from..a]), units(&whole[a..a + n]))).filter(|(a, n)| a + n <= most).collect();
    Line { line, start, len, text, marks }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(w: &Words, text: &str) -> Vec<(u32, u32, u32)> {
        w.find(text.as_bytes(), 99).iter().map(|l| (l.line, l.start, l.len)).collect()
    }

    #[test]
    fn all_words_in_any_order() {
        let text = "fn open_folder(path) {\n    let Folder = open(path)\n\n}\nopen\n";
        assert_eq!(found(&Words::of("folder open").unwrap(), text), [(0, 3, 4), (1, 8, 6)]);
        assert_eq!(found(&Words::of("Folder").unwrap(), text), [(1, 8, 6)]);
        assert_eq!(found(&Words::of("OPEN").unwrap(), text), []);
        assert!(Words::of("o").is_none() && Words::of("  ").is_none());
    }

    #[test]
    fn a_line_is_shown_without_its_indent_and_what_was_found_is_marked() {
        let l = &Words::of("rest").unwrap().find("\n\t\tlet rest = rest + rest_of;  \n".as_bytes(), 9)[0];
        assert_eq!((l.line, l.start, l.text.as_str()), (1, 6, "let rest = rest + rest_of;"));
        assert_eq!(l.marks, [(4, 4), (11, 4), (18, 4)]);
        let long = format!("{}needle{}", "ж".repeat(4000), "x".repeat(4000));
        let l = &Words::of("needle").unwrap().find(long.as_bytes(), 9)[0];
        assert_eq!(l.start, 4000);
        assert!(l.text.len() <= SHOWN && l.marks.len() == 1);
        let (at, n) = l.marks[0];
        assert_eq!(String::from_utf16_lossy(&l.text.encode_utf16().collect::<Vec<_>>()[at as usize..(at + n) as usize]), "needle");
    }

    #[test]
    fn letters_of_any_language() {
        let text = "// Скидка для всех\nlet x = \"скидка\"\nСКИДКА";
        assert_eq!(found(&Words::of("скидка").unwrap(), text), [(0, 3, 6), (1, 9, 6), (2, 0, 6)]);
        assert_eq!(found(&Words::of("let").unwrap(), "\u{feff}let x"), [(0, 0, 3)]);
    }

    #[test]
    fn whole_names_and_loose_ones() {
        let text = "pay(payment)\nrepay()\nx.pay\n$pay\n";
        assert_eq!(found(&Words::name("pay"), text), [(0, 0, 3), (2, 2, 3), (3, 1, 3)]);
        let text = "open_folder\nopenFolder\nopen the folder\nopen-folder\n";
        assert_eq!(found(&Words::loose("OpenFolder").unwrap(), text), [(0, 0, 11), (1, 0, 10), (3, 0, 11)]);
        assert_eq!(found(&Words::loose("open folder").unwrap(), "openFolder"), [(0, 0, 10)]);
        assert!(Words::loose("abc").is_none());
    }

    #[test]
    fn enough_is_enough() {
        let text = "one\n".repeat(50);
        assert_eq!(Words::of("one").unwrap().find(text.as_bytes(), 7).len(), 7);
        // Once for a line, however often it is there.
        assert_eq!(Words::of("on").unwrap().find(b"on on on on on on on on on on on on on on on\n", 7).len(), 1);
    }
}
