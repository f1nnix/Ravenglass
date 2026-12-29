//! What is kept until the next time: for each folder, its last reviews.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::comments::Draft;
use crate::ops::Range;
use crate::requests::Request;

/// Reviews kept for a folder.
const MOST: usize = 24;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Saved {
    pub root: String,
    /// The last one first.
    pub reviews: Vec<Review>,
    /// The merge request the folder was made for.
    #[serde(default)]
    pub request: Option<Request>,
    /// Comments on it that aren't sent.
    #[serde(default)]
    pub drafts: Vec<Draft>,
    /// The last note that was seen on the page of the request.
    #[serde(default)]
    pub heard: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Review {
    pub branch: Option<String>,
    pub range: Range,
    /// Files that were read, and the content that was (`content_hash`).
    #[serde(default)]
    pub read: BTreeMap<String, u64>,
    /// The last note in the threads of each file that was read, by then.
    #[serde(default)]
    pub said: BTreeMap<String, u64>,
    /// Files that changed after they were read, or where somebody answered.
    #[serde(default)]
    pub again: Vec<String>,
    /// The open file, or `TALK`.
    #[serde(default)]
    pub open: Option<String>,
    #[serde(default)]
    pub places: BTreeMap<String, Place>,
    #[serde(default)]
    pub closed: BTreeMap<String, Closed>,
    /// Files whose long lines aren't broken.
    #[serde(default)]
    pub whole: BTreeSet<String>,
    #[serde(default)]
    pub all: bool,
    /// Files that were read are in the list too.
    #[serde(default)]
    pub show_read: bool,
    #[serde(default)]
    pub fold: bool,
}

impl Review {
    pub fn new(branch: Option<String>, range: Range) -> Review {
        Review { branch, range, read: BTreeMap::new(), said: BTreeMap::new(), again: Vec::new(), open: None, places: BTreeMap::new(), closed: BTreeMap::new(), whole: BTreeSet::new(), all: false, show_read: false, fold: false }
    }
}

/// Where in a file the reader was.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Place {
    /// The line at the top of the screen, and how much of it is hidden.
    pub line: u32,
    pub shift: f32,
    pub change: Option<u32>,
}

/// The blocks that are folded in a file, by their first lines.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Closed {
    /// Of the content the lines are counted in (`content_hash`).
    pub hash: u64,
    pub lines: BTreeSet<u32>,
}

impl Saved {
    pub fn parse(root: &str, text: Option<&str>) -> Saved {
        let kept = text.and_then(|t| serde_json::from_str::<Saved>(t).ok()).filter(|s| s.root == root);
        kept.unwrap_or_else(|| Saved { root: root.into(), ..Saved::default() })
    }

    /// The last review of a branch; of this range, if one is given.
    pub fn find(&self, branch: Option<&str>, range: Option<&Range>) -> Option<&Review> {
        self.reviews.iter().find(|r| r.branch.as_deref() == branch && range.is_none_or(|x| r.range == *x))
    }

    pub fn put(&mut self, review: Review) {
        self.reviews.retain(|r| !(r.branch == review.branch && r.range == review.range));
        self.reviews.insert(0, review);
        self.reviews.truncate(MOST);
    }
}
