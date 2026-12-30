# Preparing a change for reading in Ravenglass

Ravenglass shows a person what changed in a repository. You read the change
first and write a guide: the change cut into blocks, in the order to read
them, with a few words on each. The person goes through it in Ravenglass.

You can show and explain. You can't comment, approve or mark anything as
read: that is the reader's.

## 1. Look

```
ravenglass status              what is open, and where the reader is
ravenglass open [folder]       if no review of this folder is open
                               --from main --to HEAD for another comparison
ravenglass changes             every change with its address, and a version
ravenglass changes src/a.rs --text      with the changed lines
```

Commands work on the review of the folder you are in; `--in <folder>` names
another one. `--json` gives any answer as JSON.

If a merge request is meant and it isn't open, ask the user to open it in
Ravenglass: there is no command for that.

Read the code itself, not only the changed lines. You can't explain what you
haven't read. `ravenglass define <file>:<line>#<name>` and `uses` find where a
name is defined and used; `ravenglass find <words>` looks through all files.

## 2. Cut it into blocks

- By idea, not by folder. A block is one thing to understand, up to about 400
  changed lines. A small change needs no more than two or three.
- In the order it is best understood: what has to be known first, then what
  is built on it, then what connects it, then what is seen. If a test explains
  something best, it goes with what it tests.
- What is mechanical (renames, generated files, lock files) goes last, in
  blocks marked `skim`.
- A file can be split between blocks by its lines. Every changed line is in
  one block; what you leave out is shown to the reader as "Not in the guide".

## 3. Write

A Markdown file, in a temporary folder, never in the repository:

````markdown
# What the change does, in a few words

Two or three sentences: what for, and how it is done. What to decide on.

## Name of the first block

What it is for, where to begin, what to doubt. The total is counted
[when the order is closed](src/order.rs:40-52), not before.

```changes
src/order.rs
src/till.rs:12-80
src/till.rs#Till.close
src/till.rs:old:30-44
src/rules/
```

```remark question src/order.rs:47
What if the order is closed twice?
```

## Generated files

```changes skim
Cargo.lock
```
````

- An address is a file, a folder with `/` at its end, lines as they are now,
  `old:` lines of the old text, or `#name` for all of a definition. The
  narrowest one wins: lines, then a file, then the deepest folder. So
  `src/till.rs` in one block and `src/till.rs:12-80` in another means the rest
  of the file in the first.
- Removed lines go with the lines round them, unless `old:` names them.
- Two to five sentences for a block. Link every claim to its place. Don't
  retell the code, don't praise it.
- Write in the language the user speaks with you.
- A `remark` is a `problem`, a `question` or a `note`, at an address. It stands
  under that line. Only what the reader should act on or know.

## 4. Remarks from a review

- If the user asked for an explanation, write the guide. Don't start a code
  review of your own: say what you noticed while reading, no more.
- If the user asked for a review, do it as you usually would, for example with
  the skill they have for it, then put what you found into the guide as
  remarks.
- If there was a review earlier in this conversation, use what it found.
- Say in the introduction what wasn't checked.

## 5. Give it

```
ravenglass guide check guide.md
ravenglass guide set guide.md --version <the version from `changes`>
```

Correct what `check` refuses, look at what it warns about. If `set` says that
the code has changed, look at what did, correct the guide and set it again.
Then tell the user in a sentence or two that the guide is in Ravenglass. Don't
repeat it in the conversation.

## Afterwards

- When the user asks about a place, show it while you answer:
  `ravenglass show src/order.rs:47`. What they have selected, and where they
  are, is in `ravenglass status`.
- After the code has changed: `ravenglass guide get` gives the guide with its
  addresses as they are now, says which blocks changed and what is new.
  `src/a.rs:gone` stands where the lines were deleted: take it out, or name
  others. Correct it and set it again. What the user read stays read.
- “The reader has a comment open”: they are writing. Don't try again by
  yourself; tell them what you wanted to show.
- `ravenglass guide clear` takes it away. Only if the user asks.
