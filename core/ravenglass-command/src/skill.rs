//! The skill that teaches Claude Code to write guides: a few lines in Claude
//! Code's folder, and a link to the command. Both are written only when the
//! user says so, and what isn't ours is never touched.

use std::io;
use std::path::{Path, PathBuf};

use crate::wire::home;

/// What Claude Code is told when it needs it. It comes from the program, so
/// it always fits its commands.
pub const WORDS: &str = include_str!("skill.md");

const NAME: &str = "ravenglass-guide";
/// Nobody else writes this into a skill.
const OURS: &str = "ravenglass-skill:";
/// What the link leads to, in any copy of the app.
const HELPER: &str = "Ravenglass.app/Contents/Helpers/ravenglass";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// Claude Code isn't here.
    NoClaude,
    Missing,
    Installed,
    /// Another version of the program wrote it, or the link leads nowhere.
    Old,
    /// There is a skill of that name, and it isn't ours, or not as we wrote
    /// it: somebody has changed it, or put a link in its place.
    Another,
}

/// What is there, and what would be written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub state: State,
    pub skill: PathBuf,
    /// `None`: there is no folder for commands, or another command has the
    /// name. The skill then says where the command is.
    pub link: Option<PathBuf>,
}

/// The folders all of this is about, and the command itself.
#[derive(Clone, Debug)]
pub struct Places {
    pub claude: PathBuf,
    pub commands: Vec<PathBuf>,
    pub helper: PathBuf,
}

impl Places {
    /// `CLAUDE_CONFIG_DIR` is Claude Code's own setting; the other one is for
    /// tests.
    pub fn here(helper: PathBuf) -> Option<Places> {
        let set = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
        let home = home()?;
        let commands = match set("RAVENGLASS_COMMANDS") {
            Some(all) => std::env::split_paths(&all).collect(),
            None => vec!["/opt/homebrew/bin".into(), "/usr/local/bin".into(), home.join(".local/bin")],
        };
        Some(Places { claude: set("CLAUDE_CONFIG_DIR").map_or_else(|| home.join(".claude"), PathBuf::from), commands, helper })
    }

    fn skill(&self) -> PathBuf {
        self.claude.join("skills").join(NAME).join("SKILL.md")
    }

    fn text(&self) -> String {
        let version = env!("CARGO_PKG_VERSION");
        let text = self.marked(&format!("{version} "));
        self.marked(&format!("{version} {}", sum(&text)))
    }

    /// The version and the sum of all the rest: with it, a change is seen.
    fn marked(&self, mark: &str) -> String {
        format!(
            "---
name: {NAME}
description: Prepare a change for reading in Ravenglass, the Mac app for reviewing changes. Groups a branch, a merge request or a large diff into blocks in the order to read them, explains each, and puts review findings at their lines. Use when asked to explain, walk through, group or guide a review, or to show a code review's findings in Ravenglass.
allowed-tools: Bash(ravenglass *)
metadata:
  {OURS} \"{mark}\"
---
Run `ravenglass skill print` and follow what it prints: it comes from the
installed Ravenglass and fits its commands. If `ravenglass` isn't found, the
command is `{}`.
If that isn't there either, say that Ravenglass has to be installed, and stop.
",
            self.helper.display()
        )
    }

    /// The link that is there and ours, or else where one can be made.
    fn link(&self) -> Option<PathBuf> {
        let at = |f: &PathBuf| f.join("ravenglass");
        let ours = self.commands.iter().map(at).find(|l| is_our_link(l));
        ours.or_else(|| self.commands.iter().filter(|f| f.is_dir() && can_write(f)).map(at).find(|l| std::fs::symlink_metadata(l).is_err()))
    }

    pub fn status(&self) -> Status {
        let (skill, link) = (self.skill(), self.link());
        let written = std::fs::read_to_string(&skill).ok();
        let leads = link.as_ref().is_none_or(|l| std::fs::read_link(l).is_ok_and(|to| to == self.helper));
        let state = match &written {
            _ if is_link(&skill) || skill.parent().is_some_and(is_link) => State::Another,
            Some(t) if !is_ours(t) => State::Another,
            Some(t) if *t == self.text() && leads => State::Installed,
            Some(_) => State::Old,
            None if std::fs::symlink_metadata(&skill).is_ok() => State::Another,
            None if !self.claude.is_dir() => State::NoClaude,
            None => State::Missing,
        };
        Status { state, skill, link }
    }

    pub fn install(&self) -> io::Result<Status> {
        let s = self.status();
        match s.state {
            State::Installed => return Ok(s),
            State::NoClaude => return Err(io::Error::new(io::ErrorKind::NotFound, format!("Claude Code isn't here: there is no {}", self.claude.display()))),
            State::Another => return Err(io::Error::new(io::ErrorKind::AlreadyExists, format!("{} isn't as Ravenglass writes it; it was left as it is", s.skill.display()))),
            State::Missing | State::Old => {}
        }
        if let Some(l) = &s.link {
            if is_our_link(l) {
                std::fs::remove_file(l)?;
            }
            std::os::unix::fs::symlink(&self.helper, l)?;
        }
        if let Some(folder) = s.skill.parent() {
            std::fs::create_dir_all(folder)?;
        }
        std::fs::write(&s.skill, self.text())?;
        Ok(self.status())
    }

    pub fn remove(&self) -> io::Result<Status> {
        let s = self.status();
        if s.state == State::Another {
            return Err(io::Error::new(io::ErrorKind::AlreadyExists, format!("{} isn't as Ravenglass writes it; it was left as it is", s.skill.display())));
        }
        if matches!(s.state, State::Installed | State::Old) {
            std::fs::remove_file(&s.skill)?;
            // With anything else in it, it stays.
            let _ = s.skill.parent().map(std::fs::remove_dir);
        }
        for l in self.commands.iter().map(|f| f.join("ravenglass")).filter(|l| is_our_link(l)) {
            std::fs::remove_file(l)?;
        }
        Ok(self.status())
    }
}

/// Word for word what some version of the program has written.
fn is_ours(text: &str) -> bool {
    let mark = text.split_once(OURS).and_then(|(_, t)| t.lines().next()?.trim().trim_matches('"').split_once(' '));
    mark.is_some_and(|(_, own)| !own.is_empty() && sum(&text.replacen(own, "", 1)) == own)
}

fn sum(text: &str) -> String {
    format!("{:016x}", text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01B3)))
}

fn is_link(at: &Path) -> bool {
    std::fs::symlink_metadata(at).is_ok_and(|m| m.is_symlink())
}

fn is_our_link(at: &Path) -> bool {
    std::fs::read_link(at).is_ok_and(|to| to.ends_with(HELPER))
}

fn can_write(folder: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    std::ffi::CString::new(folder.as_os_str().as_bytes()).is_ok_and(|p| unsafe { libc::access(p.as_ptr(), libc::W_OK) } == 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places(at: &Path) -> Places {
        for f in ["claude", "bin", "more"] {
            std::fs::create_dir(at.join(f)).unwrap();
        }
        Places { claude: at.join("claude"), commands: vec![at.join("none"), at.join("bin"), at.join("more")], helper: at.join("Ravenglass.app/Contents/Helpers/ravenglass") }
    }

    #[test]
    fn it_is_put_there_and_taken_away() {
        let keep = tempfile::tempdir().unwrap();
        let p = places(keep.path());
        let s = p.status();
        assert_eq!((s.state, s.link), (State::Missing, Some(keep.path().join("bin/ravenglass"))));
        assert_eq!(p.install().unwrap().state, State::Installed);
        assert_eq!(std::fs::read_link(keep.path().join("bin/ravenglass")).unwrap(), p.helper);
        // The app was moved: the link goes with it.
        let moved = Places { helper: keep.path().join("Apps/Ravenglass.app/Contents/Helpers/ravenglass"), ..p.clone() };
        assert_eq!(moved.status().state, State::Old);
        assert_eq!(moved.install().unwrap().state, State::Installed);
        assert_eq!(moved.remove().unwrap().state, State::Missing);
        assert_eq!((keep.path().join("claude/skills/ravenglass-guide").exists(), keep.path().join("bin/ravenglass").exists()), (false, false));
    }

    #[test]
    fn what_is_not_ours_stays() {
        let keep = tempfile::tempdir().unwrap();
        let p = places(keep.path());
        std::fs::write(keep.path().join("bin/ravenglass"), "somebody's").unwrap();
        assert_eq!(p.status().link, Some(keep.path().join("more/ravenglass")));
        p.install().unwrap();
        std::fs::write(keep.path().join("claude/skills/ravenglass-guide/notes.md"), "mine").unwrap();
        p.remove().unwrap();
        assert!(keep.path().join("claude/skills/ravenglass-guide/notes.md").exists() && keep.path().join("bin/ravenglass").exists());
        std::fs::write(p.skill(), "---\nname: ravenglass-guide\n---\nMine.").unwrap();
        assert_eq!(p.status().state, State::Another);
        assert!(p.install().is_err() && p.remove().is_err());
        assert_eq!(std::fs::read_to_string(p.skill()).unwrap(), "---\nname: ravenglass-guide\n---\nMine.");
    }

    #[test]
    fn what_was_changed_or_leads_elsewhere_stays() {
        let keep = tempfile::tempdir().unwrap();
        let p = places(keep.path());
        p.install().unwrap();
        let own = std::fs::read_to_string(p.skill()).unwrap() + "Mine.\n";
        std::fs::write(p.skill(), &own).unwrap();
        assert_eq!(p.status().state, State::Another);
        assert!(p.install().is_err() && p.remove().is_err());
        assert_eq!(std::fs::read_to_string(p.skill()).unwrap(), own);
        // A link to what we wrote is somebody's way to keep it.
        let there = keep.path().join("dotfiles");
        std::fs::create_dir(&there).unwrap();
        std::fs::write(there.join("SKILL.md"), Places { helper: "/old".into(), ..p.clone() }.text()).unwrap();
        std::fs::remove_dir_all(p.skill().parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&there, p.skill().parent().unwrap()).unwrap();
        assert_eq!(p.status().state, State::Another);
        std::fs::remove_file(p.skill().parent().unwrap()).unwrap();
        std::fs::create_dir(p.skill().parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(there.join("SKILL.md"), p.skill()).unwrap();
        assert_eq!(p.status().state, State::Another);
        // One of another version is ours.
        std::fs::remove_file(p.skill()).unwrap();
        std::fs::copy(there.join("SKILL.md"), p.skill()).unwrap();
        assert_eq!(p.status().state, State::Old);
    }

    #[test]
    fn nothing_is_made_where_claude_code_is_not() {
        let keep = tempfile::tempdir().unwrap();
        let p = Places { claude: keep.path().join("nobody"), ..places(keep.path()) };
        assert_eq!(p.status().state, State::NoClaude);
        assert!(p.install().is_err() && !keep.path().join("nobody").exists() && !keep.path().join("bin/ravenglass").exists());
    }
}
