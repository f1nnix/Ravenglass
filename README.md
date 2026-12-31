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
- **Blocks.** Thin lines show how deep the code is. `Z` folds the function you are in, `⇧Z` all of them; the count that is left says how many changes are inside.
- **Long lines.** They are broken to fit the window. `W` leaves them whole in this file, as you may want to read a table in Markdown, a log or data: the text then goes sideways, and its numbers stay. The file remembers it.
- **To the definition, and back.** Hold `⌘` and click a name: you are where it is defined, also when that file didn't change. Such a file is grey in the list and says so over the code. `⌘[` brings you back to the very place you left. A click on a definition leads to where it is used. If several places fit, you choose. There is no language server and no index, so nothing has to be set up or waited for; where the code alone doesn't say which one is meant, the likeliest is first.
- **Search.** `⌘P` finds a file by some letters of its name, and if no file is called so, the lines that have these words. `⇧⌘F` goes to the lines at once. `⇥` switches between the files that changed and all of them.
- **Guides.** A large change doesn't say where to begin. An agent can read it first and write you a guide: the change cut into blocks, in the order to read them, with a few words on each and links to the lines it speaks of. A link opens the code beside the guide, so you go on reading where you were; `⇧B` puts the guide away and brings it back. `Space` then goes through the change as the guide does, and a file that belongs to several blocks shows each part in its own. What the agent left out is in the last block, so a guide can't hide anything. `B` goes back to the list of files. See [below](#-a-guide-by-claude-code).
- **It keeps up.** While the agent writes, the list and the file change by themselves, and the line you read stays where it is. A file that changes after you have read it has to be read again.
- **What you have read is out of the way.** It leaves the list, and so does a folder with nothing else in it: what you see is what is left. `⇧R` brings it back.
- **Folders.** A right click on a folder marks all that is in it as read: the tests, say, if you don't read them. `E` closes all folders of the list, and opens them again.
- **It remembers.** Close it and open it again: the same review, the same place.
- **From what to what.** `⌘R` asks one question: the whole branch, what isn't committed, the last commits, or any two points.
- **Merge requests.** `⇧⌘M` lists those of your GitLab, your own server or gitlab.com: the ones that wait for your review first. The one you choose opens in a folder of its own, a worktree beside your repository, and is read like everything else. What you were doing stays as it was.
- **Comments.** In a merge request, the number of the line under the pointer gives way to a plus: write there, and the comment goes to that line in GitLab, in your name. `C` does the same from the keyboard. What you haven't sent yet is kept at its line.
- **Threads.** What was said at GitLab stands under its line. You can answer there, resolve a thread or open it again, and change or delete what you wrote. It keeps up by itself: new answers come while you read, and a file you have read comes back to the list when somebody answers in it. If the code has changed since, a thread stays at the line that took the place of its own. A resolved one is folded into a row, and a bubble in the list marks the files with open ones.
- **Discussion.** The first row of a merge request's list is a page of its own: what its author wrote about it, and what was said about all of it rather than about a line. You can write and answer there too. A dot in the list says there is something new. `D` opens it.
- **Approval.** The three dots beside the name of the merge request have it, and take it back. What is approved is the version you have read: if there is a newer one, you are told so.
- **It only reads.** Nothing in your files, branches and commits is ever written. The one thing it adds is what you asked for: the commits of a merge request, and its worktree. What it sends to GitLab is what you press: a comment, a resolved thread, an approval.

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
| `⌥R` | All that changed in the folder of this file is read, or not |
| `⇧R` | Show or hide the files that were read |
| `O`, `⇧O` | The old code of this change, of all |
| `Z`, `⇧Z` | Fold the block, or all of them; again to unfold |
| `F` | Only the changes, or whole files |
| `W` | Leave long lines whole in this file, or break them; `←`, `→` go sideways |
| `A` | Show or hide the files that didn't change |
| `E` | Close all folders of the list, or open them |
| `D` | The discussion of a merge request |
| `B`, `⇧B` | The list by the guide's blocks or by files; the guide beside the code, or away |
| `C` | Comment on the line, or in the discussion on the whole merge request; `⌘↩` sends it, `⇧⌘↩` in an answer also resolves the thread, `Esc` puts it away |
| `⌘R` | From what to what |
| `⇧⌘M` | Open a merge request |
| `⌘`-click | Where the name is defined; on a definition, where it is used |
| `G`, `⇧G` | The same for the selected name: its definition, its uses |
| `⌘[`, `⌘]` | Back to where you were, and on again |
| `⌘P` | A file, a command or a text |
| `⇧⌘F` | Find a text in the files |
| `⌘F` | Find in the file |

The keys work in any keyboard layout.

## 🧭 A guide by Claude Code

Ravenglass has a skill for Claude Code. When a large change is open, it offers to install it, once; the command is also in the menu Ravenglass, and there it can be removed again. Before anything is written, you see what and where: the skill in Claude Code's folder, and a link to the command `ravenglass`, which is in the app.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/guide-dark.png">
    <img src="docs/guide.png" alt="A guide: the change cut into blocks on the left, what each is for on the right, with links to the code and remarks.">
  </picture>
</p>

Then ask Claude Code, in the folder of the review: "Make me a guide to this change". Your usual skill for reviews works together with it: what it finds stands as remarks under the lines they are about. In a merge request you can make a comment of a remark; it goes into the box as if you had typed it, and nothing is sent before you press Send. While you read, ask about any place, and Claude shows it to you in Ravenglass.

The command works without Claude Code too, for any agent or script:

```sh
ravenglass status                      # what is open, and where you are
ravenglass changes                     # what changed, with addresses
ravenglass show src/order.rs:40-52     # go there
ravenglass guide set guide.md          # check a guide and show it
ravenglass help                        # all the rest
```

It only shows and explains. It can't mark anything as read, comment or approve: that is yours. The app listens to programs of your own user on this Mac, not to the network. How a guide is written is in [docs/guides.md](docs/guides.md).

## 🦊 GitLab

The first `⇧⌘M` asks for the address of your GitLab and an access token with the scope `api`; it opens the page where one is made. With `read_api` you can read the code and the threads, but not write. The token is kept in the Keychain and sent only to that server, over https. **GitLab Accounts…** in the menu adds another server or signs out.

The list has what is open in the project of the folder you are in, what you are asked to review, and what is yours. A pasted link works too, also for a request that is already merged. The first request of a project asks whether you have a copy of it on this Mac. If you do, choose its folder: the request goes into `<your folder>.worktrees/mr-<number>`. If you don't, Ravenglass fetches the project into `~/Library/Application Support/Ravenglass/projects` and puts the request there. Either way it uses your own Git settings, and doesn't ask again. A project you have already opened is known without the question. **Get the Latest Version** in the Review menu brings what was pushed since; what you have read and hasn't changed stays read. It doesn't touch a worktree where you changed something. If you read the request in a worktree of your own, that one stays as it is: the latest version goes into the request's own folder, and the same window goes on there with everything you have read.

Threads are asked for when a request is opened, when you come back to the program, and every half a minute while its window can be seen. Pictures in a description or a comment open in the browser.

A worktree you don't need any more goes with `git worktree remove`.

## 📦 Install

Take the `.dmg` from the [releases](https://github.com/f1nnix/Ravenglass/releases): a universal app for macOS 26 and newer.

To build it yourself, with Xcode 27 and rustup:

```bash
macos/build.sh       # for this Mac → macos/build/Ravenglass.app
macos/package.sh     # for both processors → macos/build/dist/Ravenglass-<version>.dmg
```

Checks, releases and the rest are in [CLAUDE.md](CLAUDE.md).
