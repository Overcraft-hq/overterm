# Agents in a host sandbox on macOS: the analysis (ERA-G5, second half)

## Summary

- **The question.** Decision D-11 (#33): before any sandbox code, an
  analysis of a host sandbox for macOS projects, which the container
  analysis leaves out. Can each agent CLI Overterm launches (Claude Code,
  Codex, Gemini CLI, opencode, pi) turn on its own OS sandbox for one
  launch, and what would a per-pane profile break?
- **The short answer.**
  - **Claude Code:** yes, `sandbox.enabled` through `--settings`. It covers
    Bash commands only; the agent itself, its MCP client and its hooks stay
    outside. The network goes through a proxy and a domain list.
  - **Codex:** yes, and on already in most setups: `--sandbox
    workspace-write`, the network off by default. In a linked worktree the
    main repository's `.git` stays read-only (from the source; not run), so
    a commit needs the folder added.
  - **Gemini CLI:** yes, `--sandbox` / `GEMINI_SANDBOX=sandbox-exec`, with
    six built-in Seatbelt profiles. It puts the whole process, MCP servers
    included, in the sandbox; writes only to the project folder.
  - **opencode:** none. Its own security page says "No Sandbox"; its
    permissions are a user-experience feature.
  - **pi:** none. Its README says it has no built-in permission system; an
    extension could wrap its bash tool (not tried).
- **The one thing tried on this Mac:** nested Seatbelt. Inside a
  restrictive `sandbox-exec` profile a second profile can't be applied
  (`sandbox_apply: Operation not permitted`). So if Overterm wraps the agent
  in its own profile, the agent's own sandbox can't start: one or the other.
- **What a per-pane profile breaks:** the Docker socket (closed for every
  agent), git over ssh-agent and SSH, TLS in CLIs written in Go (gh,
  kubectl, terraform), a dev server opening a port, Xcode and E2E tests
  (this repository's `make test` already runs outside the sandbox), the
  Keychain (none at all in Codex with the network off). Overterm's local
  bridge (MCP) talks to the agent's main process and is not affected; but
  its token is in the environment, so sandboxed commands see it too.
- **Recommendation:** Overterm turns on each agent's own sandbox per launch
  (Claude, Codex, Gemini), not a profile of its own; the agents without one
  (opencode, pi) say "no sandbox" on the pane. The Linux container stays a
  separate backend for Linux projects.
- **Decided (2026-12-05):** the container analysis's sixteen (Linux
  projects only) and this document's fifteen (Y1–Y15), all as recommended;
  the agent in the container gets no `sudo`. The code waits for the second
  window (Bet E); its first step is Spikes H1, H2, H4 and H5. Section 10.

## 0. Scope and how this was checked

Decision D-11 (Overcraft-hq/issue-tracker#33) chose option 2: before any
sandbox code, write the host-sandbox analysis the container analysis left
for later. Bet E (#30) and D-10 (#52) put the second window first; this
document is the sandbox's next step, not a stage of code. The finding is
ERA-G5 (#74).

The container analysis is the owner's draft
(`docs/design/agent-containers/analysis.md`, not on main). It proposes an
Overterm-managed Linux container per worktree and ends with sixteen
decisions (its Section 19). Its Section 13 says a Linux container cannot
build a macOS project, Overterm's own repository included, and leaves
"host sandboxes" to a separate analysis. This is that analysis.

Each fact carries where it comes from:

- **[run]**: run on this Mac (macOS 27.2.1), with nothing of the user's
  agent configuration touched.
- **[code]**: read statically in the CLI's own code: the installed Claude
  Code 2.1.322 binary's strings; Codex at `openai/codex` `a4f5ee3`;
  Gemini CLI at `v0.72.0`; opencode (`anomalyco/opencode`) and pi
  (`earendil-works/pi`) at their default branches on 2026-12-05.
- **[docs]**: the vendor's documentation, read on 2026-12-05.
- **[unverified]**: nobody ran it. A spike in Section 9 settles it.

Only Claude Code is installed here. Codex, Gemini CLI, opencode and pi
were read in their sources, not run. No agent session was started:
nothing read or wrote `~/.claude` or `~/.codex` beyond `claude --help`.

Overterm's own launch code was checked against `origin/main`:
`Sources/Overterm/Tabs/Agent.swift`, `AgentLaunch.swift`,
`AgentCapabilities.swift`, `AgentKillGuard.swift`,
`Sources/Overterm/Browser/BrowserBridge.swift`,
`Sources/Overterm/Tasks/TaskCreator.swift`.

## 1. What Overterm launches today

- **The command** is typed into the pane's shell: `Agent.command` with
  `AgentLaunch`'s additions, per launch, nothing written into the user's
  agent configuration.
  - Claude Code: `--mcp-config "$OVERTERM_MCP_CONFIG"`, `--settings
    <claude-hooks.json>` (hooks), and the kill guard's and Terraform
    guard's `--disallowedTools` rules.
  - Codex: two `-c mcp_servers.overterm-browser.*` overrides.
  - opencode: `OPENCODE_CONFIG_CONTENT` (inline JSON).
  - Gemini CLI: `GEMINI_CLI_SYSTEM_DEFAULTS_PATH` (a file of Overterm's,
    only where no real system defaults file exists).
  - pi: `-e <pi-notify.ts>` (an extension).
- **The bridge** (`BrowserBridge`) is HTTP on `127.0.0.1`, a random TCP
  port, a path per pane (`/mcp/<tag>`, `/hook/<tag>`). Not a unix socket.
  The pane's environment carries `OVERTERM_MCP_URL`, `OVERTERM_MCP_TOKEN`,
  `OVERTERM_MCP_CONFIG` and `OVERTERM_HOOK_URL`; the token is never in a
  file.
- **Worktrees** (`TaskCreator.worktreePath`): by default a sibling of the
  repository, `<repo>-wt-<branch>`; by a setting, `<repo>/.worktrees/<branch>`.
  Either way the worktree's `.git` is a file pointing at
  `<repo>/.git/worktrees/<name>`, and objects and refs live in the main
  repository's `.git`, outside the agent's working folder.
- **What the agent can reach** is the user's whole account (the container
  analysis, Section 1). The only limits today are the agents' permission
  prompts and Overterm's per-launch deny rules (the kill guard, Terraform's
  guard), which `AgentKillGuard` itself calls "a seat belt, not a wall: the
  sandbox is the real limit".

## 2. macOS's own mechanisms

### Seatbelt and `sandbox-exec`

- `/usr/bin/sandbox-exec` is present on macOS 27.2.1 [run]. Its man page
  says "DEPRECATED" and points to App Sandbox [run]. Every agent that
  sandboxes on macOS still uses it: Claude Code [code], Codex (only
  `/usr/bin/sandbox-exec`, never one on `PATH`) [code], Gemini CLI [code],
  and Anthropic's `srt` [docs]. Deprecated means no documentation and no
  promise; it does not mean gone. If Apple removed it, every agent's macOS
  sandbox would go with it, not only Overterm's.
- A profile is a Scheme-like text: `(deny default)`, then `allow` rules for
  files (`subpath`, `literal`, `regex`), `process-exec`, `mach-lookup`
  (XPC services: Keychain is `com.apple.SecurityServer`), `network-*`
  (IP and unix sockets), `sysctl`. Parameters come in with `-D NAME=value`.
- **Nesting fails** [run]. A process already under a restrictive profile
  cannot apply a second one:

  ```
  $ sandbox-exec -p '(version 1)(allow default)(deny file-write* (subpath "…/a"))' \
      sandbox-exec -p '(version 1)(allow default)(deny file-write* (subpath "…/b"))' /bin/sh -c …
  sandbox-exec: sandbox_apply: Operation not permitted
  ```

  (A pure `(allow default)` outer profile let the inner one start; any
  real restriction did not.) Consequence: if Overterm wraps an agent in its
  own Seatbelt profile, that agent's own sandbox cannot start inside it.
  Claude Code then runs Bash unsandboxed with a warning (its default,
  `failIfUnavailable: false`) [code]; Codex's sandboxed commands and
  Gemini CLI's relaunch would fail [unverified]. Overterm wraps, or the
  agent sandboxes; not both.
- Processes stay visible: a sandboxed agent is still in the pane's process
  tree, so Overterm's agent detection, Tab Info, the port scan and Suspend
  Tab keep working [unverified for Gemini CLI, which relaunches itself
  under `sandbox-exec`; Spike H8].

### App Sandbox

- App Sandbox is an entitlement of a signed app, applied to the whole app
  process and inherited by everything it starts. It cannot be applied to
  one child, and a terminal under App Sandbox would hand every shell its
  container. Overterm is not sandboxed and cannot be: it runs the user's
  shells, git, docker, kubectl.
- So App Sandbox is not a per-pane tool. It is relevant only as the reason
  `sandbox-exec` is deprecated.

### Other options on macOS

- **A separate macOS user per agent** (`sudo -u`): real file isolation by
  Unix permissions, but the worktree must be shared between two users,
  Keychain and ssh-agent are per user (good), and Overterm would need an
  admin step to create the user. Heavy; not proposed.
- **Endpoint Security**: needs a system extension and Apple's entitlement.
  Not for this.
- **A macOS virtual machine** (Virtualization.framework; Tart, Lume): the
  only way to isolate a macOS project as strongly as a container isolates
  a Linux one. Xcode in the VM builds the project. Costs: a full macOS
  image (tens of GB), Apple's licence allows two macOS guests per Mac, and
  the worktree has to be shared into the VM (virtiofs) with the same git
  questions as the container. A later backend at most (Decision Y12).

## 3. Each agent CLI's own sandbox, per launch

### Claude Code (2.1.322, installed)

- **Per launch:** no `--sandbox` flag [run: `claude --help`]. The switch is
  a setting, and `--settings <file-or-json>` loads one for one run
  [run: `--help`; docs]. Overterm already passes `--settings` for its
  hooks file; the sandbox block would join that file (whether two
  `--settings` flags merge is [unverified]; one file avoids the question).
  The documented example is
  `claude --settings '{"sandbox": {"enabled": true, "allowUnsandboxedCommands": false}}'` [docs].
- **Mechanism:** a Seatbelt profile generated per command, run with
  `sandbox-exec` [code]. Its base profile allows `mach-lookup` of
  `com.apple.SecurityServer` (Keychain), `trustd.agent` and a short list
  of other services [code].
- **What it covers:** Bash (and PowerShell, Monitor) commands and their
  children. Not the Read/Edit/Write tools (permission rules govern those),
  not WebFetch, not MCP servers, not hooks, not the status line, not
  LSP servers [docs]. So Claude Code itself, its MCP client (the bridge)
  and Overterm's hooks run outside.
- **Files:** writes to the working folder, `$TMPDIR` and `--add-dir`
  folders; `sandbox.filesystem.allowWrite`/`denyWrite` add or remove.
  Reads: everywhere unless `denyRead` [docs; keys in code]. Write-denied
  even inside the working folder: `.claude` settings and hooks,
  `.mcp.json`, shell rc files, `.gitconfig`, `.vscode`/`.idea`, and
  `.git/hooks` and `.git/config` [docs]. There is no built-in credential
  read deny; `sandbox.credentials.files` and `.envVars` with `deny` (or
  `mask`) add them [docs].
- **Git worktrees:** writes to the main repository's shared `.git` are
  allowed, `hooks/` and `config` there stay denied [docs]. The generator
  has `allowGitConfig` (default false) and `gitSafeDirectories` [code].
- **Network:** no direct route; a local proxy checks each host against
  `sandbox.network.allowedDomains`/`deniedDomains` (empty by default:
  unknown hosts prompt, or follow the permission mode). Tools that ignore
  proxy variables (plain `ssh`, most database drivers) fail; UDP, QUIC,
  ICMP never leave [docs].
- **Unix sockets:** blocked on macOS unless `allowUnixSockets` (paths) or
  `allowAllUnixSockets` [code; docs].
- **Local ports:** `allowLocalBinding` (macOS, default false) "allows
  binding and accepting on any local port and connecting to localhost on
  any port" [code]. So by default a sandboxed `npm run dev` cannot listen,
  and a sandboxed `curl 127.0.0.1:<bridge port>` cannot connect
  [unverified at run time; Spike H5, H6].
- **Escape hatches:** the model may retry a failed command with
  `dangerouslyDisableSandbox` (asked per permission mode);
  `allowUnsandboxedCommands: false` ignores it. `excludedCommands` runs
  matching commands outside, still through permissions [code; docs].
- **Known breakage** [docs]: Docker (incompatible; exclude it), Go CLIs on
  macOS (`gh`, `gcloud`, `terraform`, `kubectl`: TLS verification; exclude
  them or `enableWeakerNetworkIsolation`, which opens an exfiltration path
  through trustd), `open`/`osascript` (`allowAppleEvents`), clipboard
  tools, git over SSH, watchman.
- **`srt`** (`@anthropic-ai/sandbox-runtime`): the same engine as a
  standalone wrapper, `srt --settings <file> <command>`, beta, Apache-2.0
  [docs]. It can wrap a whole process (an agent that has no sandbox, an MCP
  server). Not installed here.

### Codex (`openai/codex` `a4f5ee3`, not installed)

- **Per launch:** `--sandbox read-only|workspace-write|danger-full-access`
  (`-s`), `--ask-for-approval`, `--add-dir <DIR>`, `-c` overrides such as
  `sandbox_workspace_write.writable_roots` and
  `sandbox_workspace_write.network_access`;
  `--dangerously-bypass-approvals-and-sandbox` (`--yolo`) turns it off
  [code: `utils/cli/src/shared_options.rs`]. `workspace-write` is "the
  default low-friction mode for local work" [docs]: in most setups the
  Codex Overterm starts today is already sandboxed.
- **Mechanism:** `/usr/bin/sandbox-exec` only, with a base policy plus
  generated rules [code: `sandboxing/src/seatbelt.rs`].
- **What it covers:** the commands it spawns, `git` and package managers
  included [docs]. MCP servers run outside (`--trust`: "including MCP
  commands outside the sandbox") [code]. The bridge is an HTTP server
  Codex's own process reaches, so it is unaffected.
- **Files:** writable roots are the workspace, temp folders and
  `writable_roots`; `.git`, `.agents`, `.codex` (and `.aws`) under a
  writable root stay read-only [code: `protocol/src/permissions.rs`,
  `PROTECTED_METADATA_PATH_NAMES`].
- **Git worktrees, the catch:** on macOS the resolved `gitdir` of a
  worktree's `.git` file is added as a *read* entry to carve it out of
  broader grants [code: `permissions.rs`, `resolved_gitdir_entries`]. So a
  commit in a linked worktree fails unless the main repository's git
  folder is granted explicitly (an explicit entry wins over the carve-out)
  [unverified; Spike H2]. Granting it grants `config` and `hooks` too,
  unless Overterm also denies those.
- **Network:** off in `workspace-write` unless `network_access` [code].
  With the network on, Codex can route through its managed proxy and
  allow only listed unix sockets [code].
- **Keychain:** the base policy allows no `com.apple.SecurityServer`; the
  network policy adds it only when the network is on [code]. With the
  network off, `security`, `git credential-osxkeychain` and anything
  reading the Keychain fail inside.
- **Environment:** the pane's variables, `OVERTERM_MCP_TOKEN` included,
  reach the commands unless `shell_environment_policy` excludes them
  [unverified: the key is Codex's documented config, not read here].

### Gemini CLI (`v0.72.0`, not installed; Overterm was checked against 0.40.1)

- **Per launch:** `-s`/`--sandbox`, or `GEMINI_SANDBOX` = `true`,
  `sandbox-exec`, `docker`, `podman` (and Linux-only `runsc`, `lxc`), or
  `tools.sandbox` in settings; flag over variable over settings [docs].
  Overterm already hands Gemini a system-defaults file
  (`GEMINI_CLI_SYSTEM_DEFAULTS_PATH`), where `tools.sandbox` could go, or
  the variable on the command line.
- **Mechanism on macOS:** the whole CLI relaunches itself under
  `sandbox-exec` with a built-in profile chosen by `SEATBELT_PROFILE`:
  `permissive-open` (default), `permissive-proxied`, `restrictive-open`,
  `restrictive-proxied`, `strict-open`, `strict-proxied`; parameters
  `TARGET_DIR`, `TMP_DIR`, `HOME_DIR`, `CACHE_DIR` and five
  `INCLUDE_DIR_n` from `--include-directories` [code: `sandbox.ts`,
  `sandbox-macos-*.sb`]. A newer per-tool mode (`security.toolSandboxing`)
  exists [docs; not read].
- **What it covers:** everything, because the whole process is inside:
  the model client, its tools, its MCP servers.
- **`permissive-open`** [code]: reads everywhere; writes only the project
  folder, temp, the user cache folder, `~/.npm`, `~/.cache` and the
  include folders; `~/.gemini` and its credential files denied; `.env`
  files denied read and write; network open, including binding any local
  port; Keychain (`com.apple.SecurityServer`) allowed; **Docker denied
  outright**: its sockets (Docker Desktop, Colima, OrbStack, Rancher), its
  binaries and its XPC services.
- **The `-proxied` profiles** send everything through a proxy on
  `localhost:8877` started by `GEMINI_SANDBOX_PROXY_COMMAND` [code]; there
  the bridge port is out of reach unless the proxy lets it through.
- **Git worktrees:** only `TARGET_DIR` is writable, so a commit in a linked
  worktree fails unless the main `.git` is an include folder, which makes
  all of it writable, `config` and `hooks` included [code; unverified at
  run time].

### opencode (not installed)

- **No OS sandbox.** Its `SECURITY.md`: "OpenCode does not sandbox the
  agent. The permission system exists as a UX feature"; for isolation,
  "run OpenCode inside a Docker container or VM" [code].
- **What remains:** its `permission` rules (Overterm already uses them for
  the kill guard and Terraform's guard), and wrapping the whole process
  from outside (`srt`, or Overterm's own profile), which then has to let
  opencode write its own state and reach its model provider.

### pi (not installed)

- **No OS sandbox.** Its README: no built-in permission system for
  filesystem, process, network or credential access; for boundaries,
  "containerize or sandbox Pi", with three recipes: plain Docker, Docker
  Sandboxes, OpenShell, and the Gondolin extension routing tools into a
  Linux micro-VM [code: `README.md`, `docs/containerization.md`].
- **A hook exists:** pi's `bash-spawn-hook.ts` example rewrites a bash
  command before it runs (`createBashTool(…, { spawnHook })`) [code].
  Overterm already loads a pi extension with `-e`; one could prefix
  `sandbox-exec -p …` to every bash command. That covers bash only, not
  pi's own write and edit tools [unverified].

### Side by side

| | Per launch | Covers | Writes | Network | Unix sockets | Keychain | Linked worktree commit |
|---|---|---|---|---|---|---|---|
| Claude Code | `--settings` `sandbox.enabled` | Bash and children | cwd, `$TMPDIR`, `--add-dir` | proxy, domain list | blocked unless listed | reachable (ACL prompts) | yes; `config`, `hooks` denied |
| Codex | `--sandbox workspace-write` (often the default) | spawned commands | workspace, temp, `writable_roots`; `.git` read-only | off unless enabled | blocked unless listed | only with network on | no, unless main `.git` granted [unverified] |
| Gemini CLI | `--sandbox`, `GEMINI_SANDBOX`, `SEATBELT_PROFILE` | the whole CLI | project, temp, caches, includes | open or proxied | open (Docker denied) | reachable | no, unless main `.git` included |
| opencode | none | — | — | — | — | — | — |
| pi | none (an extension could wrap bash) | — | — | — | — | — | — |

## 4. What a per-pane profile would break

"Per-pane profile" here means: the pane's agent starts with a sandbox
whose writable roots are that worktree (and what git needs), with
credential reads denied and the network limited. Whether the profile is
the agent's own (configured per launch) or Overterm's wrapper, the same
things break.

### Keychain

- **Claude Code's own login is in the Keychain** on this Mac (the
  container analysis, Section 2). Claude's sandbox covers Bash only, so its
  login keeps working. A wrapper around the whole Claude process that
  denied `com.apple.SecurityServer` would break the login. Another reason
  not to wrap.
- **Commands inside:** Claude's and Gemini's profiles allow
  `SecurityServer`, so `security find-generic-password` reaches the
  Keychain and macOS's own ACL prompt is the only guard (the user's habit
  of clicking Allow is the risk the container analysis named). Codex
  without network denies it, and with it `gh` (token in the Keychain),
  `git credential-osxkeychain`, Docker's credential helper.
- **Overterm's own secrets** (database passwords, API secrets, Terraform's
  nothing) are Keychain items created by Overterm; another process asking
  for them gets the ACL prompt. A sandbox does not make this worse or
  better unless it denies `SecurityServer`.
- **Not settable per launch in Claude:** `allowMachLookup` only adds
  services; the base profile's `SecurityServer` cannot be removed by a
  setting [code].

### The local MCP bridge

- **The agent's own connection is unaffected** in Claude Code and Codex:
  the MCP client is the agent's main process, outside the command sandbox.
  Hooks (Claude's `OVERTERM_HOOK_URL`) run outside too.
- **Gemini CLI** is entirely inside: `permissive-open` allows the loopback
  connection; a `-proxied` profile does not, unless the proxy forwards
  `127.0.0.1:<port>` [code; unverified at run time].
- **The token is in the environment** of the pane, so every sandboxed
  command inherits `OVERTERM_MCP_TOKEN`. Whether it can use it: Claude's
  sandbox forbids connecting to localhost unless `allowLocalBinding`
  [code]; turning that on for dev servers also opens the bridge to the
  agent's commands. Claude's `sandbox.credentials.envVars` with `deny`
  could strip the token from commands while the main process keeps it
  [docs; unverified that the MCP client still expands it]. Codex's
  `shell_environment_policy` could do the same [unverified].
- **Other panes' tokens** are only in other processes' environments. Same
  user, so reading another process's arguments and environment
  (`sysctl KERN_PROCARGS2`) is allowed outside a sandbox; inside, whether
  each profile allows `process-info` for other pids is [unverified; Spike
  H6].

### Git worktrees

- The worktree's `.git` is a file; objects, refs and the worktree's own
  `index`/`HEAD` live in the main repository's `.git`, outside the working
  folder (Section 1).
- **Claude Code** handles this: shared `.git` writable, `hooks`/`config`
  denied [docs].
- **Codex and Gemini CLI** need the main git folder granted for a commit;
  granting it wholesale also grants `config`, `hooks`, `info`. The
  container analysis's escape (Section 6 there: `core.fsmonitor`,
  `core.hooksPath`, `diff.*.textconv`, `filter.*` in `.git/config` run on
  the host at Overterm's next `git status`) applies unchanged. The profile
  must grant `objects`, `refs`, `logs`, `worktrees/<name>`, `packed-refs`
  and deny `config`, `hooks`, `info` (Decision Y4).
- **Config writes fail:** `push -u`, `checkout -b x origin/x` (tracking),
  `remote add`, `submodule init` (as in the container).
- Overterm's own git (`DiffModel`, Overgit) runs outside every sandbox and
  is not affected, except by what a sandbox lets the agent write.

### ssh-agent and SSH

- `SSH_AUTH_SOCK` is a unix socket under `/private/tmp/com.apple.launchd.*`.
  Blocked in Claude Code and Codex unless listed; open in Gemini's
  `-open` profiles [code].
- Claude's proxy does not carry plain `ssh`: git over SSH is "unreliable
  on macOS" there [docs]. Codex without network: no SSH at all.
- Recommended as in the container: no push from the sandbox, push on the
  host (Decision 5 of the container analysis applies as is).

### Docker socket

- Docker Desktop's socket is `~/.docker/run/docker.sock` (and
  `/var/run/docker.sock`), root in Docker's VM with `/Users` shared: the
  socket is a way out of any host sandbox.
- Blocked in all three: Claude (unix sockets; docs call Docker
  incompatible), Codex (unix sockets), Gemini (denied by name, with the
  binaries).
- So `docker compose up`, `docker build`, Testcontainers fail in a
  sandboxed pane. Overterm's answers: the stack started by Overterm (New
  Task), and `DockerMCP`, which runs in Overterm and asks before writes
  (Decision Y10).

### kubeconfig

- Reads are open by default in every profile, so `~/.kube/config` is
  readable unless denied. Overterm's pinned Kubernetes terminals point
  `KUBECONFIG` at the user's files, whose users carry credentials or exec
  plugins (`aws eks get-token`, `gke-gcloud-auth-plugin`) reading `~/.aws`
  or gcloud and writing token caches.
- `kubectl` is Go: TLS verification fails under Claude's sandbox on macOS
  unless excluded [docs]; Codex without network fails; exec plugins'
  cache writes fail under any profile that denies `~/.kube`.
- Recommended: deny `~/.kube` and cloud credentials to sandboxed panes;
  the agent reaches clusters through `KubeMCP` (read, writes through the
  page's guard), as today.

### Terraform

- Overterm's own Terraform runs (`TerraformRun`, plans, applies) are
  Overterm's processes and stay outside every sandbox.
- An agent running `terraform` in a sandboxed pane: Go TLS (Claude),
  provider downloads and state backends need the network (Codex off),
  `~/.terraform.d` writes fail, `.terraform` in the root is inside the
  worktree and fine. With credentials denied, a plan against a real
  backend fails; that is the point.
- The Terraform guard's deny rules stay useful inside a sandbox (they stop
  the command before it runs); the sandbox is the wall behind them.
- Recommended: `TerraformMCP` (`tf_validate`, `tf_plan` with its asks) is
  the agent's way; plain `terraform` in the pane is expected to fail.

### Network

- Claude: a domain list per launch; unknown hosts asked. Codex: all or
  nothing in `workspace-write` (plus its managed proxy). Gemini: open or a
  proxy the user supplies.
- Breaks with any limit: `npm install` from a registry not listed, WebFetch
  (Claude's runs outside the Bash sandbox and follows permission rules),
  databases over TCP, corporate VPN hosts, UDP.
- Loopback is its own question: dev servers need to bind
  (`allowLocalBinding`), and the browser column opens them on
  `127.0.0.1`. Allowing it also allows reaching every other local service,
  Overterm's bridge, another worktree's server, the user's Postgres
  (Decision Y6).
- Port clashes between worktrees (the container's second win) are not
  solved by a host sandbox: every pane shares the host's network stack.

### macOS projects themselves

- This is why the analysis exists, and it is where a host sandbox is
  weakest. `swift build`, `xcodebuild`, the simulator, `codesign`,
  XCTest and anything that opens a window use many XPC services and write
  under `~/Library/Developer`, `~/Library/Caches`, the module cache.
- Evidence in this repository: docs/testing.md says `make test` and
  `make e2e` must run outside the Bash tool's sandbox ("they spawn git,
  FSEvents, and for E2E the app itself"). The same holds for any host
  sandbox Overterm turns on.
- So a sandboxed agent in a macOS project edits and reads inside the
  sandbox, and builds and tests outside: Claude's `excludedCommands`
  (asked each time; "a convenience, not a security boundary"), Codex's
  approval of an unsandboxed run, or the user running them. The real wall
  for such repos is a macOS VM (Section 2), later if ever.

### Overterm features that read the agent

- Agent detection by process name: unchanged for Claude and Codex (the
  sandbox wraps their children). Gemini's relaunch puts `sandbox-exec` and
  a second node between the shell and the agent; `Agent.of(arguments:)`
  should still find `gemini.js` [unverified; Spike H8].
- Transcripts, Sessions, Usage: the agents write them from their main
  process (outside) for Claude and Codex; Gemini's `~/.gemini` is write-
  denied by its own profile except what it needs [code: the profile denies
  `~/.gemini` writes; how the CLI then keeps its sessions is unverified].
- Attention signals (OSC 777, OSC 9): the pty is unchanged.
- Drag and drop of a file outside the worktree: readable (reads are open)
  unless denied; a denied path fails visibly.

## 5. Two ways to do it

**A. Each agent's own sandbox, switched on per launch** (recommended).

- Claude Code: the `sandbox` block in Overterm's `--settings` file.
  Codex: `--sandbox workspace-write` plus `--add-dir`/`-c` for the main
  `.git`. Gemini CLI: `GEMINI_SANDBOX=sandbox-exec` and a profile name, or
  `tools.sandbox` in the defaults file. opencode and pi: none, said on the
  pane (as the kill guard says "not guarded").
- For: the agent stays outside, so its login, its MCP client (the bridge),
  its hooks and its transcripts work unchanged; each CLI already knows its
  own tools' quirks; nothing nests.
- Against: five different models; profiles are only as tunable as each
  CLI's settings (Claude cannot drop Keychain access; Codex's network is
  all or nothing; Gemini has six fixed profiles unless a custom file);
  the user's own config can widen it (Codex `--yolo` in a profile, a
  Claude `excludedCommands`).

**B. Overterm's own profile around the whole agent** (`srt`, or
`sandbox-exec` with a profile Overterm writes per pane).

- For: one model for every agent, opencode and pi included; Overterm
  decides every rule.
- Against: the agent's own sandbox cannot start inside (nesting, Section
  2), so Claude and Codex lose theirs; the profile must let the agent
  write its own state (`~/.claude`, `~/.codex`, `~/.gemini`, `~/.local/share/opencode`),
  reach its model provider, read its login from the Keychain (Claude),
  and reach the bridge: every one of those holes is also open to the
  agent's commands. Overterm would own a profile for an undocumented,
  deprecated format.

A Linux container (the container analysis) and a host sandbox are not
rivals: the container is the stronger choice for Linux projects, the host
sandbox the only light one for macOS projects.

## 6. Against the Linux container

| | Linux container (the other analysis) | Host sandbox (this one) |
|---|---|---|
| macOS projects (Xcode, AppKit, this repo) | Cannot build | Edits inside; builds and tests outside, asked |
| Strength | Separate filesystem and network namespace; boundary Docker's VM | One kernel, a Seatbelt profile; reads open unless denied; deprecated mechanism |
| Credentials | Not mounted at all | Readable unless each path is denied; Keychain reachable in Claude and Gemini |
| Port clashes between worktrees | Solved (own network namespace) | Not solved |
| Global tools (`npm -g`, caches) | Separate | Shared (writes denied outside roots, so global installs fail instead) |
| Agent login | Needs setup-token or a proxy | Unchanged |
| Bridge, hooks, transcripts | `host.docker.internal`, mounts | Unchanged (agent outside) |
| Docker for the agent | No | No |
| Cost to build | Large (image, lifecycle, proxy, ports) | Small for Claude and Codex (launch arguments), more for Gemini, none possible for opencode and pi without a wrapper |
| Who maintains the rules | Overterm | Each CLI, configured by Overterm |
| Linux `node_modules` problem | Yes | No |

## 7. Recommendation

- **Approach A**: switch on each agent's own sandbox per launch, for
  Claude Code, Codex and Gemini CLI; say "no sandbox" on opencode's and
  pi's panes. Do not wrap whole agents in Overterm's own profile.
- **Opt-in per task**, a New Task choice and a Settings ▸ Agents column
  made from the launch code (as `AgentCapabilities` does for the bridge
  and the guards), with a chip on the pane: "sandbox: worktree · net:
  listed · docker: no".
- **The profile:** writable: the worktree, temp, and the main `.git`
  minus `config`/`hooks`/`info`. Reads denied: `~/.ssh`, `~/.aws`,
  `~/.kube`, `~/.config/gh`, `~/.config/gcloud`, `~/.docker/config.json`,
  `~/.netrc`, other worktrees of the repository. Unix sockets: none.
  Network: the container analysis's "balanced" list; loopback binding on
  (dev servers), said on the chip. `OVERTERM_MCP_TOKEN` stripped from
  commands where the CLI allows. No unsandboxed retry without a person.
- **Docker, Kubernetes, Terraform** through Overterm's MCP tools, which
  run in Overterm and ask; never `excludedCommands` for them by default.
- **macOS builds and tests** outside, asked each time.
- **The container stays** the plan for Linux projects; both become one
  "Isolation" choice per task later (Decision Y15).

## 8. Stages (the decisions are made: Section 10)

1. **Claude Code and Codex.** The launch arguments (`AgentLaunch`, pure,
   unit-tested like the guards), the per-task setting, the pane chip, the
   Settings ▸ Agents column, the session restoring a sandboxed pane
   sandboxed. The git grants. Scenario: the recorded launch line, the chip.
2. **The profile's denies.** Credential paths, other worktrees, the token
   stripped, loopback; the "what failed because of the sandbox" line
   (Claude reports `sandbox_violation`s; Codex has a denial log) shown on
   the pane.
3. **Gemini CLI**, after Spike H8 (relaunch, detection, sessions).
4. **opencode and pi**: a decision (Y3) on whether to wrap them at all.

## 9. Spikes (each needs the owner's yes: they run real agent sessions)

Each in a scratch `HOME` and `CLAUDE_CONFIG_DIR`/`CODEX_HOME`, with a
fake model server on `127.0.0.1` as the hooks spike did, and a throwaway
repository with a linked worktree.

- **H1 Claude, linked worktree:** commit, branch, rebase in a sibling
  worktree with `sandbox.enabled`; `git config` refused; `.git/hooks`
  refused.
- **H2 Codex, linked worktree:** the same with `workspace-write`, with and
  without the main `.git` granted; whether `config` can be kept read-only
  while `objects`/`refs` are writable.
- **H3 Nesting:** done in part (Section 2, [run]); confirm with Claude's
  and Codex's real profiles that an outer wrapper stops theirs.
- **H4 macOS builds:** `swift build`, `swift test`, `xcodebuild -list`
  in each agent's sandbox; which fail, with what.
- **H5 Loopback:** a dev server binding, the browser column reaching it,
  with and without `allowLocalBinding`.
- **H6 Bridge and tokens:** from a sandboxed command, `curl` the bridge
  with the pane's token; read another process's environment.
- **H7 Go CLIs:** `gh`, `kubectl`, `terraform version`/`init` against a
  fake; TLS behaviour under Claude's proxy.
- **H8 Gemini relaunch:** Overterm's agent detection, Tab Info, OSC 777,
  sessions under `sandbox-exec`.
- **H9 Keychain:** `security find-generic-password` from each sandbox,
  for an item of a test keychain (never the user's login keychain).

## 10. Decisions

**Decided on 2026-12-05 by the owner** (ERA-G5, #74; Bet E, #30): every
decision below as recommended. The one open question, the container's
`sudo apt-get` for the agent (its decision 3), is answered **no**: packages
come with the image or through mise, and the agent never becomes root, so
stage 2's network policy stays out of its reach. The container's spikes
(its decision 15) are asked when the container work starts, after the host
sandbox. The code waits for the second window (Bet E, D-10); its first
step is Spikes H1, H2, H4 and H5 (Y14).

### The container analysis's sixteen (its Section 19)

They stand as written, now for **Linux projects only**; nothing here
changes their recommendations. In short:

1. **Backend:** Overterm's container (recommended) / Docker Sandboxes /
   devcontainer CLI. sbx later as a second backend?
2. **Per-repository configuration:** a safe subset of devcontainer.json
   plus Overterm's own file (recommended) / only Overterm's image /
   devcontainer CLI required.
3. **Default image:** Overterm's Dockerfile, Debian and mise
   (recommended) / Anthropic's reference / Microsoft's base. `sudo apt-get`
   for the agent?
4. **Git:** shared `.git` at the same path, `config`/`hooks`/`info`
   read-only (recommended) / a clone / no git in the container.
5. **Push:** none from the container, on the host (recommended) / a
   short-lived repository token / the SSH agent.
6. **Claude's identity:** setup-token and Overterm's proxy (recommended,
   after a spike) / setup-token as a variable / `/login` inside / an API
   key.
7. **Config folder:** one per container on the host, the worktree's
   transcript folder bound to the host's (recommended) / one shared /
   a Docker volume.
8. **What is carried over from the host:** a chosen subset (recommended)
   / nothing / everything, hooks and plugins included.
9. **Network:** Docker's default in stage 1, an internal network and a
   proxy in stage 2, "balanced" by default (recommended) / a policy from
   day one / none.
10. **Permission mode:** the agent's normal mode inside too; "no asking"
    only with the network policy on and chosen (recommended) / no asking
    by default inside.
11. **Overterm's MCP tools for the agent inside:** browser and API client
    on; Database, Docker, Notes off (recommended) / all, as on the host.
12. **The agent's `docker`:** none (recommended) / Docker-in-Docker /
    sbx for those repositories.
13. **Ports:** published at creation in stage 1, Overterm's forwarding in
    stage 2 (recommended) / publishing only.
14. **Files and caches:** `node_modules`/`.venv` in the worktree, caches
    shared per repository (recommended) / volumes per container / one
    shared cache.
15. **Spikes:** which of its Section 18 to run on the user's Docker.
16. **Scope and branch:** stage 1 on Docker Desktop only (recommended) /
    OrbStack and Colima too; and which branch it starts from (its own
    text names the old `docker` branch; now it would be main).

### New, for the host sandbox

- **Y1. Which layer sandboxes.**
  - Options: (a) each agent's own sandbox, per launch; (b) Overterm's
    profile around the whole agent (`srt` or `sandbox-exec`); (c) both.
  - Recommendation: **(a)**. (c) is not possible: nesting fails. (b) has
    to open, for the agent's own needs, the very holes it should close.
- **Y2. Default.**
  - Options: off, chosen per task in New Task / on by default for new
    tasks / on everywhere.
  - Recommendation: **off, per task**, until the spikes show what breaks.
    Codex is already in `workspace-write` for most users; Overterm says so
    rather than changing it.
- **Y3. Agents with no sandbox (opencode, pi).**
  - Options: say "no sandbox" on the pane and in Settings ▸ Agents /
    wrap the whole process (`srt`) / pi only: a bash-wrapping extension /
    refuse the sandbox option for them.
  - Recommendation: **say it**, and refuse "sandboxed" for them in New
    Task. Wrapping costs approach B's problems for two agents.
- **Y4. Git in a linked worktree.**
  - Options: the main `.git` writable but `config`, `hooks`, `info`
    denied / no commits inside the sandbox (Overterm commits on request)
    / the whole `.git` writable.
  - Recommendation: **the first**. Claude does this already; Codex and
    Gemini need it built from grants (Spike H2). Never the whole `.git`:
    Overterm's own `git status` would run what the agent wrote into
    `config`.
- **Y5. Network.**
  - Options: the container analysis's presets ("closed", "balanced",
    "open") mapped onto each CLI / each CLI's own default / open.
  - Recommendation: **"balanced"**, as in the container. Codex can only do
    on or off without its managed proxy: "balanced" there means on, said.
- **Y6. Loopback (dev servers, the browser column).**
  - Options: allow binding and loopback / deny.
  - Recommendation: **allow**, said on the chip. Denying breaks the most
    common thing an agent runs; allowing also reaches the bridge and other
    local services, which Y7 and the credential denies limit.
- **Y7. The bridge's token in sandboxed commands.**
  - Options: strip `OVERTERM_MCP_TOKEN` from commands where the CLI can
    (Claude `credentials.envVars`, Codex `shell_environment_policy`) /
    leave it.
  - Recommendation: **strip**, after Spike H6 shows the MCP client still
    has it.
- **Y8. Credential reads.**
  - Options: deny a fixed list (`~/.ssh`, `~/.aws`, `~/.kube`, gh,
    gcloud, Docker's config, `.netrc`, other worktrees) / the CLI's
    default (reads open) / deny all of `~` but the worktree and the
    agent's own folders.
  - Recommendation: **the fixed list**, in Overterm's code, the same for
    every agent that takes it. "All of `~`" breaks too much (toolchains in
    `~/.local`, `~/.cargo`, mise).
- **Y9. Keychain.**
  - Options: accept that Claude's and Gemini's commands reach it, behind
    macOS's ACL prompt / only Codex-like profiles that deny it / no
    sandbox where it matters.
  - Recommendation: **accept and say it** on the chip's details ("the
    Keychain asks before giving anything"). Claude has no setting to
    remove it.
- **Y10. Docker, Kubernetes, Terraform in a sandboxed pane.**
  - Options: blocked, the agent uses Overterm's MCP tools / their commands
    excluded from the sandbox / their sockets and credentials allowed.
  - Recommendation: **blocked, MCP tools**. Excluding `docker` hands back
    the whole Mac through the socket.
- **Y11. The unsandboxed retry.**
  - Options: off (`allowUnsandboxedCommands: false`, Codex without
    `--yolo`) / allowed, asked each time.
  - Recommendation: **allowed, asked each time**, never automatic.
    A macOS project needs it for every build (Section 4); "off" would make
    the sandbox unusable there.
- **Y12. macOS projects' builds and tests.**
  - Options: outside the sandbox, asked each time / a macOS VM backend
    later / never sandbox such repositories.
  - Recommendation: **outside, asked**; a VM backend only watched.
- **Y13. Where it shows.**
  - Options: New Task's choice, a pane chip and a Settings ▸ Agents column
    / a setting only.
  - Recommendation: **all three**, made from the launch code so they
    cannot disagree with it (`AgentCapabilities`' pattern).
- **Y14. Spikes.**
  - Options: run H1–H9 (each starts real agent sessions in scratch
    folders, against a fake model server) / only H1, H2, H4 / none.
  - Recommendation: **H1, H2, H4, H5 first**; they decide whether stage 1
    is worth building. H9 only with a test keychain.
- **Y15. One choice or two.**
  - Options: one "Isolation" choice per task (container for Linux
    projects, host sandbox for macOS) / the host sandbox only / the
    container only.
  - Recommendation: **one choice**, built host sandbox first (smaller,
    covers this repository), container after. Bet E still allows only one
    of the second window and the sandbox; D-10 put the window first.

## Sources (read 2026-12-05)

- Claude Code: `claude --help` (2.1.322); the binary's strings (settings
  schema, Seatbelt profile generator); code.claude.com/docs/en/sandboxing;
  github.com/anthropic-experimental/sandbox-runtime.
- Codex: github.com/openai/codex at `a4f5ee3`:
  `codex-rs/sandboxing/src/seatbelt.rs`, `seatbelt_base_policy.sbpl`,
  `seatbelt_network_policy.sbpl`, `codex-rs/protocol/src/permissions.rs`,
  `codex-rs/utils/cli/src/shared_options.rs`, `codex-rs/cli/src/main.rs`;
  learn.chatgpt.com/docs/sandboxing.
- Gemini CLI: github.com/google-gemini/gemini-cli at `v0.72.0`:
  `packages/cli/src/utils/sandbox.ts`, `sandbox-macos-permissive-open.sb`;
  `docs/cli/sandbox.md`.
- opencode: github.com/anomalyco/opencode `SECURITY.md`.
- pi: github.com/earendil-works/pi `README.md`,
  `packages/coding-agent/docs/containerization.md`,
  `packages/coding-agent/examples/extensions/bash-spawn-hook.ts`.
- macOS: `man sandbox-exec`; the nesting check above.
- Overterm: the files in Section 0; docs/testing.md; the container
  analysis (owner's draft).
