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
- `macos/Sources/Islands/`: the look's sizes and colours, copied from `../islands` by `macos/sync-islands.sh`. Never edited here.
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

## Releases

GitHub Actions (`.github/workflows/ci.yml`) runs the same checks on every push to `main` and keeps the signed disk image and the pictures with the run. A tag is also notarized and released. Its first lines name the five secrets this needs; without them a push still passes, with an image signed for one Mac only, and a tag fails. `macos/set-secrets.sh` puts them into the repository: the user runs it in a terminal, it asks for the password and checks everything before sending it.

To release: set `version` in `core/Cargo.toml`, build once so that `Cargo.lock` follows, commit, then `git tag v<version> && git push origin v<version>`.

## Rules

- **The repository is only read.** Git is run without optional locks, and nothing it runs may write. `git diff` with the files on the disk would write the index all the same, so it gets a copy of it (`bytes_without_writing`), read and written, not cloned: the watcher hears of a clone. Tests make repositories of their own; a real one is only for `speed.sh`.
- **One exception:** `place.rs`, when the user opens a merge request or asks for its latest version. It fetches the request and its target branch, adds a worktree beside the repository, and moves that worktree only while it is clean and has no commits of its own. If the user has no copy of the project and says so, it makes one in the app's support folder (`projects/`). A request that is read in our folder goes on being read there, whoever else has its latest version. Never a branch, the user's files, their settings, `FETCH_HEAD`; hooks are off, because the code isn't the user's. Nothing else may write.
- **Two places outside of the support folder are written to**, when the user presses Install and has seen both: the skill in Claude Code's folder, and the link to the command. What isn't ours there is never touched: the skill has a sum of its text in it, so one that somebody changed, or put a link in the place of, isn't ours either.
- **A guide can't hide a change.** Each changed line is in one block; what the agent left out is in the last one, "Not in the guide". A guide is checked before it is shown: an address that leads nowhere, or lines in two blocks, and it is refused.
- **A command can't act for the reader.** It shows, explains and brings a guide. It never marks as read, never sends anything to GitLab, never takes the keyboard: while a comment is open it leads nowhere, and while the reader types a guide comes without its page. Only programs of the same user can ask.
- **A token stays in Swift**: in the Keychain, never in the core, on the disk or in a message, and goes only to the server it was given for, over https (http for this Mac alone), not after a redirect.
- **Only what the user presses is sent to GitLab**, and only what a review needs: comments (`comments.rs`), and a thread resolved or opened again, their own comment deleted, the request approved or that taken back (`acts.rs`). Nothing is ever merged, closed or assigned. A comment goes when the user presses Send, once, and never again by itself: without an answer it may be there, and the user is told so. A new thread goes only to a line that git finds in a version of the request GitLab knows; if it can't be found, nothing is sent. What was typed is never lost: it is kept with the reviews until it is sent, or is found among the threads, or the user deletes it. The rest may be asked for twice without harm, so without an answer it is only asked how things are. An approval names the commit that is here: GitLab refuses it if there is another by now. To delete takes two words. An answer counts only if it is about that: a page for signing in is none.
- **What was sent stays where it was written.** GitLab's answer has the thread, so it is there at once. Threads are asked for on opening, on coming back, after sending and every 30 s while the window can be seen; when they can't be got, those that are known stay, and it is said once. What somebody else wrote is shown, never run: a link leads only to a web page.
- **What isn't about a line is on the page "Discussion"**, the first row of a merge request's list: the description, the general comments, and threads whose file isn't here. It has no path (`TALK`), isn't counted among the files, and is never read or left out; the page "Guide" (`GUIDE`) is before it, the same way; a dot says that somebody wrote there since it was seen. A review still begins with the first file.
- **The guide stays when its links are followed** (`beside`): it stands at the left of the card, the code at the right, each with its own bar. The core says that it is wanted, the shell whether there is room for both (`divides`); the list gives way first. The link that was clicked stays at its height while the text gets narrower. The keys that scroll go to the one that was clicked last; all others are for the code.
- **What others see is away from what only changes the list:** to approve is in the menu of the dots at the request's name, not among the buttons under the list.
- **A thread is never moved in silence:** if its own line isn't there any more, it says so. On folded lines it is in their count.
- **Nothing jumps.** Folding, old code, all files, a change by the agent, the find strip, a comment that opens or grows, a thread that comes or gets an answer: the line and the row the reader looks at stay where they are on the screen. Only folded code never hangs under an empty top (nor does a text whose long lines aren't broken any more): if too little is left over the line to hold it there, or all that is left fits in the window, the code begins at the top. So does the list of files, whatever has changed it: it is held only as far as it could be scrolled by hand, so it never hides a folder there is room for.
- **Whole lines go sideways alone.** Without breaks (`W`, kept for each file) the text moves under what stays: numbers, bars, folded places, the box of a comment. Nothing is as wide as the text: rows are as wide as the window and draw what is seen of it. A step to a change shows its first changed word.
- **What was read of a request goes with it.** The review and the comments that aren't sent are also kept under the request's own name (`Request::name`), whatever folder it is read in. If its latest version is in another folder, the same window goes on there (`Follow`; `CatchUp` if a window has that folder already), and only files with another content are to be read again.
- **What was read isn't in the list** till it changes or somebody answers in it, nor are the folders that have nothing else, until the reader asks for it (`⇧R`). Steps go through what is in the list. A folder is marked with all that changed below it; a mark is of what a file contains, so one that isn't loaded yet gets it when it is (`reading`).
- **Read is kept for each block's part of a file**, by what changed in it. The file is read when all its parts are. By blocks, a change that belongs to another block is folded and says to which.
- **What is found is looked for anew each time**, in the files as the review has them: on the disk, or at the commit the range ends with. Nothing is indexed, nothing written. The texts are kept in memory while the reader goes on asking (`texts`), and each file is asked whether it is the same before every answer. They are read when ⌘ goes down, a word is chosen or a search opens, by four threads: more are slower. In a repository of 4,000 files a definition then takes 4 to 15 ms (35 if nothing was read yet) and a text less, and it has to stay so: a file is parsed only if its bytes say that the name may be defined there, and only the part around it. A place that only looks like a definition (`&mut Order`) can cost a whole long file, so `may_be_defined` has to be exact. `cargo run --release -p ravenglass-runtime --example ask` asks a repository and prints the times.
- **One clear answer is gone to, several are shown.** Never a guess in silence: if a name isn't defined in these files, it is said, with where it is used. An answer that comes after the reader went on is dropped.
- **Every place that is left is remembered**, also within a file: `⌘[` leads to the same line at the same height. A file that didn't change is grey and says so, wherever it is shown, and is in the list only while it is open.
- **Nobody's folders are searched.** Where a project is, the user is asked, once; only folders they opened or chose are looked at.
- The core decides, the shell draws. The shell tells where the reader is (`scrolled`) only when scrolling has settled, and calls `code.flush()` before anything that starts from that place.
- The main thread only draws. What takes time is done in the core's threads; a list makes the words of the rows that are seen.
- No git words where plain ones do. No editor, commits, old and new code in two columns.
- Every text the user sees is `tr("…")`: English in the code, Russian in `Localizable.xcstrings`. `macos/Resources/texts.py` fails if one is missing or not used.
- Comments say why, in plain words; no comment repeats the code.

## Look

The interface follows Islands, the look shared by our programs: `../islands`. Before any change in how something looks or moves, read `../islands/SKILL.md` and the parts of its guide the change touches.

- Sizes, colours, type and times come from its tokens (the Swift package `Islands`); none is written by hand.
- The theme at the start is Facets.
- A screen is ready when pictures of the running program, light and dark, pass `../islands/guide/checklist.md`.
- What this program does its own way: a changed file has a bar in place of an icon, green for new, blue for changed, coral for deleted, the same in every theme; in the list of files a `line` goes down from the arrow of each open folder, as in the code; comments in code are `dim`, not `faint`, because here they are read.
