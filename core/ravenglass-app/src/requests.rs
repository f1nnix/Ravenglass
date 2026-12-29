//! Merge requests of GitLab: what is asked, what the answers mean, and which
//! of the folders here is a copy of a project.
//!
//! The core knows an account by its address and its user's name. The token
//! is the shell's: it adds it to a question on its way out.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::fuzzy;
use crate::acts::Approval;
use crate::ops::{Point, Range, Spot, Version, WebAnswer};
use crate::talk::About;
use crate::threads::{Note, Thread};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    /// `https://gitlab.example.com`, with a path if GitLab isn't at the top.
    pub address: String,
    pub user: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    pub address: String,
    /// `group/project`: where it is to be merged.
    pub project: String,
    pub number: u64,
    pub title: String,
    pub author: String,
    pub target: String,
    /// The branch it is of, if that is in the same project.
    pub source: Option<String>,
    /// Where it began, known once it was asked for by itself.
    #[serde(default)]
    pub base: Option<String>,
    /// Neither merged nor closed.
    pub is_open: bool,
    pub is_draft: bool,
    /// When it last changed, seconds since 1970.
    pub time: i64,
}

impl Request {
    pub fn link(&self) -> String {
        format!("{}/{}/-/merge_requests/{}", self.address, self.project, self.number)
    }

    /// What to read of it. A merged one is a part of its target, so it has
    /// parted with it nowhere: its own beginning is taken.
    pub fn range(&self, target: String) -> Range {
        let from = match &self.base {
            Some(base) if !self.is_open => Point::Rev(base.clone()),
            _ => Point::Branch(target),
        };
        Range::new(from, Point::Now)
    }

    fn key(&self) -> (String, String, u64) {
        (self.address.clone(), self.project.to_lowercase(), self.number)
    }

    pub fn is(&self, other: &Request) -> bool {
        self.key() == other.key()
    }

    /// What is kept of it is kept under this, whatever folder it is read in.
    pub fn name(&self) -> String {
        let (address, project, number) = self.key();
        format!("{address}/{project}!{number}")
    }

    /// All of it is compared, not a part that the user chose.
    pub fn is_whole(&self, range: &Range) -> bool {
        let from_its_beginning = match &range.from {
            Point::Branch(_) => true,
            Point::Rev(rev) => self.base.as_ref() == Some(rev),
            _ => false,
        };
        from_its_beginning && range.to == Point::Now
    }
}

/// Why a request is in the list; the first of these come first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Why {
    /// The user is asked to review it.
    Review,
    /// It is to be merged into the project that is open.
    Here,
    /// It is by the user, or given to them.
    Mine,
}

// ----- questions -------------------------------------------------------------------

const NEWEST: &str = "state=opened&order_by=updated_at&per_page=100";

/// What concerns the user in every project.
pub fn lists(account: &Account) -> Vec<(Why, String)> {
    // `reviews_for_me` is younger than the parameter that says the same.
    let mine = |scope: &str| (Why::Mine, format!("merge_requests?scope={scope}&{NEWEST}"));
    vec![(Why::Review, format!("merge_requests?scope=all&reviewer_username={}&{NEWEST}", escaped(&account.user))), mine("assigned_to_me"), mine("created_by_me")]
}

pub fn of_project(project: &str) -> String {
    format!("projects/{}/merge_requests?{NEWEST}", escaped(project))
}

pub fn one(project: &str, number: u64) -> String {
    format!("projects/{}/merge_requests/{number}", escaped(project))
}

/// What it was at each push.
pub fn versions(project: &str, number: u64) -> String {
    format!("{}/versions?per_page=100", one(project, number))
}

/// Where a comment goes.
pub fn discussions(project: &str, number: u64) -> String {
    format!("{}/discussions", one(project, number))
}

/// The most there are in a page of an answer.
pub const PAGE: usize = 100;

/// What is written there.
pub fn threads(project: &str, number: u64, page: u32) -> String {
    format!("{}?per_page={PAGE}&page={page}", discussions(project, number))
}

/// Where an answer in a thread goes.
pub fn replies(project: &str, number: u64, thread: &str) -> String {
    format!("{}/{}/notes", discussions(project, number), escaped(thread))
}

pub fn thread_at(project: &str, number: u64, thread: &str) -> String {
    format!("{}/{}", discussions(project, number), escaped(thread))
}

pub fn note_at(project: &str, number: u64, thread: &str, note: u64) -> String {
    format!("{}/{note}", replies(project, number, thread))
}

pub fn approvals(project: &str, number: u64) -> String {
    format!("{}/approvals", one(project, number))
}

pub fn approve(project: &str, number: u64) -> String {
    format!("{}/approve", one(project, number))
}

pub fn unapprove(project: &str, number: u64) -> String {
    format!("{}/unapprove", one(project, number))
}

pub fn reply(text: &str) -> String {
    serde_json::json!({ "body": text }).to_string()
}

/// A comment on a line, as GitLab wants it.
pub fn comment(text: &str, spot: &Spot) -> String {
    let mut position = serde_json::json!({
        "position_type": "text",
        "base_sha": spot.version.base,
        "start_sha": spot.version.start,
        "head_sha": spot.version.head,
        "old_path": spot.old_path,
        "new_path": spot.new_path,
    });
    for (name, line) in [("old_line", spot.old_line), ("new_line", spot.new_line)] {
        if let Some(line) = line {
            position[name] = line.into();
        }
    }
    serde_json::json!({ "body": text, "position": position }).to_string()
}

/// The project itself.
pub fn project(project: &str) -> String {
    format!("projects/{}", escaped(project))
}

fn escaped(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { out.push(b as char) } else { out.push_str(&format!("%{b:02X}")) }
    }
    out
}

// ----- answers ---------------------------------------------------------------------

#[derive(Deserialize)]
struct Wire {
    iid: u64,
    title: String,
    #[serde(default)]
    state: String,
    #[serde(default)]
    draft: bool,
    source_branch: String,
    target_branch: String,
    source_project_id: Option<u64>,
    target_project_id: Option<u64>,
    author: Option<Person>,
    references: Option<References>,
    #[serde(default)]
    web_url: String,
    #[serde(default)]
    updated_at: String,
    diff_refs: Option<Refs>,
}

#[derive(Deserialize)]
struct Person {
    name: String,
}

#[derive(Deserialize)]
struct References {
    full: String,
}

#[derive(Deserialize)]
struct Refs {
    base_sha: Option<String>,
}

fn read(w: Wire, address: &str) -> Option<Request> {
    let full = w.references.and_then(|r| r.full.rsplit_once('!').map(|p| p.0.to_string()));
    let project = full.or_else(|| Some(linked(&w.web_url)?.1))?;
    Some(Request {
        address: address.into(),
        project,
        number: w.iid,
        title: w.title,
        author: w.author.map(|a| a.name).unwrap_or_default(),
        target: w.target_branch,
        source: (w.source_project_id == w.target_project_id).then_some(w.source_branch),
        base: w.diff_refs.and_then(|r| r.base_sha),
        is_open: w.state == "opened" || w.state.is_empty(),
        is_draft: w.draft,
        time: time(&w.updated_at).unwrap_or(0),
    })
}

/// `None`: this isn't GitLab's answer.
pub fn read_list(body: &[u8], address: &str) -> Option<Vec<Request>> {
    let all: Vec<Wire> = serde_json::from_slice(body).ok()?;
    Some(all.into_iter().filter_map(|w| read(w, address)).collect())
}

pub fn read_one(body: &[u8], address: &str) -> Option<Request> {
    read(serde_json::from_slice(body).ok()?, address)
}

/// What its author wrote about it.
pub fn read_about(body: &[u8]) -> Option<About> {
    #[derive(Deserialize)]
    struct Wire {
        title: String,
        // It is `null` when nobody wrote any.
        description: Option<String>,
        author: Option<Author>,
        #[serde(default)]
        created_at: String,
        source_branch: String,
        target_branch: String,
    }
    let w: Wire = serde_json::from_slice(body).ok()?;
    let author = w.author.map(|a| a.name).unwrap_or_default();
    Some(About { title: w.title, author, time: time(&w.created_at), source: w.source_branch, target: w.target_branch, text: w.description.unwrap_or_default() })
}

/// They go to git, so they have to be commits.
fn commit(id: Option<String>) -> Option<String> {
    id.filter(|i| i.len() >= 40 && i.bytes().all(|b| b.is_ascii_hexdigit()))
}

#[derive(Deserialize)]
struct WireThread {
    id: String,
    notes: Vec<WireNote>,
}

#[derive(Deserialize)]
struct WireNote {
    id: u64,
    #[serde(default)]
    body: String,
    author: Option<Author>,
    #[serde(default)]
    created_at: String,
    /// GitLab wrote it itself: who pushed, what was renamed.
    #[serde(default)]
    system: bool,
    #[serde(default)]
    resolvable: bool,
    #[serde(default)]
    resolved: Option<bool>,
    position: Option<WirePosition>,
}

#[derive(Deserialize)]
struct Author {
    #[serde(default)]
    name: String,
    #[serde(default)]
    username: String,
}

#[derive(Deserialize)]
struct WirePosition {
    base_sha: Option<String>,
    start_sha: Option<String>,
    head_sha: Option<String>,
    old_path: Option<String>,
    new_path: Option<String>,
    #[serde(default)]
    position_type: String,
    old_line: Option<u32>,
    new_line: Option<u32>,
}

fn note(w: WireNote) -> Note {
    let (author, user) = w.author.map(|a| (a.name, a.username)).unwrap_or_default();
    Note { id: w.id, author, user, time: time(&w.created_at).unwrap_or(0), text: w.body }
}

/// `None`: GitLab wrote all of it itself.
fn thread(w: WireThread) -> Option<Thread> {
    let mut notes: Vec<WireNote> = w.notes.into_iter().filter(|n| !n.system).collect();
    let p = notes.iter_mut().find_map(|n| n.position.take());
    let file = p.as_ref().and_then(|p| p.new_path.clone().or(p.old_path.clone()));
    let can_resolve = notes.iter().any(|n| n.resolvable);
    let is_resolved = can_resolve && notes.iter().filter(|n| n.resolvable).all(|n| n.resolved == Some(true));
    (!notes.is_empty()).then(|| Thread { id: w.id, spot: p.and_then(spot), file, can_resolve, is_resolved, notes: notes.into_iter().map(note).collect() })
}

/// `None`: it is about a place in a picture.
fn spot(p: WirePosition) -> Option<Spot> {
    let (old_line, new_line) = match p.position_type.as_str() {
        "file" => (None, None),
        "text" if p.old_line.or(p.new_line).is_some() => (p.old_line.filter(|l| *l > 0), p.new_line.filter(|l| *l > 0)),
        _ => return None,
    };
    let (old, new) = (p.old_path.clone().or(p.new_path.clone())?, p.new_path.or(p.old_path)?);
    Some(Spot { version: Version { head: commit(p.head_sha)?, base: commit(p.base_sha)?, start: commit(p.start_sha)? }, old_path: old, new_path: new, old_line, new_line })
}

/// How many there are in the page, and those of them that people wrote.
/// `None`: this isn't GitLab's answer.
pub fn read_threads(body: &[u8]) -> Option<(usize, Vec<Thread>)> {
    let all: Vec<WireThread> = serde_json::from_slice(body).ok()?;
    Some((all.len(), all.into_iter().filter_map(thread).collect()))
}

pub fn read_thread(body: &[u8]) -> Option<Thread> {
    thread(serde_json::from_slice(body).ok()?)
}

pub fn read_note(body: &[u8]) -> Option<Note> {
    serde_json::from_slice(body).ok().map(note)
}

/// `me`: the name the user signs in with.
pub fn read_approval(body: &[u8], me: Option<&str>) -> Option<Approval> {
    #[derive(Deserialize)]
    struct Wire {
        user_has_approved: bool,
        #[serde(default)]
        user_can_approve: bool,
        #[serde(default)]
        approved_by: Vec<By>,
    }
    #[derive(Deserialize)]
    struct By {
        user: Author,
    }
    let w: Wire = serde_json::from_slice(body).ok()?;
    let others = w.approved_by.into_iter().map(|b| b.user).filter(|u| Some(&*u.username) != me).map(|u| u.name).collect();
    Some(Approval { is_mine: w.user_has_approved, can_approve: w.user_can_approve, others })
}

/// The newest first. `None`: this isn't GitLab's answer.
pub fn read_versions(body: &[u8]) -> Option<Vec<Version>> {
    #[derive(Deserialize)]
    struct Wire {
        id: u64,
        head_commit_sha: Option<String>,
        base_commit_sha: Option<String>,
        start_commit_sha: Option<String>,
    }
    let mut all: Vec<Wire> = serde_json::from_slice(body).ok()?;
    all.sort_by_key(|w| std::cmp::Reverse(w.id));
    Some(all.into_iter().filter_map(|w| Some(Version { head: commit(w.head_commit_sha)?, base: commit(w.base_commit_sha)?, start: commit(w.start_commit_sha)? })).collect())
}

/// Why GitLab said no: its name for that, if it has one, and its words.
pub fn read_refusal(answer: &WebAnswer) -> (String, String) {
    let body: serde_json::Value = serde_json::from_slice(&answer.body).unwrap_or_default();
    let error = body["error"].as_str().unwrap_or_default().to_string();
    let said = match &body["message"] {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Null => body["error_description"].as_str().unwrap_or(&error).to_string(),
        other => other.to_string(),
    };
    let said = if said.is_empty() { format!("HTTP {}", answer.status) } else { said.chars().take(300).collect() };
    (error, said)
}

/// The address of a project for ssh. It goes to git, so it has to be one.
pub fn read_ssh(body: &[u8], project: &str) -> Option<String> {
    #[derive(Deserialize)]
    struct Wire {
        ssh_url_to_repo: String,
    }
    let url = serde_json::from_slice::<Wire>(body).ok()?.ssh_url_to_repo;
    let place = url.strip_prefix("ssh://").or_else(|| Some(&url).filter(|u| !u.contains("://")).map(String::as_str))?;
    let host = place.split_once('@').map_or(place, |p| p.1);
    let is_plain = !place.starts_with('-') && !host.starts_with('-') && !url.contains(|c: char| c.is_whitespace() || c.is_control() || c == '=');
    (is_plain && parts(&url)?.1.to_lowercase().ends_with(&project.to_lowercase())).then_some(url)
}

/// Seconds since 1970 of `2018-09-07T11:16:17.520+02:00`.
fn time(s: &str) -> Option<i64> {
    let number = |from: usize, to: usize| s.get(from..to)?.parse::<i64>().ok();
    let (y, m, d) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
    let seconds = number(11, 13)? * 3600 + number(14, 16)? * 60 + number(17, 19)?;
    let zone = s.get(19..)?.trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    let away = match zone.split_at_checked(1) {
        Some((sign @ ("+" | "-"), z)) => (z.get(..2)?.parse::<i64>().ok()? * 3600 + z.get(z.len() - 2..)?.parse::<i64>().ok()? * 60) * if sign == "-" { -1 } else { 1 },
        _ => 0,
    };
    // Days of the civil calendar, the year beginning in March.
    let (y, m) = if m > 2 { (y, m - 3) } else { (y - 1, m + 9) };
    let days = 365 * y + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + (153 * m + 2) / 5 + d - 1 - 719_468;
    Some(days * 86400 + seconds - away)
}

// ----- names -----------------------------------------------------------------------

/// The page of a request: what is before the project, the project, the number.
fn linked(link: &str) -> Option<(String, String, u64)> {
    let (scheme, rest) = link.trim().split_once("://").filter(|s| matches!(s.0, "https" | "http"))?;
    let (place, tail) = rest.split_once("/-/merge_requests/").or_else(|| rest.split_once("/merge_requests/"))?;
    let (host, project) = place.split_once('/')?;
    let digits = tail.find(|c: char| !c.is_ascii_digit()).unwrap_or(tail.len());
    Some((format!("{scheme}://{host}"), project.to_string(), tail[..digits].parse().ok()?))
}

/// What the user typed or pasted, if it names one request: a link, or `!12`
/// of the project that is open.
pub fn named(typed: &str, accounts: &[Account], here: Option<&(String, String)>) -> Option<(String, String, u64)> {
    let typed = typed.trim();
    if let Some(n) = typed.strip_prefix('!') {
        let (address, project) = here?.clone();
        return Some((address, project, n.parse().ok()?));
    }
    let (site, path, n) = linked(typed)?;
    let whole = format!("{site}/{path}");
    let account = accounts.iter().find(|a| starts(&whole, &format!("{}/", a.address)))?;
    Some((account.address.clone(), whole[account.address.len() + 1..].to_string(), n))
}

fn starts(s: &str, with: &str) -> bool {
    s.get(..with.len()).is_some_and(|b| b.eq_ignore_ascii_case(with))
}

/// The host and the path of a repository's address, however it is written.
fn parts(url: &str) -> Option<(String, String)> {
    let (place, path) = match url.split_once("://") {
        Some((_, rest)) => rest.split_once('/')?,
        // git@host:group/project.git
        None => url.split_once(':').filter(|p| !p.0.contains('/'))?,
    };
    let host = place.rsplit_once('@').map_or(place, |p| p.1);
    let host = host.rsplit_once(':').filter(|p| p.1.bytes().all(|b| b.is_ascii_digit())).map_or(host, |p| p.0);
    let path = path.trim_matches('/');
    Some((host.to_lowercase(), path.strip_suffix(".git").unwrap_or(path).to_string()))
}

/// How sure it is that `url` is of the server at `address`: 2, the same
/// host; 1, one beside it, as `ssh.example.com` is to `gitlab.example.com`.
fn nearness(url: &str, address: &str) -> Option<(u8, String)> {
    let ((host, path), (site, top)) = (parts(url)?, parts(&format!("{address}/"))?);
    let beside = || {
        let (a, b) = (host.split_once('.')?.1, site.split_once('.')?.1);
        (a == b && a.contains('.')).then_some(1)
    };
    let sure = if host == site { 2 } else { beside()? };
    // Over ssh the path has nothing of where GitLab is on its site.
    let project = if top.is_empty() || !starts(&path, &format!("{top}/")) { path } else { path[top.len() + 1..].to_string() };
    Some((sure, project))
}

/// The account and the project a folder's remotes lead to.
pub fn project_of(remotes: &[Remote], accounts: &[Account]) -> Option<(String, String)> {
    let all = remotes.iter().flat_map(|r| accounts.iter().filter_map(move |a| nearness(&r.url, &a.address).map(|(sure, p)| (sure, r.name == "origin", a.address.clone(), p))));
    all.max_by_key(|x| (x.0, x.1)).map(|x| (x.2, x.3))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Remote {
    pub name: String,
    pub url: String,
}

/// The remote that is the request's project.
pub fn remote_for<'a>(remotes: &'a [Remote], request: &Request) -> Option<&'a Remote> {
    let sure = |r: &Remote| nearness(&r.url, &request.address).filter(|n| n.1.eq_ignore_ascii_case(&request.project)).map(|n| n.0);
    remotes.iter().filter_map(|r| Some((sure(r)?, r.name == "origin", r))).max_by_key(|x| (x.0, x.1)).map(|x| x.2)
}

// ----- the list --------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequestRow {
    pub request: Arc<Request>,
    pub why: Why,
}

/// What was found, each request once, for the first of its reasons.
#[derive(Clone, Debug, Default)]
pub struct Found(BTreeMap<(String, String, u64), RequestRow>);

impl Found {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn get(&self, address: &str, project: &str, number: u64) -> Option<&RequestRow> {
        self.0.get(&(address.to_string(), project.to_lowercase(), number))
    }

    pub fn add(&mut self, why: Why, requests: Vec<Request>) {
        for r in requests {
            let row = self.0.entry(r.key()).or_insert_with(|| RequestRow { request: Arc::new(r), why });
            row.why = row.why.min(why);
        }
    }

    pub fn rows(&self, before: &Found, query: &str) -> Vec<RequestRow> {
        let mut all: Vec<RequestRow> = self.0.values().chain(before.0.iter().filter(|(k, _)| !self.0.contains_key(*k)).map(|x| x.1)).cloned().collect();
        all.sort_by_key(|r| (r.why, -r.request.time));
        if query.trim().is_empty() {
            return all;
        }
        let keys: Vec<String> = all.iter().map(|r| format!("!{} {} {} {}", r.request.number, r.request.title, r.request.project, r.request.author)).collect();
        fuzzy::best(query.trim(), keys.iter().map(String::as_str).zip(all), 100)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(address: &str) -> Account {
        Account { address: address.into(), user: "ann".into() }
    }

    fn remote(name: &str, url: &str) -> Remote {
        Remote { name: name.into(), url: url.into() }
    }

    #[test]
    fn an_answer_is_read() {
        let body = br#"[{"iid":12,"title":"Gift cards","state":"opened","draft":true,"sha":"ab","source_branch":"cards","target_branch":"main","source_project_id":3,"target_project_id":3,
            "author":{"id":1,"name":"Ann Lee","username":"ann"},"references":{"short":"!12","full":"shop/web!12"},"web_url":"https://g.example.com/shop/web/-/merge_requests/12","updated_at":"2018-09-07T11:16:17.520Z","diff_refs":{"base_sha":"cd","head_sha":"ab"}},
            {"iid":7,"title":"From a fork","source_branch":"x","target_branch":"main","source_project_id":4,"target_project_id":3,"web_url":"https://g.example.com/shop/web/-/merge_requests/7","updated_at":"2018-09-07T13:16:17.520+02:00"}]"#;
        let r = read_list(body, "https://g.example.com").unwrap();
        assert_eq!((&*r[0].project, r[0].number, &*r[0].author, r[0].source.as_deref(), r[0].base.as_deref(), r[0].is_draft), ("shop/web", 12, "Ann Lee", Some("cards"), Some("cd"), true));
        assert_eq!((&*r[1].project, r[1].source.as_deref(), r[1].is_open), ("shop/web", None, true));
        assert_eq!((r[0].time, r[1].time), (1536318977, 1536318977));
        assert_eq!(r[0].link(), "https://g.example.com/shop/web/-/merge_requests/12");
        assert_eq!(read_list(b"<html>", "https://g.example.com"), None);
    }

    #[test]
    fn versions_are_commits_the_newest_first() {
        let (a, b) = ("a".repeat(40), "b".repeat(40));
        let one = |id: u64, head: &str| format!(r#"{{"id":{id},"head_commit_sha":"{head}","base_commit_sha":"{a}","start_commit_sha":"{b}","state":"collected"}}"#);
        let body = format!("[{},{},{},{}]", one(1, &a), one(3, &b), one(4, "--upload-pack=x"), r#"{"id":5,"head_commit_sha":null}"#);
        let read = read_versions(body.as_bytes()).unwrap();
        assert_eq!(read.iter().map(|v| (&v.head, &v.base, &v.start)).collect::<Vec<_>>(), [(&b, &a, &b), (&a, &a, &b)]);
        assert_eq!(read_versions(b"{}"), None);
    }

    #[test]
    fn a_folder_is_known_by_its_remotes() {
        let accounts = [account("https://gitlab.example.com"), account("https://code.other.org/gitlab")];
        let of = |url: &str| project_of(&[remote("origin", url)], &accounts).map(|p| p.1);
        for url in ["git@gitlab.example.com:shop/web.git", "ssh://git@gitlab.example.com:2222/shop/web.git", "https://ann@GitLab.example.com/shop/web/", "git@ssh.example.com:shop/web.git", "https://code.other.org/gitlab/shop/web.git", "git@code.other.org:shop/web.git"] {
            assert_eq!(of(url).as_deref(), Some("shop/web"), "{url}");
        }
        for url in ["git@github.com:shop/web.git", "/srv/shop/web.git", "https://other.org/shop/web"] {
            assert_eq!(of(url), None, "{url}");
        }
        // The very host goes before one beside it.
        let all = [remote("mirror", "git@backup.example.com:shop/web.git"), remote("work", "git@gitlab.example.com:shop/web.git"), remote("origin", "git@gitlab.example.com:ann/web.git")];
        let request = Request { address: "https://gitlab.example.com".into(), project: "Shop/web".into(), ..Request::default() };
        assert_eq!(remote_for(&all, &request).map(|r| &*r.name), Some("work"));
    }

    #[test]
    fn a_link_names_a_request() {
        let accounts = [account("https://g.example.com"), account("https://code.other.org/gitlab")];
        let here = ("https://g.example.com".to_string(), "shop/web".to_string());
        let of = |s: &str| named(s, &accounts, Some(&here)).map(|n| format!("{} {} {}", n.0, n.1, n.2));
        assert_eq!(of("https://g.example.com/a/b/c/-/merge_requests/12/diffs?x=1#n").as_deref(), Some("https://g.example.com a/b/c 12"));
        assert_eq!(of("https://code.other.org/gitlab/a/b/-/merge_requests/3").as_deref(), Some("https://code.other.org/gitlab a/b 3"));
        assert_eq!(of(" !7 ").as_deref(), Some("https://g.example.com shop/web 7"));
        // The token of one server isn't for another whose name begins the same.
        assert_eq!(of("https://g.example.com.evil.net/a/b/-/merge_requests/1"), None);
        assert_eq!((of("gift cards"), of("!x"), named("!7", &accounts, None)), (None, None, None));
    }

    #[test]
    fn what_waits_for_the_user_comes_first() {
        let r = |n: u64, time| Request { number: n, time, title: format!("title {n}"), project: "p".into(), ..Request::default() };
        let (mut now, mut before) = (Found::default(), Found::default());
        before.add(Why::Here, vec![r(9, 50), r(1, 5)]);
        now.add(Why::Here, vec![r(1, 10), r(2, 20)]);
        now.add(Why::Mine, vec![r(3, 99), r(2, 20)]);
        now.add(Why::Review, vec![r(1, 10)]);
        let numbers = |q| now.rows(&before, q).iter().map(|r| r.request.number).collect::<Vec<_>>();
        assert_eq!(numbers(""), [1, 9, 2, 3]);
        assert_eq!(numbers("!3"), [3]);
        assert_eq!(one("a/b c", 2), "projects/a%2Fb%20c/merge_requests/2");
    }
}
