# Guided reviews: the design

Status: built, except merge requests by command and what is under "Left for later".

An agent reads a large change first and writes a **guide**: the change cut into blocks, in the order to read them, with a few words on each and its remarks at their lines. The reader goes through it in Ravenglass. The agent talks to the program through a command, `ravenglass`, and learns how from a skill, `ravenglass-guide`.

Three promises hold it together:

1. **A guide can't hide a change.** Every changed line is in exactly one block. What the agent left out is in a last block, "Not in the guide", which is always shown.
2. **A command can't act for the reader.** It shows and explains. It never sends anything to GitLab and never marks anything as read.
3. **Every claim leads to code.** A link in a guide is an address that was checked when the guide came in.

## Addresses

One way to name a place, the same in commands, blocks and links:

| Address | What it is |
| --- | --- |
| `src/order.rs` | the file |
| `src/orders/` | everything in the folder |
| `src/order.rs:12`, `src/order.rs:12-40` | lines, as they are now |
| `src/order.rs:old:12-40` | lines of the old text, for what was removed |
| `src/order.rs#Order.total` | a definition, found as ⌘-click finds it |

In a block the narrowest address wins: lines, then a file, then the deepest folder. So `model.rs` in one block and `model.rs:136-183` in another means "the rest of the file" in the first. Removed lines go with the lines around them unless `old:` names them.

## The guide

A Markdown file: agents write it well, and it can be read anywhere. Two kinds of fenced block have a meaning, `changes` and `remark`. A `##` heading begins a block, and blocks aren't nested.

````markdown
# Search, and going to a definition

Two ways to get to code that isn't on the screen. Neither keeps an index.

## Going there, and back

```changes
core/ravenglass-app/src/seek.rs
core/ravenglass-app/src/model.rs
```

Every place that is left is remembered [before the next one is shown](core/ravenglass-app/src/model.rs:847-848).

```remark question core/ravenglass-app/src/model.rs:773-775
A place whose line is gone keeps its old number. Is that near enough?
```

## The palette

```changes
core/ravenglass-app/src/model.rs:136-183
core/ravenglass-app/src/model.rs:1175-1316
macos/Sources/Ravenglass/PaletteView.swift
```

## Carried over to Swift, and words

```changes skim
core/ravenglass-ffi/
core/Cargo.lock
```
````

- `changes skim`: the agent thinks a glance is enough (renames, generated files, lock files). The reader sees that this is the agent's opinion, and the lines still count as unread.
- `remark` is a `problem`, a `question` or a `note`, at an address.

**The check.** `guide check` and `guide set` refuse a guide if two blocks claim the same lines, or if an address leads nowhere. They warn about lines in no block, and about blocks over 400 lines that aren't `skim`. Errors name ranges, not single lines.

**Lines that were deleted.** With their old numbers they would name other code, and nobody would see it. So `guide get` writes `src/a.rs:gone` there, and a guide with that is refused till somebody has looked at it.

**Tried on a real change**, the one that added search (44 files, 5,012 changed lines), with a throwaway script. The guide was 2.3 KB. Two files had to be split between blocks, one of them three ways, so blocks of whole files wouldn't do. The check found a file that had really been forgotten. It also changed two rules: the deepest folder wins, and errors are given as ranges.

## Reading it

- **The list has two orders**, files and blocks; `B` switches. A block is a row with its number, title and lines left, and opens to its files. The order of blocks is the order of steps: space, `J`, `K` and `↩` go through the change as the guide does.
- **The page "Guide"** is the first row, as "Discussion" is: the introduction, then the blocks with their words. It says that an agent wrote it.
- **A link opens the code beside the page.** The words that were clicked stay where they are, and the next link changes only the code. The page stays there, whatever is read next, till it is put away (`⇧B`, or its button); its row in the list shows it alone again, and so does `⌘[` from the first link. Going on with the keys from the end of the page is no link: the code then has all the room. In a window under 700 points there is no room for both, and a link leads to the code alone.
- **In a file that is in several blocks**, the changes of the others are folded, with their count and their block's title: "28 changed lines in “The palette”". They open where they are.
- **Read is kept for each block's part of a file**, by its content. A file is read when all its parts are, and marking the file marks them all. After the agent changes something, only the parts with other lines are to be read again.
- **A remark stands under its line** like a thread, and says that it is the agent's. "Comment…" puts its words into the comment box, where the reader changes them and presses Send, or doesn't. "Dismiss" takes it away.

**When the code changes**, parts are found again by their lines, as the way back is now. New changes go to "Not in the guide", and a block says that it changed since it was written. The agent gets the guide with its present addresses (`guide get`), corrects it and sets it again; what was read stays read.

A guide is kept with the review in the support folder, and for a merge request under the request's name too. It is never written into the repository.

## The command

Words for people, `--json` for programs. It works on the review of the current folder's repository; if several are open, it lists them and asks for `--in <folder>`, and never guesses.

| Command | What it does |
| --- | --- |
| `ravenglass open [folder] [--from A] [--to B]` | opens a review, starts the program if needed |
| `ravenglass open <link or !12>` | asks for a merge request, see below; not built |
| `ravenglass requests` | open merge requests; not built |
| `ravenglass status` | open reviews; for each: folder, range, request, what is read, where the reader is, what is selected |
| `ravenglass changes [--text]` | the changes the review shows, with addresses, sizes and the names around them, and a `version` |
| `ravenglass show <address>` | goes there; `⌘[` leads back |
| `ravenglass find <words> [--changed]` | lines with these words |
| `ravenglass define <address>`, `uses <address>` | where a name is defined, or used |
| `ravenglass guide check\|set <file or ->` | checks a guide, or checks and shows it |
| `ravenglass guide get`, `guide clear` | the guide with its present addresses; takes it away |
| `ravenglass skill install\|remove\|status\|print` | the skill, see below |

`guide set --version V` is refused if the code has changed since `changes` gave that `version`, with the files that did. Exit codes: 0 done, 1 refused (with the reasons), 2 wrong use, 3 the program isn't running, 4 it waits for the reader (only for merge requests, so not used yet).

**A merge request is opened by the reader.** Opening one fetches it and may add a worktree, which today happens only when the user asks. So the command brings the request up in a window with an Open button, and ends with 4 until it is pressed. One that is already open is shown at once.

**What there is no command for:** to comment, resolve, approve, delete, mark as read, change settings, or read a token.

### How it is connected

- A socket in the support folder that only this user can open. No port, so no web page can reach it.
- One JSON object a line, with the version of the protocol in each: `{"v":1,"do":"show","in":"/…/shop","at":"src/order.rs:12"}` → `{"v":1,"ok":true}` or `{"v":1,"ok":false,"code":"nowhere","say":"…"}`.
- The bridge holds the socket (`ravenglass-ffi/src/command.rs`) and asks Swift only for the windows. No token goes through the socket.
- The command is a small Rust program in `Ravenglass.app/Contents/Helpers/ravenglass`. It can't be beside the program itself: `Ravenglass` and `ravenglass` are the same name on most Macs' disks.

### What it does while the reader types

- A comment is open: `show`, and `open` with another range, are refused with `writing`. To go elsewhere would close its box, and the next letters would be taken for keys.
- They type anywhere else: a first guide comes without its page, and only says that it is there.

### What a guide may do on the screen

The code under review may be a stranger's, and may have talked the agent into something. So a guide is shown, never run: links lead to addresses in this review or to web pages, pictures aren't loaded, and it can be 1 MB at most. A text with over a hundred quotes in each other is shown as it was written.

## The skill

`ravenglass-guide` teaches Claude Code to write guides. It works beside `/code-review` and doesn't replace it: that one looks for mistakes, this one explains and puts in order.

| The user asks for | Claude Code |
| --- | --- |
| an explanation, a walk through a change | writes the guide |
| a review, to be read in Ravenglass | does its usual review, then writes the guide with the findings as remarks |
| a guide, after a review in the same conversation | uses the findings that are there |

A guide alone never starts a code review by itself; that costs time and tokens nobody asked for.

What is installed is only a few lines, `~/.claude/skills/ravenglass-guide/SKILL.md`:

```markdown
---
name: ravenglass-guide
description: Prepare a change for reading in Ravenglass, the Mac app for reviewing changes. Groups a branch, a merge request or a large diff into blocks in the order to read them, explains each, and puts review findings at their lines. Use when asked to explain, walk through, group or guide a review, or to show a code review's findings in Ravenglass.
allowed-tools: Bash(ravenglass *)
metadata:
  ravenglass-skill: "1"
---
Run `ravenglass skill print` and follow the guide it prints: it comes from the
installed Ravenglass and fits its commands. If the command isn't found, say
that Ravenglass has to be installed or opened once, and stop.
```

The real instructions come from the program, so they never fall behind it. Rex does the same. `allowed-tools` spares the user a question for every command; that is safe only because no command acts for them.

What `skill print` says, in short:

1. `ravenglass status`, then `ravenglass changes --json`. Read the code itself, not only the changed lines.
2. Cut by idea, not by folder. One block is one thing to understand, up to about 400 lines.
3. Order by what has to be known first: data, then what works on it, then what connects it, then what is seen. A test goes with what it tests if it explains it.
4. Put what is mechanical into `skim` blocks, last.
5. For each block: what it is for, where to begin, what to doubt. Two to five sentences, every claim linked. Don't retell the code, don't praise it.
6. Put findings in as remarks. Say what wasn't checked.
7. `ravenglass guide check`, correct, `ravenglass guide set --version …`.
8. If the user asks about a place, `ravenglass show` it while answering.

### The program suggests it

- **When:** a review of 15 files or 400 changed lines and more is opened, `~/.claude` is there, and the skill isn't.
- **How:** one quiet row under the list: "Claude Code can explain large changes", with "Install the Skill…" and "Not Now". It covers nothing and moves nothing. After "Not Now" it doesn't come again.
- **At any time:** "Install the Claude Code Skill…" in the program's menu and in the palette. Once it is there, the same place removes it.
- **Before anything is written**, it says what will be: the skill's folder, and a link to the command in the first of `/opt/homebrew/bin`, `/usr/local/bin` and `~/.local/bin` that is there and can be written to. Nothing asks for a password.
- **What isn't ours isn't touched:** if there is another skill or command of that name, it says so and leaves it.
- Running sessions of Claude Code find the skill by themselves, without a restart.

## In what order to build it

Each step is of use alone.

1. **The command**: the socket, `status`, `changes`, `show`, `open` for a folder, `find`, `define`, `uses`.
2. **The guide**: its text and check (`ravenglass-guide`, a crate of pure functions), the page, blocks in the list, what is read by parts.
3. **The skill** and its suggestion.
4. **Remarks**, and a comment made from one.
5. **Merge requests** by command. Not built: a merge request is opened in the program, then all commands work on it.

Left for later: `ravenglass://` links for explainers kept elsewhere (they would only show a place in a review that is open), and a question from the reader back to the agent.

## To be tried before it is relied on

- Whether Claude starts `/code-review` by itself when this skill calls for it. Claude Code's documentation doesn't say. If it doesn't, the skill asks the user to type it.
- Where the skill goes if Claude Code's folder was moved with `CLAUDE_CONFIG_DIR`. The program can't see that setting; `ravenglass skill install`, run in a terminal, can.
