//! What is kept until the next time: for each folder, its last reviews.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::ops::Range;

/// Reviews kept for a folder.
const MOST: usize = 24;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Saved {
    pub root: String,
    /// The last one first.
    pub reviews: Vec<Review>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Review {
    pub branch: Option<String>,
    pub range: Range,
    /// Files that were read, and the content that was (`content_hash`).
    #[serde(default)]
    pub read: BTreeMap<String, u64>,
    /// Files that changed after they were read.
    #[serde(default)]
    pub again: Vec<String>,
    #[serde(default)]
    pub open: Option<String>,
    #[serde(default)]
    pub places: BTreeMap<String, Place>,
    #[serde(default)]
    pub all: bool,
    #[serde(default)]
    pub fold: bool,
}

/// Where in a file the reader was.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Place {
    /// The line at the top of the screen, and how much of it is hidden.
    pub line: u32,
    pub shift: f32,
    pub change: Option<u32>,
}

impl Saved {
    pub fn parse(root: &str, text: Option<&str>) -> Saved {
        let kept = text.and_then(|t| serde_json::from_str::<Saved>(t).ok()).filter(|s| s.root == root);
        kept.unwrap_or_else(|| Saved { root: root.into(), reviews: Vec::new() })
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
