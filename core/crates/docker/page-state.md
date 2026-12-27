# What a resource page's state shares

Docker's page is the first of the pages that list resources (Docker,
Kubernetes, then the databases and Activity). This note says which of its
state is the page's own and which every such page has the same way, so the
next page takes the shared part instead of writing it again. It is written
from the Swift app (`DockerPageModel`, `KubernetesPageModel`, `Sources/Overterm/ResourcePage/`)
and from what `overterm-docker` already holds.

## Shared: the same on every resource page

| State | Swift | In Rust now | What it is |
|---|---|---|---|
| The filter field's text, per section | `DockerPageModel.filters[section]`, `ResourceFilter<Key>` | `overterm_docker::filter::{Filter, Term, FilterKey, Comparison}` | words that all hold, `key:value`, `-` for not, `a\|b` for either, `>3` compared. The generic part is `Filter<K>`; a page brings its own `FilterKey` and what a term means for its rows. It lives in `overterm-docker` until a second page needs it, then moves to a crate both use (Kubernetes is next: its `KubeFilter` is the same with other keys). |
| Selection, several rows | `selection: Set<String>`, `imageSelection`… | — | ids, never row indexes: a list read again keeps what is selected; a row that went drops out of it. |
| Collapsed groups | `collapsed: Set<String>` | — | by group id (a compose project, a Testcontainers run, a namespace). |
| Sort and columns | `ResourceSort`, `ResourceTable`'s `columnsChanged` | — | one column and a direction per list; widths and order kept per list in the app's defaults, never in settings.json. |
| A row's verbs | `ResourceVerb`, `ResourceActionBar`, `ResourceVerbMenu` | — | one list for the detail's buttons and the right-click menu; a verb that can't be done is shown greyed with why, never hidden. |
| A write's question | `confirm`, `destroy`, `confirmTyped` (`WriteConfirmation`) | `Endpoint::confirmation_scope` | what it reaches (`Docker Desktop on this Mac · context desktop-linux`, a remote host first), the name typed for what can't be undone. |
| A read-only target | `DockerEngine.writeRefusal`, `KubeProxyFlags` | `Engine::set_write_refusal` | every method but GET/HEAD refused before it is sent, with the reason the settings give. |
| Busy rows | `busy: Set<String>` | — | a verb running on a row; the row says so and its verbs wait. |
| The page's error | `error: String?` | `DockerError { status, message }` | the server's own message (`HTTPResponse.errorMessage`, `overterm_net::Response::error_message`). |
| Read only while shown | `DockerModel.wants`, `KubernetesModel` follows | — | a list, a stats stream or a log is followed only while its page (or panel) is on screen in a window that shows; hidden, it stops and its last reading stays. |
| Logs | `LogFeed`, `LogFollower`, `LogsPane` | `overterm-logs` (`LogFeed`, `LogSource`, `follow`) and `LogChunk::lines` here | 5,000 lines, 1,000 a source, 16 MB, merged by time; the follower picks up after the last line it showed. Kubernetes' pod logs use the same crate. |
| Usage sampled while shown | `DockerUsageMonitor`, `KubeUsageRing` | `stats::{Usage, UsageReadings}` | one-shot reads set against the read before; a restart or a stop forgets the container. |
| The key sheet and command bar | `KeySheet`, `ResourceCommandBar` | — | a page lists its keys once; `?` shows them, `:` takes a command. |

## The page's own

| State | Why it isn't shared |
|---|---|
| Sections (Containers, Images, Volumes, Networks, Builds, Compose files, Apple containers) | each page has its own kinds. |
| Running only (`runningOnly`) | a Docker list's switch; Kubernetes says the same with `status:` words. |
| The engine and its runtime (`Endpoint`, `Runtime`, `Engine`) | Docker's: Kubernetes has contexts and a proxy instead. |
| Compose and Testcontainers groups (`compose::group`, `testcontainers::sessions`) | Docker's grouping; other pages group by their own owners. |
| A container's terminal, files, settings sheet, Scout's report | Docker's details. |

## Rules a new page keeps

- Nothing is read for a page that isn't on screen.
- Ids, not positions, for anything kept across a read.
- One list of verbs; greyed with a reason, never hidden.
- Every write asks first, and names what it reaches.
- Tests reach a fake server of their own (`overterm_docker::fake::FakeEngine`
  here), never a person's engine, cluster or database.
