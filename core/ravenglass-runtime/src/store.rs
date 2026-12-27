//! Reviews on the disk, a file for each folder, in our own folder.

use std::path::PathBuf;

use ravenglass_text::content_hash;

pub(crate) struct Store {
    folder: PathBuf,
}

impl Store {
    pub fn new(support: PathBuf) -> Store {
        Store { folder: support.join("reviews") }
    }

    fn file(&self, root: &str) -> PathBuf {
        self.folder.join(format!("{:016x}.json", content_hash(Some(root.as_bytes()))))
    }

    pub fn load(&self, root: &str) -> Option<String> {
        std::fs::read_to_string(self.file(root)).ok()
    }

    /// Whole or not at all: a crash never leaves half a file.
    pub fn save(&self, root: &str, text: &str) {
        let file = self.file(root);
        let next = file.with_extension("new");
        let written = std::fs::create_dir_all(&self.folder).and_then(|()| std::fs::write(&next, text)).and_then(|()| std::fs::rename(&next, &file));
        if let Err(e) = written {
            log::error!("cannot keep the review: {e}");
        }
    }
}
