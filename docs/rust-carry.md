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

## Merged into `main` after `rust` began at 466ec4b5, not yet merged into `rust`

- [ ] #491 An agent can propose a second agent, which New Task opens filled in. Worktrees, New Task, agents (#162, Ali)
- [ ] #495 Copy mode: a pane read, selected and copied from the keyboard. Terminal pane (#159, Ali)
- [ ] #495 Space is Quick Look in Files and Notes; ⌥↩ types the path. File tree (#163, Bahattin); notes (#180, Ali)
- [ ] #494 A low window's inspector comes back at the page's size; a locked page is said to be. Browser (#179, Bahattin)
- [ ] #494 A hover leaves the keyboard in the text. Editor (#164, Ali)
- [ ] #509 Joined, broken and moved lines keep their changes apart. Editor (#178, Ali)
- [ ] #525 The right object behind a Namespace column. Kubernetes page (#172, Ali)
- [ ] #525 A password in a URL masked where it stayed readable; a formula in an exported CSV cell made inert. Masking (#156, Bahattin), git readers (#157, Bahattin), databases (#173, Bahattin); shared answers `masking`, `git` will change
- [ ] #530 Quotes escaped whatever follows them; names in an INSERT quoted. Shell words (#156, Bahattin), databases (#173, Bahattin), API client (#176, Bahattin), Docker (#169, Bahattin), Kubernetes (#171, Ali), Terraform (#175, Ali), notes (#180, Ali), Activity (#177, Ali); shared answers `masking` may change
- [ ] #535 An agent's hidden write is asked about; credentials that stayed readable are masked. Masking (#156, Bahattin), databases (#173, Bahattin), API client (#176, Bahattin), Disk (#177, Ali), Kubernetes (#171, Ali); shared answers `masking` will change
- [x] #504 Tests only: no test leaves a plist in ~/Library/Preferences. Nothing to carry
