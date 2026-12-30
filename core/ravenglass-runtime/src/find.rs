//! Looking through all files: for words, and for where a name is defined.
//!
//! There is no index: nothing has to be made before the first question, or
//! kept up while an agent writes. The files are read once and kept (`texts`),
//! and all processors parse those that may have the answer.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::{Arc, OnceLock};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use memchr::memmem;
use parking_lot::Mutex;
use ravenglass_app::{Change, Defined, Found, Hit, Listing, Sought, Source, Where};
use ravenglass_names::{self as names, Definition, Kind, Lang, Use};
use ravenglass_text::search::{Line, Words};

use crate::git::{Elsewhere, Git};
use crate::list::{LINK, MODULE};
use crate::texts::{Kept, Text};

/// Places that are shown at most, and of one file.
const MOST: usize = 200;
const MOST_IN_FILE: usize = 40;
const MOST_USES: usize = 500;

/// Files are read by so many threads at once: with more, they wait for each
/// other in the system, and it takes longer.
const READERS: usize = 4;

/// A file to look through.
#[derive(Clone, Copy)]
struct File<'a> {
    path: &'a Arc<str>,
    change: Option<&'a Change>,
    /// What it was before the change.
    old: bool,
}

/// A file that has the name, for all that is asked about it.
struct Having<'a> {
    file: File<'a>,
    text: Text,
    lang: Option<Lang>,
    /// Where the name is defined in it, once somebody wanted to know.
    defined: OnceLock<Vec<(Hit, Definition)>>,
}

/// Does `work` for the numbers up to `count` on so many threads, `step` of
/// them at a time, till `is_over`; what came of it is in their order.
pub(crate) fn across<T: Send>(count: usize, threads: usize, step: usize, is_over: impl Fn() -> bool + Sync, work: impl Fn(Range<usize>, &mut Vec<(usize, T)>) + Sync) -> Vec<T> {
    let next = AtomicUsize::new(0);
    let all = Mutex::new(Vec::new());
    let look = || {
        let mut mine = Vec::new();
        while !is_over() {
            let first = next.fetch_add(step, Ordering::Relaxed);
            if first >= count {
                break;
            }
            work(first..count.min(first + step), &mut mine);
        }
        all.lock().append(&mut mine);
    };
    std::thread::scope(|s| {
        for _ in 1..threads.min(count.div_ceil(step)) {
            s.spawn(|| {
                unsafe { libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_USER_INITIATED, 0) };
                look();
            });
        }
        look();
    });
    let mut all = all.into_inner();
    all.sort_by_key(|x| x.0);
    all.into_iter().map(|x| x.1).collect()
}

pub(crate) fn processors() -> usize {
    std::thread::available_parallelism().map_or(4, usize::from)
}

impl Git {
    /// Somebody asks something new: nobody waits for what was asked before.
    pub fn newer(&self, round: u64) {
        self.newest.fetch_max(round, Ordering::Relaxed);
    }

    fn is_old_news(&self, round: u64) -> bool {
        self.newest.load(Ordering::Relaxed) > round
    }

    /// The changed files come first: they are what is being read.
    fn files<'a>(files: &'a Listing, changed: bool) -> Vec<File<'a>> {
        let known: HashSet<&str> = files.changes.iter().map(|c| &*c.path).collect();
        let first = files.changes.iter().map(|c| File { path: &c.path, change: Some(c), old: c.new.is_none() });
        let rest = files.tree.paths().filter(|p| !changed && !known.contains(&***p)).map(|path| File { path, change: None, old: false });
        first.chain(rest).collect()
    }

    /// The text of a file that is worth looking through, and what is to be
    /// kept of it if it isn't what was `before`.
    fn text(&self, file: &File, before: Option<Kept>, elsewhere: &Elsewhere) -> (Option<Text>, Option<Kept>) {
        let object = |id: &str| Kept::of_object(before.clone(), id, || self.blobs.read(self, id).ok());
        let Some(c) = file.change else {
            return match elsewhere.id(file.path) {
                Some(id) => object(&id),
                None => Kept::of_disk(before, &self.root.join(&**file.path)),
            };
        };
        let Some(blob) = if file.old { &c.old } else { &c.new }.as_ref().filter(|b| b.mode != LINK && b.mode != MODULE) else { return (None, None) };
        match &blob.source {
            Source::Object(id) => object(id),
            Source::File { .. } => Kept::of_disk(before, &self.root.join(&**file.path)),
        }
    }

    /// Does `work` for the text of every file, till there is `enough` of what
    /// comes of it. `None`: somebody asks for something else now.
    fn through<'a, T: Send>(&self, round: u64, files: &[File<'a>], enough: usize, work: impl Fn(&File<'a>, &Text) -> Vec<T> + Sync) -> Option<Vec<T>> {
        self.texts.asked();
        let elsewhere = self.elsewhere.read().clone();
        let count = AtomicUsize::new(0);
        // Files are taken in their order, so once there is enough, what is
        // left can only come after it.
        let is_over = || count.load(Ordering::Relaxed) >= enough || self.is_old_news(round);
        let found = across(files.len(), READERS, 16, is_over, |some, out| {
            let mut new = Vec::new();
            for (i, before) in some.clone().zip(self.texts.kept(files[some].iter().map(|f| f.path))) {
                let (text, kept) = self.text(&files[i], before, &elsewhere);
                new.extend(kept.map(|k| (files[i].path.clone(), k)));
                let found = text.map(|t| work(&files[i], &t)).unwrap_or_default();
                if !found.is_empty() {
                    count.fetch_add(found.len(), Ordering::Relaxed);
                    out.push((i, found));
                }
            }
            self.texts.keep(new);
        });
        (!self.is_old_news(round)).then(|| found.into_iter().flatten().collect())
    }

    /// The reader is about to ask, maybe of what is open.
    pub fn warm(&self, files: &Listing, open: Option<&Where>) {
        std::thread::scope(|s| {
            if let Some(at) = open {
                s.spawn(|| self.texts.syntax(language_of(at), &at.doc, at.old));
            }
            if !self.texts.is_fresh() {
                self.read_all(files);
            }
        });
    }

    /// It begins at the end, where a question that comes meanwhile isn't yet.
    fn read_all(&self, files: &Listing) {
        let mut all = Git::files(files, false);
        all.reverse();
        self.through(u64::MAX, &all, usize::MAX, |_, _| Vec::<()>::new());
    }

    /// Gives back the memory for the texts.
    pub fn forget(&self) {
        self.texts.clear();
    }

    pub fn find(&self, round: u64, files: &Listing, query: &str, changed: bool) -> Found {
        let all = Git::files(files, changed);
        let look = |words: &Words| {
            let is_cut = AtomicBool::new(false);
            let hits = self.through(round, &all, MOST + 1, |file, text| lines(file, text, words, MOST_IN_FILE, &is_cut));
            found(hits.unwrap_or_default(), MOST, is_cut.into_inner())
        };
        let there = Words::of(query).map(|w| look(&w)).unwrap_or_default();
        if there.hits.is_empty()
            && !self.is_old_news(round)
            && let Some(words) = Words::loose(query)
        {
            return look(&words);
        }
        there
    }

    /// Where a name is written, whatever it is there.
    pub fn used(&self, files: &Listing, name: &str) -> Found {
        let (words, is_cut) = (Words::name(name), AtomicBool::new(false));
        let hits = self.through(u64::MAX, &Git::files(files, false), MOST_USES + 1, |file, text| lines(file, text, &words, MOST_USES, &is_cut));
        found(hits.unwrap_or_default(), MOST_USES, is_cut.into_inner())
    }

    /// All definitions of `total`, or of `Order.total`, with nothing known of
    /// who asks: those in the files that changed are first.
    pub fn named(&self, files: &Listing, name: &str) -> Found {
        let last = name.rsplit(['.', ':', '#']).next().unwrap_or(name);
        let owner = crate::ask::owner(name);
        let all = self.through(u64::MAX, &Git::files(files, false), MOST + 1, |file, text| {
            if last.is_empty() || memmem::find(text, last.as_bytes()).is_none() {
                return vec![];
            }
            let h = Having { file: *file, text: text.clone(), lang: language(file.path, text), defined: OnceLock::new() };
            h.places(last).into_iter().filter(|(_, d)| owner.is_none_or(|o| d.within.as_deref() == Some(o))).map(|p| p.0).collect()
        });
        found(all.unwrap_or_default(), MOST, false)
    }

    pub fn define(&self, round: u64, files: &Listing, at: &Where, unit: u32, uses: bool) -> Defined {
        let side = if at.old { &at.doc.old } else { &at.doc.new };
        let text = side.text.as_str();
        let Some(line) = side.text.lines().get(at.line as usize) else { return Defined::default() };
        let place = line.start as usize + bytes_of(&text[line.start as usize..line.end as usize], unit);
        let lang = language_of(at);
        let of_place = |start: usize, end: usize| place_in(&at.path, at.old, text, start, end);

        // `docs/a.md`, `./order`, `order.h`
        if !uses
            && let Some(path) = path_at(text, place).and_then(|p| find_path(files, &at.path, p))
        {
            let hit = Hit { path: path.clone(), text: path.clone(), ..Hit::default() };
            return Defined { name: path.to_string(), sought: Sought::Definitions, found: Found { hits: vec![hit], more: false }, sure: 1 };
        }
        // The files are read while this one is parsed.
        let known = std::thread::scope(|s| {
            if self.texts.is_empty() {
                s.spawn(|| self.read_all(files));
            }
            names::look(lang, text, &self.texts.syntax(lang, &at.doc, at.old), place)
        });
        let Some(u) = known else { return Defined::default() };
        // All that is asked below is about files that have the name, or the
        // name of what it is of: they are read once.
        let (name, of) = (memmem::Finder::new(&u.name), u.of.as_ref().map(memmem::Finder::new));
        let having = |was: bool| -> Option<Vec<Having>> {
            // From old code to old code: what it calls may be gone by now.
            let mut all = Git::files(files, false);
            if was {
                all.iter_mut().for_each(|f| f.old = f.change.is_some_and(|c| c.old.is_some()));
            }
            self.through(round, &all, usize::MAX, |file, text| {
                let has = name.find(text).is_some() || of.as_ref().is_some_and(|o| o.find(text).is_some());
                if has { vec![Having { file: *file, text: text.clone(), lang: language(file.path, text), defined: OnceLock::new() }] } else { vec![] }
            })
        };
        let used = |sought, having: &[Having]| {
            // A name of a function isn't seen outside of it.
            let found = match u.local.as_ref().and_then(|d| d.scope.clone()) {
                Some(scope) => {
                    let lines = Words::name(&u.name).find(text.as_bytes(), usize::MAX);
                    let first = side.text.lines().partition_point(|l| (l.end as usize) < scope.start) as u32;
                    let last = side.text.lines().partition_point(|l| (l.start as usize) < scope.end) as u32;
                    Found { hits: lines.into_iter().filter(|l| (first..last).contains(&l.line)).map(|l| hit(&at.path, at.old, l)).collect(), more: false }
                }
                // `Rc::new`, not every `new`.
                None => {
                    let name = u.of.as_ref().filter(|_| sought == Sought::NotDefined).and_then(|of| text[..u.at.end].rfind(of.as_str()).map(|i| &text[i..u.at.end])).unwrap_or(&u.name);
                    let (words, is_cut) = (Words::name(name), AtomicBool::new(false));
                    let hits = across(having.len(), processors(), 4, || self.is_old_news(round), |some, out| {
                        out.extend(some.map(|i| (i, lines(&having[i].file, &having[i].text, &words, MOST_USES, &is_cut))));
                    });
                    found(hits.into_iter().flatten().collect(), MOST_USES, is_cut.into_inner())
                }
            };
            let sure = found.hits.len() as u32;
            Defined { name: u.name.clone(), sought, found, sure }
        };
        if uses || u.is_definition {
            let having = if u.local.is_some() { Some(vec![]) } else { having(false) };
            return having.map(|h| used(Sought::Uses, &h)).unwrap_or_default();
        }
        if let Some(d) = &u.local {
            return Defined { name: u.name.clone(), sought: Sought::Definitions, found: Found { hits: vec![of_place(d.start, d.end)], more: false }, sure: 1 };
        }
        // Files that name whose it is; then all of them; then those in other
        // languages: what is written in one may be made for another.
        let Some(there) = having(at.old) else { return Defined::default() };
        for reach in [Reach::Named, Reach::Family, Reach::Others] {
            let (hits, sure, is_known) = self.defined(round, files, &there, &u, at, reach);
            if self.is_old_news(round) {
                return Defined::default();
            }
            if reach == Reach::Named && !is_known {
                // `Rc::new`: there are many `new`, but none is of `Rc`.
                if self.is_foreign(round, &there, &u) {
                    break;
                }
                continue;
            }
            if hits.is_empty() {
                continue;
            }
            let more = hits.len() > MOST;
            return Defined { name: u.name.clone(), sought: Sought::Definitions, found: Found { hits: hits.into_iter().take(MOST).collect(), more }, sure };
        }
        let there = if at.old { having(false).unwrap_or_default() } else { there };
        used(Sought::NotDefined, &there)
    }

    /// Definitions of a name, the likeliest first, how many of them are as
    /// good as the first, and whether that one is of what was named.
    fn defined(&self, round: u64, files: &Listing, there: &[Having], u: &Use, at: &Where, reach: Reach) -> (Vec<Hit>, u32, bool) {
        let owners = u.owners();
        if reach == Reach::Named && owners.is_empty() {
            return (vec![], 0, false);
        }
        let names_owner = |path: &str, text: &[u8]| owners.iter().any(|o| memmem::find(text, o.as_bytes()).is_some() || path.split(['/', '.']).any(|p| p.eq_ignore_ascii_case(o)));
        let is_own = |l: Lang| (l.family() == u.lang.family()) == (reach != Reach::Others);
        let asked: Vec<&Having> = there.iter().filter(|h| h.file.path != &at.path && h.file.change.is_none_or(|c| at.old || c.new.is_some()) && h.lang.is_some_and(is_own)).collect();
        let elsewhere = across(asked.len(), processors(), 1, || self.is_old_news(round), |some, out| {
            for i in some {
                let h = asked[i];
                if reach != Reach::Named || names_owner(h.file.path, &h.text) {
                    out.push((i, h.definitions(&u.name)));
                }
            }
        });
        let elsewhere = elsewhere.into_iter().flatten().cloned();
        let text = if at.old { at.doc.old.text.as_str() } else { at.doc.new.text.as_str() };
        let own = u.here.iter().filter(|_| reach != Reach::Others).map(|d| (place_in(&at.path, at.old, text, d.start, d.end), d.clone()));
        let mut found: Vec<(Hit, Definition)> = own.chain(elsewhere).collect();
        // `mod place;` only says that there is a file.
        let is_file = found.iter().all(|(_, d)| d.kind == Kind::Module && !d.has_body);
        if reach == Reach::Family && is_file
            && let Some(path) = module(files, u, &at.path)
        {
            return (vec![Hit { path: path.clone(), text: path, ..Hit::default() }], 1, true);
        }
        let ranks = names::rank(u, &at.path, &found.iter().map(|(h, d)| (&*h.path, d)).collect::<Vec<_>>());
        let best = ranks.iter().max().copied().unwrap_or(0);
        let sure = ranks.iter().filter(|r| **r > best - names::CLEAR).count() as u32;
        let is_known = found.iter().zip(&ranks).any(|((h, d), r)| *r == best && u.is_of(&h.path, d));
        let mut order: Vec<usize> = (0..found.len()).collect();
        // Among equals the changed files are first already.
        order.sort_by_key(|i| std::cmp::Reverse(ranks[*i]));
        (order.into_iter().map(|i| std::mem::take(&mut found[i].0)).collect(), sure, is_known)
    }

    /// What the name is asked of is a type, and not one of these files.
    fn is_foreign(&self, round: u64, there: &[Having], u: &Use) -> bool {
        let Some(of) = u.of.as_ref().filter(|of| of.starts_with(char::is_uppercase) && of.contains(char::is_lowercase)) else { return false };
        let is_there = AtomicBool::new(false);
        across(there.len(), processors(), 1, || is_there.load(Ordering::Relaxed) || self.is_old_news(round), |some, _: &mut Vec<(usize, ())>| {
            for h in some.map(|i| &there[i]) {
                // A case may be called so too.
                if h.places(of).iter().any(|(_, d)| matches!(d.kind, Kind::Type | Kind::Module)) {
                    is_there.store(true, Ordering::Relaxed);
                }
            }
        });
        !is_there.into_inner()
    }
}

impl Having<'_> {
    fn definitions(&self, name: &str) -> &[(Hit, Definition)] {
        self.defined.get_or_init(|| self.places(name))
    }

    fn places(&self, name: &str) -> Vec<(Hit, Definition)> {
        let Some(lang) = self.lang.filter(|l| names::may_define(*l, &self.text, name)) else { return vec![] };
        let text = String::from_utf8_lossy(&self.text);
        let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
        names::definitions(lang, text, name).into_iter().map(|d| (place_in(self.file.path, self.file.old, text, d.start, d.end), d)).collect()
    }
}

/// The first `most` lines of a file that have the words.
fn lines(file: &File, text: &[u8], words: &Words, most: usize, is_cut: &AtomicBool) -> Vec<Hit> {
    let mut lines = words.find(text, most + 1);
    if lines.len() > most {
        lines.pop();
        is_cut.store(true, Ordering::Relaxed);
    }
    lines.into_iter().map(|l| hit(file.path, file.old, l)).collect()
}

fn found(mut hits: Vec<Hit>, most: usize, is_cut: bool) -> Found {
    let more = hits.len() > most || is_cut;
    hits.truncate(most);
    Found { hits, more }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Reach {
    /// Files where the type before the dot is named too.
    Named,
    Family,
    Others,
}

fn language_of(at: &Where) -> Lang {
    let side = if at.old { &at.doc.old } else { &at.doc.new };
    Lang::of(&at.path, side.text.line(0)).unwrap_or(Lang::Other)
}

fn language(path: &str, text: &[u8]) -> Option<Lang> {
    let first = &text[..memchr::memchr(b'\n', text).unwrap_or(text.len()).min(200)];
    Lang::of(path, &String::from_utf8_lossy(first))
}

fn hit(path: &Arc<str>, old: bool, l: Line) -> Hit {
    Hit { path: path.clone(), old, line: l.line, start: l.start, len: l.len, text: l.text.into(), marks: l.marks }
}

/// A place of a text by its bytes.
fn place_in(path: &Arc<str>, old: bool, text: &str, start: usize, end: usize) -> Hit {
    let begin = text[..start].rfind('\n').map_or(0, |i| i + 1);
    let stop = text[start..].find('\n').map_or(text.len(), |i| start + i);
    let line = memchr::memchr_iter(b'\n', &text.as_bytes()[..begin]).count() as u32;
    let units = |s: &str| s.encode_utf16().count() as u32;
    let whole = &text[begin..stop];
    let blank = whole.len() - whole.trim_start().len();
    let shown: String = whole.trim().chars().take(240).collect();
    let mark = (units(&whole[blank.min(start - begin)..start - begin]), units(&text[start..end]));
    let marks = if mark.0 + mark.1 <= units(&shown) { vec![mark] } else { vec![] };
    Hit { path: path.clone(), old, line, start: units(&whole[..start - begin]), len: mark.1, text: shown.replace('\t', " ").into(), marks }
}

/// Bytes before a UTF-16 unit of a line.
fn bytes_of(line: &str, unit: u32) -> usize {
    let mut units = 0;
    line.char_indices().find(|(_, c)| { units += c.len_utf16() as u32; units > unit }).map_or(line.len(), |(i, _)| i)
}

/// What looks like the path of a file around a place.
fn path_at(text: &str, at: usize) -> Option<&str> {
    let is_in = |b: &u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'/' | b'@' | b'+') || *b >= 0x80;
    let bytes = text.as_bytes();
    let start = at - bytes[..at].iter().rev().take_while(|b| is_in(b)).count();
    let end = at + bytes[at..].iter().take_while(|b| is_in(b)).count();
    let path = text.get(start..end)?;
    // The dot after a sentence, not the one of `../..`.
    let path = if path.ends_with("/..") || path.ends_with("/.") { path } else { path.trim_end_matches('.') };
    // In quotes or brackets, or with folders: `a.b` in code is no file.
    let around = (start.checked_sub(1).map(|i| bytes[i]), bytes.get(end));
    let is_quoted = matches!(around, (Some(b'"' | b'\'' | b'`' | b'<' | b'('), Some(b'"' | b'\'' | b'`' | b'>' | b')' | b'#')));
    let is_name = path.starts_with('.') || path.chars().any(char::is_alphanumeric);
    let is_path = is_name && path.len() > 2 && (path.contains('/') || path.contains('.')) && (is_quoted || path.contains('/'));
    is_path.then_some(path)
}

/// The file a written path means, seen from the file `here`.
fn find_path(files: &Listing, here: &str, path: &str) -> Option<Arc<str>> {
    let folder = here.rfind('/').map_or("", |i| &here[..i]);
    let mut parts: Vec<&str> = if path.starts_with('.') { folder.split('/').filter(|p| !p.is_empty()).collect() } else { vec![] };
    for p in path.trim_start_matches(['@', '/']).split('/') {
        match p {
            "." | "" => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    let wanted = parts.join("/");
    // The repository's own folder: only a file that stands for it.
    if parts.is_empty() {
        let own = ["index.", "mod.", "__init__."];
        return files.tree.paths().find(|p| !p.contains('/') && ***p != *here && own.iter().any(|s| p.starts_with(s))).cloned();
    }
    let is = |p: &str, whole: bool| {
        let Some(rest) = (if whole { p.strip_prefix(&*wanted) } else { p.rfind(&*wanted).filter(|i| *i > 0 && p.as_bytes()[i - 1] == b'/').map(|i| &p[i + wanted.len()..]) }) else { return false };
        // Without its ending, or a folder that has a file for itself.
        rest.is_empty() || (rest.starts_with('.') && !rest.contains('/')) || ["/index.", "/mod.", "/__init__."].iter().any(|s| rest.strip_prefix(s).is_some_and(|r| !r.contains('/')))
    };
    let beside = |p: &str| p.split('/').zip(here.split('/')).take_while(|(a, b)| a == b).count();
    let exact = files.tree.paths().find(|p| ***p == *wanted).or_else(|| files.tree.paths().find(|p| is(p, true)));
    let near = || files.tree.paths().filter(|p| is(p, false)).max_by_key(|p| (beside(p), std::cmp::Reverse(p.len())));
    exact.or_else(near).filter(|p| ***p != *here).cloned()
}

/// The file that is the module a name means.
fn module(files: &Listing, u: &Use, here: &str) -> Option<Arc<str>> {
    let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
    let mut best: HashMap<bool, (usize, Arc<str>)> = HashMap::new();
    for path in files.tree.paths().filter(|p| ***p != *here) {
        let mut parts = path.rsplit('/');
        let (name, folder) = (parts.next()?, parts.next().unwrap_or(""));
        let stem = name.split('.').next().unwrap_or(name);
        let stem = if matches!(stem, "index" | "mod" | "__init__") { folder } else { stem };
        let is_named = same(stem, &u.name);
        // What a file gives without a name is called as anybody likes.
        let is_brought = !u.is_member && u.from.iter().any(|f| same(f, stem)) && u.from.contains(&u.name);
        if !(is_named || is_brought) || Lang::of(path, "").is_none_or(|l| l.family() != u.lang.family()) {
            continue;
        }
        let beside = path.split('/').zip(here.split('/')).take_while(|(a, b)| a == b).count() + path.split(['/', '.']).filter(|p| u.from.iter().any(|f| same(f, p))).count();
        if best.get(&is_named).is_none_or(|b| b.0 < beside) {
            best.insert(is_named, (beside, path.clone()));
        }
    }
    best.remove(&true).or_else(|| best.remove(&false)).map(|b| b.1)
}
