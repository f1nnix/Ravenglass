//! The command's questions through the socket, to reviews without windows.

use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex};

use ravenglass_command::wire;
use ravenglass_ffi::command::{CommandHost, ReviewItem, serve_commands};
use ravenglass_ffi::input::Input;
use ravenglass_ffi::{Core, CoreHost, WebReply};
use serde_json::{Value, json};

struct Quiet;
impl CoreHost for Quiet {
    fn changed(&self) {}
    fn web(&self, _: String, _: String, _: String, _: Option<String>) -> WebReply {
        WebReply { status: 0, body: vec![], trouble: None, never_left: true }
    }
}

struct Windows {
    support: String,
    open: Mutex<Vec<ReviewItem>>,
    shown: Mutex<Vec<String>>,
}

impl CommandHost for Windows {
    fn reviews(&self) -> Vec<ReviewItem> {
        self.open.lock().unwrap().clone()
    }

    fn show(&self, folder: String) -> Option<ReviewItem> {
        let mut all = self.open.lock().unwrap();
        if let Some(r) = all.iter().find(|r| r.folder == folder) {
            return Some(r.clone());
        }
        let core = Core::start(Arc::new(Quiet), self.support.clone());
        core.send(Input::Open { path: folder.clone() });
        all.insert(0, ReviewItem { core, folder, selected: None, typing: false });
        all.first().cloned()
    }

    fn bring(&self, folder: String) {
        self.shown.lock().unwrap().push(folder);
    }
}

fn repository(at: &Path) {
    std::fs::create_dir_all(at.join("src")).unwrap();
    let git = |args: &[&str]| assert!(Command::new("git").args(["-c", "user.name=T", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false", "-c", "maintenance.auto=false"]).args(args).current_dir(at).status().unwrap().success());
    git(&["init", "-q", "-b", "main"]);
    std::fs::write(at.join("src/a.rs"), "fn a() {}\n").unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-q", "-m", "begin"]);
    std::fs::write(at.join("src/a.rs"), "fn a() { b() }\n").unwrap();
}

#[test]
fn a_question_goes_to_the_review_of_its_folder() {
    let keep = tempfile::tempdir().unwrap();
    let root = keep.path().canonicalize().unwrap();
    let (one, two) = (root.join("one"), root.join("two"));
    repository(&one);
    repository(&two);
    let support = root.join("support").to_string_lossy().into_owned();
    let host = Arc::new(Windows { support: support.clone(), open: Mutex::default(), shown: Mutex::default() });
    let commands = serve_commands(support.clone(), host.clone()).unwrap();
    assert!(serve_commands(support.clone(), host.clone()).is_none(), "one listens there");
    let at = wire::socket(Path::new(&support));
    let ask = |q: Value| wire::ask(&at, &q).unwrap().unwrap();
    let path = |p: &Path| p.to_string_lossy().into_owned();

    assert_eq!(ask(json!({ "do": "status" }))["code"], "version");
    assert_eq!(ask(json!({ "v": 1, "do": "status" }))["reviews"], json!([]));
    assert_eq!(ask(json!({ "v": 1, "do": "changes", "in": path(&one) }))["code"], "no-review");
    for at in [&one, &two] {
        let a = ask(json!({ "v": 1, "do": "open", "folder": path(at), "from": "HEAD" }));
        assert_eq!((&a["folder"], &a["files"]), (&json!(path(at)), &json!(1)), "{a}");
    }
    assert_eq!(ask(json!({ "v": 1, "do": "status" }))["reviews"].as_array().unwrap().len(), 2);
    // From a folder within.
    let c = ask(json!({ "v": 1, "do": "changes", "in": path(&one.join("src")) }));
    assert_eq!((&c["folder"], &c["files"][0]["path"]), (&json!(path(&one)), &json!("src/a.rs")));
    let no = ask(json!({ "v": 1, "do": "show", "at": "src/a.rs", "in": path(&root) }));
    assert!(no["code"] == "no-review" && no["reviews"].as_array().unwrap().len() == 2, "{no}");
    ask(json!({ "v": 1, "do": "show", "at": "src/a.rs:1", "in": path(&two) }));
    assert_eq!(*host.shown.lock().unwrap(), [path(&two)]);
    commands.stop();
    assert!(wire::ask(&at, &json!({ "v": 1, "do": "status" })).unwrap().is_none());
}
