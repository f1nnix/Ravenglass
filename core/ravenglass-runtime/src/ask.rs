//! What is answered to commands from outside: what changed, where something
//! is, a guide that is checked and shown.
//!
//! All of it is worked out on the thread of whoever asks. The core only hears
//! what comes of it, as an event like those of the reader, and nothing here
//! can do what only the reader may: write to anybody, mark something as read.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use ravenglass_app::{Checked, Event, Hit, Listing, Numbers, OpenError, Phase, Point, Range, Seated, Sought, Status, ViewModel, Wanted, Where};
use ravenglass_guide::{Address, Changed, Guide, Lines, Report, Role, Trouble, check};
use ravenglass_names::{self as names, Lang};
use ravenglass_text::{Doc, Hunk, Kind, blocks, content_hash};
use serde_json::{Map, Value, json};

use crate::find::{across, processors};
use crate::git::Git;
use crate::{Msg, Runtime};

/// The protocol: the first thing in each question and answer.
pub const VERSION: u64 = 1;

/// A folder that was just opened is being compared.
const PATIENCE: Duration = Duration::from_secs(30);
/// How long the sums are waited for.
const COUNTING: Duration = Duration::from_secs(2);
/// Lines around a change in its text.
const AROUND: u32 = 3;
/// States of the code that are remembered, to say what has changed since.
const STATES: usize = 8;

type State = (String, BTreeMap<Arc<str>, u64>);

/// What is kept from one question to the next.
#[derive(Default)]
pub(crate) struct Outside {
    pub git: Mutex<Option<Arc<Git>>>,
    states: Mutex<Vec<State>>,
}

/// Why something isn't done. The code is for programs, the words for people.
struct No {
    code: &'static str,
    say: String,
    more: Map<String, Value>,
}

type Answer = Result<Value, No>;

fn no(code: &'static str, say: impl Into<String>) -> No {
    No { code, say: say.into(), more: Map::new() }
}

/// The review, with the list as it is this moment.
struct Asked {
    view: ViewModel,
    range: Range,
    listing: Arc<Listing>,
    git: Arc<Git>,
}

/// An answer that says why there is none.
pub fn refusal(code: &str, say: &str) -> Value {
    json!({ "v": VERSION, "ok": false, "code": code, "say": say })
}

impl Runtime {
    /// `selected`: what the reader has selected, as an address. `typing`: the
    /// keys they press go into some text.
    pub fn ask(&self, request: &Value, selected: Option<&str>, typing: bool) -> Value {
        let word = |k: &str| request[k].as_str().filter(|s| !s.is_empty());
        let need = |k: &'static str| word(k).ok_or_else(|| no("usage", format!("`{k}` is missing")));
        let answer = match word("do").unwrap_or_default() {
            "status" => self.status(selected),
            "open" => self.open(word("from"), word("to"), selected),
            "changes" => self.changes(word("at"), request["text"] == true),
            "show" => need("at").and_then(|at| self.go(at)),
            "find" => need("words").and_then(|w| self.find(w, request["changed"] == true)),
            "define" => need("at").and_then(|at| self.define(at, false)),
            "uses" => need("at").and_then(|at| self.define(at, true)),
            "guide check" => need("text").and_then(|t| self.guide(t, word("version"), None)),
            "guide set" => need("text").and_then(|t| self.guide(t, word("version"), Some(typing))),
            "guide get" => self.guide_now(),
            "guide clear" => self.guide_away(),
            other => Err(no("usage", format!("There is no command `{other}`."))),
        };
        // Texts were read for it: it is to be seen when they aren't needed.
        self.settle();
        match answer {
            Ok(mut a) => {
                (a["v"], a["ok"]) = (VERSION.into(), true.into());
                a
            }
            Err(n) => {
                let mut a = refusal(n.code, &n.say);
                n.more.into_iter().for_each(|(k, v)| a[k] = v);
                a
            }
        }
    }

    /// Waits till the core has heard all that was sent.
    fn settle(&self) {
        let (done, wait) = mpsc::channel();
        let _ = self.inbox.send(Msg::Task(Box::new(move |_| _ = done.send(()))));
        let _ = wait.recv_timeout(PATIENCE);
    }

    /// Waits for the list, if the folder was only just opened.
    fn ready(&self) -> Result<Asked, No> {
        self.settle();
        let start = Instant::now();
        loop {
            let view = self.view();
            match (&view.phase, &view.error) {
                (Phase::Empty, _) => return Err(no("not-ready", "No folder is open there.")),
                (Phase::Failed(why), _) => return Err(no("not-ready", format!("`{}` can't be read: {}.", view.path, failed(why)))),
                (_, Some(why)) => return Err(no("range", format!("This can't be compared: {why:?}."))),
                _ => {}
            }
            if let (Some(listing), Some(range), Some(git)) = (view.listing.clone(), view.range.clone(), self.outside.git.lock().clone()) {
                return Ok(Asked { view, range, listing, git });
            }
            if start.elapsed() > PATIENCE {
                return Err(no("not-ready", "Ravenglass is still comparing the files. Ask again in a moment."));
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// As it is now: whoever asks may have written a file a moment ago, and
    /// the watcher waits till they are done.
    fn fresh(&self) -> Result<Asked, No> {
        let mut a = self.ready()?;
        let now = a.git.list(&a.range).map_err(|e| no("range", format!("This can't be compared: {e:?}.")))?;
        if now.changes != a.listing.changes || now.tree.files != a.listing.tree.files {
            self.send(Event::Refresh);
        }
        a.listing = Arc::new(now);
        Ok(a)
    }

    // ----- the review -------------------------------------------------------------

    fn status(&self, selected: Option<&str>) -> Answer {
        let mut v = self.ready()?.view;
        // The files are counted right after the list is there. If that takes
        // long, what is known by then has to do.
        let start = Instant::now();
        while !v.is_counted && start.elapsed() < COUNTING {
            std::thread::sleep(Duration::from_millis(5));
            v = self.view();
        }
        let mut out = json!({
            "folder": v.repo.as_ref().map(|r| r.root.clone()),
            "branch": v.repo.as_ref().and_then(|r| r.branch.clone()),
            "range": v.range.as_ref().map(|r| json!({ "from": written(&r.from), "to": written(&r.to), "main": v.main })),
            "files": v.changed,
            "read": v.read,
            "added": v.added,
            "removed": v.removed,
        });
        if let Some(r) = &v.request {
            out["request"] = json!({ "link": r.link(), "number": r.number, "title": r.title, "author": r.author, "target": r.target });
        }
        if let Some(g) = &v.guided {
            let blocks = (0..).zip(v.blocks.iter()).filter(|(_, s)| s.files > 0).map(|(i, s)| json!({ "number": number(i, g.rest()), "title": title(&g.guide, i), "files": s.files, "lines": s.added + s.removed, "left": s.left, "changed": s.is_other && i < g.rest() }));
            out["guide"] = json!({ "title": g.guide.title, "blocks": blocks.collect::<Vec<_>>() });
        }
        if let Some(o) = &v.open {
            let line = v.top.or(o.current.and_then(|c| Some(o.doc.as_ref()?.hunks.get(c as usize)?.new.start)));
            out["at"] = Address { lines: line.map(|l| Lines { old: false, from: l, to: l + 1 }), ..Address::file(&o.path) }.to_string().into();
            if let Some(h) = o.doc.as_ref().zip(o.current).and_then(|(d, c)| d.hunks.get(c as usize)) {
                out["change"] = address(&o.path, h).to_string().into();
            }
        } else if v.guiding || v.talk.is_some() {
            out["at"] = if v.guiding { "the page of the guide" } else { "the discussion" }.into();
        }
        if let Some(s) = selected {
            out["selected"] = s.into();
        }
        Ok(out)
    }

    fn open(&self, from: Option<&str>, to: Option<&str>, selected: Option<&str>) -> Answer {
        let a = self.ready()?;
        if from.is_some() || to.is_some() {
            let point = |name: Option<&str>, or: &Point| name.map_or(Ok(or.clone()), |n| point(&a.git, n));
            // Only the end is named: what that branch or commit brings.
            let range = Range::new(point(from, &Point::Fork)?, point(to, &Point::Now)?);
            if a.view.phase == Phase::Proposal || range != a.range {
                self.is_free()?;
                self.send(Event::SetRange(range.clone()));
                self.settle();
                let start = Instant::now();
                loop {
                    let v = self.view();
                    if let Some(why) = v.refused.or(v.error) {
                        return Err(no("range", format!("This can't be compared: {why:?}.")));
                    }
                    if v.range.as_ref() == Some(&range) && v.listing.as_ref().is_some_and(|l| !Arc::ptr_eq(l, &a.listing)) {
                        break;
                    }
                    if start.elapsed() > PATIENCE {
                        return Err(no("not-ready", "Ravenglass is still comparing the files. Ask again in a moment."));
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
        }
        self.status(selected)
    }

    fn changes(&self, only: Option<&str>, text: bool) -> Answer {
        let a = self.fresh()?;
        let only = only.map(|at| a.seat(&HashMap::new(), &address_of(at)?, false).map_err(|say| no("nowhere", say))).transpose()?;
        let docs = a.docs();
        let version = self.state(&a.range, &docs);
        let is_asked = |p: &str| only.as_ref().is_none_or(|o| if o.folder { p.strip_prefix(&*o.path).is_some_and(|r| r.starts_with('/')) } else { p == o.path });
        let files: Vec<Value> = a.listing.changes.iter().zip(&docs).filter(|(c, _)| is_asked(&c.path)).map(|(c, d)| {
            let doc = &d.doc;
            let mut f = json!({ "path": &*c.path, "status": status(c.status), "added": doc.facts.added, "removed": doc.facts.removed });
            if let Some(old) = &c.old_path {
                f["old_path"] = old.to_string().into();
            }
            if let Some(kind) = kind(doc) {
                f["kind"] = kind.into();
            }
            f["changes"] = (0..doc.hunks.len()).map(|i| change(&c.path, doc, i, text)).collect();
            f
        }).collect();
        Ok(json!({ "version": version, "folder": a.listing.repo.root, "range": { "from": written(&a.range.from), "to": written(&a.range.to), "main": a.listing.main }, "files": files }))
    }

    /// A name for the code as it is now.
    fn state(&self, range: &Range, docs: &[Changed]) -> String {
        let files: BTreeMap<Arc<str>, u64> = docs.iter().map(|d| (d.path.clone(), d.doc.facts.hash)).collect();
        let all = files.iter().fold(format!("{range:?}"), |s, (p, h)| s + "\n" + p + " " + &h.to_string());
        let name = format!("{:012x}", content_hash(Some(all.as_bytes())) & 0xFFFF_FFFF_FFFF);
        let mut states = self.outside.states.lock();
        states.retain(|s| s.0 != name);
        states.insert(0, (name.clone(), files));
        states.truncate(STATES);
        name
    }

    /// Refuses if the code isn't what it was when it had this name.
    fn is_still(&self, version: &str, range: &Range, docs: &[Changed]) -> Result<(), No> {
        let was = self.outside.states.lock().iter().find(|s| s.0 == version).map(|s| s.1.clone());
        let now = self.state(range, docs);
        if now == version {
            return Ok(());
        }
        let Some(was) = was else { return Err(no("stale", format!("`{version}` isn't the code as it is now, `{now}`. Ask for `changes` again."))) };
        let is: BTreeMap<Arc<str>, u64> = docs.iter().map(|d| (d.path.clone(), d.doc.facts.hash)).collect();
        let files: Vec<&str> = was.keys().chain(is.keys().filter(|k| !was.contains_key(*k))).filter(|k| was.get(*k) != is.get(*k)).map(|k| &**k).collect();
        let mut n = no("stale", format!("The code has changed since `{version}`: {}. It is `{now}` now.", some(&files)));
        n.more.insert("files".into(), json!(files));
        n.more.insert("version".into(), now.into());
        Err(n)
    }

    // ----- places --------------------------------------------------------------------

    /// To go elsewhere closes the box of a comment, and what is typed next
    /// would be taken for keys.
    fn is_free(&self) -> Result<(), No> {
        if self.view().is_writing { Err(no("writing", "The reader has a comment open in Ravenglass, so nothing was shown. Ask again when it is sent or closed.")) } else { Ok(()) }
    }

    fn go(&self, at: &str) -> Answer {
        let a = self.ready()?;
        self.is_free()?;
        let to = address_of(at)?;
        // A file may have come since the list was made.
        let a = if a.listing.tree.find(&to.path).is_none() && a.listing.tree.folder(&to.path).is_none() { self.fresh()? } else { a };
        let seat = a.seat(&HashMap::new(), &to, false).map_err(|say| no("nowhere", say))?;
        self.settle();
        let start = Instant::now();
        while self.view().listing.is_none_or(|l| l.tree.find(&seat.path).is_none() && l.tree.folder(&seat.path).is_none()) && start.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(5));
        }
        self.send(Event::GoTo { path: seat.path.clone(), folder: seat.folder, lines: seat.lines });
        Ok(json!({ "at": seat.to_string() }))
    }

    fn find(&self, words: &str, changed: bool) -> Answer {
        let a = self.ready()?;
        let found = a.git.find(u64::MAX, &a.listing, words, changed);
        Ok(json!({ "hits": hits(&found.hits), "more": found.more }))
    }

    /// Where a name is defined, or used: one at a place, or one by itself.
    fn define(&self, at: &str, uses: bool) -> Answer {
        let a = self.ready()?;
        let place = address_of(at).ok().filter(|p| a.listing.tree.find(&p.path).is_some());
        let Some(place) = place else {
            let name = at.trim().trim_start_matches('#');
            if name.contains(['/', ' ']) {
                return Err(no("nowhere", a.no_file(name)));
            }
            let found = if uses { a.git.used(&a.listing, last(name)) } else { a.git.named(&a.listing, name) };
            return Ok(json!({ "name": name, "found": if found.hits.is_empty() { "nothing" } else if uses { "uses" } else { "definitions" }, "hits": hits(&found.hits), "more": found.more }));
        };
        let Some(name) = place.name.clone() else { return Err(no("usage", format!("Which name? `{place}#name`."))) };
        let doc = a.git.load(&Wanted { path: place.path.as_str().into(), change: a.change(&place.path).cloned(), before: None }).doc;
        let old = place.lines.is_some_and(|l| l.old) || doc.new.text.is_empty();
        let text = if old { &doc.old.text } else { &doc.new.text };
        // On the line that is named, or where it is defined.
        let (line, unit) = match place.lines {
            Some(l) => {
                let on = (l.from..l.to.min(text.len() as u32)).find_map(|i| Some((i, word_in(text.line(i as usize), last(&name))?)));
                let (i, at) = on.ok_or_else(|| no("nowhere", format!("There is no `{}` in `{}:{l}`.", last(&name), place.path)))?;
                (i, text.line(i as usize)[..at].encode_utf16().count() as u32)
            }
            None => {
                let start = defined(&place.path, text.as_str(), &name).map_err(|say| no("nowhere", say))?;
                let line = text.lines().partition_point(|l| (l.end as usize) < start);
                (line as u32, text.as_str()[text.lines()[line].start as usize..start].encode_utf16().count() as u32)
            }
        };
        let old_path = a.change(&place.path).and_then(|c| c.old_path.clone());
        let d = a.git.define(u64::MAX, &a.listing, &Where { path: place.path.as_str().into(), old_path, old, line, doc }, unit, uses);
        let found = match d.sought {
            _ if d.found.hits.is_empty() => "nothing",
            Sought::Definitions => "definitions",
            _ => "uses",
        };
        Ok(json!({ "name": d.name, "found": found, "sure": d.sure, "hits": hits(&d.found.hits), "more": d.found.more }))
    }

    // ----- the guide -------------------------------------------------------------------

    fn guide(&self, text: &str, version: Option<&str>, set: Option<bool>) -> Answer {
        let guide = Guide::parse(text).map_err(|all| wrong(&all))?;
        let a = self.fresh()?;
        let docs = a.docs();
        if let Some(v) = version {
            self.is_still(v, &a.range, &docs)?;
        }
        let (seats, report) = a.check(&guide, &docs);
        if !report.errors.is_empty() {
            return Err(wrong(&report.errors));
        }
        let answer = said(&guide, &report);
        if let Some(typing) = set {
            let by_path = by_path(&docs);
            let seats: Vec<Address> = seats.into_iter().flatten().collect();
            let mut lines = BTreeMap::new();
            for s in seats.iter().filter(|s| s.lines.is_some()) {
                if !lines.contains_key(&s.path) {
                    lines.insert(s.path.clone(), a.doc(&by_path, &s.path).map(|d| Numbers::of(&d)).unwrap_or_default());
                }
            }
            let checked = Checked { text: text.into(), seats: seats.iter().map(Seated::from).collect(), lines, parts: report.parts, ..Checked::default() };
            self.send(Event::SetGuide { guide: Box::new(checked), quiet: typing });
        }
        Ok(answer)
    }

    /// The guide with its addresses as they are now, and what isn't in it.
    fn guide_now(&self) -> Answer {
        let a = self.fresh()?;
        let Some(g) = a.view.guided.clone() else { return Err(no("no-guide", "This review has no guide.")) };
        let docs = a.docs();
        let by_path = by_path(&docs);
        let text = g.text_now(|p| a.doc(&by_path, p).ok());
        let mut out = json!({ "text": text, "version": self.state(&a.range, &docs) });
        let changed: Vec<Value> = (0..g.rest()).zip(a.view.blocks.iter()).filter(|(_, s)| s.is_other).map(|(i, _)| json!({ "number": i + 1, "title": title(&g.guide, i) })).collect();
        out["changed"] = changed.into();
        match Guide::parse(&text) {
            Ok(guide) => {
                let (_, report) = a.check(&guide, &docs);
                out["left"] = report.left.iter().map(ToString::to_string).collect::<Vec<_>>().into();
                out["errors"] = troubles(&report.errors);
            }
            // Lines it was about are gone.
            Err(errors) => out["errors"] = troubles(&errors),
        }
        Ok(out)
    }

    fn guide_away(&self) -> Answer {
        if self.ready()?.view.guided.is_none() {
            return Err(no("no-guide", "This review has no guide."));
        }
        self.send(Event::ClearGuide);
        Ok(json!({}))
    }
}

impl Asked {
    fn change(&self, path: &str) -> Option<&ravenglass_app::Change> {
        let node = self.listing.tree.find(path)?;
        self.listing.changes.get(self.listing.tree.nodes[node as usize].change? as usize)
    }

    /// The texts of all that changed, in the order of the list.
    fn docs(&self) -> Vec<Changed> {
        let all = &self.listing.changes;
        across(all.len(), processors(), 4, || false, |some, out| {
            out.extend(some.map(|i| (i, Changed { path: all[i].path.clone(), doc: Arc::new(self.git.bare(&all[i])) })));
        })
    }

    /// One text; `known`: those that were read already.
    fn doc(&self, known: &HashMap<&str, Arc<Doc>>, path: &str) -> Result<Arc<Doc>, String> {
        if let Some(d) = known.get(path) {
            return Ok(d.clone());
        }
        let doc = match self.change(path) {
            Some(c) => self.git.bare(c),
            None => Doc::bare(None, Some(&self.git.read_as_it_is(path).map_err(|e| format!("`{path}` can't be read: {}.", e.0))?)),
        };
        Ok(Arc::new(doc))
    }

    /// Where an address is; with a name, all lines of what is called so if
    /// `whole`, or the line with the name.
    fn seat(&self, known: &HashMap<&str, Arc<Doc>>, a: &Address, whole: bool) -> Result<Address, String> {
        let is_file = !a.folder && self.listing.tree.find(&a.path).is_some();
        if !is_file {
            return match self.listing.tree.folder(&a.path) {
                Some(_) if a.lines.is_none() && a.name.is_none() => Ok(Address { folder: true, ..Address::file(&a.path) }),
                _ => Err(self.no_file(&a.path)),
            };
        }
        if a.lines.is_none() && a.name.is_none() {
            return Ok(a.clone());
        }
        let doc = self.doc(known, &a.path)?;
        if doc.kind != Kind::Text {
            return Err(format!("`{}` has no lines: it isn't text, or there is too much of it.", a.path));
        }
        let is_gone = doc.new.text.is_empty() && !doc.old.text.is_empty();
        if let Some(l) = a.lines {
            let text = if l.old { &doc.old.text } else { &doc.new.text };
            let len = text.len() as u32;
            return match l.from < len {
                true => Ok(Address { lines: Some(Lines { to: l.to.min(len), ..l }), name: None, ..a.clone() }),
                false if is_gone && !l.old => Err(format!("`{0}` isn't there any more. Lines of its old text are named so: `{0}:old:{l}`.", a.path)),
                false if l.old && len == 0 => Err(format!("`{}` has no old text.", a.path)),
                false => Err(format!("There is no `{a}`: {} has {len} lines.", if l.old { "its old text" } else { "the file" })),
            };
        }
        let text = if is_gone { &doc.old.text } else { &doc.new.text };
        let start = defined(&a.path, text.as_str(), a.name.as_deref().unwrap_or_default())?;
        let line = text.lines().partition_point(|l| (l.end as usize) < start) as u32;
        let lines = if whole { blocks::whole(text, line) } else { line..line + 1 };
        Ok(Address { lines: Some(Lines { old: is_gone, from: lines.start, to: lines.end }), name: None, ..a.clone() })
    }

    fn no_file(&self, path: &str) -> String {
        let is = |p: &&Arc<str>| p.strip_suffix(path).is_some_and(|r| r.ends_with('/'));
        let name = path.rsplit('/').next().unwrap_or(path);
        let like: Vec<String> = self.listing.tree.paths().filter(is).take(3).map(ToString::to_string).collect();
        let like = if like.is_empty() { self.listing.tree.paths().filter(|p| p.rsplit('/').next() == Some(name)).take(3).map(ToString::to_string).collect() } else { like };
        if like.is_empty() { format!("There is no `{path}`.") } else { format!("There is no `{path}`. Is it {}?", like.iter().map(|p| format!("`{p}`")).collect::<Vec<_>>().join(" or ")) }
    }

    fn check(&self, guide: &Guide, docs: &[Changed]) -> (Vec<Result<Address, String>>, Report) {
        let known = by_path(docs);
        // The same file may be named a hundred times.
        let mut read: HashMap<&str, Arc<Doc>> = known;
        for p in &guide.places {
            let path = &*p.address.path;
            if (p.address.lines.is_some() || p.address.name.is_some()) && !read.contains_key(path) && self.listing.tree.find(path).is_some() && let Ok(d) = self.doc(&read, path) {
                read.insert(path, d);
            }
        }
        let seats: Vec<_> = guide.places.iter().map(|p| self.seat(&read, &p.address, matches!(p.role, Role::Changes(_)))).collect();
        let report = check(guide, &seats, docs);
        (seats, report)
    }
}

fn by_path(docs: &[Changed]) -> HashMap<&str, Arc<Doc>> {
    docs.iter().map(|d| (&*d.path, d.doc.clone())).collect()
}

// ----- names -----------------------------------------------------------------------

fn last(name: &str) -> &str {
    name.rsplit(['.', ':', '#']).next().unwrap_or(name)
}

/// The type or the module in `Order.total`.
pub(crate) fn owner(name: &str) -> Option<&str> {
    let rest = name.strip_suffix(last(name))?.trim_end_matches(['.', ':', '#']);
    Some(last(rest)).filter(|o| !o.is_empty())
}

/// Where in the text the one definition of this name begins.
fn defined(path: &str, text: &str, name: &str) -> Result<usize, String> {
    let lang = Lang::of(path, text.lines().next().unwrap_or_default()).ok_or_else(|| format!("Names in `{path}` aren't known: it is in no language Ravenglass reads."))?;
    let mut all = names::definitions(lang, text, last(name));
    all.retain(|d| owner(name).is_none_or(|o| d.within.as_deref() == Some(o)));
    if all.iter().any(|d| d.has_body) {
        all.retain(|d| d.has_body);
    }
    let line = |at: usize| memchr::memchr_iter(b'\n', &text.as_bytes()[..at]).count() + 1;
    match &all[..] {
        [one] => Ok(one.start),
        [] => Err(format!("`{name}` isn't defined in `{path}`.")),
        many => Err(format!("`{name}` is defined {} times in `{path}`: lines {}. Name the lines.", many.len(), many.iter().take(12).map(|d| line(d.start).to_string()).collect::<Vec<_>>().join(", "))),
    }
}

/// Where a whole word is in a line, in bytes.
fn word_in(line: &str, word: &str) -> Option<usize> {
    let is_in = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    line.match_indices(word).map(|(i, _)| i).find(|i| !line[..*i].ends_with(is_in) && !line[i + word.len()..].starts_with(is_in))
}

// ----- how it is written ---------------------------------------------------------------

fn address_of(text: &str) -> Result<Address, No> {
    Address::parse(text).ok_or_else(|| no("usage", format!("`{text}` isn't an address. They are `src/a.rs`, `src/orders/`, `src/a.rs:12-40`, `src/a.rs:old:12-40`, `src/a.rs#name`.")))
}

/// The lines of a change; of the old text, if nothing took their place.
fn address(path: &str, h: &Hunk) -> Address {
    if h.new.is_empty() { Address::lines(path, true, h.old.start, h.old.end) } else { Address::lines(path, false, h.new.start, h.new.end) }
}

fn change(path: &str, doc: &Doc, i: usize, text: bool) -> Value {
    let h = &doc.hunks[i];
    let mut out = json!({ "at": address(path, h).to_string(), "added": h.new.len(), "removed": h.old.len() });
    if !h.new.is_empty() && !h.old.is_empty() {
        out["old"] = Address::lines(path, true, h.old.start, h.old.end).to_string().into();
    }
    let (side, line) = if h.new.is_empty() { (&doc.old.text, h.old.start) } else { (&doc.new.text, h.new.start) };
    if let Some(s) = side.scope(line as usize) {
        out["in"] = side.line(s).trim().chars().take(120).collect::<String>().into();
    }
    if text {
        let new = &doc.new.text;
        let after = i.checked_sub(1).map_or(0, |p| doc.hunks[p].new.end);
        let before = doc.hunks.get(i + 1).map_or(new.len() as u32, |n| n.new.start);
        let mut said = String::new();
        let mut add = |sign: char, line: &str| { said.push(sign); said.push_str(line); said.push('\n') };
        (h.new.start.saturating_sub(AROUND).max(after)..h.new.start).for_each(|l| add(' ', new.line(l as usize)));
        h.old.clone().for_each(|l| add('-', doc.old.text.line(l as usize)));
        h.new.clone().for_each(|l| add('+', new.line(l as usize)));
        (h.new.end..(h.new.end + AROUND).min(before)).for_each(|l| add(' ', new.line(l as usize)));
        out["text"] = said.into();
    }
    out
}

fn hits(all: &[Hit]) -> Vec<Value> {
    // A file that is a definition has no line.
    let at = |h: &Hit| if h.len == 0 && h.line == 0 && h.text == h.path { Address::file(&h.path) } else { Address::lines(&h.path, h.old, h.line, h.line + 1) };
    all.iter().map(|h| json!({ "at": at(h).to_string(), "text": &*h.text })).collect()
}

fn number(block: u32, rest: u32) -> Value {
    if block < rest { (block + 1).into() } else { Value::Null }
}

fn title(guide: &Guide, block: u32) -> &str {
    guide.title_of(block).unwrap_or("Not in the guide")
}

fn troubles(all: &[Trouble]) -> Value {
    all.iter().map(|t| if t.line > 0 { json!({ "line": t.line, "say": t.say }) } else { json!({ "say": t.say }) }).collect()
}

fn wrong(all: &[Trouble]) -> No {
    let mut n = no("guide", format!("The guide has {}.", if all.len() == 1 { "an error".into() } else { format!("{} errors", all.len()) }));
    n.more.insert("errors".into(), troubles(all));
    n
}

fn said(guide: &Guide, r: &Report) -> Value {
    let rest = guide.blocks.len() as u32;
    let blocks: Vec<Value> = (0..).zip(&r.blocks).filter(|(i, s)| *i < rest || s.files > 0).map(|(i, s)| json!({ "number": number(i, rest), "title": title(guide, i), "files": s.files, "added": s.added, "removed": s.removed })).collect();
    json!({ "blocks": blocks, "remarks": guide.remarks.len(), "warnings": troubles(&r.warnings), "left": r.left.iter().map(ToString::to_string).collect::<Vec<_>>() })
}

fn some(files: &[&str]) -> String {
    let more = files.len().saturating_sub(8);
    files.iter().take(8).map(|f| format!("`{f}`")).collect::<Vec<_>>().join(", ") + &if more > 0 { format!(" and {more} more") } else { String::new() }
}

fn status(s: Status) -> &'static str {
    match s {
        Status::Added => "added",
        Status::Deleted => "deleted",
        Status::Renamed => "renamed",
        _ => "changed",
    }
}

fn kind(d: &Doc) -> Option<&'static str> {
    match d.kind {
        Kind::Text => None,
        Kind::Binary { .. } => Some("binary"),
        Kind::Large { .. } => Some("large"),
        Kind::Submodule { .. } => Some("submodule"),
        _ => Some("missing"),
    }
}

fn failed(why: &OpenError) -> &str {
    match why {
        OpenError::NoFolder => "there is no such folder",
        OpenError::NotARepository => "it is no git repository",
        OpenError::NoGit => "git isn't installed",
        OpenError::Failed(why) => why,
    }
}

/// A point of a comparison, as it is typed.
fn point(git: &Git, name: &str) -> Result<Point, No> {
    match name {
        "fork" => return Ok(Point::Fork),
        "HEAD" | "head" => return Ok(Point::Head),
        "now" => return Ok(Point::Now),
        _ => {}
    }
    let full = git.ask(&["rev-parse", "--symbolic-full-name", "--verify", "--quiet", "--end-of-options", name]).unwrap_or_default();
    let full = full.lines().find(|l| l.starts_with("refs/heads/") || l.starts_with("refs/remotes/"));
    match full {
        Some(f) => Ok(Point::Branch(f.into())),
        None if git.id(name).is_some() => Ok(Point::Rev(name.into())),
        None => Err(no("range", format!("There is no branch, tag or commit `{name}` here."))),
    }
}

fn written(p: &Point) -> String {
    match p {
        Point::Fork => "fork".into(),
        Point::Head => "HEAD".into(),
        Point::Now => "now".into(),
        Point::Before(c) => format!("{c}^"),
        Point::Commit(c) | Point::Rev(c) => c.clone(),
        Point::Branch(b) => b.trim_start_matches("refs/heads/").trim_start_matches("refs/remotes/").into(),
    }
}
