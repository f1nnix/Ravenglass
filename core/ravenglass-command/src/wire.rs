//! The socket: one JSON object a line, a question and its answer.
//!
//! It is a file only this user can open, in a folder only this user can look
//! into. There is no port, so no web page can reach it.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::os::unix::io::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

/// A guide can be 1 MB; its text is written in JSON.
pub const MOST: u64 = 4 << 20;
/// The system has room for no longer names of sockets, with the zero.
const LONGEST: usize = 103;

/// The folder the app keeps the reviews in.
pub fn support() -> Option<PathBuf> {
    std::env::var_os("RAVENGLASS_SUPPORT").filter(|s| !s.is_empty()).map(PathBuf::from).or_else(|| Some(home()?.join("Library/Application Support/Ravenglass")))
}

pub fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").filter(|h| !h.is_empty()).map(PathBuf::from)
}

fn user() -> u32 {
    unsafe { libc::geteuid() }
}

/// Where the socket is for the app with this support folder.
pub fn socket(support: &Path) -> PathBuf {
    let at = support.join("command/socket");
    if at.as_os_str().len() <= LONGEST {
        return at;
    }
    // The folder's name in short, among the user's own temporary files.
    let name = support.as_os_str().as_encoded_bytes().iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01B3));
    PathBuf::from(format!("/tmp/ravenglass-{}/{name:016x}", user()))
}

/// `None`: another one of the app listens there already.
pub fn listen(at: &Path) -> io::Result<Option<UnixListener>> {
    let folder = at.parent().unwrap_or(Path::new("/"));
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(folder)?;
    // Somebody else may have made it before us.
    let about = std::fs::symlink_metadata(folder)?;
    if !about.is_dir() || about.uid() != user() {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "the folder of the socket isn't ours"));
    }
    std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700))?;
    if UnixStream::connect(at).is_ok() {
        return Ok(None);
    }
    // Left by one that didn't end well.
    if std::fs::symlink_metadata(at).is_ok() {
        std::fs::remove_file(at)?;
    }
    let listener = UnixListener::bind(at)?;
    std::fs::set_permissions(at, std::fs::Permissions::from_mode(0o600))?;
    Ok(Some(listener))
}

/// Whoever is at the other end is this user.
pub fn is_own(stream: &UnixStream) -> bool {
    let (mut uid, mut gid) = (0, 0);
    let known = unsafe { libc::getpeereid(stream.as_raw_fd(), &mut uid, &mut gid) } == 0;
    known && uid == user()
}

/// A question. `None`: there is nothing more.
pub fn read(from: &mut BufReader<UnixStream>) -> io::Result<Option<Value>> {
    read_up_to(MOST, from)
}

fn read_up_to(most: u64, from: &mut BufReader<UnixStream>) -> io::Result<Option<Value>> {
    let mut line = Vec::new();
    let size = from.by_ref().take(most + 1).read_until(b'\n', &mut line)?;
    if size == 0 {
        return Ok(None);
    }
    if size as u64 > most {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "it is too long"));
    }
    serde_json::from_slice(&line).map(Some).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

pub fn write(to: &mut UnixStream, what: &Value) -> io::Result<()> {
    let mut line = serde_json::to_vec(what)?;
    line.push(b'\n');
    to.write_all(&line)
}

/// Asks the app. `None`: nobody listens there.
pub fn ask(at: &Path, question: &Value) -> io::Result<Option<Value>> {
    let Ok(mut stream) = UnixStream::connect(at) else { return Ok(None) };
    if !is_own(&stream) {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "another user listens there"));
    }
    // To compare a large folder takes a while.
    stream.set_read_timeout(Some(Duration::from_secs(120)))?;
    write(&mut stream, question)?;
    // It is as long as what was asked for: the texts of a whole review.
    let answer = read_up_to(1 << 30, &mut BufReader::new(stream))?;
    answer.ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "Ravenglass ended without an answer")).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_question_gets_its_answer() {
        let keep = tempfile::tempdir().unwrap();
        let at = keep.path().join("command/socket");
        assert!(ask(&at, &json!({})).unwrap().is_none());
        let l = listen(&at).unwrap().unwrap();
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode(at.parent().unwrap()), mode(&at)), (0o700, 0o600));
        let t = std::thread::spawn(move || {
            // The second time it is only looked whether somebody listens.
            for s in l.incoming().take(2).flatten() {
                assert!(is_own(&s));
                let mut to = s.try_clone().unwrap();
                if let Ok(Some(q)) = read(&mut BufReader::new(s)) {
                    write(&mut to, &json!({ "you said": q["do"] })).unwrap();
                }
            }
        });
        assert_eq!(ask(&at, &json!({ "do": "a\nb" })).unwrap(), Some(json!({ "you said": "a\nb" })));
        assert!(listen(&at).unwrap().is_none(), "somebody listens there");
        t.join().unwrap();
        // It is gone, its file isn't.
        assert!(at.exists() && listen(&at).unwrap().is_some());
    }

    #[test]
    fn an_answer_may_be_longer_than_a_question() {
        let keep = tempfile::tempdir().unwrap();
        let at = keep.path().join("socket");
        let l = listen(&at).unwrap().unwrap();
        let long = "x".repeat(MOST as usize + 1);
        let t = std::thread::spawn({
            let long = long.clone();
            move || {
                let mut s = l.accept().unwrap().0;
                let _ = read(&mut BufReader::new(s.try_clone().unwrap()));
                write(&mut s, &json!({ "text": long })).unwrap();
            }
        });
        assert_eq!(ask(&at, &json!({})).unwrap().unwrap()["text"], long);
        t.join().unwrap();
    }

    #[test]
    fn a_long_folder_has_a_short_socket() {
        let long = PathBuf::from("/private/var".to_string() + &"/folder".repeat(20));
        let at = socket(&long);
        assert!(at.as_os_str().len() <= LONGEST && at != socket(&long.join("b")));
        assert_eq!(socket(Path::new("/s")), Path::new("/s/command/socket"));
    }
}
