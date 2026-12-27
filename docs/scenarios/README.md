# The Swift scenarios' checks, area by area

The Swift app has 134 end-to-end scenarios (`Sources/OvertermE2E`, 11,474
checks as counted here). They run inside the Swift app and read its objects, so none can
try the Rust app as it is: what they ask is carried over, not their code
(issue-tracker#188). Each file here is one area's, named by its issue, and
lists every one of its scenarios' checks with what becomes of them.

**Why here, a file an area.** An area's owner sorts and changes only their own
file, so two people never edit one list (the issue's rule: no shared list
file). They are under `docs/` and not in the scenario crate because nothing
builds from them: a change to a list rebuilds nothing, and a person looks for
what the app's tests ask among the docs, beside `testing.md`. The Rust
scenarios themselves live in `desktop/crates/e2e/src/areas/<area>/`, a file
each (`overterm-e2e`).

## How a file reads

Under each scenario, a row is one part of it: the Swift function that makes
those checks (a scenario's own, or a helper it calls, its checks counted once
per scenario), how many, and what becomes of them. The checks themselves are
listed under it, folded, as the Swift scenario says them. When a part's checks
go different ways, the row is split and says which.

| Sorted | Means | Where, or why |
|---|---|---|
| **kept** | a Rust scenario will ask it, without a screen | the scenario as `area::name` (`desktop/crates/e2e/src/areas/area/name.rs`) |
| **kept (window)** | the same, but only a real window can show it: a picture, the system's own drag, full screen, the title bar | the same |
| **unit** | a Rust test answers it already | the test, as `crate path::test`: `overterm-window src/tests/session.rs::a_window_comes_back` |
| **unit, to write** | a Rust test should, and none does yet | the crate, and what it should try |
| **dropped** | nothing will ask it | why: AppKit's own workaround, a Swift-only path, superseded by a rule that makes it impossible |
| — | not sorted yet | |

Counted by a script over the Swift sources (a `check("…")` and the like, each
scenario walked through the functions it calls), so a check written another
way can be missing; the counts are the script's. All of them, 27 December
2026: kept 9,548, kept (window) 111, unit 1,656, unit to write 10, dropped
149. Most are kept because the Rust app doesn't have the page yet, not
because nothing could answer them sooner: an area that writes a pure rule
moves its checks to unit.

## Fake servers until an area has its own

Rust fakes are in `core/crates/fakes` (an area its own module), or in the
area's crate where it made one first: Docker's engine is
`overterm_docker::fake`, a cluster's API server `overterm-kube-fake`. Until an
area has one, the Swift scenarios' own serve on the Mac:
`swift build --product OvertermFakes`, then
`.build/debug/OvertermFakes docker|kube --socket <path> [--tcp]` serves the
Swift scenarios' Docker engine or Kubernetes API server on that socket; it says
`ready <socket>` (and `tcp <port>`), stops when its standard input closes, and
starts empty, as the scenarios' fakes do. `overterm_fakes::swift` starts it
from a Rust test.
