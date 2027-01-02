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
- [x] #495 Copy mode: a pane read, selected and copied from the keyboard: `copying` and `pane::copy_mode` in `overterm-terminal` (#159, Ali)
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

## Merged into `main` as 2.0.4's last and 2.0.5's first, merged into `rust` at 39dd95f4

- [x] #551 A command is seen behind a wrapper's path, in `eval`, `chamber exec` and `find -exec`, over lines that end in a backslash; comments where a shell has them: `overterm-command-line`, `overterm-terraform` (#175, Ali)
- [x] #551 A manifest that an error quotes is cut from its text before it is shown: `overterm-kube-rows::manifest` (#171, Ali)
- [ ] #551 The same in a condition, an event and a list, for people and agents. Kubernetes page (#172, Ali)
- [x] #551 What Terraform's files, stream, diagnostics and lock say, and a write behind Terragrunt's words, a flag's value or a variable: `overterm-terraform` (#175, Ali)
- [ ] #551 An agent's prompt of several lines is read line by line (`overterm-agents`), and its tab marked. Terraform (#175, Ali)
- [x] #567 One rule for credentials in a text, in both apps: `overterm-masking` (#156, Bahattin)
- [x] #584 A name in settings.json over two lines is no edit in place; found by the Rust side's own test: `overterm-settings`
- [ ] #570 An answer to an agent is one key press, and no Return goes to a question that nobody has seen; a card shows the whole command that it offers to allow, without its passwords. `overterm-agents` has the rules; what types and what shows them: Inbox, overview, notifications (#162, Ali)
- [ ] #570 A write that waits for a person's yes keeps its tab's mark while its agent works. Window (#162, Ali)
- [x] #570 Prices by exact name, a long request's own; Codex's limits as written last, a repeated count and a fork's lines counted once; a budget said for who spent it; a limit said once a window: `overterm-usage` (#184, Ali)
- [x] #570 Tab Info prices a cache that Claude keeps for an hour as one: `overterm-usage`'s sum, as everywhere (#184, Ali)
- [ ] #570 A container made while the list is read is seen. Docker (#169, Bahattin)
- [x] #570 A cell that only names a manifest's field is read whole, and a manifest that Go printed is cut from a message: `overterm-kube-rows::manifest` (#171, Ali)
