<p align="center">
  <img src="docs/icon.png" width="104" height="104" alt="">
</p>

<h1 align="center">Ravenglass</h1>

<p align="center">Read what an agent changed. A native Mac app.</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/featured-image-dark.png">
    <img src="docs/featured-image.png" alt="Ravenglass: the changed files on the left, a whole file with its changes marked on the right, the old code of one change opened in place.">
  </picture>
</p>

Open a repository and agree to what it proposes: everything since the branch left main, with what isn't committed yet. Then press Space until you have read it all.

## ✨ Features

- **Whole files.** The changes are marked in the file, not cut out of it. `F` leaves only the changes, and `F` again brings the file back at the same place.
- **Old code in place.** `O` opens what was there before, for one change.
- **It keeps up.** While the agent writes, the list and the file change by themselves, and the line you read stays where it is. A file that changes after you have read it has to be read again.
- **It remembers.** Close it and open it again: the same review, the same place.
- **From what to what.** `⌘R` asks one question: the whole branch, what isn't committed, the last commits, or any two points.
- **It only reads.** Nothing in the repository is ever written.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/range-dark.png">
    <img src="docs/range.png" alt="Choosing since when to show the changes: the whole branch, what is not committed, or one of the last commits.">
  </picture>
</p>

## ⌨️ Keys

| | |
|---|---|
| `Space`, `⇧Space` | On through the whole review, and back |
| `J`, `K` | The next change, the previous one; after the last, the next file |
| `]`, `[` | The next file, the previous one |
| `↩` | Read; on to the next one that isn't |
| `R` | Read, or not |
| `O`, `⇧O` | The old code of this change, of all |
| `F` | Only the changes, or whole files |
| `A` | All files, or only the changed ones |
| `⌘R` | From what to what |
| `⌘P` | A file or a command |
| `⌘F` | Find in the file |

The keys work in any keyboard layout.

## 📦 Install

Take the `.dmg` from the [releases](https://github.com/f1nnix/Ravenglass/releases): a universal app for macOS 26 and newer.

To build it yourself, with Xcode 27 and rustup:

```bash
macos/build.sh       # for this Mac → macos/build/Ravenglass.app
macos/package.sh     # for both processors → macos/build/dist/Ravenglass-<version>.dmg
```

Checks, releases and the rest are in [CLAUDE.md](CLAUDE.md).
