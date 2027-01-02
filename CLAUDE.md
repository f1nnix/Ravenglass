# CLAUDE.md

Ravenglass is a native Mac app for reading what an agent changed in a git repository, or what a GitLab merge request changes. AppKit only, over a Rust core. It reads the repository; the one thing it ever adds is the worktree of a merge request, and it sends to GitLab only what a reviewer presses: a comment, a resolved thread, an approval.

## Where things are

- `core/`: the Rust core, Crux pattern.
  - `ravenglass-text`: lines, comparing two texts, code colours, blocks to fold, finding lines by some words (`search`). Pure functions.
  - `ravenglass-names`: where a name is defined, by tree-sitter alone: `look` says what a name is at its place of use, `define` finds definitions in another text, `rank` which of them is meant, `languages` has a table for each language. `part` parses only what is around a name. Pure functions, no index, no queries.
  - `ravenglass-guide`: a guide's text, addresses (`src/a.rs:12-40`, `#name`), the check, which change belongs to which block (`sort`), and how lines are found again after a change (`follow`). Pure functions.
  - `ravenglass-app`: the state machine: what is open, read, folded, where the reader is. No files, no clock, no git; it asks for them as effects. `requests` knows GitLab's questions and answers, `hub` the way from the list to an open folder, `comments` what is written on a line and its way to GitLab, `threads` what is there already and keeping it up, `talk` the page of the request itself, `seek` the way to a definition or a line that was found, and back; `guided` the guide, its blocks and what is read of each; `acts` what a reviewer does besides writing: resolves, deletes their own comment, approves.
  - `ravenglass-runtime`: carries the effects out: git, files, the watcher, the store. `find` looks through the files for a text or a definition, `texts` keeps what it read, `place` puts a merge request into its worktree, `spot` finds a line of the screen in the request, and the line of a thread on the screen; `ask` answers what the command asks.
  - `ravenglass-ffi`: the bridge to Swift (UniFFI). The state goes over as a `Snapshot`, a file's text and marks as packed numbers. `command` listens on the socket in the support folder.
  - `ravenglass-command`: the program `ravenglass`, in the app's `Contents/Helpers`: it asks through the socket and says the answer in words. `skill.md` is the skill for Claude Code, `skill.rs` installs it.
- `macos/Sources/Ravenglass/`: the app. `ReviewWindow` holds the screen together, `CodeView` draws the file, `CommentBox` and `ThreadBox` stand in it under a line, `TalkPage` is the page of a merge request with its description (`PageText`), `GuidePage` that of the guide, `TreeView` draws the list, `PaletteView` what floats. `GitLab` asks the server and keeps the tokens, `AccountSteps` signs in. `Script` drives it for the checks.
- `macos/Sources/Islands/`: the look's sizes and colours. Made elsewhere, never edited here; no number of the look is written by hand.
- `docs/`: the README's pictures; `docs/pictures.sh` takes them anew from the built app.
- `icon/`: the icon's source; `icon/make.sh` makes `macos/Resources/Ravenglass.icns`.
- Generated, not in git, never edited: `macos/Frameworks/`, `macos/Sources/RavenglassRust/`.

## Building and checking

```sh
macos/build.sh                                       # core and app → macos/build/Ravenglass.app
(cd core && cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings)
(cd macos && swift test)                             # after build.sh, which makes the core's Swift side
macos/check.sh                                       # the app itself, through macos/Scripts/*.txt
macos/speed.sh ~/dev/some-repository                 # times and lost frames; only on a release build
macos/package.sh                                     # both processors → macos/build/dist/Ravenglass-<version>.dmg
```

A change in the app isn't done until `macos/check.sh` says `ok` for every script. New behaviour gets a line there; the commands are in `Script.swift`. What can be clicked gets a line in `mouse.txt` too: keys go past everything that may lie over a button. `held code` and `held tree` fail if anything on the screen moved since `hold`. For a change in how things look, look at the pictures in `macos/build/shots`.

A scripted run has to have its own `RAVENGLASS_SUPPORT`, and keeps settings and tokens in memory, so it never touches the user's reviews or Keychain. A script with `$GITLAB` or `$HOST` in it gets a small GitLab of its own on this Mac, `Scripts/gitlab.py`; its token is `test-token`, and `read-only` can't comment. Files beside its repositories change what it does: `answer`, `remark`, `description`, `deleted`, `silent`, `lost`, `expired`, `denied`; what was sent to it is in `comments`. `tell …` runs the real command, as an agent would; the skill's folders are the script's own (`CLAUDE_CONFIG_DIR`, `RAVENGLASS_COMMANDS`), and without them a scripted run never looks at the user's.

## Rules

- **The repository is only read.** Git runs without optional locks, and nothing it runs may write. The one exception is `place.rs`, which adds the worktree of a merge request: never a branch, the user's files, their settings or `FETCH_HEAD`, and hooks are off.
- **A token stays in Swift**: in the Keychain, never in the core, on the disk or in a message, and goes only to the server it was given for.
- **Only what the user presses is sent to GitLab**, once, and never again by itself. What was typed is never lost.
- **A guide can't hide a change**, and a command can't act for the reader: it shows and explains, never marks as read, never sends, never takes the keyboard.
- **Nothing jumps.** Whatever changes, the line and the row the reader looks at stay where they are on the screen.
- **Nothing is guessed in silence.** Names and places that can't be found are said; nobody's folders are searched.
- The core decides, the shell draws. The shell tells where the reader is (`scrolled`) only when scrolling has settled, and calls `code.flush()` before anything that starts from that place.
- The main thread only draws. What takes time is done in the core's threads. Looking for a name has to stay as fast as it is: `cargo run --release -p ravenglass-runtime --example ask` prints the times.
- No git words where plain ones do.
- Every text the user sees is `tr("…")`: English in the code, Russian in `Localizable.xcstrings`. `macos/Resources/texts.py` fails if one is missing or not used.
- Comments say why, in plain words; no comment repeats the code.
