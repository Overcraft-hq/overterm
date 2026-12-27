# To carry from `main`

The Swift app ships from `main` while the Rust one is written on `rust`. What
changes behaviour on `main` has to reach the Rust app too: this list holds it,
by area, until it does. An area isn't finished while its list has an open line.

- **Who writes a line**: whoever merges `main` into `rust`, for every pull
  request that came with it and changes what a person or an agent sees or gets
  (a fix, a new rule, a new word). Tests, CI and docs alone are left out.
- **Who closes it**: the area's owner (docs/rust.md; the issue it belongs to),
  ticking it in the pull request that ports it.
- **Shared answers** (docs/rust-answers.md) make many of these fail on their
  own: a changed answer in `Tests/Answers` is a line here too.
- If this list grows over two merges in a row, either Swift stops taking new
  features or this work stops (#151).

Each line: the pull request, what changed, the area and its issue, who.

## Merged into `main` after `rust` began at 466ec4b5, merged into `rust` at 57ea5a62

- [ ] #491 An agent can propose a second agent, which New Task opens filled in. Worktrees, New Task, agents (#162, Ali). Its setting `agents.startTasks` and its commands are in `overterm-settings` already (the shared answers brought them)
- [ ] #495 Copy mode: a pane read, selected and copied from the keyboard. Terminal pane (#159, Ali)
- [ ] #495 Space is Quick Look in Files and Notes; ⌥↩ types the path. File tree (#163, Bahattin); notes (#180, Ali)
- [ ] #494 A low window's inspector comes back at the page's size; a locked page is said to be. Browser (#179, Bahattin)
- [ ] #494 A hover leaves the keyboard in the text. Editor (#164, Ali)
- [ ] #509 Joined, broken and moved lines keep their changes apart. Editor (#178, Ali)
- [ ] #525 The right object behind a Namespace column. Kubernetes page (#172, Ali)
- [x] #525 A password in a URL masked where it stayed readable: `GitRemoteURL.withoutUserinfo` takes what isn't one address from its start as a text; `overterm-git` follows (#157, Bahattin)
- [ ] #525 A formula in an exported CSV cell made inert. Databases (#173, Bahattin)
- [x] #530 A word typed into a shell quoted as Swift's `ShellWord` does: `overterm-command-line::quote` (#156, Bahattin)
- [ ] #530 Quotes escaped whatever follows them; names in an INSERT quoted. databases (#173, Bahattin), API client (#176, Bahattin), Docker (#169, Bahattin), Kubernetes (#171, Ali), Terraform (#175, Ali), notes (#180, Ali), Activity (#177, Ali); shared answers `masking` may change
- [x] #535 Credentials that stayed readable are masked: Swift's `scrubCredentials` and the Rust `masking` crate are one rule now, the best of both, on `main` too (Masking, #156, Bahattin)
- [ ] #535 An agent's hidden write is asked about. Databases (#173, Bahattin), API client (#176, Bahattin), Disk (#177, Ali), Kubernetes (#171, Ali)
- [x] #504 Tests only: no test leaves a plist in ~/Library/Preferences. Nothing to carry
