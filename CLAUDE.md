# CLAUDE.md

Ravenglass is a native Mac app for reading what an agent changed in a git repository. AppKit only, over a Rust core. It reads the repository and never writes to it.

## Where things are

- `core/`: the Rust core, Crux pattern.
  - `ravenglass-text`: lines, comparing two texts, code colours. Pure functions.
  - `ravenglass-app`: the state machine: what is open, read, folded, where the reader is. No files, no clock, no git; it asks for them as effects.
  - `ravenglass-runtime`: carries the effects out: git, files, the watcher, the store.
  - `ravenglass-ffi`: the bridge to Swift (UniFFI). The state goes over as a `Snapshot`, a file's text and marks as packed numbers.
- `macos/Sources/Ravenglass/`: the app. `ReviewWindow` holds the screen together, `CodeView` draws the file, `TreeView` the list, `PaletteView` what floats. `Script` drives it for the checks.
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

A scripted run has to have its own `RAVENGLASS_SUPPORT`, and keeps settings in memory, so it never touches the user's reviews.

## Releases

GitHub Actions (`.github/workflows/ci.yml`) runs the same checks on every push to `main` and keeps the disk image and the pictures with the run. A tag also makes a release of the image. Its first lines name the five secrets that signing and notarizing need; without them the image is signed for one Mac only.

To release: set `version` in `core/Cargo.toml`, build once so that `Cargo.lock` follows, commit, then `git tag v<version> && git push origin v<version>`.

## Rules

- **The repository is only read.** Git is run without optional locks, and nothing it runs may write. Tests make repositories of their own; a real one is only for `speed.sh`.
- **Nothing jumps.** Folding, old code, all files, a change by the agent, the find strip: the line and the row the reader looks at stay where they are on the screen.
- The core decides, the shell draws. The shell tells where the reader is (`scrolled`) only when scrolling has settled, and calls `code.flush()` before anything that starts from that place.
- The main thread only draws. What takes time is done in the core's threads; a list makes the words of the rows that are seen.
- No git words where plain ones do. No editor, commits, comments, two columns.
- Every text the user sees is `tr("…")`: English in the code, Russian in `Localizable.xcstrings`. `macos/Resources/texts.py` fails if one is missing or not used.
- Comments say why, in plain words; no comment repeats the code.

## Look

The interface follows Islands, the look shared by our programs: `../islands`. Before any change in how something looks or moves, read `../islands/SKILL.md` and the parts of its guide the change touches.

- Sizes, colours, type and times come from its tokens (the Swift package `Islands`); none is written by hand.
- The theme at the start is Facets.
- A screen is ready when pictures of the running program, light and dark, pass `../islands/guide/checklist.md`.
- What this program does its own way: a changed file has a bar in place of an icon, green for new, blue for changed, coral for deleted, the same in every theme; comments in code are `dim`, not `faint`, because here they are read.
