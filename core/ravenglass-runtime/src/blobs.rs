//! Old texts, from `git cat-file` processes that stay: a new one for each
//! file would take longer than all the rest.

use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, ChildStdout, Stdio};

use parking_lot::Mutex;

use crate::git::{Answer, Failed, Git};

struct Reader {
    child: Child,
    ask: ChildStdin,
    said: BufReader<ChildStdout>,
}

impl Drop for Reader {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[derive(Default)]
pub struct Blobs(Mutex<Vec<Reader>>);

impl Blobs {
    pub fn read(&self, git: &Git, id: &str) -> Answer<Vec<u8>> {
        let free = self.0.lock().pop();
        let mut reader = match free {
            Some(r) => r,
            None => Reader::start(git)?,
        };
        let read = match reader.read(id) {
            // It was killed, or the disk went away: once more with a new one.
            Err(_) => {
                reader = Reader::start(git)?;
                reader.read(id).map_err(|e| Failed(e.to_string()))?
            }
            Ok(read) => read,
        };
        self.0.lock().push(reader);
        read.ok_or_else(|| Failed(format!("{id} is not in the repository")))
    }
}

impl Reader {
    fn start(git: &Git) -> Answer<Reader> {
        let failed = |e: std::io::Error| Failed(e.to_string());
        let mut child = git.command().args(["cat-file", "--batch"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(failed)?;
        let (Some(ask), Some(said)) = (child.stdin.take(), child.stdout.take()) else { return Err(Failed("no pipes".into())) };
        Ok(Reader { child, ask, said: BufReader::with_capacity(64 << 10, said) })
    }

    /// `None`: there is no such object.
    fn read(&mut self, id: &str) -> std::io::Result<Option<Vec<u8>>> {
        self.ask.write_all(format!("{id}\n").as_bytes())?;
        let mut head = String::new();
        if self.said.read_line(&mut head)? == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        let Some(size) = head.trim_end().rsplit(' ').next().and_then(|s| s.parse::<usize>().ok()).filter(|_| !head.trim_end().ends_with("missing")) else { return Ok(None) };
        let mut bytes = vec![0; size + 1];
        self.said.read_exact(&mut bytes)?;
        bytes.pop();
        Ok(Some(bytes))
    }
}
