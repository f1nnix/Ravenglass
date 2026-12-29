//! Merge requests in the review: the list to choose from, and getting the
//! chosen one into a folder of its own, where it is read like any other work.

use std::sync::Arc;

use crate::comments::Draft;
use crate::model::{Model, Palette, PaletteKind, Phase, Toast};
use crate::ops::*;
use crate::requests::{self, Account, Found, Request, RequestRow, Why};
use crate::saved::Saved;
use crate::view::PaletteRow;
use crate::{Out, Reply};

/// What is known of GitLab. It outlives the folder that is open.
#[derive(Default)]
pub struct Hub {
    pub accounts: Vec<Account>,
    pub trouble: Option<HubTrouble>,
    /// It is being brought here.
    pub getting: Option<Arc<Request>>,
    /// Its whole project is, for there was no copy of it.
    pub copying: bool,
    /// A folder with a request is ready to be opened; `true`: it is the one
    /// that is read here, and this window goes along.
    pub placed: Option<(u64, String, bool)>,
    /// Comments that aren't sent, and are in that folder now.
    moved: Vec<Draft>,
    /// Folders where a copy of a project may be.
    folders: Vec<String>,
    /// The account and the project of the folder that is open.
    here: Option<(String, String)>,
    found: Found,
    /// Of the time before: shown until the new answers are here.
    before: Found,
    /// The one whose link was typed.
    typed: Option<Request>,
    waiting: usize,
    /// Answers to an earlier question have another number.
    round: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HubTrouble {
    NoAccount,
    /// The token isn't good any more, or not for reading requests.
    Denied { address: String },
    Unreachable { address: String, why: String },
    NoRequest,
    /// None of the folders is a copy of its project: the user knows whether
    /// there is one. `why`: git tried to fetch it, and couldn't.
    NoCopy { request: Arc<Request>, why: Option<String> },
    /// The folder that was chosen isn't one.
    Another { folder: String, request: Arc<Request> },
    /// What git said.
    Failed(String),
}

/// What was asked of GitLab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Asked {
    List { why: Why },
    /// What the user typed.
    Typed { query: String },
    /// The chosen one, as it is now; `folder`: where it is to be put.
    Chosen { folder: Option<String> },
    /// Where the project of the chosen one can be got.
    Project,
}

impl Hub {
    pub fn is_busy(&self) -> bool {
        self.waiting > 0
    }

    pub fn close(&mut self) {
        (self.getting, self.trouble, self.typed) = (None, None, None);
        self.copying = false;
    }
}

impl Model {
    pub(crate) fn set_accounts(&mut self, accounts: Vec<Account>, out: &mut Out) {
        if self.hub.accounts == accounts {
            return;
        }
        self.hub.accounts = accounts;
        (self.hub.found, self.hub.before) = Default::default();
        self.ask_threads_anew(out);
        if self.palette.as_ref().is_some_and(|p| p.kind == PaletteKind::Requests) && self.hub.getting.is_none() {
            self.ask_requests(out);
            self.fill_palette();
        }
    }

    pub(crate) fn open_requests(&mut self, folders: Vec<String>, out: &mut Out) {
        self.hub.folders = folders;
        self.palette = Some(Palette::new(PaletteKind::Requests, None));
        self.ask_requests(out);
    }

    fn ask_requests(&mut self, out: &mut Out) {
        self.hub.close();
        self.hub.round += 1;
        self.hub.waiting = 0;
        if self.hub.accounts.is_empty() {
            self.hub.trouble = Some(HubTrouble::NoAccount);
            return;
        }
        let was = std::mem::take(&mut self.hub.found);
        if !was.is_empty() {
            self.hub.before = was;
        }
        for account in self.hub.accounts.clone() {
            for (why, path) in requests::lists(&account) {
                self.ask(&account.address, path, Asked::List { why }, out);
            }
        }
        if self.repo.is_some() {
            self.hub.waiting += 1;
            let round = self.hub.round;
            out.git(GitOp::Remotes, move |o| match o {
                GitOutput::Remotes(remotes) => Some(Reply::Remotes { round, remotes }),
                _ => None,
            });
        }
    }

    fn ask(&mut self, address: &str, path: String, asked: Asked, out: &mut Out) {
        self.hub.waiting += 1;
        let (round, address) = (self.hub.round, address.to_string());
        out.web(WebOp { address: address.clone(), method: Method::Get, path, body: None }, move |answer| Reply::Web { round, address, asked, answer });
    }

    pub(crate) fn remotes(&mut self, round: u64, remotes: &[requests::Remote], out: &mut Out) {
        if round != self.hub.round {
            return;
        }
        self.hub.here = requests::project_of(remotes, &self.hub.accounts);
        if let Some((address, project)) = self.hub.here.clone() {
            self.ask(&address, requests::of_project(&project), Asked::List { why: Why::Here }, out);
        }
        self.heard();
    }

    /// One answer fewer to wait for.
    fn heard(&mut self) {
        self.hub.waiting = self.hub.waiting.saturating_sub(1);
        if self.hub.waiting == 0 {
            self.hub.before = Found::default();
        }
        self.fill_palette();
    }

    pub(crate) fn web(&mut self, round: u64, address: String, asked: Asked, answer: WebAnswer, out: &mut Out) {
        if round != self.hub.round {
            return;
        }
        let good = (200..300).contains(&answer.status);
        // 403: the token is good, but not for this.
        let trouble = if matches!(answer.status, 401 | 403) {
            HubTrouble::Denied { address: address.clone() }
        } else if answer.status == 404 {
            HubTrouble::NoRequest
        } else {
            HubTrouble::Unreachable { address: address.clone(), why: answer.trouble.unwrap_or_else(|| format!("HTTP {}", answer.status)) }
        };
        match asked {
            Asked::List { why } => match requests::read_list(&answer.body, &address).filter(|_| good) {
                Some(list) => self.hub.found.add(why, list),
                // A remote only looked like one of this server's projects.
                None if why == Why::Here && matches!(answer.status, 403 | 404) => {}
                None => self.hub.trouble = Some(trouble),
            },
            Asked::Typed { query } => {
                if self.palette.as_ref().is_some_and(|p| p.query == query) {
                    self.hub.typed = requests::read_one(&answer.body, &address).filter(|_| good);
                    self.hub.trouble = self.hub.typed.is_none().then_some(trouble);
                }
            }
            Asked::Chosen { folder } => {
                if self.hub.getting.is_some() {
                    match requests::read_one(&answer.body, &address).filter(|_| good) {
                        Some(request) => self.place(Arc::new(request), folder, out),
                        None => (self.hub.getting, self.hub.trouble) = (None, Some(trouble)),
                    }
                }
            }
            // Without an answer there is still the address that is known.
            Asked::Project => {
                if let Some(request) = self.hub.getting.clone() {
                    let ssh = requests::read_ssh(&answer.body, &request.project).filter(|_| good);
                    out.git(GitOp::Copy { request: request.clone(), ssh }, move |o| match o {
                        GitOutput::Placed(result) => Some(Reply::Placed { round, request, folder: None, result }),
                        _ => None,
                    });
                }
            }
        }
        self.heard();
    }

    /// A link or a number that isn't in the list is asked for by itself.
    pub(crate) fn typed_request(&mut self, query: &str, out: &mut Out) {
        self.hub.typed = None;
        // Trouble with an account stays; what was wrong with one request goes.
        self.hub.trouble = self.hub.trouble.take().filter(|t| matches!(t, HubTrouble::NoAccount | HubTrouble::Denied { .. } | HubTrouble::Unreachable { .. }));
        let Some((address, project, number)) = requests::named(query, &self.hub.accounts, self.hub.here.as_ref()) else { return };
        if self.hub.found.get(&address, &project, number).is_none() {
            self.ask(&address, requests::one(&project, number), Asked::Typed { query: query.into() }, out);
        }
    }

    pub(crate) fn request_rows(&self, query: &str) -> Vec<PaletteRow> {
        let hub = &self.hub;
        // It is about one request now.
        if hub.getting.is_some() || matches!(hub.trouble, Some(HubTrouble::NoCopy { .. } | HubTrouble::Another { .. })) {
            return Vec::new();
        }
        let rows = match requests::named(query, &hub.accounts, hub.here.as_ref()) {
            Some((address, project, number)) => {
                let typed = hub.typed.as_ref().map(|r| RequestRow { request: Arc::new(r.clone()), why: Why::Here });
                hub.found.get(&address, &project, number).cloned().or(typed).into_iter().collect()
            }
            None => hub.found.rows(&hub.before, query),
        };
        rows.into_iter().map(PaletteRow::Request).collect()
    }

    /// Brings a request here. `folder`: the copy of the project to use.
    pub(crate) fn get_request(&mut self, request: Arc<Request>, folder: Option<String>, out: &mut Out) {
        let path = requests::one(&request.project, request.number);
        let address = request.address.clone();
        self.hub.trouble = None;
        self.hub.copying = false;
        self.hub.getting = Some(request);
        self.ask(&address, path, Asked::Chosen { folder }, out);
    }

    /// The user has no copy of the project: it is to be fetched.
    pub(crate) fn get_copy(&mut self, out: &mut Out) {
        if let Some(HubTrouble::NoCopy { request, .. } | HubTrouble::Another { request, .. }) = self.hub.trouble.clone() {
            self.ask(&request.address, requests::project(&request.project), Asked::Project, out);
            (self.hub.getting, self.hub.copying, self.hub.trouble) = (Some(request), true, None);
            self.fill_palette();
        }
    }

    /// The user showed where the copy of the project is.
    pub(crate) fn get_in(&mut self, folder: String, out: &mut Out) {
        if let Some(HubTrouble::NoCopy { request, .. } | HubTrouble::Another { request, .. }) = self.hub.trouble.clone() {
            self.get_request(request, Some(folder), out);
            self.fill_palette();
        }
    }

    pub(crate) fn get_latest(&mut self, out: &mut Out) {
        let Some(request) = self.saved.request.clone() else { return };
        self.palette = Some(Palette::new(PaletteKind::Requests, None));
        self.hub.close();
        self.hub.round += 1;
        self.hub.waiting = 0;
        self.get_request(Arc::new(request), self.repo.as_ref().map(|r| r.root.clone()), out);
    }

    fn place(&mut self, request: Arc<Request>, folder: Option<String>, out: &mut Out) {
        self.hub.getting = Some(request.clone());
        let folders = folder.clone().map_or_else(|| self.repo.iter().map(|r| r.root.clone()).chain(self.hub.folders.clone()).collect(), |f| vec![f]);
        let round = self.hub.round;
        out.git(GitOp::Place { request: request.clone(), folders }, move |o| match o {
            GitOutput::Placed(result) => Some(Reply::Placed { round, request, folder, result }),
            _ => None,
        });
    }

    pub(crate) fn placed(&mut self, round: u64, request: Arc<Request>, folder: Option<String>, result: Result<Placed, PlaceError>, out: &mut Out) {
        // The user closed the list meanwhile: they don't wait for it now.
        if round != self.hub.round || self.hub.getting.is_none() {
            return;
        }
        let was_copying = std::mem::take(&mut self.hub.copying);
        self.hub.getting = None;
        match result {
            Ok(placed) if self.phase == Phase::Review && self.repo.as_ref().is_some_and(|r| r.root == placed.root) => {
                self.palette = None;
                self.saved.request = Some((*request).clone());
                self.stale = true;
                self.seek_again();
                self.seek_threads(out);
                self.ask_threads_anew(out);
                self.touch(out);
                self.say(match placed.state {
                    PlacedState::Moved => Toast::Moved,
                    PlacedState::Kept => Toast::Kept,
                    PlacedState::Made | PlacedState::Same => Toast::Latest,
                });
            }
            Ok(placed) => {
                self.palette = None;
                if placed.state == PlacedState::Kept {
                    self.say(Toast::Kept);
                }
                let here = self.phase == Phase::Review && placed.state != PlacedState::Kept && self.saved.request.as_ref().is_some_and(|r| r.is(&request));
                self.save(out);
                // The window that opens it finds its review there.
                out.load_both(placed.root.clone(), request.name(), move |text, before| Reply::Prior { placed, request, here, text, before });
            }
            Err(e) => {
                self.hub.trouble = Some(match (e, folder) {
                    (PlaceError::NoCopy, Some(folder)) => HubTrouble::Another { folder, request },
                    (PlaceError::NoCopy, None) => HubTrouble::NoCopy { request, why: None },
                    (PlaceError::Failed(why), _) if was_copying => HubTrouble::NoCopy { request, why: Some(why) },
                    (PlaceError::Failed(why), _) => HubTrouble::Failed(why),
                });
            }
        }
        self.fill_palette();
    }

    pub(crate) fn prior(&mut self, placed: Placed, request: &Request, here: bool, text: Option<&str>, before: Option<&str>, out: &mut Out) {
        let mut saved = Saved::parse(&placed.root, text);
        saved.request = Some(request.clone());
        let is_same = placed.state == PlacedState::Same;
        saved.take_over(Saved::parse(&request.name(), before), placed.branch, request.range(placed.target), is_same);
        self.hub.moved = saved.drafts.clone();
        if let Ok(text) = serde_json::to_string(&saved) {
            out.save(placed.root.clone(), text);
        }
        self.count += 1;
        self.hub.placed = Some((self.count, placed.root, here));
    }

    /// The shell says so, because another window may have that folder.
    pub(crate) fn follow_request(&mut self, out: &mut Out) {
        let Some((_, root, true)) = self.hub.placed.clone() else { return };
        // Here they would be sent a second time.
        let moved = std::mem::take(&mut self.hub.moved);
        self.saved.drafts.retain(|d| !moved.iter().any(|m| m.is(d)));
        self.open_folder(root, None, out);
        self.say(Toast::Moved);
    }
}
