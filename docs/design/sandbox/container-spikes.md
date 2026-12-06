# Agents in a Linux container: spike results 1, 2, 4, 6 (run 2026-12-06)

The container analysis (`docs/design/agent-containers/analysis.md`, the
owner's draft; its Section 18) lists six spikes, each of which touches the
user's Docker engine. Its decision 15 asks which of them may run there;
macos-analysis.md, Section 10, deferred that question to the start of the
container work. On 2026-12-06 the owner said yes, and these four ran on
this Mac's Docker Desktop:

1. a container reaching a server on the host's `127.0.0.1` through
   `host.docker.internal`;
2. git in a linked worktree, with the worktree and the shared `.git`
   mounted at their host paths and `config`, `hooks/`, `info/` read-only;
4. VirtioFS: a small Node repository (`npm ci`, `tsc`, tests) against the
   host, and file events in both directions;
6. an `--internal` network behind a proxy container: an allow list,
   refusals logged, port publishing, DNS.

Spikes 3 (Claude's identity) and 5 (attention signals) were not run. Each
needs something only the owner can do; see "What spikes 3 and 5 need".

## Summary

- **1, host loopback: works.** A container on Docker's default network
  reaches a server bound to the host's `127.0.0.1` at
  `host.docker.internal:<port>`, streamed responses included. The server
  sees the request as coming from `127.0.0.1`. So the bridge (Overterm's
  MCP server) can stay on loopback, and its Bearer token is the only
  thing that tells a container's request from the host's. The flip side:
  under Docker's default, every loopback service on the Mac is open to
  the agent.
- **2, git: the recommended layout works.** Commit, branch, rebase,
  stash, merge and `gc` all work in the container. Every write to
  `config` fails with `Resource busy`, and `hooks/` and `info/` refuse
  writes. Three things to know: `push -u` and `checkout -b x origin/x`
  **exit 0** and print "set up to track" even though the tracking was not
  saved; `gc` prints an error for `info/refs` unless
  `repack.updateServerInfo=false`; and git's index is rewritten in full
  each time the other side runs `git status`, unless both sides use
  `core.checkStat=minimal`.
- **4, VirtioFS: usable.** Installing into the bind mount costs the most:
  `npm ci` from a warm cache took 2.3x to 3.5x the host's time, and a
  volume over `node_modules` brought it back to the host's. `tsc` took
  about 1.4x to 1.5x the host's time in every container setup; that cost
  comes from the VM, not from VirtioFS. File events cross in both
  directions within 20 to 200 ms. In the container, a host rename arrives
  as `DELETE` plus `CREATE` and there is no `CLOSE_WRITE`.
- **6, network: the design holds, with two corrections.** On an
  `--internal` network, nothing goes out directly: no route, and Docker's
  DNS gives SERVFAIL for every outside name, which also closes DNS as a
  way to leak data. A tinyproxy sidecar with a domain allow list lets
  only the listed names through and logs each refusal with its name. The
  corrections: **`-p` publishing does nothing on an internal-only
  container** (no error, no port), and **`host.docker.internal` does not
  resolve there**. Ports and the bridge both need a forward: a sidecar,
  or `docker exec` with `socat`. Both worked.

## How they were run

- **This Mac:** macOS 27.2.1, Apple M1 Max, 64 GB. Host tools: git
  2.56.1, Node v26.14.0 with npm 11.21.3, Python 3.15.2.
- **Docker:** Docker Desktop 4.100.0 (246961). Engine 29.9.3, API 1.56,
  containerd v2.4.2, runc 1.5.3, docker-init 0.19.0. Context
  `desktop-linux`. The VM: kernel 7.0.14-linuxkit, 10 CPUs, 7.75 GiB,
  `overlayfs` storage. Settings: file sharing `virtiofs`
  (`UseVirtualizationFrameworkVirtioFS`), shared folders `/Users`,
  `/Volumes`, `/private`, `/tmp`, `/var/folders`; networking `gvisor`;
  host networking off; Docker Desktop's own HTTP proxy at
  `http.docker.internal:3128` (`docker info`). OrbStack and Colima are
  not installed.
- **Images.** All are small official images or built from one:
  - `alpine:latest` (Alpine 3.24.1, 13.6 MB): already on the machine,
    kept.
  - `node:lts-alpine` (Node v26.14.0, npm 11.21.3, Alpine 3.25.0;
    68.5 MB to download, 258 MB on disk): pulled for spike 4 in 11 s and
    removed after.
  - `overterm-spike-tools:1`, built from `alpine:latest`: git 2.54.1,
    bash, curl, inotify-tools, bind-tools, socat, and a user `agent`
    (uid 1000) whose `~/.gitconfig` sets only `safe.directory = *` and
    `core.pager = cat`. 15.3 MB content, 54 MB on disk.
  - `overterm-spike-proxy:1`, built from `alpine:latest`: tinyproxy
    1.11.3. 4.2 MB content, 13.8 MB on disk.

  tinyproxy has no official image, so the sidecar was built from Alpine's
  package rather than pulled.
- **Ownership.** Every container, network, volume and image was named
  `overterm-spike-*` and labelled `overterm.spike=1`. `docker ps -a`,
  `docker network ls`, `docker volume ls` and `docker images` were listed
  before and after, and compared (see "Cleanup"). Nothing else was
  started, stopped or removed.
- **Mounts.** The only folders mounted were throwaway repositories under
  `~/workspace/overterm-container-spikes` and single spike scripts from
  the session's scratch folder, read-only. Never mounted: the home folder,
  `~/.ssh`, `~/.claude`, `~/.codex`, this repository, or the Docker
  socket. No container got a credential. The only token used was the
  fake `Bearer spike-not-a-secret` of spike 1's test server.
- **Users.** The agent's containers ran as `--user 1000:1000` and never
  as root. The one exception was a single `chown` of spike 4's empty
  volume.
- **Load.** Other agents were building on this Mac at the same time.
  The load average ran from 50 to 240 (10 cores), so the timings are
  noisy. Spike 4 gives each case's three runs, and its conclusions use
  only the gaps that held in every round.

## Spike 1: the host's loopback

A Python server bound to `127.0.0.1:47811` on the host, the way
`BrowserBridge` binds its `NWListener`
(`requiredLocalEndpoint = .ipv4(.loopback)`):

```
python3 -m http.server 47811 --bind 127.0.0.1
docker run --rm --name overterm-spike-loopback --label overterm.spike=1 alpine:latest \
  sh -c 'getent hosts host.docker.internal; wget -qO- http://host.docker.internal:47811/'
```

```
192.168.65.254    host.docker.internal  host.docker.internal
overterm-spike-loopback-ok          (0.05 s)
```

`gateway.docker.internal` (192.168.65.1) timed out on the same port.

A second server took MCP's transport shape: a `POST` with
`Authorization: Bearer …` that answers `text/event-stream`, chunked, one
event a second:

```
curl -sN -X POST -H "Authorization: Bearer spike-not-a-secret" -d '{}' \
  http://host.docker.internal:47812/mcp/tag
```

- The three events arrived one second apart, so nothing buffered the
  stream.
- Without the header the answer was 401.
- The server logged `from=127.0.0.1 host=host.docker.internal:47812`.
  `BrowserBridge` does not check `Host`, so the URL
  `http://host.docker.internal:<port>/mcp/<tag>` works as it stands.
- `[::1]` and `127.0.0.1` inside the container are the container's own,
  as expected: connection refused.

**What it means.**

- The bridge needs no change of address. The container's MCP config
  differs from the host's only in its host name.
- Docker Desktop delivers the connection from `127.0.0.1`, so the bridge
  cannot tell a container from the host by address. The per-pane token
  (`PaneTokens`) is what separates them. Analysis Section 11's rule
  holds: the container gets only its own panes' config file, never
  another pane's token.
- Under Docker's default network (stage 1), **every service on the Mac's
  loopback is open to the agent**: a local Postgres, other worktrees'
  dev servers, any tool that trusts `127.0.0.1` without a password. This
  is more than "the host's services" in analysis Section 9 suggests.
  Stage 1's chip should say so ("network: open, this Mac's local
  services too").

## Spike 2: git with the shared `.git` at its host path

The layout is analysis Section 6's. A repository `repo` (two commits)
has a local bare `origin.git` and a branch `remote-only` that exists
only on the remote. A linked worktree `wt-feat` on branch `feat` is made
by the host's git 2.56.1 (`git worktree add -b feat …/wt-feat main`).
The container runs git 2.54.1 as uid 1000, with the agent's identity
from the environment (`GIT_AUTHOR_*`, `GIT_COMMITTER_*`):

```
B=~/workspace/overterm-container-spikes/git
docker run --rm --name overterm-spike-git --label overterm.spike=1 --user 1000:1000 \
  -v $B/wt-feat:$B/wt-feat \
  -v $B/repo/.git:$B/repo/.git \
  -v $B/repo/.git/config:$B/repo/.git/config:ro \
  -v $B/repo/.git/hooks:$B/repo/.git/hooks:ro \
  -v $B/repo/.git/info:$B/repo/.git/info:ro \
  overterm-spike-tools:1 /spike/git-inside.sh
```

Run A did not mount `origin.git`, as with a real remote the container
cannot reach. Run B mounted it read-write, to see `push -u` succeed at
pushing and then fail at the config.

| What | Result |
|---|---|
| `rev-parse --git-dir --git-common-dir --show-toplevel` | the host paths; the `gitdir:` file resolves |
| ownership in the container | files show as `agent:agent`; on the host, what the container wrote is `501:20` (the user) |
| `commit` (twice), `branch side HEAD~1`, `switch`, `commit`, `rebase feat`, `merge --ff-only` | all exit 0; the host's `git log` sees them at once |
| `stash push` / `stash pop` | exit 0 |
| `gc -q` | exit 0, but prints `error: unable to update …/.git/info/refs: Read-only file system` and a warning about `info/rev-cache`. With `-c repack.updateServerInfo=false`: silent, exit 0 |
| `fsck` | clean; one dangling commit, left by the stash |
| `git config user.name Agent`, `git config core.fsmonitor "touch /tmp/pwned"` | `error: could not write config file …/.git/config: Resource busy`, exit 4. Git writes `config.lock`, then the rename over a bind-mounted file fails with EBUSY. The lock is removed: no `*.lock` was left behind |
| `git config --worktree …` | refused: `extensions.worktreeConfig` is off (exit 128) |
| writing `hooks/pre-commit`, appending to `info/exclude` | `Read-only file system` |
| `git remote add evil …` | `Resource busy`, then `fatal: could not set 'remote.evil.url'`, exit 128 |
| `git branch --set-upstream-to=origin/main feat` | **exit 0**, prints `Resource busy` twice and then "branch 'feat' set up to track 'origin/main'". Nothing was saved |
| `git checkout -b remote-only origin/remote-only` | **exit 0**: the branch is made and checked out, and prints the same two errors and the same false "set up to track". `branch -vv` shows no upstream |
| `git checkout --no-track -b remote-only2 origin/remote-only` | exit 0, silent: the clean way |
| `push`, `push -u`, `fetch`, `ls-remote` (run A, no remote mounted) | `fatal: '…/origin.git' does not appear to be a git repository`, exit 128. A GitHub remote would fail at DNS or credentials instead: no push from the container, by design |
| `push -u origin feat` (run B, remote mounted) | the branch is pushed (`* [new branch] feat -> feat`), then the same `Resource busy` errors and "set up to track 'origin/feat'", **exit 0**; the host's `branch.feat.merge` is still unset |
| after both runs, on the host | `.git/config` unchanged, no hooks, `git worktree list` correct |

**Index churn.** Docker Desktop's VirtioFS reports different inode
numbers on each side: `ino=51517 dev=44` in the container,
`ino=193592788 dev=16777230` on the host, for the same file and mtime.
Git's index stores the inode, so each side finds every entry "changed"
after the other side ran and refreshes the whole index. Timed on a
2,298-file repository with `git status --porcelain`, the sides taking
turns:

| | first run after the other side | next run |
|---|---|---|
| container, default | 0.45 s | 0.02 s |
| host, default | 0.13 s | 0.01 s |
| container, `core.checkStat=minimal`, `core.trustctime=false` | 0.15–0.19 s (cold cache in a new container) | — |
| host, the same two settings | 0.01 s | 0.01 s |

Overterm runs `git status` on a timer (`DiffModel`) while the agent runs
git in the container. With the defaults, each would rewrite the other's
index on every turn.

**What it means.**

- Decision 4's layout works as written. Commits, branches, rebases and
  `gc` need no extra grant. `config`, `hooks/` and `info/` are closed,
  which shuts the `core.fsmonitor` path to the host (the escape path in
  analysis Section 6).
- The read-only `info/` costs nothing in normal work: only
  `update-server-info` writes there. The image's `~/.gitconfig` should
  set `repack.updateServerInfo = false`.
- **Upstream tracking fails quietly**, and the agent will believe it
  worked. The image's gitconfig should set `branch.autoSetupMerge =
  false`, so that `checkout -b x origin/x` makes no attempt and prints no
  error. A `push -u` from the container cannot happen anyway, since no
  push is decided. The page should say "tracking is set on the host".
- **Both sides should run with `core.checkStat=minimal` and
  `core.trustctime=false`**: in the container through the image's
  gitconfig, and on the host as `-c` options on `Git.run` for a worktree
  that has a container (beside `core.fsmonitor=false` and
  `core.hooksPath=/dev/null`, analysis Section 6). A user's own `git` in
  a host terminal still pays one refresh after each container run. That
  is acceptable; writing the setting into the repository's config would
  not be.
- The container's git (2.54.1, Alpine) is older than the host's
  (2.56.1). A worktree that the newer git made, including its per-worktree
  `refs/` folder, worked. `count-objects` printed a harmless "garbage
  found: …/worktrees/wt-feat/refs" warning. The image should still carry
  a git no older than the host's within a minor version or two.

## Spike 4: VirtioFS

### Builds and tests

A generated repository, `node/app`:

- 300 TypeScript modules, each importing `lodash` and the module before
  it, and 50 test files;
- devDependencies `typescript@5.7.2`, `@types/node@22.10.2`,
  `lodash@4.17.21`, `@types/lodash@4.17.13`: 1,996 files, 33 MB in
  `node_modules`;
- `skipLibCheck: false`, so `tsc` reads every `.d.ts`.

The lock file came from the host's `npm install`. `npm ci` fetched from
`registry.npmjs.org`: the host directly, the container through Docker's
default network (Docker Desktop's proxy). Nothing blocked the registry.

The bench (`bench.mjs`, run with Node on both sides) times three runs of:

- `npm ci --prefer-online` with an empty cache ("cold");
- `npm ci --offline` from that cache ("warm");
- `npx tsc -p .`;
- `node --test dist/test/`.

It ran in four places:

- **host:** the repository on APFS;
- **container-bind:** the repository mounted at its host path, the cache
  in the container's own filesystem;
- **container-bind+volume:** the same, with a named volume
  (`overterm-spike-node-modules`) over `node_modules`;
- **container-own-fs:** a copy in the container's `/tmp`, as a baseline
  for the VM itself.

Each container ran `node:lts-alpine` as uid 1000. Seconds, median of
three, with the three runs in brackets:

Round 1 (load average 53 → 68):

| | cold `npm ci` | warm `npm ci` | `tsc` | tests |
|---|---|---|---|---|
| host | 1.28 (1.28, 1.66, 1.00) | 0.83 (0.83, 0.97, 0.80) | 3.30 (3.30, 3.08, 3.58) | 2.14 (1.74, 2.14, 2.23) |
| container-bind | 1.61 (1.61, 1.31, 3.18) | 2.93 (2.45, 3.21, 2.93) | 4.90 (3.29, 4.90, 15.05) | 3.11 (3.11, 2.23, 7.58) |
| container-bind+volume | 0.72 (0.81, 0.72, 0.66) | 0.53 (0.54, 0.53, 0.52) | 3.19 (3.19, 4.96, 2.93) | 3.08 (3.08, 4.44, 2.20) |
| container-own-fs | 0.78 (0.78, 0.69, 3.17) | 0.55 (0.54, 0.55, 0.63) | 2.81 (2.81, 5.33, 2.68) | 1.15 (0.93, 1.90, 1.15) |

Round 2 (load average 59 → 52, the steadiest):

| | cold `npm ci` | warm `npm ci` | `tsc` | tests |
|---|---|---|---|---|
| host | 0.70 (0.70, 1.08, 0.63) | 0.49 (0.49, 0.87, 0.48) | 2.01 (3.54, 2.01, 1.85) | 1.51 (2.41, 1.51, 1.48) |
| container-bind | 1.34 (1.34, 1.44, 1.20) | 1.12 (1.10, 1.12, 1.12) | 3.07 (3.25, 3.07, 3.06) | 2.35 (7.07, 2.35, 2.32) |
| container-bind+volume | 0.75 (0.85, 0.75, 0.69) | 0.52 (0.52, 0.51, 0.53) | 3.01 (3.11, 2.98, 3.01) | 2.26 (2.31, 2.23, 2.26) |
| container-own-fs | 0.73 (1.34, 0.70, 0.73) | 0.56 (0.56, 0.55, 0.57) | 2.81 (2.98, 2.81, 2.79) | 1.08 (1.08, 1.00, 1.46) |

Two earlier rounds at a load average of 140 to 240 showed the same
order, with outliers of up to 23 s on the bind mount and up to 7 s on the
host. They are left out of the tables.

What held in every round:

- **Installing into the bind mount is the slow part.** Warm `npm ci`
  writes 2,000 small files through VirtioFS: 2.3x to 3.5x the host's
  time. The same install into a volume took about 0.5 s, as fast as the
  host or faster. Cold `npm ci` was 1.3x to 2x, since the download weighs
  more there.
- **`tsc` is about 1.4x to 1.5x the host's in any container.** In round
  2, the bind mount took 3.07 s, the volume 3.01 s and the container's own
  filesystem 2.81 s, against the host's 2.01 s. Most of that cost is the
  VM itself (the same Node, under Linux, on the VM's CPUs while the Mac
  was loaded), not VirtioFS. The bind mount added the worst outliers
  (15 s in round 1).
- **Tests:** about 1.5x the host's on the bind mount, with or without
  the volume (`dist/` is on the bind mount either way). In the
  container's own filesystem they were faster than on the host.
- `git status` over 2,298 files: about 20 ms a run on either side once
  the index is settled (see spike 2 for the turn-taking cost).

### File events

`watch.mjs` is Node's `fs.watch(dir, {recursive: true})`: FSEvents on
macOS, inotify on Linux. It prints each event's arrival time in
milliseconds and, when the file holds its writer's `Date.now()`, the
delay. The delays compare the VM's clock with the Mac's; Docker Desktop
keeps them in step, and the numbers were consistent.

**Container writes, host watches (FSEvents).** The writer ran in
`node:lts-alpine` as uid 1000 and made, modified, renamed, deleted,
atomically replaced (write a temp file, then `mv`) and `chmod`ed files,
and made a subfolder with a file in it. Every change reached the host,
within 39 to 76 ms of the write. As usual with FSEvents, Node reports
each one as `rename`.

**Host writes, container watches (inotify).** Two watchers on the bind
mount: Node's recursive `fs.watch`, and `inotifywait -m -r -e
create,modify,close_write,moved_from,moved_to,delete,attrib`. The same
steps ran on the host.

- Node's watcher saw every change, 18 to 200 ms after the write.
- `inotifywait`'s raw events show how Docker Desktop delivers them:
  - a new file: `CREATE`, `ATTRIB`, `MODIFY`;
  - an append: `ATTRIB`, `MODIFY`;
  - `mv a b`: **`DELETE a`, `CREATE b`**, never `MOVED_FROM`/`MOVED_TO`;
  - `rm`: `DELETE`;
  - `chmod`: `ATTRIB` and `MODIFY`;
  - **never `CLOSE_WRITE`**.
- `inotifywait -r` missed a file made in a new subfolder half a second
  after the folder. Node's watcher, which scans a new folder when it
  appears, saw it.

**What it means.**

- **Host to container:** dev servers and test watchers built on chokidar,
  Node's `fs.watch`, watchman or webpack, which listen for modify and
  create, will work. A tool that waits for `CLOSE_WRITE` (some `entr` and
  `inotifywait` scripts) or pairs `MOVED_FROM` with `MOVED_TO` will not.
- **Container to host:** Overterm's `DirectoryWatcher`, the diff pane and
  the editor see the agent's writes as fast as a host process's.
- **Decision 14 needs a nuance.** "`node_modules` in the worktree, the
  container runs it" works, but each install costs 2x to 3x the
  host's time (`tsc`'s 1.5x is the VM's; a volume does not change it).
  Since the container runs the worktree anyway (option 1),
  the editor on the host is the only host reader of `node_modules`, and
  only for types. A middle way to measure on a real project: a volume
  over `node_modules` by default, and an "install on the host too" choice
  for the editor's types. The volume also ends the "installed for another
  platform" clash (analysis Section 8). Synchronized file shares stay
  unneeded at this size.

## Spike 6: an internal network and a proxy

```
docker network create --internal --label overterm.spike=1 overterm-spike-int   # 172.19.0.0/16
docker network create            --label overterm.spike=1 overterm-spike-ext   # 172.20.0.0/16
docker run -d --name overterm-spike-proxy --label overterm.spike=1 --network overterm-spike-ext \
  -v …/tinyproxy.conf:/etc/tinyproxy/tinyproxy.conf:ro -v …/filter:/etc/tinyproxy/filter:ro \
  overterm-spike-proxy:1 tinyproxy -d -c /etc/tinyproxy/tinyproxy.conf
docker network connect overterm-spike-int overterm-spike-proxy
docker run --rm --name overterm-spike-agent --label overterm.spike=1 --network overterm-spike-int \
  --user 1000:1000 overterm-spike-tools:1 /spike/net-inside.sh
```

The proxy's configuration: `Port 8888`, `Allow` the private ranges,
`DisableViaHeader Yes`, `FilterType ere`, `FilterURLs Off` (match the
host name only), `FilterDefaultDeny Yes` (the filter file is an allow
list), `ConnectPort 443` (CONNECT only to 443), `LogLevel Info`. The
allow list:

```
^registry\.npmjs\.org$
^api\.github\.com$
^github\.com$
```

From the agent's container, which is on the internal network only:

| Request | Result |
|---|---|
| `ip route` | `172.19.0.0/16 dev eth0` only: no default route |
| `curl https://registry.npmjs.org/`, `http://example.com/` (no proxy) | exit 6: the name does not resolve |
| `curl http://1.1.1.1/` | exit 7: no route |
| `curl -x http://http.docker.internal:3128 …` (Docker Desktop's proxy) | exit 5: does not resolve |
| `curl -x proxy https://registry.npmjs.org/lodash` | 200, 0.16 s |
| `curl -x proxy https://api.github.com/zen` | 200, 0.16 s |
| `curl -x proxy https://example.com/` | `CONNECT tunnel failed, response 403` (`HTTP/1.1 403 Filtered`, `Server: tinyproxy`) |
| `curl -x proxy http://example.com/` | 403 |
| `curl -x proxy https://registry.npmjs.org.evil.example/` | 403: the anchored pattern holds |
| `curl -x proxy https://host.docker.internal:47811/` | refused: CONNECT only to 443 |
| `curl -x proxy http://host.docker.internal:47811/` | 403: not on the list |
| `curl http://host.docker.internal:47811/`, `http://192.168.65.254:47811/`, `gateway.docker.internal` | do not resolve, or no route |

The proxy's log, one line per refusal, with the client's address in the
line before:

```
CONNECT   Dec 06 13:22:22.015 [1]: Request (file descriptor 4): CONNECT example.com:443 HTTP/1.1
NOTICE    Dec 06 13:22:22.015 [1]: Proxying refused on filtered domain "example.com"
CONNECT   Dec 06 13:22:22.023 [1]: Request (file descriptor 4): CONNECT registry.npmjs.org.evil.example:443 HTTP/1.1
NOTICE    Dec 06 13:22:22.023 [1]: Proxying refused on filtered domain "registry.npmjs.org.evil.example"
INFO      Dec 06 13:22:22.027 [1]: Refused CONNECT method on port 47811
NOTICE    Dec 06 13:22:22.031 [1]: Proxying refused on filtered domain "host.docker.internal"
```

**DNS.** The container's resolver is Docker's embedded one
(`nameserver 127.0.0.11`, `options ndots:0`).

- It answered the proxy's name (`overterm-spike-proxy` → 172.19.0.2).
- It gave **SERVFAIL** for every outside name, in about 1 ms:
  `example.com`, `registry.npmjs.org`, `host.docker.internal`, and an
  invented `spike-exfil-test.example.com`. At that speed it does not
  forward the question.
- Asking another server directly (`dig @1.1.1.1`, `dig @192.168.65.7`,
  Docker Desktop's resolver) failed with "network unreachable".

So in this layout DNS is not a way out, and analysis Section 9's open
DNS risk is closed. The proxy resolves the names itself, on the external
network.

**Port publishing.** A container on the internal network only, run with
`-p 127.0.0.1::8080` and listening on `0.0.0.0:8080`:

- `docker run` succeeded without a warning, and `HostConfig.PortBindings`
  holds the request;
- but `NetworkSettings.Ports` is `{"8080/tcp":[]}` and `docker port`
  prints nothing. **No port was published.**

Two ways round it, both tested:

- **A forwarding sidecar.** `overterm-spike-pubfwd` is on the external
  network with `-p 127.0.0.1::8080`, joined to the internal one, and
  runs `socat TCP-LISTEN:8080,fork TCP:overterm-spike-pub:8080`. The
  host's `curl http://127.0.0.1:62163/` got `published-ok`. It cannot
  reach a server bound to `127.0.0.1` inside the agent's container
  (exit 7).
- **`docker exec` with stdio** (analysis Section 10, option 2).
  `printf 'GET / …' | docker exec -i overterm-spike-pub socat -
  TCP:127.0.0.1:8080` returned `published-ok`. On port 9090, bound to
  `127.0.0.1` only, it returned `loopback-only-ok`. It works on the
  internal network and for loopback-bound servers.

The listening ports, read as Overterm would read them, from
`/proc/net/tcp` (state `0A`): `0100007F:2382` (127.0.0.1:9090),
`00000000:1F90` (0.0.0.0:8080), and `0B00007F:…` (127.0.0.11: Docker's
own DNS, which the port chips must skip).

**The bridge from the internal network.** `host.docker.internal` does
not resolve there, so the container cannot reach the bridge directly.
A sidecar on both networks, `socat TCP-LISTEN:47812,fork
TCP:host.docker.internal:47812`, carried spike 1's streamed MCP-shaped
`POST` from the internal container to the host's loopback server. The
three events came one second apart, and the server saw
`from=127.0.0.1 host=overterm-spike-fwd:47812`.

**What it means.**

- Analysis Section 9's design holds as written: `--internal` per
  container, a proxy sidecar on both networks, `HTTPS_PROXY`/`HTTP_PROXY`
  for the agent, the name checked on CONNECT and in `Host`, no TLS
  interception. tinyproxy is enough for a first version: 4 MB, a
  host-name allow list, one log line per refusal. The page's
  "api.example.com blocked · allow" can be read from its `NOTICE` lines.
  Overterm's own small proxy (Swift or Go in the image) would be the
  alternative, if the log or the reload needs more control.
- **Decision 13 needs a change for stage 2.** Publishing at creation
  does not work once the network policy is on. So stage 2's ports have
  to be Overterm's forward, either through `docker exec` (it reaches
  loopback-bound servers too) or through a published sidecar. Stage 1,
  on Docker's default network, can still publish at creation.
- **The bridge in stage 2** goes through the sidecar, as analysis Section
  11 foresaw ("the proxy sidecar forwards TCP"). The forward should
  carry exactly one port, the bridge's, and the Bearer token stays the
  check.
- Docker Desktop's `http.docker.internal:3128` cannot be reached from
  the internal network, so it is not a way around the policy.

## What this means for the container stage

1. **Stage 1 can be built as the analysis describes**, on Docker
   Desktop, with these changes:
   - The image's `~/.gitconfig` sets `safe.directory = *`,
     `repack.updateServerInfo = false`, `branch.autoSetupMerge = false`,
     `core.checkStat = minimal` and `core.trustctime = false`.
   - `Git.run` adds `-c core.checkStat=minimal -c core.trustctime=false`
     for a worktree that has a container, beside the
     `core.fsmonitor`/`core.hooksPath` options.
   - The MCP config file inside the container points at
     `http://host.docker.internal:<port>/mcp/<tag>`, with only that
     container's panes' tokens.
   - The chip says the network is open and that this Mac's local
     services are reachable.
2. **Stage 2 (network policy):** a tinyproxy sidecar per container (or
   per repository), the agent on `--internal` only, and ports through
   Overterm's forward. Publishing at creation does not work there.
3. **Decision 14** should be measured once more on a real project before
   it is fixed. These numbers point to a volume over `node_modules`, not
   the worktree.

**The first code, recommended:** `DockerRunSpec`, pure. From a worktree,
its common git folder, the container's name and the image, it makes the
`docker create` request: the five mounts at host paths (the worktree, the
common `.git`, and `config`/`hooks`/`info` read-only), the labels,
`--user 1000:1000`, `--init`, the resource limits, the environment
(git identity, `TERM`/`TERM_PROGRAM`/`COLORTERM`, the MCP config path),
and no credential, home or socket mount. It also produces the line
behind "Copy as `docker run`". Then:

- the Engine API's create, start, stop and remove in `DockerAPI`;
- a `FakeDockerEngine` scenario that records the request;
- the image's Dockerfile with the gitconfig above;
- `-c` options on `Git.run`.

Unit tests check the mounts against this spike: the paths are the same
on both sides, the three read-only mounts are present, and nothing from
`~` other than the worktree and the repository is mounted. Nothing in
that first step needs spike 3 or 5.

**Built since (2026-12-06):** all of the above, and the container as a
task — New Task's Isolation = container for Claude Code in a Linux
project on Docker Desktop, Build Image…, the tab's `docker exec`, the
chip, a split in the same container, restore, removal with the worktree,
and the MCP config with the browser's and API client's tools only
(docs/architecture.md, "The agent's Linux container"). Then (same day,
"While it runs" there): Claude Code's folder on a named volume per
repository (`CLAUDE_CONFIG_DIR`, `/login` once a repository, never the
host's `~/.claude` or keychain); the screen check reading a contained
pane's agent, OSC notifications and progress passing through `docker exec`'s
terminal as they would locally; the task's port block published at the same
numbers and its listeners read from `/proc/net/tcp*` for the pane's pills;
Tab Info's processes by `docker top`; Suspend as `docker pause`; a launch
sweep of this app's own unrecorded containers (an owner label). Still open
from stage 1: spikes 3 and 5 below, which only the owner can run — the
`claude setup-token` path stays unbuilt until spike 3 shows the token works
in the container — and Codex in the image. Stage 2 (the network policy) is
not started.

**Built since (stage 4):** spike 6's network as a choice per task — open,
internet only, or allowed hosts only — behind an egress container of
Overterm's own on the agent's internal network. Not tinyproxy: it checks
the name only, and a public name resolving to 192.168.65.254 would reach
this Mac's loopback through the proxy's own `host.docker.internal`.
`egress.py` (Python's standard library, already in the image) resolves the
name itself and dials only public addresses. It is also the bridge's one
forward and publishes the task's ports, as spike 6's `socat` forward did.
Codex is in the image (`overterm/agent:3`, a pinned release checked by
SHA-256), on its own volume a repository (`CODEX_HOME`), run with
`--sandbox danger-full-access`: its bubblewrap sandbox can't make
namespaces in a container with no capabilities under Docker's default
seccomp profile, so the container is its sandbox. Not yet tried on a real
engine by the owner: the egress in each mode, a refusal in its log, Codex's
`codex login --device-auth` in a container. Spike 3, and with it
`claude setup-token`, is still the owner's.

## What spikes 3 and 5 need from the owner

- **Spike 3 (Claude's identity):**
  - The owner runs `claude setup-token` on the host and keeps the token,
    for instance in a file only they can read, or pastes it into the
    scratch run themselves. An agent cannot make it: it is the owner's
    login, and its browser step is theirs.
  - Then, in a throwaway container, a spike can check two things:
    1. that Claude Code answers with `CLAUDE_CODE_OAUTH_TOKEN` set;
    2. that it answers with `ANTHROPIC_BASE_URL` pointing at a small
       proxy on the host that adds the token, the container holding only
       a fake one. The proxy records only header names, never values.
  - It also shows whether `.claude.json` in the container's config folder
    gets the quota answer.
  - The owner's yes covers one real model request, or a few, on their
    account.
- **Spike 5 (attention signals):**
  - The owner opens a tab in their own Overterm, runs
    `docker run --rm -it -e TERM_PROGRAM=ghostty -e TERM=xterm-256color
    -e COLORTERM=truecolor --label overterm.spike=1 --name
    overterm-spike-osc alpine:latest sh`, and inside it prints
    `printf '\e]777;notify;Spike;from the container\a'` and
    `printf '\e]9;4;1;50\a'`.
  - Then they say whether the tab is marked and whether the progress
    shows.
  - The second half needs Claude Code in the container, so it waits for
    spike 3's token: the owner lets a containerized Claude ask a question
    and watches for "needs you".
  - It cannot be automated here: the project's rule forbids synthetic
    input, and the check is about what the owner's window shows.

## Cleanup

Removed by exact name at the end:

- the containers `overterm-spike-proxy`, `overterm-spike-fwd`,
  `overterm-spike-pub` and `overterm-spike-pubfwd` (the rest ran with
  `--rm`);
- the networks `overterm-spike-int` and `overterm-spike-ext`;
- the volume `overterm-spike-node-modules`;
- the images `overterm-spike-tools:1`, `overterm-spike-proxy:1` and
  `node:lts-alpine`, which was not on the machine before. `alpine:latest`
  was there before and is kept.

The host's two test servers were stopped by their pids, and
`~/workspace/overterm-container-spikes` was deleted by its literal path.
`docker system prune` was never run.

Before and after, `docker ps -a` showed one container, the user's
`cg-test-pg` (`Exited (255) 5 weeks ago`), untouched. The before and
after lists of volumes (93) and images (74) match. The networks match by
name (`bridge`, `host`, `none`, `kind`), but the default `bridge` has a
new ID. Docker Desktop's Resource Saver had stopped the VM. The first
`docker run` started it again (`com.docker.virtualization` started at
13:10:44 UTC), and the engine makes its default `bridge` anew at each
start (created 13:10:49 UTC). Nothing of the user's was changed.
