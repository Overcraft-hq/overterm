# Overterm in Rust

Overterm is being written again in Rust: one app for macOS, Linux and Windows,
its interface in GPUI, its terminal Ghostty's core drawn by us. The Swift app
ships from `main` until this one takes its place. The work gathers on the
branch `rust` — pull requests go there — and reaches `main` once.

## Layout

| Path | What |
|---|---|
| `Cargo.toml` | the workspace: shared lints, edition, profiles, and the dependencies two crates or more use |
| `core/crates/*` | what has no interface: files, processes, protocols, rules. Never GPUI, never a desktop crate |
| `desktop/crates/*` | the app, over the core. `app` is the program (`overterm-app`) |
| `core/crates/workspace-rules` | the rules below, as tests |
| `core/crates/links` | an `overterm://` link read as untrusted text: the four forms it may be (a tab, a folder, a setting, a review) or why it is none, a tab's link written, the repository a review's number is in |
| `core/crates/incoming` | what a link to Overterm asks this app for: those four forms, `new-task` and `attention`, a folder of Windows, the preview's own scheme |
| `core/crates/licenses` | what the app ships and under which licences, for its Acknowledgements |
| `core/crates/ghostty-vt-sys` | Ghostty's terminal core, built from its pinned source and linked |
| `core/crates/ghostty-vt` | a terminal over that core: output, frames, events, input, scrollback, images |
| `core/crates/ghostty-config` | a person's Ghostty configuration, read by Ghostty's own rules; its themes |
| `core/crates/text` | a text being edited: its places, edits and undo, commands, finding, and its file |
| `core/crates/syntax` | a text's language, its syntax tree kept up with the edits, highlights by line |
| `core/crates/lsp` | the language servers: found, started, told of a text's edits, asked, ended |
| `core/crates/vim` | Vim's keys over a text: what each one does, for the editor to do |
| `core/crates/agents` | the coding agents in the panes: what each asks and does, how it is answered, started and picked up again, who needs the person first |
| `core/crates/agent-tools` | tools of the bridge that need no crate of their own: what an agent tells and asks the person of itself, what it may read of the computer and of the disk |
| `core/crates/notes` | a vault of notes as Obsidian keeps one: its files, links, index, renames, search, bases, drawings |
| `core/crates/agent-container` | an agent in a Linux container of its worktree: what it is given and never given, its network and the egress in front of it, its record, the line that enters it, made, woken, stopped, removed and swept on Docker's engine; only on a Mac |
| `core/crates/browser` | the browser column's rules, apart from any web view: its row of chrome, which links it takes, what agents may reach, what extensions are granted |
| `core/crates/masking` | what must not be read in a text somebody else wrote: credentials, an address's password |
| `core/crates/kube-rows` | what a cluster serves, and its lists as rows: what to ask and when, reading, following, sorting, filtering |
| `core/crates/kube` | the way to a cluster: a person's contexts from `kubectl`'s own files, and what is asked of one |
| `core/crates/kube-detail` | one object: what is said of it, what hangs on it, its events, history, YAML and logs, and when each is read |
| `core/crates/fakes` | servers that are made up, for tests: where one listens (the loopback, or a socket in an isolated run's folder), its end with its value, an area's own in its folder; the databases' Redis, S3 and Prometheus/Loki/Tempo (`databases`); the Swift scenarios' Docker engine and Kubernetes API server run on the Mac until an area has its own (docs/scenarios/README.md) |
| `core/crates/kube-fake` | a cluster's API server that is made up, for tests: as values, and over HTTP on 127.0.0.1 |
| `core/crates/kube-gitops` | what Argo CD and Flux deploy, from where and how it goes; what of it git may be given |
| `core/crates/kube-agents` | what an agent may read of the person's clusters, as the bridge's tools |
| `core/crates/kube-metrics` | what a cluster's pods and nodes use, from metrics-server while somebody looks, and what objects say of themselves in numbers |
| `core/crates/kube-prometheus` | a cluster's Prometheus: found, asked what it holds, and asked no more than it can bear |
| `core/crates/kube-charts` | what a cluster's numbers look like: its charts, when a volume is full, what a container should ask for |
| `core/crates/terraform` | what Terraform and its files say (a plan, a state, what it says as it goes, a checkout's roots), read by an allow-list and masked as it is read |
| `core/crates/settings` | what a person can set, and their keys: `settings.json` and `keybindings.json` read, edited in place — each edit read again before it is written, so that it has happened and changed nothing else —, and what of a change is held back |
| `core/crates/themes` | Settings ▸ Themes without a window: a Ghostty theme file read for drawing it, the catalogue (the person's folder before Ghostty's own table from `ghostty-config`), the gallery's filter, grid and Back, a theme file edited in place, a VS Code theme imported. A crate of its own: `ghostty-config` reads a configuration by Ghostty's rules for the terminal; this is the settings page's, which draws, filters and writes theme files |
| `core/crates/palette` | ⌘K without a window: rows ranked for what is typed, every command with its key as bound now, every setting a row (a security one never turned from there), the command history kept — never a line with a secret —, ranked and browsed |
| `core/crates/terraform-run` | what starts terraform: which program, with which variables, and the few command lines there are |
| `core/crates/terraform-agents` | what an agent may ask of Terraform, as the bridge's tools |
| `core/crates/activity` | what runs on the computer: whose it is, what it uses, its ports, what was left behind, how it is stopped |
| `core/crates/runnables` | what a checkout has to run, by its Makefile, `package.json` and justfile: read, never run |
| `core/crates/disk` | what the disk holds: what a folder is and whose, what removing it frees, what may go and what is asked first |
| `core/crates/docker` | the Docker engine as Overterm speaks to it: found as the CLI finds it, reached over `overterm-net` (a remote one through the system's ssh forwarding its socket, started by `overterm-platform`), the `docker` CLI run through `overterm-platform` for what the API doesn't say (Compose's resolved files, buildx's history, Scout, a runtime's status), a fake engine of the tests' own; its answers, its log and JSON streams, archives, builds, Scout's reports, image names, stats, platforms, the lists' filter, Testcontainers' runs, Compose's projects — its files read, never written — and what they say (`facts`), an image older than its code (`stale`), a commit's plan, a volume's and a container's files, a tag's news from its registry, Apple's `container`, an agent's brief's parts, the list's CPU and memory read while a page wants them (`usage`), the containers' events kept for an Events tab (`events`); what a resource page's state shares, `page-state.md` |
| `core/crates/usage` | what the agents used and what is left, what they are doing, the conversations they kept and why they changed a file, from the files that they write themselves |
| `core/crates/tasks` | what New Task began: each task's text, worktree, agent and pull request, kept beyond its tab; what a new one begins with, and one put away and taken up again |
| `core/crates/checkpoints` | a checkout as it was at an agent's every turn, kept beside the repository; compared with, and put back |
| `core/crates/bridge` | the server by which agents reach the app's tools, and the one place where a person is asked for a yes |
| `core/crates/logs` | a log read and kept, whoever writes it (Docker, Kubernetes): lines, the feed's bounded store, errors and pins, the paths a line names, a source followed again |
| `core/crates/blocks` | what a pane has run: the command ledger from the shell's titles, its exits and the scrollbar; the list of its commands, each one's output out of the scrollback, what is said of one; its whole output as it goes out |
| `core/crates/clipboard` | the clipboard history's rules: what a copy is, whether it is kept and how — never Overterm's own secrets nor a password manager's, what looks like a credential only when asked —, how an item is said; the history's SQLite file, 0600 before SQLite opens it, in a 0700 folder, never through a link, deleted rows zeroed |
| `core/crates/swift-text` | text as the Swift app reads and writes it where Rust's own differs: a number as `Double(String)` reads one and as Swift prints it, and a list's cell kept from running in a spreadsheet (`ListExport.inert`) — the one copy the database's, a cluster's and Activity's lists use |
| `core/crates/foundation` | the Swift app's state files as Foundation writes them: `JSONEncoder`'s pretty JSON byte for byte (and `JSONSerialization`'s compact one), a file written whole, one that can't be read set aside |
| `core/crates/snippets` | saved commands and their `{{placeholders}}`: the person's in `snippets.json`, a repository's `.overterm/snippets.json` read and added to without moving the team's bytes — never through a link —, Run… on a file's `{{file}}`, `{{line}}` and `{{selection}}`, and the checkout's own entry points beside them (a Makefile's targets, package.json's scripts, a justfile's recipes — read, never run) |
| `core/crates/saved-layouts` | an island kept by name, its tabs, panes, folders, agents and pins, in `layouts.json` as the Swift app writes it; what a checkout is worked with — its pages cut to their first segment, API environment, database, compose project — in `working-sets.json`, readable by its owner alone — remembered and put back from ⌘K by `overterm-app`'s `working_sets`, each page saying what it shows through a small hook of its own (`overterm_browser_column::addresses`, `Apis::picked_within`, `overterm_database_page::chosen_connection`, the Docker hub's snapshot) |
| `core/crates/onboarding` | learning as you go: which launch this is, what a fresh install sets once, the welcome sheet, the Start card's steps and tips and every sentence they say, the setup check's rows and what it finds — each agent's CLI on the PATH or in a known place, looked at and never run, nothing in a folder macOS guards |
| `core/crates/search` | ⌘F's and Go to File's rules: the fuzzy score and file names ranked, git grep's arguments and its output read back, the panes that printed a query, which rows each scope shows |
| `core/crates/github` | what the person's `gh` answers, read: pull requests, their checks, conversation and review threads, CI gone red and a failed job's log, masked, the inbox across repositories in one GraphQL call and what of it is unread; a review's comments where GitHub anchors them, the one request that posts them and its question, the notes and briefs an agent is handed (`review`); `gh` itself, run through `overterm-platform` with git's environment, its login its own |
| `core/crates/answers` | the shared answers' reader: the cases the Swift app records under `Tests/Answers`, checked byte for byte (docs/rust-answers.md) |
| `core/crates/settings` | settings.json and keybindings.json as the Swift app reads and edits them: JSON5 read, edited in place, the schema, what is held when changed outside |
| `core/crates/cli` | the `overterm` command: its words, the app it reaches and what it is told |
| `core/crates/git` | git as Overterm reads it: status, diffs, the log and its graph, refs, stashes, worktrees, blame, search, conflicts, stacks' readers, a remote's address without its password; a review's patch cut into files, its rows side by side, its file list and filter (`review`), what changed inside an edited line (`highlight`); By Reason's hunks under the reason of the edit that made them and the composer's Draft (`reasons`) |
| `core/crates/net` | HTTP/1.1 — or HTTP/2 (`Protocol::Http2`: prior knowledge over TCP or a unix socket, ALPN `h2` over TLS) — to a server over TCP, TLS (the system's certificates, or a configuration of the caller's) or a unix socket: bounded, cancellable, streamed, upgraded into bytes both ways; a body written as it goes beside its answer read as it comes (`duplex`), an answer's trailers |
| `core/crates/api` | the API client's files and plans: Bruno's `.bru` written back byte for byte, a request, variables, the plan that goes out, AWS SigV4, the importers (cURL, `.http`, Postman, OpenAPI in JSON or YAML), GraphQL's schema and its Prettify (`graphql_format`), Protobuf by descriptor, saved examples, the mock server's answers, a collection on disk, cookies, MCP servers' configs and OAuth's pure parts, an environment's secrets, a WebSocket's plan, a gRPC request's plan (`grpc`: metadata, auth, messages, .proto files, the client certificate bruno.json names), what a checkout offers to start from (`discovery`: OpenAPI, Postman and .http files) |
| `core/crates/api-script` | the API client running: Bruno's scripts in Boa over the Swift app's own prelude, a request from start to end, the HTTP client over `overterm-net`, the collection runner, WebSockets; the MCP client (`mcp`: JSON-RPC over a process's stdio started by `overterm-platform`, Streamable HTTP and the 2024 SSE transport, the server's own requests answered, refused or waited on) and MCP authorization's network side (`mcp_sign_in`: discovery, registration, the loopback redirect, the token exchange and refresh); gRPC (`grpc`: over `overterm-net`'s HTTP/2, unary and every stream, length-prefixed messages by `overterm_api::protobuf`, gzip read, status and trailers, server reflection, a call left open; mTLS — `identity`: bruno.json's files read, a PEM certificate and key, PKCS#8 encrypted or not, or a PKCS#12 bundle, by `overterm-database-tls`'s loader and presented through it; `protoc`: a collection's .proto files compiled by the machine's protoc, run through `overterm-platform`, its descriptor set read by `overterm_api::protobuf::file_set`); an API a tab serves, found at the paths frameworks publish OpenAPI at (`discovery`); the agents' `api_` tools as far as they are pure (`agent`: their definitions, arguments, what an agent is told — credentials masked, secrets taken out) and a request's responses this session (`history`) |
| `core/crates/database` | the database client's core: SQL's text and dialects, completion, export, every console language and the per-kind dispatcher, connections and their secrets, table edits, a table browsed (`browse`: a one-table SELECT's WHERE and ORDER BY written again in place or refused, a cell as a condition, the filter bar's completion), S3's signer, the SSH tunnel, Kafka's wire, BSON and Mongo's sign-in; sizes in `ByteCountFormatter`'s English words (`byte_count`: a file's in thousands, a server's in 1,024s, pinned to Swift's answers); a server's page (`monitoring`: `Driver::monitoring` gives the `Monitoring` a driver has — its parts, the overview's facts, sessions, slow queries, locks, sizes, each said when the engine can't) |
| `core/crates/database-sqlite` | SQLite through its C library, bundled: the one database crate with `unsafe`, each block with its reason; a file of the app's own beside the client (`file`: opened only if there, never through a link, values bound, rows as SQLite holds them); the server page's overview (the file, pages, free pages, journal, encoding, tables) and `integrity_check` on request |
| `core/crates/database-postgres` | PostgreSQL's protocol: SCRAM, TLS, cancel, the catalog, values as the server writes them; the server page (`monitor`: every part, Redshift's from its own system tables; sessions stopped by `pg_cancel_backend`/`pg_terminate_backend`, never its own) |
| `core/crates/database-kafka` | Kafka over `KafkaWire` on a socket: SASL PLAIN, SCRAM and OAUTHBEARER (the client credentials grant at the token URL, its token kept until 80 % of its life), GSSAPI with the system's Kerberos ticket (`kerberos`: RFC 4752 through `overterm-gssapi`, the default ticket or the user's principal, `<service>@<host>`, no security layer; macOS and Linux, said on Windows — Swift's `KafkaKerberos`), TLS with a client certificate when the connection names one (`identity`: the PEM chain's file, the key or PKCS#12 bundle and its passphrase the keychain's — Swift's `KafkaClientIdentity`), each partition's leader, topics, PEEK by offset (gzip, Snappy, LZ4, zstd), PUBLISH, groups and their lag; topics created, deleted, their configs read and changed; an empty group's offsets reset, the plan first, EXECUTE an admin's OffsetCommit; a Schema Registry's values (`schema`: Confluent's five-byte frame, the schema fetched by id over `overterm-net` and kept for the connection, a failure a minute; Avro's binary encoding and Protobuf's wire format against the registry's own text — both read here, every count and nesting bounded —, JSON Schema as text, a `schema` column saying how); TAIL (`tail`: a topic followed as an `overterm-logs` source, by offset from each leader as no consumer group, on connections of its own; its own place kept, so a dropped stream goes on with nothing twice; shown again, a partition far behind skips to its newest, said; a failure tried again from where it was, longer each time, unless the topic is gone or the broker refused; 500 records a partition a round, a fetch grown to 16 MB at most; stopped by dropping its stream); the server page's overview (brokers, topics, partitions under-replicated or leaderless, groups — what the protocol says, no JMX) |
| `core/crates/database-mongo` | MongoDB's and DocumentDB's OP_MSG on a socket: SCRAM, TLS, a replica set's primary, `mongodb+srv://`'s DNS (`dns::system`: macOS's own resolver through `overterm-dnssd`, a VPN's split DNS too; elsewhere `/etc/resolv.conf`'s servers over UDP), cursors, the catalog by sampling, the mongo shell's statements; the server page (`monitor`, read over the driver's connection in `page`: serverStatus and hello, `$currentOp`'s operations as sessions and lock waits, the profiler or `$queryStats`, storage; killOp — DocumentDB's without slow queries and locks) |
| `core/crates/dnssd` | macOS's system resolver through dnssd's `DNSServiceQueryRecord`, as Swift's `MongoSRV` asks it: a name's records as the Mac resolves them, scoped resolvers included, five seconds at most; the C binding is the crate's purpose and its `unsafe`, each block with its reason; empty elsewhere |
| `core/crates/gssapi` | Kerberos through the system's GSS-API (RFC 2744): macOS's GSS.framework, MIT krb5's or Heimdal's libgssapi on Linux, loaded with `dlopen` when first asked (never linked, so a Linux machine without Kerberos runs everything else); a credential, an initiator's and an acceptor's context, wrap and unwrap; the C binding is the crate's purpose and its `unsafe`, each block with its reason; empty on Windows (SSPI's). `tests/realm` makes a throwaway MIT KDC realm for tests — skipped without its tools |
| `core/crates/database-mysql` | MySQL's and MariaDB's protocol, spoken here: the v10 handshake, mysql_native_password and caching_sha2_password (its RSA step too), TLS, text queries, values as the server writes them, KILL QUERY; the server page (`monitor`: every part, MariaDB told by the server's version; KILL QUERY / KILL, never its own thread) |
| `core/crates/database-oracle` | Oracle's protocol, spoken here with no Instant Client (after OracleNIO and python-oracledb's thin mode, Apache-2.0): TNS packets, the connect and the listener's refusal, TCPS (its renegotiation too), O5LOGON with 11g and 12c verifiers and the server's proof checked, 23ai's fast sign-in, execute, define and fetch, a CLOB's start by a LOB read, the server's break answered with a reset; values as Swift's `OracleValueText` says them, DBMS_OUTPUT after a block, DESC; the server page (`monitor`: every part from the v$ views and dba_segments, a user without SELECT_CATALOG_ROLE told the grant and given user_segments; ALTER SYSTEM CANCEL SQL / KILL SESSION, never its own session nor killing one of Overterm's own, never on a read-only connection); recorded and stand-in exchanges in its tests, a real server only with `OVERTERM_ORACLE_URL` |
| `core/crates/database-duckdb` | DuckDB through its own release library, fetched pinned and SHA-checked (Building, DuckDB): values cast to text in DuckDB, the catalog, keys and a Save in one transaction; its C calls written by hand, the crate's `unsafe` in two modules, each block with its reason; the server page's overview (the file, blocks, WAL, memory, tables, threads) |
| `core/crates/database-redis` | Redis over RESP, plain or TLS; the server page (`monitor`: INFO, CLIENT LIST, the slow log with secrets masked; CLIENT KILL ID); Pub/Sub (`listen`: channels and patterns on a connection of their own, dropped to stop) |
| `core/crates/database-tls` | TLS for the databases' sockets (and the API client's trusted hosts): any certificate, the system's, or a CA's bundle; a client's certificate presented when the server asks (`client_with`), read by the one loader the drivers and the API client share (`identity`: a PEM chain and key — PKCS#8 encrypted or not, PKCS#1, SEC1 — or a PKCS#12 bundle with p12-keystore, AES or the legacy 3DES/RC2; what failed said as a kind, its words the caller's) |
| `core/crates/database-http` | the databases reached over HTTP: ClickHouse, InfluxDB, Neo4j, Elasticsearch/OpenSearch, RabbitMQ, Kafka Connect, ksqlDB, DynamoDB, Prometheus/Loki/Tempo; the server pages (`*_monitor`, each engine's answers read pure and checked against Swift's: RabbitMQ's overview and nodes, connections as sessions, queues by size; DynamoDB's tables; ClickHouse's system tables; BigQuery's jobs and INFORMATION_SCHEMA; InfluxDB's by version; Neo4j's transactions and counts; Elasticsearch's and OpenSearch's health, tasks, Query Insights and indices) |
| `desktop/crates/terminal` | a terminal pane: a program's screen drawn, and keys, mouse, clipboard and drops given to it |
| `desktop/crates/editor` | the editor people see, over the text and its syntax: a file, or a text others embed |
| `desktop/crates/info` | what runs in a tab, in a panel under it; the one reading of the computer for the app |
| `desktop/crates/activity` | the Activity page: every process and port of the computer, read only while it shows |
| `desktop/crates/disk` | the Disk page: what each checkout and each tool's cache takes, read only while it shows |
| `desktop/crates/api` | the API client (⌥⌘R): the Bruno collections of the checkout in front, a request open as a form over its file's text in the editor (every edit an edit to the text, ⌘S Bruno's file), sent (secrets from the platform's store) and answered, its responses kept for the session and compared; requests and folders made, renamed, put in the Trash, a collection imported, a folder run; read only while it shows |
| `desktop/crates/db` | the Databases page (⌥⌘B): the saved connections in their groups, schemas and tables under an opened one, the connection form (secrets to the platform's store, never the file); opened and read only while it shows |
| `desktop/crates/notes` | the sidebar's notes (⌥⌘N): a vault's tree, links, outline, tags and tasks, a note as it reads, and what agents may ask of the vault |
| `desktop/crates/docker` | the Docker page (⌥⌘P): containers by compose project with their CPU and memory, images, volumes, networks, a container's overview, log and events beside the list; read only while it shows |
| `desktop/crates/logs` | a log tab, whoever writes the log (Docker's container, later a pod's): the filter (words, a regular expression, marking), levels, a merged feed's sources, the errors strip and pins, Copy and Save As; the lines `overterm-logs`' |
| `desktop/crates/resource-list` | the list of any page that shows many of one kind: columns, sort, choice and keys, its rows the page's |
| `desktop/crates/chart-view` | a chart over time, drawn: one for every page that has any |
| `desktop/crates/kubernetes` | the Kubernetes page: contexts, every kind of a cluster as a list, one object beside it, and what a person changes of it; the sidebar's panel of a checkout, with what is bound to it and what deploys it |
| `desktop/crates/terraform` | Terraform in the window: a checkout's roots in the sidebar, a plan and its apply at the right |
| `desktop/crates/changes` | what changed in the checkout of the tab in front, at the right of the window (⌥⌘D): Uncommitted or since the branch left its base, each file's diff, a file, a hunk or picked lines staged, taken back or thrown away, a commit; read only while it shows |
| `desktop/crates/review` | a review over the tabs (⇧⌘R): a branch with what isn't committed, some commits, a range or a pull request (`gh pr diff`), its files at the left, the one picked side by side, `j` `k` `n` `p` `v` and `/` |
| `desktop/crates/checkpoints-view` | an agent's checkpoints of a checkout: what changed since one, why, and the way back |
| `desktop/crates/clipboard` | the clipboard history: watched only while Settings ▸ Clipboard has it on, each copy judged and kept by `core/crates/clipboard`'s rules on a thread of its own, its key taken from every app (`overterm-platform`'s `hot_key`), its panel over the window or over another app; an isolated run's clipboard a stand-in in its folder, its key a recorder |
| `desktop/crates/onboarding` | the welcome sheet a fresh install's first start opens with, once: the panels to keep and the look, each its setting as it is pressed |
| `desktop/crates/inbox` | all that waits for the person in one list, and answered there |
| `desktop/crates/menu-bar` | the item in a Mac's menu bar and its menu |
| `desktop/crates/quick-look` | a Mac's own preview of a file, for the files' panel |
| `desktop/crates/webview` | a web page in a window: the system's engine laid over the place GPUI keeps for it (WebKit on a Mac; none yet elsewhere), its state read, a script run in it, a picture taken; its data in memory unless asked to be kept |
| `desktop/crates/browser` | the browser at the right of the window (⇧⌘B): each terminal tab's pages, the address with Back, Forward and Reload, a page's chips, how far it loaded or why it didn't, the browser's keys; where a system has no engine in a window, pages open in the person's browser |
| `desktop/crates/simulator` | the iOS simulator beside the terminal, on a Mac: what `simctl` lists and is asked, where a tap lands and the keys that type a text, the screenshots' fallback, the agents' `sim_` tools; what needs no Xcode, built everywhere |
| `desktop/crates/preview` | a file shown other than as text: 3D models, pictures, tables, PDF |
| `desktop/crates/update` | is there a newer Overterm: versions compared, the preview's releases read and its file picked for this computer, the release's signed sums checked before a download is used, what each system does with it, what is said of it, the changelog's entries and the What's new chip (Building, Updates) |
| `desktop/crates/import` | what the shipped app keeps for a person, copied into the preview's own folder |
| `desktop/packaging/macos` | the app as a Mac's bundle: its programs, its icon, what it says of itself, signed |
| `core/crates/links` | an `overterm://` link read as untrusted text: the four forms it may be (a tab, a folder, a setting, a review) or why it is none, a tab's link written, the repository a review's number is in |
| `core/crates/command-line` | a command line read as a shell splits it, never run: its commands, and the program behind `sudo` and the like |
| `core/crates/layout` | what a window holds and by which rules: tabs, their order and islands, panes, the sidebar |
| `desktop/crates/window` | the app's window: the strip in the title bar, the sidebar, panes, menus, keys |
| `desktop/crates/e2e` | the app tried end to end from inside: scenarios an area a folder, the window read as text, the runner (Scenarios) |
| `desktop/crates/files` | the sidebar's files: a checkout as a tree, kept as the disk has it |
| `desktop/crates/notify` | what the system tells the person of a tab that needs him: which notice, its words and buttons, until when, on each system |
| `desktop/crates/field` | one line to type in; Undo, Copy and their like, one set for all that has the keyboard |
| `desktop/crates/ask-agent` | what the person hands an agent to look at: to which, with what, and the very text that is sent |
| `desktop/crates/ask` | what an agent asks the person, as a card over its pane: what is an answer and what is none |
| `desktop/crates/agents` | the agents of every window at a glance, a card a tab, and the board of tasks as the page's other view; the conversations that they had before |
| `desktop/crates/usage` | what the agents used and what is left of their limits: the gauge at the strip's end, the view at the right, and what is told of a budget |
| `desktop/crates/tasks` | New Task's sheet: what is asked, what is said while it is typed, the worktree made; the board of all tasks, and agents compared |
| `desktop/crates/fonts` | the fonts inside the app, those Ghostty has inside it |
| `core/crates/platform` | the one crate that knows its system: programs, terminals, watching, secrets, the trash, folders, Overterm's own small files, what a second start hands to the app that runs (`handover`) |
| `core/crates/reader` | a file from anywhere, read by a program that closes itself off first: both halves of that |
| `core/crates/model3d` | 3D files as meshes, materials and facts, read by a process of its own, `overterm-model` |
| `core/crates/pictures` | pictures as pixels, still and moving, read by a process of its own, `overterm-picture` |
| `core/crates/pages` | a PDF's pages as pixels and their words, by a process of its own, `overterm-page` |
| `core/crates/typefaces` | the computer's fonts, looked up for a process that can open none |
| `core/crates/chart` | a chart over time up to where it is drawn: its lines as points at a size, ticks, what is under the pointer, its values as CSV |
| `core/crates/table` | the rows of a CSV, TSV or JSON Lines file of any size, read where they are looked at |
| `rust-toolchain.toml` | Rust's version, for rustup and mise |
| `mise.toml` | Zig's version (`ghostty-vt-sys` reads it here) and cargo-deny's |
| `deny.toml` | which licences a dependency may have |

A new crate is a folder with a `Cargo.toml` under one of the two `crates`
folders; the workspace finds it. Its manifest starts:

```toml
[package]
name = "overterm-…"
version.workspace = true
edition.workspace = true
license.workspace = true
publish.workspace = true

[lints]
workspace = true
```

## The rules

`make rust-test` checks them (`core/crates/workspace-rules`), from the
manifests and `Cargo.lock`, which holds every platform's dependencies at once:

- **A core crate reaches no desktop crate and no GPUI**, directly or through
  others. The failure says the way: `core-a → helper → gpui`.
- **Every crate takes the shared fields and lints.** The root's lints hold
  only where a crate asks for them.
- **One version of what two crates use**, in the root's
  `[workspace.dependencies]`. A dependency only one crate uses stays in that
  crate, so adding a crate changes no shared file but `Cargo.lock`; the second
  crate to need it moves it to the root.

`unsafe` is refused by the shared lints. A crate that calls C allows it for
itself, with the reason, and each block says why it is sound
(`// SAFETY: …`, which clippy asks for).

## The system goes through `overterm-platform`

`main` calls `process::warden::run_if_asked()` first, makes one `Platform` and
one `Processes`, and hands them on; there is no global of either. The crate's
documentation has the interface and what each system does
(`cargo doc -p overterm-platform --open`). Code over it does not:

- **use `std::process`, `HOME` or `env::temp_dir()`**, but `Processes`,
  `Platform::environment()` and `Platform::folders()`;
- **call it on the interface's thread**: it blocks. `Runner` gives futures;
- **leave a `Pty` unread** before its end: on macOS its program then never
  finishes exiting;
- **take a `SecretError` for "no password"**, or keep a secret anywhere else;
- **pass over a watcher's `Rescan` or `Unwatched`**: changes were lost, or will be;
- **start a watcher of its own** for a folder others follow too, as a checkout:
  `Platform::watchers()` has one for all, gone with the last;
- **run a `.cmd` through `cmd /c` itself**: npm's programs are such files on
  Windows, agents and language servers among them. `find_program` finds them
  and `Command` starts them, node with its script for those npm, pnpm and yarn
  made (`Shim`), so that Ctrl+C asks nothing and arguments arrive as they are;
- **name a socket in the runtime folder** with more than 30 bytes;
- **leave a program that reads others' files open on Windows**: there one can't
  close itself off, it is started so, with `Command::confined`;
- **ask for `Platform::the_persons` in a test**: it is refused there.

**Isolated runs.** A test makes `Platform::isolated`. The app is isolated by
`OVERTERM_ISOLATED`: `1` for a folder that goes with the run, a full path for
one that stays. Folders, trash and secrets are then the run's own, and a child
gets only the variables on the list in `platform/src/environment.rs`. One more
is set by name, `platform.environment().with("KUBECONFIG", …)`. A mise or rustup
shim finds nothing in the new home: use the tool's own folder.

**An app that is started from a terminal of Overterm's** has that terminal's key to
the agents' bridge in its environment. `Platform::environment` hands on all of the
person's variables but those (`is_a_way_in`): with them the agents in the new app's
panes would speak to the other app, in the name of the terminal it came from.

**The folders it makes are the person's alone**, and the temporary and the
runtime one are looked at each time: one that is somebody else's, a link, or
open to others is refused. On Windows that takes a list of rights of the
folder's own, for `%TEMP%` may be a `C:\Temp` that every user reads; what is made
in it takes that list over. A disk that keeps no rights (exFAT) is refused with
it.

**A file that is read as it was looked at** (`sealed::Sealed`), as Terraform's
plan has to be: `take` leaves it without a name, `lend` reads it again, compares
its SHA-256 and gives it to one run (`Command::reading`). On macOS and Linux that
is descriptor 3, `/dev/fd/3`. Windows has no such thing: there the app's own is
open to nobody else and gone when it is closed, and a run reads a copy that
nobody can change, rename or delete while the program runs. That its path leads
to it takes that no folder above can be renamed meanwhile: NTFS refuses it while
a file below is open, as `tests/sealed.rs` tries on GitHub's machine.

**A program that outlives the app**, as Terraform's apply has to:

- `Processes::hold_launched` starts it suspended behind a launcher, the app's own
  program with an argument of its own (`run_if_asked`). `Held::id` is written
  down before `release`. The launcher writes down that it is about to start the
  program and then which process it is (`Began`), hears an interrupt and goes on
  waiting, ends the program's helpers, deletes its copy on Windows and writes how
  it ended to a file (`Outcome`), whole or not at all. Helpers are known by how
  their names begin, and one whose parent goes on is left to it; what else the program
  leaves goes on, and is named there, but for the hosts that Windows starts for its
  consoles. Where a script of the program's name has ended and the program goes on, that
  is waited for.
- **The app's next run** asks `ProcessId::is_running` first and reads the
  `Outcome` after. Neither: the launcher was killed, the computer went down or the
  disk was full, and how it ended nobody knows. An app that is still there sees the
  launcher's own code. The program may run on then, and `Began` names it on every
  system. As long as the launcher is there, `Processes::signal_session` interrupts
  the program; whoever sends one waits for `Began::As` first, or it may be lost.
- **It may not outlive the app after all**: in a job that lets nobody out, as some
  remote logins on Windows are, it ends with it. `Processes::can_outlive_the_app`
  says so before anything is started, for the person to know. systemd does the same to
  what a service starts, which nothing says.
- **After a restart of the computer** nothing of it runs. `this_boot` has
  another name then, so what was kept with the older one was cut off. On Windows no
  clock says it, for with its fast start the system goes on after a shutdown. There it
  is the event that Windows writes each time a computer is turned on, but for one that
  only comes out of hibernation. Where the log has none, it isn't known.
- **On another computer** its number says nothing. `this_machine` names this one, by the
  id that the system has for itself, for what is kept in a home that two may share.
- On Windows the app has no console, nor has its launcher: an interrupt goes to it
  by an event with a name of this logon's own, and it presses Ctrl-Break for the
  program alone. From another logon (ssh, another desktop) it isn't heard.
  GitHub's machine tries all of this with a program of ours. With the real
  terraform, from an installed app and across a sign-out nobody has yet.

**A run that holds a lock is let go, not killed, when the app quits**
(`Run::let_go_when_quitting`): Terraform's plan, whose lock would stay in the
person's name. It is asked to end as any other, and has the time that
`Processes::shutdown` gives; if it still runs then, it goes on alone, the run says
`Stopped::LetGo`, and the app's own program is started once more to read what it
says, because a program in Go ends at the first word nobody reads. Nobody learns
how it ended, and what it wrote, a plan with secrets in it too, is for the next
start to delete.

- **A run is asked to end once**, whoever does it first, the person or the quit:
  at a second interrupt Terraform gives up at once, and leaves its lock.
- **Only a person who insists asks again** (`Run::insisted_by`): for what takes
  long to tidy up after a stop, or can't be stopped. The press sends the run's
  own signal once more and kills what is still there when its grace is over; it
  says whether it was heard, came too late, or was for a run that was let go. By
  Terraform's source its second interrupt ends the tidying and names what is
  left, which nobody knows after a kill: give it the time to say so.
- An app that crashes or is killed lets nothing go: its children are ended.
- As tried: with a program of ours, `tests/quitting.rs`. With the real terraform
  and a real lock nobody has yet.

One test is ignored by default, since it mounts a disk image to try the real
macOS Trash: `cargo test -p overterm-platform -- --ignored`.

## Building

```sh
make rust-run     # build in debug and open the window
make rust-test    # every crate's tests
make rust-lint    # formatting and clippy as CI has them; FIX=1 formats
make rust-deny    # licences and known vulnerabilities
make rust-licenses # the licence texts the app shows; CHECK=1 only checks
make rust         # the release build; CONFIG=debug the debug one
make rust-app     # a Mac's bundle, "Overterm Preview.app"; CONFIG=debug the debug one
make rust-clean   # this checkout's Rust builds
```

About says the commit the app was built from: git's for the folder it is built
in, or what `OVERTERM_COMMIT` says where there is no git, else "unknown".

`make rust-run FILE=<a file>` opens it in place of a terminal. The app has
three more programs, which have to lie beside it: `overterm-model` reads 3D
files, `overterm-page` PDF and `overterm-picture` pictures. `make rust` and
`make rust-run` build all four,
`cargo run -p overterm-app` alone doesn't, and then such a file says that this
build has no reader for it.

Without `make` (Windows):
`cargo build -p overterm-app -p overterm-model3d -p overterm-pages -p overterm-pictures --bins`,
`cargo run -p overterm-app`,
`cargo test --workspace`, `cargo clippy --workspace --all-targets`.

A machine is set up once; a new clone or worktree then builds with no step of
its own. Either way needs a C toolchain and the network the first time:

- **With [mise](https://mise.jdx.dev)**: nothing more. It installs the pinned
  Rust, Zig and cargo-deny when they are first used (`make` calls it; by hand,
  `mise exec -- cargo …`). `mise.toml` needs no `mise trust`.
- **With [rustup](https://rustup.rs)**: it installs the pinned Rust by itself.
  Zig of the version in `mise.toml` has to be on `PATH`
  ([downloads](https://ziglang.org/download)), or named by `OVERTERM_ZIG`. A
  Zig of another version is passed over.

### macOS

Xcode or its command line tools. No Metal toolchain: GPUI compiles its shaders
as the app starts (`runtime_shaders`).

### Linux

```sh
sudo apt-get install build-essential libfontconfig-dev libxkbcommon-x11-dev
```

Those are Ubuntu's names; the two libraries bring FreeType's, xkbcommon's and
XCB's with them. Wayland's and Vulkan's are found when the app starts, not
linked.

### Windows

Visual Studio's Build Tools with "Desktop development with C++", for the
linker and the Windows SDK. Git is only needed for the repository itself.

### DuckDB

The DuckDB driver links DuckDB's own library as its release ships it, never
its C++ compiled here (minutes, and gigabytes of disk). Fetch it once a
machine, a version:

```sh
Scripts/fetch-duckdb.sh --rust
```

It is the Swift app's script and pin: the release's archive for this system
(macOS's universal one, Linux's and Windows' for x86-64 and arm64), each
checked against its SHA-256, put with `duckdb.h` in
`$CARGO_HOME/overterm/duckdb/<version>-<system>` — or `OVERTERM_DUCKDB_DIR`,
which the crate's build.rs reads too. The build fetches nothing. Without the
library the crate builds all the same, says so in a warning, and its driver
says so when it connects; its tests skip. `OVERTERM_DUCKDB_REQUIRED=1` makes
that a failure, as CI and a release build have it. build.rs links a hard link
to the library (else a copy) in its OUT_DIR, which Cargo puts on the loader's
path for every test and `cargo run`. Nothing puts it there for a shipped app:
that is the packaging's, below.

To bump DuckDB: the script's version and its five digests, from the release's
page, and `core/crates/licenses/pinned/duckdb` (its version, pin and
LICENSE; `make rust-licenses CHECK=1` refuses the old pin).

#### What the packaging must do for DuckDB

Linux's packager is `desktop/packaging/linux` (#166), Windows'
`desktop/packaging/windows` (#168) — Packages, below; macOS's is `overterm-bundle`. `overterm-app` links the library by name (the Databases page
depends on the drivers) when the build found it, and the loader finds it at run time, never
from the build machine's folder. Each packager does the following.

- **Build with `OVERTERM_DUCKDB_REQUIRED=1`.** A release without the library
  builds otherwise, and its DuckDB kind only says so when it connects.
- **macOS.** The release's `libduckdb.dylib` is universal (x86_64, arm64).
  Its install name is `@rpath/libduckdb.dylib`, and it links only
  `libc++` and `libSystem`.
  - Copy it to `Overterm.app/Contents/Frameworks/libduckdb.dylib`, thinned
    to the app's architectures with `lipo` if the app isn't universal.
  - Give the binary an rpath `@executable_path/../Frameworks`. Either
    `overterm-app`'s own build.rs prints
    `cargo::rustc-link-arg-bins=-Wl,-rpath,@executable_path/../Frameworks`
    (a dependency's build script can't add link arguments to the binary,
    so `database-duckdb`'s can't do it), or the packager runs
    `install_name_tool -add_rpath` before signing.
  - Sign the dylib again with the app's identity, before the app.
    DuckDB's own signature (hardened runtime, their team) fails the hardened
    runtime's library validation in an app signed by another team. Any
    `strip` or `lipo` happens before signing.
  - Check: `otool -l` on the binary shows the `LC_RPATH`, and the bundle opens
    a DuckDB connection with `DYLD_*` unset.
  - `overterm-bundle` does all of this when `overterm-app` names the library: it takes the
    one `database-duckdb`'s build script left beside the programs, copies it to
    `Contents/Frameworks`, adds the rpath with `install_name_tool` and signs it before the
    programs. A build without the library carries none.
- **Linux.**
  - Ship `libduckdb.so` in the package's own library folder: the AppImage's
    `usr/lib`, or the .deb's `/usr/lib/overterm`. Never the system's
    `/usr/lib`, where it could clash with a distribution's DuckDB.
  - Link the binary with a RUNPATH to that folder relative to itself
    (`-Wl,-rpath,$ORIGIN/../lib`, or wherever the package puts it beside
    the binary).
  - Check with `readelf -d` that the binary's `NEEDED` names `libduckdb.so`
    and its `RUNPATH` is there.
  - `LD_LIBRARY_PATH` must not be what finds it.
- **Windows.** Ship `duckdb.dll` beside `overterm.exe`: the loader searches
  the executable's own folder first. `duckdb.lib` is only the import library
  for linking, and doesn't ship.
- **The licence.** DuckDB's MIT text is on the Acknowledgements page already.
  `core/crates/licenses/pinned/duckdb`, pinned to the script's
  `DUCKDB_VERSION`, puts it in `target/licenses`, the folder the packager
  ships, for all three systems.

### Packages

The preview's packages are made by `.github/workflows/rust-packages.yml` on
GitHub's machines, from a release build, checked from the package alone and
kept as the run's artifacts for 14 days — never a release: the release
workflow calls it for one (Releasing the preview).
It runs for a push to `rust` that changes the Rust code, a pull request that
changes `desktop/packaging`, or by hand; it doesn't wait for `rust.yml`.

**Linux** (`desktop/packaging/linux`, #166): `package.sh` makes a .deb and an
AppImage of `target/release`, `target/licenses` and DuckDB's library;
`verify.sh` checks them. Both hold one tree, `usr/lib/overterm`: the app and
its three readers, `libduckdb.so`, `licenses/`. The app's RUNPATH is
`$ORIGIN`, set by `patchelf` when packaging, so the build itself is the same
as `make rust`'s. `/usr/bin/overterm-app` links to the app — `overterm` is the
CLI's name. The desktop file and the icon are `io.github.overcraft-hq.overterm`,
the Swift app's bundle identifier. The .deb's dependencies are what
`dpkg-shlibdeps` reads off the binaries, and `libvulkan1`, which GPUI loads
when it starts. Built on Ubuntu 22.04: its glibc (2.35) is the oldest the
packages run on — Ubuntu 22.04, Debian 12 and newer. The workflow installs and
removes the .deb on a stock Ubuntu and starts the AppImage on a screenless X
server; what it can't see is a person's to try:

- a window on X11 and on Wayland (GNOME, KDE), on a clean Ubuntu 22.04 and 24.04;
- the menu entry, its icon, and the dock's icon matching it — GPUI is given no
  `app_id` yet, so Wayland can't tie the window to the desktop file;
- links: the desktop file claims no scheme before a link can be handed to the app
  that runs (Links);
- Turkish and Japanese input (IBus, Fcitx), Orca, and Claude Code in a pane.

**Windows** (`desktop/packaging/windows`, #168): `package.ps1` puts the four
programs, `duckdb.dll` beside them and `licenses\` in one folder and gives it
to Inno Setup (`overterm.iss`). Inno Setup, not MSI or MSIX: MSIX installs
nothing unsigned, so a preview without a certificate couldn't be tried at all;
an MSI per user is awkward in WiX and its toolset is a download of its own,
where Inno Setup is one script, on GitHub's Windows image, installs for the
person alone without an administrator (or for everyone, if they choose), and
its uninstaller removes what it installed and nothing more — `%APPDATA%\Overterm`
and `%LOCALAPPDATA%\Overterm` stay. The shortcut carries the AppUserModelID
`io.github.overcraft-hq.overterm`, which notifications and the taskbar go by.

Signing is a step that runs only when the repository has the secrets
`WINDOWS_CERTIFICATE_PFX` (the code-signing certificate and its key as a
PFX, base64) and `WINDOWS_CERTIFICATE_PASSWORD`: the certificate is put in the
runner's user store for the run, `signtool` names it by thumbprint, every
program, the installer and its uninstaller are signed and timestamped
(`duckdb.dll` keeps the DuckDB Foundation's own signature), and the check
then refuses anything not validly signed. Without them everything is unsigned
and SmartScreen warns. No certificate is in the
repository, a test one neither. `verify.ps1` installs the installer silently
for the runner's user, checks the folder, the Start menu's shortcut and Apps &
features, starts the app for 20 s, removes it, and checks that a file in
`%APPDATA%\Overterm` stayed. A person still has to try:

- installing, opening and removing it on a clean Windows 11, and what
  SmartScreen says of an unsigned one;
- a notification and the taskbar's button — the app doesn't set its
  AppUserModelID yet, so Windows may not tie its window to the shortcut;
- the programs have no icon of their own (no resource is linked into them): the
  shortcut and Apps & features show `overterm.ico`, the taskbar may not;
- Narrator, and Turkish input.

### Updates

How the preview finds a newer preview, which file each system takes, and how
that file is checked before it is used: `desktop/crates/update`
(`overterm-update`, issue-tracker#181). Its rules and words that the Swift
app has too (`UpdateChecker`, `Changelog`) answer as Swift's do
(`Tests/Answers/updates`).

**Its own releases, apart from the Swift app's.** A preview is released as
a GitHub release tagged `preview-v<version>`, always a pre-release and never
"latest". The Swift app asks `releases/latest`, which is neither, so it never
sees one. The preview asks for the newest thirty releases and takes only its
own tags, published and marked pre-release, so it never sees the Swift app's.
Its version is the workspace's (`Cargo.toml`, `3.0.0-preview.N`), compared as
SemVer: a pre-release comes before its release, and pre-releases compare by
their identifiers (the one way it answers otherwise than Swift's
`isNewer`). GitHub is asked without gh and without signing in: the
repository is public, and gh is no tool a Linux or Windows machine has.

**What a release carries.** The packages, named as the packaging names them,
and the checksums signed:

| File | For |
|---|---|
| `Overterm-Preview-<v>-arm64.dmg` | macOS, Apple silicon |
| `Overterm-<v>-x86_64.AppImage` | Linux, run from the AppImage (`APPIMAGE` set) |
| `overterm_<v>_amd64.deb` | Linux, installed by the .deb |
| `Overterm-<v>-x64-setup.exe` | Windows |
| `SHA256SUMS`, `SHA256SUMS.sig` | `sha256sum`'s lines for all of the above, and their Ed25519 signature |

In both Linux names the version's `-` is a `~`, which Debian sorts before
the release it precedes (`3.0.0~preview.1`). A system or processor with no
file of its own (Intel Macs, Linux and Windows on ARM), or a release with
two, is sent to the release's page.

**The signature is Overterm's own.** Ed25519 over `SHA256SUMS`, made by the
release workflow with a key only the repository's secrets hold
(`UPDATE_SIGNING_KEY`), checked by the public half built into the app: the
workflow builds with `OVERTERM_UPDATE_PUBLIC_KEY`, the repository's variable
`UPDATE_PUBLIC_KEY` (`verify::PUBLIC_KEY`). One key, free, the same check on
three systems — where each system's own code signing is another tool, two of
them cost money, and none is bought yet; when one is, it signs the packages
as well, and this check stays. A build without the key (`make rust`, the
packages workflow's artifacts) checks for updates but downloads none: it
sends the person to the page.

**Checked before it is used, in this order**: the signature is the key's over
the sums' exact bytes; the sums name the file once; GitHub's own digest of
the file, where it says one, is the signed sum; the download is the size the
release says and hashes to the sum. A download goes to a hidden file beside
where it is going (`.overterm-update-*.part`), deleted at any failure or when
the person gives it up, and takes its name only once all of that passed — so
a file of that name already there stays whole until then. GitHub sends a
download on to its storage once; redirects are followed five times at most,
never from https to plain http.

**What each system does with it** (`install::Plan`), so that an update that
stops half-way leaves the app that runs as it was:

- **macOS**: the disk image goes to Downloads and is opened; the person quits
  the preview and drags the new one to Applications — as the Swift app's
  update does. Installed by Homebrew, the preview's cask is
  `overterm-preview`, never the Swift app's `overterm`, and its upgrade line
  is typed into a tab, never run.
- **Linux, AppImage**: downloaded beside the running AppImage and renamed
  over it — one step on one disk; the running program keeps its file open
  and runs on until it is started again. A folder it can't write in falls
  the person is sent to the page.
- **Linux, .deb**: downloaded to Downloads; `sudo apt install <file>` is typed
  into a tab for the person to run, never run — it needs root. A repository
  of our own for apt is a later step.
- **Windows**: the installer goes to Downloads and is started with
  `/SILENT /SUPPRESSMSGBOXES /NORESTART`; the app quits for it. Inno Setup
  closes what is left of the app (`CloseApplications`), keeps the person's
  choice of "for me" or "for everyone", and puts the old files back if it
  fails part way.

**The app's side** (`desktop/crates/app/src/updates.rs`, over
`overterm-update`'s `state`, which decides what is said and which buttons
there are):

- **When it asks**: once a day at the start, after the window shows, while
  `updates.checkDaily` is on (`updates.lastCheck` in `onboarding.json`), quiet
  unless newer; and at Overterm Preview ▸ Check for Updates…, which opens
  Settings ▸ About. An isolated run asks nobody but a stand-in on 127.0.0.1
  whose port it is handed (`OVERTERM_UPDATE_PORT`, of the platform's `HANDED`).
- **Where it is said**: Settings ▸ About — the version and commit, where an
  update is, its buttons, and What's new — and a chip at the strip's end while
  a newer version is there, which opens About.
- **Nothing without a press**: a release found is said; Download is a press;
  the checked file's next step another — Open Disk Image (by what the system
  opens it with, the platform's `Openers`), Install (the AppImage renamed over
  the running one), Type It in a Tab (the `apt` line, never run), Install When
  It Quits (Inno Setup started as the app quits, `Processes::hold_detached`, so
  closing still asks as ever). A copy installed by the `overterm-preview` cask
  offers Upgrade in a Tab instead. Without the key only Release Page.
- **What's new**: the preview's own changelog, `desktop/CHANGELOG.md`, bundled.
  After an update (the start's `Launch`), with `updates.whatsNew` on, the strip
  says "What's new in <version>" until it is pressed (About, at the entries
  since the version it came from — skipped ones too) or put away with its ×;
  Help ▸ What's New does the same. The keys are Swift's
  (`onboarding.whatsNewSeen`, `onboarding.whatsNewFrom`), in `onboarding.json`.
- **The version** is the workspace's everywhere: `--version`, About, the
  bundle's `CFBundleShortVersionString` (a pre-release read too), the packages
  and the check. The Swift app's `VERSION` is that app's alone.

Not done yet: the `updates` scenarios of `docs/scenarios/181-updates.md` (the
unit tests cover the same against a stand-in server), the acknowledgements in
About, a progress figure for a download, and restarting an AppImage for the
person.

### Releasing the preview

`.github/workflows/rust-release.yml`, run by hand only (Actions → Rust
release → Run workflow) on `rust`; nothing triggers it otherwise, since it
runs a macOS machine and ends in a release. Bump the workspace's version
(`Cargo.toml`, `[workspace.package]`) to the next pre-release and write its
entry in `desktop/CHANGELOG.md` in a commit first: it refuses a version that
isn't one, has no entry, or whose tag or release exists; the entry goes into
the notes under "What changed".
It checks the update key before building, calls `rust-packages.yml` with the
version (the .deb, the AppImage and the installer, each checked as on every
push, built with the key's public half), makes the Mac's disk image itself,
writes and signs `SHA256SUMS`, checks the signature with the public half alone,
and makes a **draft** pre-release `preview-v<version>` with every file
attached. A draft makes no tag and is seen by nobody but the repository's
people.

The owner sets the key once — free, and only theirs to make:

```sh
openssl genpkey -algorithm ed25519 -out update-key.pem
gh secret set UPDATE_SIGNING_KEY < update-key.pem
gh variable set UPDATE_PUBLIC_KEY --body "$(openssl pkey -in update-key.pem -pubout -outform DER | tail -c 32 | base64)"
```

and keeps `update-key.pem` somewhere safe off the computer. Lost, no preview
updates itself again (each is installed by hand once, with a new key); out,
anybody can sign an update, so a new key is made at once, and the previews
built with the old one are installed by hand again. Ticking `unsigned` releases
without it: downloaded by hand, never updated to.

Then, before publishing the draft — publishing makes the tag, and it stays a
pre-release, never "latest", so the Swift app never offers it:

1. Write **What works where** into its notes: what works on macOS, Linux and
   Windows, and what doesn't yet.
2. Install each file on a clean machine: the disk image on a Mac (Apple
   silicon), the .deb and the AppImage on Ubuntu 22.04 and 24.04, the installer
   on Windows 11. Each opens, says this version in About, and runs a shell in a
   tab; the Mac's runs beside Overterm and leaves its files alone.
3. Overterm (the Swift app), on the same Mac, still checks for updates and
   offers none of the preview's.

Once published, from the previous preview on each of the three:

4. It finds this version and updates to it: the AppImage in place, the .deb by
   the `apt` line it types, the installer over the installed app, the disk
   image opened. The updated app opens, says the new version, and the
   person's settings are there.
5. An update stopped half-way — the network cut, the app quit while it
   downloads — leaves the old app running and opening, and no file of the
   update behind but in Downloads.

A step that fails before publishing: delete the draft. After: delete the
release and its tag. Then fix, and run it again with the next version. 4 and 5 need a previous preview
with the app's side of updates (Updates), so they start with the second
preview released.

What costs money or publishes is the owner's alone: running the workflow (a
macOS machine), publishing the release, a Developer ID and notarization for
the Mac, a certificate for Windows (Packages), and the preview's Homebrew
cask, `overterm-preview`, in the tap.

## Ten minutes by hand

What no test can show and would hurt most if it were wrong, the worst first. On
a Mac, from this checkout: `make rust-run FILE="$PWD/README.md"`. Or, since the
Dock, the menu bar and ⌘-Tab know only a bundle by its name, `make rust-app` and
`open "Overterm Preview.app" --args "$PWD/README.md"`. It opens with that file. It has folders of its own, apart from the Swift app's, and reads your
Ghostty configuration. The whole lists are in "To try by hand" of the terminal,
the editor, the window and the previews.

1. **What is typed arrives once.** ⌘T. Type `echo ğüşıöç İ` and Return, then
   ⌥E and E (`é`; with a U.S. layout Option is Alt, skip it), then hold `x` for
   a second. Each letter is there once, and `x` repeats and stops.
2. **What is running isn't lost.** `vim /tmp/try.txt`, `i`, type a word. ⌘Q:
   it asks, and names the tab as still running. Cancel: vim is as it was.
3. **A tab goes to another window with what runs in it.** Right click on vim's
   tab, Move Tab to New Window. The new window is in front; type a word at
   once: it lands in vim. Right click, Move Tab to Window, and back it is.
   `:q!`.
4. **What isn't saved is asked about.** In README's tab type a letter, then ⌘W:
   it asks. Cancel, ⌘Z: the text is as it was, and ⌘W closes the tab without a
   word.
5. **It comes back.** Move the window to the other half of the screen and make
   it smaller. ⌘Q, Quit, `make rust-run`: the same tabs, the same place and
   size, and what was printed above a line that says so.
6. **The title bar is a title bar.** Drag the window by the empty space in the
   strip; click twice there: it grows, twice again: back. Then type: it lands
   in the terminal.
7. **The bar of menus.** Open each menu: lines with their keys, Undo grey over a
   terminal. About shows the version. ⌘H, and a click in the Dock: it is back
   and typing lands in the terminal.
8. **A tab says that it waits.** `sleep 5; printf '\a'`, Return, and ⌘T before
   the five seconds are over. The first tab gets a mark, and "1 waiting" stands
   at the right of the strip, and a tray with a 1 in the menu bar. ⌥⌘↓ goes
   there.
9. **A tab onto a pane.** With two tabs, drag the one that isn't in front down
   over the terminal: five places are drawn. Let go at the right edge: both are
   side by side, and typing goes on in the one you dragged.
10. **A password is typed unheard.** `sudo -k true`, and stay at the question.
    In another terminal app: `ioreg -l -w 0 | grep SecureInput` prints a line.
    ⌃C at the question, ask again: it prints none.

## Ghostty's terminal core

`ghostty-vt-sys` builds `libghostty-vt` from Ghostty 1.4.0's source.

- **The pin** is `ghostty/build.zig.zon`: a commit, and the hash of its
  contents, which Zig checks as it fetches. Ghostty's own dependencies are
  pinned the same way by Ghostty.
- **Always `ReleaseFast`**, in a debug build of ours too. Cargo's debug profile
  once turned into Zig's, and the terminal was thousands of times slower. A
  test asks the linked library how it was built.
- **Built once a machine**, not once a worktree: about a minute, the result
  (13 MB) kept in `~/.cargo/overterm/ghostty-vt/<what it was built from>`.
  Another pin, Zig or platform is another folder; deleting the folder is safe.
- It isn't cross-compiled: each platform builds its own.

- **The bindings** (`src/bindings.rs`) are generated from the pinned headers
  and checked in: `make rust-bindings`, which needs libclang. The build stops
  if the headers are not the ones they were made from, so a bump of Ghostty
  can't misread memory; tests compare every size, offset and value with what
  the library says of itself.

`ghostty-vt` is the interface everything else uses, written here: the crates.io
packages follow an older Ghostty, mirror its C header, and keep a terminal on
one thread. A pane shares a `SharedTerminal` between two threads: the one that
reads the pty feeds it and gets back replies and events, the interface takes a
`Frame` (rows it can keep, shared with the frame before) and asks the rest
through `with`. Nothing a program asks for is done by the crate: a clipboard
request, a notification or a resize is an event for the pane to answer.

- The types behind the library's untyped pointers are in `src/keys.rs`, which a
  test compares with the headers' comments. A new field goes there.
- `cargo run --release -p ghostty-vt --example measure` says how fast output is
  parsed, what a frame costs, and how long one waits while output pours in.

To bump Ghostty: the pin, `GHOSTTY` in `ghostty-vt-sys`, `make rust-bindings`,
then read the diff of the bindings and run the tests on every platform.

## The terminal pane

`desktop/crates/terminal` is the GPUI view over `ghostty-vt` and the platform
crate; its `lib.rs` says which module does what. What holds it together:

- **The interface waits for nothing.** A session's threads read the program,
  parse it, write the replies at once and write what is typed. The interface is
  woken when there is something new to draw and takes a frame only as it draws
  one; while a frame is due, or the window can't be seen, output wakes nobody
  (`Session::hush`). A pty is always read to its end.
- **Cells are whole pixels of the screen**, measured again when the scale
  changes. A row is shaped when its version changes and kept (`Inks`).
- **Box drawing, blocks, braille, sextants and Powerline's separators are
  drawn by us** (`sprites`), never the font's, so that they join.
- **Keys go through the terminal's encoder**, whatever they are. On a Mac the
  system's own event is read (`keys::native`): GPUI's leaves out which Option
  it was and what the key types without it. A dead key is left to the system,
  whose input method answers through `PaneInput`. A key bound to something is
  looked up first (`pane::binds`). One with ⌘ that is bound to nothing is told
  to the program in the Kitty protocol, and is the system's otherwise.
- **The clipboard's rules**: a paste that could run something is asked about,
  a program's reading is, and a refusal answers it with nothing, unless the
  person's configuration says otherwise. An
  isolated run has a clipboard of its own.
- **A paste of a picture alone goes to an agent as its own key**: a terminal can't
  send a picture, and Claude Code, Codex, pi and Gemini CLI read it from the
  clipboard themselves at Ctrl+V (Claude Code on Windows at Alt+V, which nobody has
  tried there yet). The pane only says that it was one (`PaneEvent::Picture`); the
  window knows what runs, and presses the key for one of those started by the person
  himself, not behind `sudo`. In a shell, `vim` or opencode nothing is pressed: there
  the key means something else.
- **A link is opened only for `http`, `https` and `mailto`**: the program chose
  the address.
- **Addresses in plain text** (`addresses`) are found by Ghostty's rules, for
  the same three kinds and only with ⌘ or Ctrl held, in the run of characters
  under the pointer (`Terminal::run_at`, over wrapped rows). Hidden text and
  cells that hold more than they show end one. `link-url = false` turns them
  off; a program's own links stay.
- **A file's name in plain text is a link too** (`paths`), with the same key: where one
  begins and ends is Ghostty's rule, and so is that it has a separator in it
  (`src/main.rs`, not `main.rs`); one with a blank in it isn't found. Which file it is, is
  the Swift app's: as written, then without `:12`, `:12:5` or `(12,5)`, and what `git
  grep` prints behind the line; beside the shell's folder, the tab's, then the checkout's
  top. It is looked up beside the interface and marked only when it is there. A program's
  own link with `file://` goes the same way, if it names this machine. On Windows a name
  that begins with another computer isn't looked at: that would tell it who asks.
- **A press on one runs nothing** (`overterm-app`'s `named`), for a program printed it:
  text goes to the editor at its line and column, a script as well; what there is a
  preview of is shown in that; a film or a sound that isn't marked as a program goes to
  the system. All else, a program, an archive, an installer or a folder, is shown where it
  lies.
- **Finding text is Ghostty's search** (`pane::search`), read beside the
  interface a millisecond of the terminal at a time and only while the pane is
  drawn; the matches marked are asked for with the frame, under one lock. Which
  match is next is `ghostty-vt`'s: Ghostty 1.4.0's own order is wrong while the
  screen's rows are on two of its pages, and there it also misses a match that
  goes over from one page to the next. a to z match in either case, every other
  letter as written: ı and İ are never i. Its keys are Ghostty's search
  actions and its colours `search-*`, from the person's configuration; of the
  bound keys those also work in the bar itself.
- **A search reads until it has 10,000 matches**, the newest, and the bar then
  says `3/10240+`: a letter is a million times in a full scrollback, and
  Ghostty's own time for a step grows with every match kept. Next from the
  oldest of them goes round to the newest. While a search is open the parser
  feeds it every 32 KB (`Terminal::keep_up`), and where many of its matches lost
  their lines at once it begins again. `cargo run --release -p ghostty-vt
  --example search` measures all of this.
- **At a password prompt a Mac's Secure Event Input is on** (`pane::secure_input`
  over `overterm_platform::secure_input`): a terminal that takes lines and
  echoes nothing, looked for five times a second while the pane has the
  keyboard. It shuts every other app's shortcuts out, so it is held by a value
  whose drop ends it, and an isolated run has none. `macos-auto-secure-input =
  false` turns it off, at once. With `terminal.secureKeyboardEntry`, which is the
  line in the app's menu, it is on whatever runs, for as long as a terminal has
  the keyboard. A lock in the pane's bar says that it is on, by either.
- **Kitty's keyboard is told of releases too** (`pane::tests::protocols` has
  every flag). A Mac tells no app that a key was let go of while ⌘ is held, so
  the pane says it as ⌘ goes. Flags a program left behind go with a reset, or
  with a shell's next prompt (below).
- **A program's image comes with its bytes, or as a file it leaves in the
  temporary folder** with `tty-graphics-protocol` in its name, which is removed
  once read. One that names any other file or shared memory is refused, which
  it hears if it asks: over ssh the name is of another machine's file, and
  shared memory is removed by its name, whoever's it is. Ghostty's app takes
  both.
- **`image-storage-limit`** is Ghostty's: bytes for each of the two screens,
  320 MB unless said, those not shown going first; 0 turns images off, and
  another limit counts at once. The terminal holds every image; those on the
  screen are held twice more, as GPUI's own copy and as the card's texture, so
  a pane whose every image shows costs three times the limit at the most, and
  one that shows none the limit; nearer four times for images sent without
  transparency, held at three bytes a pixel and drawn at four.
  `ghostty_vt::Pixels` are taken once, which saves another copy.
- **A shell's marks** (OSC 133) are events with a command's text, exit code and
  time (`CommandStep`), and `jump_to_prompt` goes by them. A pane keeps where
  commands failed (`failures.rs`), by marks that move with their lines, and
  forgets one when the next prompt comes at its row or above it: the screen was
  cleared. ⌥⌘↓ goes to the next one below, then to a tab that wants you, and
  with none of them to the first above. The Swift app never comes to the tabs
  while a command has failed in the pane.
- **A click at the prompt moves the cursor there** (`cursor-click-to-move`,
  `Terminal::click_prompt`), as the shell's mark asks: `cl=line`, which ours
  say, is arrow keys, one for each character typed between the two places;
  `click_events`, which fish says itself from 4.1, is the click. A click past
  the end goes to the end, one on the prompt to the beginning. One in earlier
  output does nothing, nor does a drag, a second click, Shift, a link opened
  with the key held, or a program that has the mouse or the alternate screen;
  the first click of a double one does move, as in Ghostty. Two things are
  otherwise than there: a wide character is one arrow (Ghostty counts its two
  cells), and a click on the prompt at the right does nothing. Arrows stay on
  the line the cursor is on, however many rows it takes; a tab or a `^A` in it
  is one character in several cells, and the cursor ends beside the click.
- **Shells get our own integration** (`shell/`, given by `integration`): marks,
  the folder (OSC 7), the title and a bar for a cursor at the prompt, for zsh,
  bash (macOS's 3.2 too) and fish. Ghostty's scripts for zsh and bash are under
  the GPL: they are not to be read for it, let alone copied. Its description
  of the terminal (`terminfo/xterm-ghostty`, MIT) ships.
  - Nothing of the person's is changed. The scripts are written to the support
    folder; zsh finds them by `ZDOTDIR`, bash by `--rcfile`, fish by
    `XDG_DATA_DIRS`, and each puts back what it was found by. They run around
    the person's own hooks, `$?` and `$_` stay, and every name in them begins
    with `_overterm_`.
  - **Bash isn't started as a login shell**, since such a one reads no file it
    is given: the script reads what a login shell would, and `logout` works,
    but `shopt login_shell` says off.
  - **PowerShell** gets `overterm.ps1` after the person's profile, as text by
    `-NoExit -Command`: Windows runs no script files until somebody turns them
    on, and that setting isn't ours. It goes around their `prompt` and
    PSReadLine's reader, throws nothing (each error would stay in their
    `$Error`) and works in strict mode. It names each cmdlet with its module:
    a name alone is looked for in every module there is, and with hundreds the
    first prompt took more than 20 s. A person's own first command may wait for
    that, as in any terminal: the modules are theirs, and PowerShell keeps what
    it learnt of them in their home. Without PSReadLine prompts are told and
    commands aren't. Only signed scripts allowed by an administrator, or
    PowerShell's constrained language: none of it.
  - **`cmd`** reads no file and runs nothing at its prompt, but the prompt is
    text with words of its own, from `PROMPT`: the marks, the folder (OSC 9;9)
    and the title go around the person's. That a command starts, its line and
    how it ended can't be told, nor is there a bar for the cursor. Ours marks
    what is typed as ending with its line (`133;I`), since nobody says that it
    has. Two things follow: after a resize that wraps the line, a click doesn't
    move the cursor until the next prompt; and who types `prompt` has theirs
    alone from then on.
  - **Git's bash, MSYS2's and Cygwin's** on Windows get `overterm.bash` too.
    They are known by their library (`msys-2.0.dll`, `cygwin1.dll`); the `bash`
    in Windows' own folder is WSL's and starts plain. Their folders have names
    nobody else knows (`/c/Users`), so the script asks them for the usual one,
    once a folder. Their prompt has a title of its own, which stays.
  - A shell starts plain when `shell-integration` is `none`, when it is none of
    these (on Windows zsh and fish too), when the scripts can't be written,
    when `/etc/zshenv` minds `ZDOTDIR`, and for bash with `POSIXLY_CORRECT`.
    One started inside the first (`exec zsh`, ssh, sudo) is plain too.
  - Bash 3.2 has no `PS0`: commands are told by a `DEBUG` trap, only if the
    person has none, and a line that is one `( … )` isn't told.
  - After each command the shell takes the keyboard back from a program that
    asked for Kitty's keys and died.
  - `shell/` is tried with real shells in empty homes (`pane::tests::shells`,
    `powershell`, `cmd`), those the machine has. Git's bash is looked for
    in its usual places (`git_bash`), and elsewhere has a stand-in for its
    answers; MSYS2's and Cygwin's have only that. PowerShell finds a profile by
    the registry, whatever home it is given: an isolated run's starts without
    the person's and reads `profile.ps1` in its own home.

### On Windows

Between a program and the pane is the system's console, `ConPTY`: it draws what
the program writes on a screen of its own and tells us of that screen, and it
turns what we write into key presses. That it does so is the reason for most of
what is otherwise there.

So what comes from it isn't what a program printed: Git's bash writes `$ ` for its
prompt, and `$` and the cursor one to the right may come. A test that looks for a
text in it reads it by `console::shown` (`core/crates/platform/tests/console`),
never with `contains` on the bytes.

- **The shell** is PowerShell 7 if it is found, else Windows PowerShell, else
  `cmd`; the one that was asked for comes first (`Launch.shell`), then the
  configuration's.
- **Keys go as records** (win32-input-mode, `records.rs`) once the console asked
  for them, which it does in its first words: as text, Ctrl+C and the arrows
  work, but a lone Escape waits for the next key and is lost with it, and
  Shift+Enter is Enter. A program that asks for Kitty's keys gets those.
- **What passes**: colours, styles, titles, links, the marks (OSC 133), the
  folder, notifications, the clipboard, Kitty's keyboard, bracketed paste,
  synchronized output. **What it keeps for itself**: images (Kitty's and
  sixel), questions about the terminal (DA1, DA2, DECRQM, colours), which it
  answers itself or drops, and the mouse, unless the program asked the console
  for it as well. A program that reads key events, as PowerShell and
  `cmd` do, never sees a paste's brackets.
- **There is no stopping a program for a while**: Suspend Tab has no
  counterpart, and `Signal::unavailable` says why. Interrupt and Terminate are
  one signal, Ctrl+Break.
- **What a pane started ends with it**, by a job object: what runs in its
  console, and helpers without one. A program that leaves the job on purpose
  stays, and so does **one made for windows** (`code .`, a browser) with all it
  started, when the tab closes and when the app quits. A program's own file
  says which it is (`process/windows/windowed.rs`), so a browser that a tool
  runs without a window stays as well if the tool leaves it, and a second
  console (`start cmd`) ends, window or not. **When the app is killed or
  crashes, windows end too**: only the system is left then, and it ends all
  that is in the job.
- **Closing a tab can leave something running that Git's bash started**: that
  bash has every program it starts leave the job. One in the tab's console ends
  as that closes; a helper without a console stays. It isn't only for tabs with
  Git's bash in them: an agent in a PowerShell tab may run its commands with
  it, and a server it sent to the background may stay. Activity's list of what
  was left behind has the server (`node`, `python`), but not Git's own programs
  (`ssh-agent`, `tail`): What runs on the computer. A job that nobody may
  leave isn't the answer: a program that asks to leave without looking whether
  it may would not start at all, which is worse than one that stays.
- **Heavy output is as fast as the console**, not as the pane:
  `cargo run --release -p overterm-terminal --example through` writes 16 MB
  through a pipe and through a terminal, and says how much of the time was
  ours. On a desktop with Windows 11 (`conhost` 10.0.26100), in MB/s of what
  the program wrote:

  | | a pipe | the console alone | parsed, with frames |
  |---|---|---|---|
  | lines, 64 bytes a write | 42 | 1.9 | 1.9 |
  | lines, 4 KB a write | 560 | 16 | 14 |
  | lines, 64 KB a write | 1,184 | 20 | 15 |
  | colours, 4 KB a write | 217 | 3.7 | 3.7 |
  | other letters, 4 KB a write | 184 | 1.8 | 1.8 |
  | whole screens, 4 KB a write | 293 | 58 | 48 |

  Parsing and frames are at most 11 % of that time, and the rest is waiting
  for the console: a program that writes line by line pays for each write, and
  colours and other alphabets cost it several times plain text. Of whole
  screens it tells only the last, so little of them arrives. The pipe's size
  (`ROOM` in `console.rs`) changes nothing between 4 KB and 1 MB. The same
  machine gave half of this at another time of the day, both columns alike. A
  Mac takes 41, 124, 131, 65, 62 and 144 through its own.
- **A watched folder is free, those above it aren't.** A worktree watched from
  its top can be moved (`git worktree move`), removed and checked out over, its
  folders replaced by files and back. While a folder *in* it is watched, all of
  that works but one thing: Windows refuses to rename or move the worktree, or
  any folder above the watched one, whoever asks. It works again some
  milliseconds after the watcher is dropped, on whose own thread the folder is
  let go. So a worktree is watched from its top, by one watcher for all who
  want to know (`Watchers`), and an open file by that one. A shell that stands
  in a folder holds it as well, as with any terminal there.
- **A newer console can be shipped** and isn't yet: Microsoft's
  `Microsoft.Windows.Console.ConPTY` (MIT, a package of 1.7 MB; Windows 10 1809
  and later) has the console as rewritten for Windows Terminal 1.22. It hands a
  program's sequences on as they are instead of telling of a screen. Tried with
  1.25.261218001: 6 to 20 times as fast for lines, colours and other alphabets
  written in 4 to 64 KB, the same (1.1 times) in 64 bytes, 1.2 times for whole
  screens. Images and questions about the terminal pass, and its widths of
  characters agree with ours in 12 of 12 cases, the system's in 5. A
  pane's console has 2.3 MB of its own instead of 1.4, and 11.9 MB in all
  instead of 8.2. Our tests pass with it. That build crashes on processors
  without AVX (microsoft/terminal#21082), so it takes a later one.
- **WSL**: `overterm_platform::wsl` reads the list of distributions and writes
  the command line and the paths; nothing starts one yet, and nothing here was
  tried with one installed.

### Recordings

`core/crates/ghostty-vt/tests/recordings` has what vim, less, top, git, a
screen drawn as an agent's, wide letters and a program full of questions wrote
to a terminal, and beside each what Ghostty's whole surface, the GhosttyKit
today's app is built on, made of it: its text and styles, its answers to a list
of questions, its number of lines, and all of it again after it became
narrower. `tests/recordings.rs` compares the library with that on every system,
and says what isn't compared.

`Terminal::dump` writes all a terminal holds as text, cell by cell (its module
says how to read it). For a program's output kept in a file:

```sh
cargo run -p ghostty-vt --example dump -- 80x24 < output
```

To record again: `record.py` there, in an empty home of its own, on any system
with those programs. When Ghostty's pin moves, or a recording is added, the
surface plays them on a Mac with `Frameworks/GhosttyKit.xcframework` built. It
opens no window:

```sh
kit=Frameworks/GhosttyKit.xcframework/macos-arm64
cd core/crates/ghostty-vt/tests/recordings
xcrun swiftc -swift-version 5 -I $OLDPWD/$kit/Headers surface.swift \
  $OLDPWD/$kit/libghostty-internal.a -lc++ -framework Carbon \
  -framework CoreText -framework Metal -framework QuartzCore \
  -framework IOSurface -framework UniformTypeIdentifiers -o /tmp/surface
/tmp/surface *.rec
```

### Beside Ghostty's drawing

The same tool writes how the surface draws a recording, 80 by 24 cells at two
pixels a point, still with no window: `surface --draw <folder> *.rec`. The
app's diagnosis `recorded` (below) draws the same ones the same size, and a few
made-up screens, which it leaves in its folder for the tool. The two are looked
at side by side, by hand; no test compares them.

With JetBrains Mono at 13 points, each at its defaults, they agree on the
cell, the baseline, the padding and every background, and top's and git's
screens are the same to the eye and nearly to the pixel. That takes two things
GPUI doesn't do on a Mac (`app/src/appearance.rs`):

- **Letters no bolder than the font has them.** The system thickens light ones
  unless the app's own preferences say `AppleFontSmoothing` 0, so the app
  writes that there; with `font-thicken = true` it takes it away again, from
  the next start. It goes for all of the app's text. An isolated run writes no
  preferences: its letters keep about a sixth more ink than Ghostty's, in the
  pictures of `diagnose` too.
- **Colours that are sRGB.** GPUI's layer doesn't say what its colours are, and
  the system then shows them as the screen's own, too vivid on most Macs.

**Chinese, Japanese and Korean** from another font are as large as Ghostty has
them, and at the left of their cells: the other font is drawn so much larger
that its ideographs are as wide as the person's font would have them, which is
its letters' height and no more than two cells (`ink::ideograph`). A Korean font
whose characters are narrower than its size isn't made larger than others are.
Emoji stay in the middle, where Ghostty has them too.

What is still different: a character the font lacks is made smaller when it is
wider than its cell and something follows it, where Ghostty lets it lie over
that; bold ideographs are bold, and Ghostty's are not; Arabic is joined at other
places (neither is right); some symbols come from another of the system's fonts.

### The person's configuration

libghostty-vt reads no configuration, so `ghostty-config` does, from Ghostty's
folders and in its order: `$XDG_CONFIG_HOME/ghostty` (`~/.config` when that
isn't set), then on a Mac Application Support. `Reader::read` gives:

- `Config`, where what nobody set is `None`. `TerminalSettings::of` puts it
  over Ghostty's defaults, each system's own, as today's app has them with a
  file or without.
- `NotApplied`, each line without effect: its file, line, key, value and
  reason (no such key, a wrong value, not supported, a file). A wrong line
  stops nothing. The app writes them to its standard error, without the values,
  until a settings page shows them.

What holds it together:

- **Nothing in the files is run**, and none is written. Their sizes and numbers
  are bounded.
- **An isolated run reads only below its own home** (`Places::within`),
  whatever a file names and wherever a link leads.
- **Themes are in the program**: Ghostty's own as one table (`src/themes.txt`),
  so that a name finds the same one on every system. The person's folder is
  looked in first; a name with a `/` in it is no way out of either. When
  Ghostty's pin moves, `cargo run -p ghostty-config --example themes` writes
  the table again, and a test says so.
- **The keys start as Ghostty's own**, a table for macOS and one for the other
  systems (`src/keybinds-*.txt`, from `Keybinds.init` in its `Config.zig`; a
  test says when the pin has moved past them), with the few that Overterm has
  otherwise over them (`TerminalSettings::keys`). The files change the result.
- **No key is swallowed for nothing.** A default the app can't do yet stays in
  `Config` with its action, but the pane isn't given it, and the program gets
  the key. Once `performs` says yes to the action, the key works. A line of the
  person's own that asks for such an action is among `NotApplied`; a default
  never is. What the pane can't do itself it gives the app as
  `PaneEvent::Asked`.
- **Option is Alt by the keyboard** where nobody says: on Apple's two American
  layouts, as Ghostty has it. GPUI says which layout it is and when it changes,
  so no call of our own is needed.
- **It is read again** when a file changes, the system turns light or dark, or
  a key asks (`reload_config`); `TerminalPane::apply` changes a pane that is
  open. Only the limits of the scrollback, the shell's integration and what is
  started wait for the next terminal.
- **What is set in the app itself goes over the files** (`Reader::over`), as
  keys and values and no text, so that a value brings in no line of its own.
- **`command` and `initial-command`** (`asked.rs`) come after `Launch.shell` and
  before the person's shell; the second is for the first pane an app opens
  (`Launch.started`). A line without a sign the system's shell would read is
  started as it is, any other by `/bin/sh -c` or `cmd /c`; `shell:` always goes
  there, `direct:` never. On Windows Ghostty has no `cmd` in between and knows
  no quotes; here both work, and so do a path with spaces and an npm program's
  name. A program that isn't found is said in the pane, and no other shell is
  started for it. Its name is looked for in the app's own `PATH`, which is
  short when a Mac's Finder started it: a whole path is safer.
- **Our script goes by the program that is started**, and only when its
  arguments leave it a person's shell (`-l`, `-i`; PowerShell's `-NoLogo`,
  `-NoProfile`, `-ExecutionPolicy`). What `cmd` starts gets none, nor does a
  shell behind another word (`exec zsh`, `env A=1 zsh`).

### The fonts inside the app

`desktop/crates/fonts` has what Ghostty has inside it: JetBrains Mono, upright
and italic, each a file with every weight from 100 to 800, and the Nerd Fonts'
symbols; on Linux the Bold and Bold Italic files of the same package too.
`register` makes them known as the app starts, from the program's own
memory; nothing is installed, and no other program sees them.

- **JetBrains Mono is what is drawn when no `font-family` is set**, and stands
  in for what the person's families lack, before the system's choice.
- **An icon** (`runs::is_icon`) that the font lacks is drawn from the symbols.
  It is made to fit its cell, or two when the next one is blank, as in Ghostty.
  Ghostty has a table besides, of how each icon is sized with the others of its
  set; here an icon is scaled by its own width.
- **Bold and italic are the files' own**, where GPUI can choose them:

| | Regular, italic | Bold | Icons, and standing in |
|---|---|---|---|
| macOS | yes | the file's 700 | yes |
| Linux | yes | the Bold and Bold Italic files: GPUI 0.3.0 draws a file only at the weight it opens with | icons drawn by us from the file's outlines; JetBrains Mono yes |
| Windows | yes | the file's 700 | icons by a run of their own; for text the system's choice: GPUI gives DirectWrite only installed fonts to stand in |

On Linux GPUI takes no font without an "m", and the symbols have none: neither
by name nor to stand in. The system's search would find an icon in whatever is
installed: DejaVu Sans has other pictures at some of GitHub's (U+F400 to U+F441,
U+EF00 to U+EF19). So the pane reads the icon's outline from the file
(`fonts/src/outline.rs`) and gives it to GPUI as a small SVG (`icons.rs`). GPUI
keeps one mask of it for every size, as of a glyph, and the colour is the
text's.

A window full of different icons, each in a colour, on Linux with a graphics
card at 120 frames a second (the diagnosis `icons`):

| | 81x24 cells: a frame made in | 199x55 | |
|---|---|---|---|
| the system's glyphs | 1.1 ms | 5.0 ms | 120 frames/s |
| pictures, as it is | 1.0 ms | 6.0 ms | 120, and 113 to 119 frames/s |
| paths in every frame | 11.8 ms | 57.8 ms | 59 and 10 frames/s |

The slowest frame of the large one took 9 ms. They are as sharp as the text
beside them, without the colours at its edges.

**Emoji on Linux.** GPUI leaves a character the font lacks to cosmic-text there,
which asks DejaVu Sans and Noto Sans Symbols2 before Noto Color Emoji: 😀 and ⌚
came out in one colour. A font of colours can't be named, for it has no "m". But
cosmic-text asks those of its list only in the weight of the text, and after
them every font there is, first those with "Emoji" in their names. So emoji are
runs of their own (`runs::is_emoji`, `ink::Inks::is_emoji`) in a font of ours,
`OvertermEmoji.ttf`: an empty "m", no emoji, and weight 1, which no other has.
What is an emoji is Ghostty's rule: U+FE0F asks for colour and U+FE0E for text,
and without them it is as Unicode has it, so ❤ is text. The person's own font
comes first for one that says nothing.

This rests on cosmic-text 0.19's order, which nobody promises: a test with the
system's fonts fails if it changes, and says it was skipped where no font of
colours is installed. Without one, or with one that hasn't "Emoji" in its
PostScript name, everything is as the system's search has it. One that asks to
be text is still in colour if no other font has it.

On macOS the fonts go to the system for this process
(`CTFontManagerRegisterGraphicsFont`) and not to GPUI's `add_fonts`: GPUI takes
one weight of a font from memory, and can't have it stand in for another. The
system doesn't find a font's other weights from memory either, so the bold is
registered beside the regular. On Linux the static files share the family's name
with the variable ones, and GPUI tells them apart by weight; only that build has
them, half a megabyte. `tests/drawn.rs` lays out a line in each style with the
system's own text drawing, on all three systems, and measures its ink.

**The files are checked in**, 3.6 MB, as what the notes' reading view and the
drawings need is (`Resources/notes`): they change with a version of the fonts,
a build needs no network for them, and what ships can be seen in the
repository. Ghostty's source is fetched instead because it is 700 MB unpacked
and is compiled. `Scripts/fetch-rust-fonts.sh` writes them, from the packages
Ghostty's own build pins (`ghostty/build.zig.zon`), which Zig checks against
their hashes; a test has the files' own. They are never changed: the Open Font
License asks another name for a font that is. A change of Ghostty's pin asks for
these to be compared.

`OvertermEmoji.ttf`, 748 bytes, is ours and has no notice to carry:
`Scripts/make-emoji-asks.py` writes it, and the same test has its hash. Only the
Linux build has it.

### Looking at the pane

Its checks run in GPUI's test window (`src/pane/tests.rs`), and what they can't
show is looked at with the app's `diagnose` feature, which is in no build that
ships:

```sh
OVERTERM_ISOLATED=1 OVERTERM_DIAGNOSE=/tmp/look OVERTERM_DIAGNOSE_ONLY=pictures \
  cargo run --release -p overterm-app --features diagnose
```

The app opens its window without activating it, types from inside, and writes to
the folder: `recorded` what programs wrote, for a look beside Ghostty's drawing
of it, `pictures` made-up screens (text in many scripts, the fonts' styles and
icons, boxes, a process monitor, an agent's prompt, images), `configured` a
configuration read by the app and changed while the window is open, `shell` a
real shell and vim in an empty home, `measure` what frames, output and idling
cost, `busy` whether two panes full of output and a table scrolled beside them
keep the screen's rate, `icons` what a window full of icons costs, `images`
what a pane costs when its images are at their limit (on a Mac with
`MallocLargeCache=0`: its malloc keeps large blocks that were freed, and they
count as the app's until the system wants them), `editor` the editor with a
file, a search and a conflict, and what a file of 50 MB and one of a single
line cost, `preview` a model, a drawing, a table and a PDF, how
a long one of the last two scrolls, and how models of up to 5 million triangles
turn (it needs the readers built in release too). Each run says first how long
the first text took from the program's start. It never sends a key or a click to the system. On Linux GPUI can't take
the picture: the file
`showing` names the screen that is up, for a picture taken from outside.
`measure` says which card drew, or that software did, whose numbers say nothing
of a card's.

On Linux GPUI gives a font whose weights are all in one file (Ubuntu Mono) its
plain weight only: the pane draws bold itself where a family has none
(`ink::twice`), which the app's own font has.

A window others cover isn't drawn, which is the point of it; `measure`
and `busy` keep theirs above them, for half a minute and for some fifteen
seconds, and say when nobody could see it. `images` does the same.

### To try by hand

What no test here can show, since it takes a real keyboard, an input method, a
screen reader or another app. The pane is done when a person has seen each of
these, on a Mac, on X11, on Wayland and on Windows; with the shell at its
prompt unless it says otherwise.

| Try | What should happen |
|---|---|
| Turkish Q: `ğ ü ş ı ö ç İ`, then the dead keys `^` `¨` `~` before `a` and before a space | Each letter once; `â ä ã`; with the space the accent alone. While it waits the accent shows underlined at the cursor, and Esc or Backspace takes it away with nothing sent |
| Mac: Option-e, then e | With a U.S. layout Option is Alt: the shell gets Alt-e. With any other, or `macos-option-as-alt = false`: `´` underlined, then `é` |
| Hold a letter, an arrow, Backspace | It repeats at the system's rate and stops as the key is let go of; no accent menu on a Mac |
| Japanese (`nihongo`, Space, Return) and Chinese Pinyin (`nihao`, 1) | What is composed is underlined at the cursor, wide, over what is there; the suggestions open right below it, also at the right edge, on the last row, after a scroll and on a second screen of another scale; Return only accepts, and the text arrives once |
| Change the input method or click another window while composing | Nothing is typed twice or lost without being seen, and the next key works |
| VoiceOver (Mac), Orca (Linux) with the pane in front: run `echo hello` | It says it is a terminal and reads the last lines; new output can be read, and long output doesn't make it or the app stop |
| Trackpad, slowly, over a long scrollback; then in `less` and `vim` | The text follows the finger by the pixel and stays where it is let go of, with no jump of a line; a flick runs out smoothly. In the programs whole lines, none lost in a slow move |
| Drop a file named `a b'ş.txt` from the file manager, then two at once | The paths, quoted for the shell, with a space between; nothing is run. `ls` with them finds the files |
| Mac: `sudo -k true`, and look at the password prompt; then change to another app and back; then Ctrl-C | Secure Keyboard Entry is on only while the prompt waits and this app is in front (`ioreg -l -w 0 \| grep SecureInput` has its process's number); after it, other apps' shortcuts work again. Nothing of it on Linux |
| `"appearance.backgroundImage"` with a photograph's full path in `settings.json`; `…ImageFit` as `contain`, `stretch`, `none`; `vim`; Tab Peek; then the line taken away | The picture under the text of every terminal, pale, at once; no upside-down photograph; `vim` with a theme covers it with its own ground; small in Tab Peek too; gone again |
| Mac: Secure Keyboard Entry in the app's menu; a second pane; a file's tab; another app; the menu again | A lock in the bar of the terminal that has the keyboard and in no other; none while a file or another app has it; the line has a tick, also after a new start |
| Copy, paste, and on Linux select and middle click, to and from another app | The same text, `ş` and emoji too; a paste of two lines asks first where the shell doesn't take pastes whole |
| Click in a command that is typed, on a wide character, past the end | The cursor goes there |
| Windows, in PowerShell and in `cmd`: the letters and dead keys above, AltGr, the arrows, Esc alone, Shift+Enter, Ctrl+C at a `ping -t`, a paste of two lines, a narrower window; then close the tab with the `ping` running | Each does what it does in Windows Terminal, and no `PING.EXE` is left |
| Windows with Git, `command = "C:\Program Files\Git\bin\bash.exe" -l`: `cd` to a folder with a space, then a new tab; a click in what is typed; `less` of a long file; `ping 127.0.0.1`, then close the tab | The prompt is as in Git Bash and `~/.bash_profile` was read. The new tab is in the same folder, the click moves the cursor, `less` fills the window and leaves it as it was, and nothing is left running |

## The editor

Cores without an interface, and what people see over them.

### The text (`overterm-text`)

- **The rope is `ropey` 2.0.0-beta.1**, pinned exactly: it counts bytes,
  characters, UTF-16 units and lines in the tree itself, a copy costs nothing,
  and it is the rope of the view below, so the two share one text. It is a
  beta: `tests/random.rs` holds random edits, undo and commands against a plain
  `String` (`PROPTEST_CASES=60000 cargo test --release -p overterm-text --test
  random` for a long run).
- **Places are bytes**; `position` turns them into the other three.
- **`Buffer`** is the text with its undo, a run of typing or of deleting one
  step. Every edit gives back `Splice`s: what the syntax and the view follow.
- **`Document`** is a buffer and its file. Saving is a value to run on another
  thread. It writes a file beside the old one and renames it into place,
  keeping permissions, links, line endings, a byte order mark and UTF-16. A
  file changed outside is never written over: the save, or `Outcome`, gives a
  `Conflict` back, and the person chooses its `Resolution`. A file that isn't
  text is refused, one that isn't Unicode opens read only, and past 256 MB
  nothing opens.
- **Saving on Windows** (`replace.rs`) takes more: a rename gives the file its
  folder's rights, so that a private one could be read by others, and is refused
  while anybody has it open. `ReplaceFileW` hands on the rights, the other
  streams and the time it was made; the new file has the old one's rights before
  there is any text in it. Where that can't be (a program has the file open and
  doesn't let it be renamed, or the disk doesn't know how) the file itself is
  written, once the text is whole beside it: that stays until it is on the disk,
  and the error names it if the writing fails half way. A program that allows
  neither, or has locked a part, still stops a save, and nothing has changed.
  The owner stays too: a new file is whoever's saves, or all administrators' if
  Overterm runs as one, so a file that belongs to anybody else is always written
  in place. So is one that has fewer rights than its folder hands on and doesn't
  say that it is to stay so (moved there, or a tool's doing): `ReplaceFileW`
  works a file's list out anew, and it would come out open to everybody the
  folder lets in. What comes out as much is set again as it was, to the letter.
- **`Finder`** searches a copy of the text on any thread, until its `Cancel`.

### The syntax (`overterm-syntax`)

- **The pin** is `grammars/build.zig.zon`: Helix's release, each grammar at the
  revision that release names, each with the hash Zig checks. They are one set:
  bump them together, from Helix's `languages.toml`, then the revisions in the
  licences' `source.toml`. A test compiles every query. Of two patterns for the
  same node, the later wins.
- **Built once a machine**, as Ghostty's core is, in `~/.cargo/overterm/syntax`
  (25 MB, some seconds), always optimised, by the system's C and C++ compiler.
  The program is about 25 MB larger for them, 4 MB compressed.
- **`Syntax` stays with the interface.** `edit` moves what it knew with the
  text; `parse` gives work for another thread, which `finish` takes back. Past
  8 MB, or ten seconds, a text stays plain.
- **`Tree::highlights`** says what is in some lines, the languages inside them
  too, and `paint` makes one style a place of it.
- **`Tree::symbols`** says what is defined in the text, for where no language
  server does: by Helix's queries, and for the languages those know nothing of
  by the grammars' own. That is Go, TypeScript, JavaScript, Python, Ruby, PHP,
  Rust, Swift, Java, C++ and Lua.

On an M1 Max, in release:

| | |
|---|---|
| A 50 MB file opened, saved | 48 ms, 92 ms; 120 MB of memory |
| A key in it, and all its matches of a word | 1 µs, 15 ms |
| 5 MB of Swift parsed, and again after a key | 760 ms, 73 ms, neither on the interface's thread |
| 80 lines' highlights | 0.6 ms |
| All 114,000 functions of 4 MB of Rust found | 370 ms, on another thread |

### The language servers (`overterm-lsp`)

The client of the Language Server Protocol. The crate's documentation says how
an editor is joined to it, and what each server may run of a checkout (`cargo
doc -p overterm-lsp --open`); what comes of it is under What people see.

- **One server for each language and project**, shared by its texts, started by
  the first and ended five minutes after the last. Shut down in the protocol's
  order, then by force, with all it started. `Servers::shutdown` waits for that.
- **The list is code** (`list.rs`): a language's files, what marks its project's
  folder, and which programs may be its server, the first that is here. Nothing
  is downloaded, and nothing in a checkout names a program or its options.
- **terraform-ls gets no credential**: `environment.rs` has what is taken from
  its environment, and it lives in an empty home folder.
- **No async runtime.** Threads of the server's write, read and watch; answers
  are futures any executor waits for. Dropping one cancels the question.
- **Changes are the buffer's splices**, sent as they come, in the units settled
  with the server: UTF-8, or UTF-16 for those that know no other. One that takes
  only whole texts gets one a quarter of a second after the last key.
- **Nothing it sends is taken as it is**: `wire.rs`, `documents.rs`, `line.rs`
  and `hear.rs` have the bounds, `edits.rs` what a rename may touch.

The tests' server is `overterm-lsp-fake`, which misbehaves as it is told to.
Real ones are asked only by hand: `OVERTERM_LSP_TESTS=1 cargo test -p
overterm-lsp --test real -- --nocapture`, those of gopls, clangd, sourcekit-lsp
and rust-analyzer that are installed, in a home of their own, Go without the
network.

On an M1 Max in release, a key in 10 MB of source (`cargo test --release -p
overterm-lsp --test speed -- --ignored --nocapture`), half and 99 of 100 below:

| | |
|---|---|
| The interface's thread, the buffer's own edit in it | 7 µs, 23 µs |
| Until what a server that answers at once says of it is here | 70 µs, 0.3 ms |
| The same for one that takes whole texts, the quarter of a second in it | 0.3 s, 0.4 s |

### Vim's keys (`overterm-vim`)

The Swift app's Vim mode as a core. The editor is joined to it as `cargo doc -p
overterm-vim --open` says; what comes of it is under What people see.

- **A key goes in with the pane as it is, and what to do comes back**, a list of
  `Do`: an edit with the cursor it leaves, a selection, steps joined, undone or
  done again, a scroll, a save. The engine holds no text and touches no view.
- **In insert mode the pane types**, input methods and all. The engine takes
  only Esc, and hears what was typed from the text's changes.
- **The answers are data**: `tests/cases/engine.json` has every case of the
  Swift engine's tests, `tests/cases/vim.json` 1,532 more that Vim itself
  answered (`cargo test -p overterm-vim --test cases -- --ignored` asks the one
  installed again). Where the Swift engine isn't as Vim is, this one is, but for
  the groups named "not as Vim does"; each group says why.
- **Swift's own answers to the same keys** are `Tests/Answers/vim` (written by
  `VimAnswerTests`, docs/rust-answers.md), checked by `tests/answers.rs`; the
  503 where this engine is as Vim is and Swift's isn't are written beside them
  with the group's reason.
- `tests/random.rs` presses any keys on any text (`PROPTEST_CASES=300000 cargo
  test --release -p overterm-vim --test random` for a long run).

It has motions, operators with text objects, registers, marks, visual mode by
letters and by lines, `.`, search, `:s` and the `:` commands an editor has. A
pattern is one of Rust's `regex`, as in the find bar, not Vim's. It doesn't
have macros, blocks (`^V`), sentences, tags, numbered registers, `:g`, `^A`,
or `^R` while inserting.

On an M1 Max, in release, the engine's part of a key in 50 MB, the slowest of
its start, its middle and its end:

| | |
|---|---|
| A motion, an operator, an insert, `u`, `.` | 27 µs at the most |
| `*`, a search that finds near by | 0.3 ms |
| A search through all of it; `yG`, `dG` | 18 ms; 31 ms |
| `:%s` with 940,000 replacements | 1.6 s |
| The same keys in one line of 50 MB | 40 µs; a block that isn't there 78 ms |

### What people see (`overterm-editor`)

**It is built on the editor of `gpui-base` 1.1.0** (Apache-2.0, part of
gpui-kit; not the styled `gpui-component`), pinned exactly: it draws, scrolls,
wraps, moves carets, and tells a screen reader. It is made for our GPUI and has
our rope. Everything else is ours. `cargo doc -p overterm-editor --open` has
the interface; it is one type, `EditorPane`. What we use is our copy of it with
one addition, a part of a line drawn as something else (`desktop/patched/README.md`:
what is changed in it, and how it goes to a newer version).

- **The view never edits.** It is read-only for good, so its own history never
  runs: a key goes to a command of ours, that to the `Buffer`, and what the
  buffer did (its `Splice`s) is done again in the view (`bridge.rs`). What an
  input method composes goes the same way, for our `InputHandler` is registered
  after the view's. `tests/random.rs` holds the two texts beside each other
  after any mix of typing, composing, every command, undo and others' texts
  (`PROPTEST_CASES=4000` for a long run).
- **A long text comes in pieces** (`filling.rs`). The view measures every line
  it is given, on the interface's thread, about 30 ms a MB. It gets as much as
  fills the window at once and the rest between keys and frames; the buffer has
  all of it, so what is typed, saved, found or undone meanwhile is the whole
  text's. So does what replaces more than 1 MB at once.
- **Where it was to go is looked at after the frame** (`aiming.rs`). After a new
  width the view wraps for 4 ms a frame and guesses the other lines' rows, and it
  scrolls no further than the text went in its last frame. A place given in
  pixels is then the wrong one, so the view is told again until a frame changes
  nothing, or the person scrolls. Whoever scrolls the view goes through
  `scroll_to` or `aim_at_caret`.
- **The keys are one list** (`keys.rs`): each command's name, its keys on each
  system, and where it works. A shortcut system takes it from there.
- **Colours are one table**, `Look`, made from the terminal's until the app has
  a look of its own: `Look::of_terminal`, `EditorPane::set_look`.
- **Parsing, highlights and finding** are on other threads; the view is given
  what is on the screen and a little more.
- **A file is watched** by its folder, never the home folder: there, and where
  nothing watches, it is asked every two seconds while its window is in front.
  On Windows it is watched from its checkout's top (the nearest folder above
  with a `.git`), so that the worktree can still be moved. Changes are looked
  through on the watcher's thread: a build writing thousands of files, beside
  the open one too, never wakes the interface.
  - From the top is not for the others. On Linux every folder is a watch, and a
    person has a number of them for all programs, 65,536 on the machine tried:
    30,000 folders took 0.3 s and half of that, 100,000 can't be had. A Mac
    would compute 50 ms for every 20,000 files written elsewhere, and does
    nothing now. Windows computes about 0.8 s for them, in the 12 s it takes to
    write them (`cargo run --release -p overterm-platform --example following`).
  - When a folder above is renamed, Linux tells nobody who watches the one
    below: the file is found gone at the next look, when its window is gone
    back to or it is saved.
- **A vault's note is written as in Obsidian** (`note.rs`, `EditorPane::set_note`): Return goes
  on with a list, and `[[`, `[[Note#`, `#`, a property and `/` offer what the vault has, which
  its owner says (`NoteHelp`; `overterm-notes-view`'s `helping.rs`, which has the vault read from
  the first of these on). There is nothing else in its lists: of prose's own words, two letters in, a
  list would take the Return that ends the line. A picture pasted, or files that are some,
  is kept where the vault has its attachments and shown at the caret; one that comes with
  text, as a table's cells do, is pasted as that. Bold, Italic and Toggle Task are any
  Markdown's, with no key of ours, as in the Swift app.
  A heading folds what is under it, down to the next of its level, by the arrows and the keys
  that fold any block (`folds.rs::sections`), in Live Preview too; as with any fold, what is
  typed on its line opens it.
  Where the pointer rests on a link, a glance says where it goes: a note's first lines or its
  section, as it is being written where it is open, or the lines around a place in the code.
  F12 and a press with the link key follow it. A place is a path with a folder or a line,
  `src/a.rs:42`, and it is only ever a file of a checkout that a tab is in: the one that the
  note's own `checkout` property says, else the first that has it, the note's own and the
  nearest tabs first (`host::checkouts`). One that leads nowhere says why, with the caret there.
- **A note can be in Live Preview** (`live.rs`, `EditorPane::set_live_preview`): its
  text drawn as what it says, and as it is written on the lines where a caret or a
  selection is, or on all the lines of a comment that one is in. What is drawn how is
  the notes' core's (`overterm_notes::live`), from the whole text at every edit; the
  view conceals the markup and has the rest as decorations.
  - The text is never another, so a copy, a search, an undo and what an input method
    composes are of what is written, and a row breaks where what is seen does. A match
    in what isn't seen is seen once it is gone to.
  - It is told to the view with the edit or the caret's move itself: no frame has the
    line as it was. While the mouse's button is down nothing changes, or the letters
    would move away under the pointer.
  - A press on a task's box ticks it, an edit like any other; one on a link is the
    owner's to follow (`EditorEvent::Follow`). On a line that is being written both are
    letters.
  - Headings are bold and coloured, not larger: the view has one height for all its
    rows. A text over 256 KB, which comes to the view in pieces, is as it is written.
  - No other text is any different: its list of what is concealed is empty, and 5 MB of
    source take as long at every step as with the published view. The longest note that
    is drawn so (256 KB, something in every line) takes 10 ms a key with its frame, and
    6 ms when the caret goes to another line (`measure_live`); most of it is by its
    length.
- **Vim's keys** (`vim.rs`) are off unless `Options::vim` has the `VimMemory`
  the app's panes share, and `EditorPane::set_vim` switches them in an open
  one. Without them nothing listens, and nothing is slower.
  - Its keys come before every shortcut (`App::intercept_keystrokes`), so on
    Linux and Windows `^F`, `^D`, `^[` and the like are Vim's; those it has no
    use for are the editor's, as `^F` is while one types. `^C` copies there
    when something is selected. One function, `copies`, says which is whose.
  - An input method composes only in insert mode. Elsewhere what it puts
    together is shown at the pane's foot, and what comes of it is a command:
    `f`, a dead `^` and `a` go to the next `â`.
  - The cursor is a block over the whole letter, painted by us: the view knows
    only a caret between two. The foot has the mode, the keys that wait for
    more, and the `:` and `/` line. `Options::relative_line_numbers` counts the
    lines from the caret's.
  - `za`, `zc`, `zo`, `zM` and `zR` fold as the editor's own keys do.
  - **A key that may read all of a long text** (1 MB and more) is pressed on
    another thread, on a copy that costs nothing. If it isn't done in 50 ms the
    pane says so, Esc stops it, and what is pressed meanwhile waits its turn.
    The text can't change until then, but for its owner's doing: then what was
    pressed is let go, and the pane says that too.
  - `:w`, `:wq` and `:x` save here. `:wa`, `:q` and `:qa` are events for the app
    (`EditorEvent::{SaveAll, Close, CloseAll}`), which asks about what is
    unsaved, with a `!` or not.
  - `tests/vim.rs` presses all of the engine's cases in a real pane, and any
    keys, clicks, commands and others' edits one after another
    (`PROPTEST_CASES=6000` for a long run).
- **Language servers** (`servers.rs`) are those of the `Serving` in
  `Options::servers`; a pane without one starts none. `EditorPane::serve` is the
  one place that starts one: as a file is opened, if `Serving::asking` has
  nothing against it. An answer of "not yet" is there for a question to the
  person: `serve` is called again when they have said yes.
  - What is wrong is underlined, has a dot beside its line, and is said at the
    foot when the caret is on it (`problems.rs`). F8 and Shift-F8 go from one
    to the next, and the count at the foot opens them as a list (`picker.rs`).
    ⇧⌘M, or Ctrl-Shift-M, lists those of every open file, in all the app's
    windows: the files with the worst first, 2,000 at most and the rest counted.
    Every word typed has to be somewhere in a row (`warning main.rs unused`),
    Tab turns between the two lists, and what a server finds meanwhile comes
    into them.
    Ask an Agent to Fix Problems… (in a right click's menu, no key; `fixing.rs`) hands the same
    rows to the Ask an Agent sheet as the Swift app's `EditorProblemsBrief`
    does: `path:line:column: severity: message (source)`, a paragraph a file,
    the errors and warnings (hints only where there is nothing else), the
    worst 50 and the rest counted, a message cut at 400 characters and every
    line masked. It is an event for the app (`EditorEvent::FixProblems`), which
    opens the sheet; nothing goes until the person sends it.
  - Completion (`completion.rs`) comes with the second letter of a word, with
    the letters the server names, or with Ctrl-Space; `Options::completions`
    off leaves only the last two. The words of the text are in it too, and
    without a server they are all of it. It ranks as the Swift app does
    (`matching.rs`). A snippet is put in with its defaults and the caret at its
    first stop. With several carets there is none.
  - Where no server is, an embedder's source stands in for one (`knowing.rs`:
    `Knows`, set by `Options::knower` or later by `EditorPane::set_knower`) — a
    cluster's fields, a console's tables and columns, a GraphQL schema. Its items
    rank as a server's beside the text's words; `opens` names a character that
    opens the list (the `.` of `orders.`), `is_incomplete` has it asked again at
    each letter, and one that only offers says nothing on hover.
  - An answer is about the text that was asked about. What was typed since is
    kept with it (`bridge::Since`), and carries its places along.
  - What is known of a word (`hover.rs`) is shown when the pointer rests on it,
    with Show Hover (Option-F1 on a Mac, Ctrl-F1 elsewhere) and with F8: what is
    wrong there, then what the server says. It goes with the next key.
  - What a call takes (`signature.rs`) is over the caret while its arguments are
    typed, the current one marked; the server is asked with every letter, and
    says when the call is over.
  - F12, or a click with ⌘ (Ctrl elsewhere) held, goes to a definition, and
    Shift-F12 lists the references (`places.rs`). A place in another file is an
    event for the app, `EditorEvent::GoTo`: the tab that has the file, in
    whichever window, or a new one gives the place to its pane's `go_to`, and
    shows the text also where it showed the file's preview. ⇧⌘O, or Ctrl-Shift-O, lists the symbols:
    the server's, or what the grammar knows (`Tree::symbols`) where there is no
    server or it has none to say.
    What was asked is let go when the caret or the text moves on, and what
    found nothing, or takes long, is said at the foot.
  - F2 gives what the caret is on another name (`renaming.rs`), which the Swift
    app can't. In this file alone it is an edit like any other. If it is in more,
    all of it is made ready, and what will change in which file is said and
    asked, with the files that keep the old name and why. Then a file open in a
    pane changes there, in any window, and any other is written, if it is still
    as it was read.
  - Format Document (`formatting.rs`: Option- or Alt-Shift-F, Ctrl-Shift-I on
    Linux) is one undo step. `Options::format_on_save` does it before each save,
    which waits 3 s for it and then writes the text as it is, and says so.
  - What is shown at a place of the text (`popup.rs`) lies over everything, on
    the side of the line that has room, inside the window whatever its size,
    and never has the keyboard, but for the field a new name is typed in: a
    list's keys are taken before the text's while it is there.
  - The foot also says how it stands with the server: starting, running, which
    program was looked for and isn't here, or why it stopped (`foot.rs`). A
    click there says why the last one ended and what it wrote last, and offers
    Restart, a command too: another starts for all its files, also where two
    had died and none was started any more.
  - The tests' server is the core's, `overterm-lsp-fake`: the test program plays
    it when it is started again (`tests/serving.rs`). `OVERTERM_LSP_TESTS=1 cargo
    test -p overterm-editor real -- --ignored --nocapture --test-threads=1` takes
    the real ones that are installed through all of it, in a project of two files
    made for it, a home of their own and Go without the network
    (`tests/real.rs`): what a word is, a mistake made and gone, a name completed,
    what a call takes, the definition and every place in the other file, the
    symbols, a new name in both files and the server hearing of the one that
    isn't open, the whole text formatted, Restart, and nothing left running.
    Where a language has none on the `PATH`, the servers Zed downloaded for
    itself are taken from the person's own home (gopls, vtsls, basedpyright),
    and run in the bench's. On macOS 27 clangd (Xcode's), gopls 0.23 and 0.24
    and sourcekit-lsp (Xcode's) do all of it, a server's answers in 3 to 60 ms
    once it has read the project; vtsls (TypeScript) and basedpyright (Python)
    all but what a completion is, which they say only of an item that is
    resolved, and neither app asks (the Swift one neither), and basedpyright
    has no formatter. What differs: gopls gives the word in the function's
    comment the new name too; sourcekit-lsp needs 3 s for its first problems
    and 1 s to start; clangd needs a `compile_commands.json` to know the files
    that aren't open; vtsls and basedpyright need 13 s to start, and tsserver
    says `(loading...)` of a word until it has read the project; a function
    TypeScript imports is renamed at a call as an alias in that file
    (`typescript.preferences.useAliasesForRenames`), so its case is two
    scripts. rust-analyzer, and the servers of the other languages, weren't
    installed and are untried here.
- **Find and replace** (`search.rs`, `replacing.rs`: ⌘F, and ⌥⇧⌘F for the second
  row, since ⌥⌘F and ⇧⌘H are the app's on a Mac; Ctrl-F and Ctrl-H elsewhere,
  where Vim's keys keep theirs in the text). Return in the second row replaces
  the match that is selected and goes to the next, and only goes there when
  something else is selected; Replace All (⌥⌘Return, Ctrl-Alt-Return) is one
  undo step. In a regular expression `$1`, `${name}`, `\n` and `\t` mean what
  they say, a new line being the file's own kind. "Sel" looks only in what is
  selected, in all of it when there are several places, or in what was when the
  bar was opened, and goes along with the edits. All of them are looked for
  beside the interface; when the text was edited meanwhile, or the bar closed,
  nothing is replaced. More than 5,000 are given to the text as 5,000 larger
  changes. The bar has its last query and replacement again when it is opened
  with nothing selected, and goes nowhere until it is asked to. A match that
  lies under the bar is scrolled out from under it (`room.rs`), as any place one
  goes to while the bar is there. For the first lines the text has some empty
  rows over its first one until the bar closes, which nobody sees who doesn't
  scroll there: what is on the screen stays where it is when the bar comes and
  goes.
- **The marks beside the lines** (`marks.rs`, `Options::git_marks`) say which
  were added or changed since the last commit, and where some were taken away.
  Alt-F5 and Shift-Alt-F5, on Linux F7 and Shift-F7, go from one to the next, and the foot says what it
  is. Git is asked by the runner of Go to File (`Files::committed`): `rev-parse`
  for the name of what the commit has, and `cat-file blob` only when that is
  another than before, so no filter of the repository's runs (a file kept by
  Git LFS has no marks). Of the commit's text the pane keeps a number a line.
  It is asked when the file is on the screen, and again after a save or when
  something was written in git's own folder: a commit in a terminal beside it
  takes the marks away. Behind another tab nothing is asked nor compared. The
  lines are compared (`Fingerprint`, in the core) beside the interface 300 ms
  after the last key; until then the marks go along with the edits. What a line
  ends with is no change.
- **Save As** (`elsewhere.rs`) writes the text to another file, which is the
  pane's from then on. What was written and undone in it stays; the language, the
  marks, the language server and the watching are the new file's, and so is the
  tab's name.
  - **Another file is replaced only after a yes to our own question**, whatever
    the system's dialog asked before: not each may ask, and on a Mac GPUI changes
    some names after the panel has asked (`a.sql.s` comes back as `a.sql`). So
    where the system asks, a person is asked twice. The core refuses as well
    (`SaveError::Taken`), so nobody can forget it.
  - One that is open in another tab, in whatever window, is not written over: two
    panes of one file would each write over the other. The app answers that
    (`Options::others`).
  - A link leads to its file, which is asked about and written, and stays a link.
    A name that differs only in capitals renames the file where the system takes
    both for one, and makes another where it doesn't.
  - ⇧⌘S on a Mac. Elsewhere those keys are the window's, for the sidebar, so it
    has none and is in the menu of a right click, as on a Mac.
- **A file that isn't there** (`missing.rs`), in a tab from the last time or named
  to the program, is said to be missing, with a button that makes it, empty, and
  opens it; Return does the same. Without its folder, or behind a link that leads
  nowhere, there is no button. The name is watched like any file, so it opens
  when somebody else makes it, at the place it was asked for.
- **Who last changed the caret's line** (`blamed.rs`) is at the foot, dim: the
  author, how long ago, and what the commit says, with its short name in the tip
  over it. `git blame` is asked about the last commit's text and not about the
  file: the marks know which of its lines this one was, so it is right in a text
  that isn't saved, no filter runs, and a line within a mark is "Not committed
  yet" without asking. It is asked 250 ms after the caret came to rest, about 64
  lines at once (which takes git as long as one), one question at a time, and
  not while the marks are still to be compared, nor behind another tab; what it
  said is kept until there is another commit. Without the marks there is none of
  it. `blame.rs` reads what git prints and knows nothing of the editor: if a
  second place needs a blame, it can move to `core/crates/git` as it is.
- **A press on that shows the commit** (`commit_card.rs`), as does Show Line's Last
  Commit in the menu: the whole message, the author, the date, the hash to copy, and
  Open on GitHub where a remote is GitHub's or a company's own (`github.…`). What is
  known already is there at once, the rest as git says it. Nobody is asked but the
  repository: a commit that no remote's branch has here is "Not pushed yet", and the
  address is made of the remote's host and path, without what a URL may carry. The
  editor opens nothing itself (`EditorEvent::Link`).
- **A press on a mark** (`change.rs`), or Show Old Lines at the caret, shows what
  the lines were under what they are, in rows the text keeps free for them; those
  of lines that are gone are where these were. A press again, Esc or × closes
  them, and going to the next change with one open opens that one.
  - Revert puts them back, as does Revert Hunk at the caret. It is one edit, taken
    back by one undo; nothing is saved, and git is only read. The change is looked
    for again in the text as it is, beside the interface, and when something is
    typed meanwhile nothing is done.
  - The commit's text is fetched when the first one is opened and let go when the
    last is closed. A commit that has the file otherwise closes it.
  - Up to 200 of the lines are shown, twelve rows at a time, in one colour. What
    is put back and what Copy takes is all of them, with the line endings that the
    text has (Copy: that the commit has).
  - Unlike the Swift app it doesn't ask before it reverts, for the old lines are
    seen, and by the command it takes only the change at the caret, never the next.
- **A merge's conflicts** (`merging.rs`) are resolved in the file. Each side has
  its shade, and over the text it says which one this is, "Conflict 1 of 2 · ours
  HEAD, theirs cart", with Accept Ours, Theirs and Both beside it. Each takes the
  marks away with what isn't wanted, is one step to undo, and goes to the next.
  Alt-F8 and ⇧ with it, on Linux Ctrl-F8, go round all of them.
  - What reads the marks is `overterm_text::MergeConflict`, without a pane, and is
    there for the conflict screen too. It knows git's three ways to write one,
    `\r\n`, and a mark longer than seven signs: `.gitattributes` may say so, and
    git is asked for that once a file, when a line begins like a mark. A text that
    only shows some, as a page about git does, looks like one with conflicts until
    it has a longer mark there.
  - One that is broken, or has another within it, is shaded as such, the line says
    why, and there is nothing to accept. The Swift app takes a side of one with two
    `=======` as well; here it isn't clear which of them is git's.
  - The text is read when it is opened and after an edit that touches a mark or
    brings one, on another thread; any other edit only moves what is known.
  - **Nothing is told to git from here.** Whoever knows that the file is in a merge,
    the conflict screen (#190), calls `EditorPane::offer_mark_resolved(true)`. The
    line then stays when no conflict is left and has Mark Resolved, which saves the
    file and sends `EditorEvent::Resolved`; `git add` is the owner's, and then
    `offer_mark_resolved(false)`. `EditorEvent::Conflicts` tells how many are left.
    Nobody calls it yet, so the button isn't seen. Nor is Three Panes there, which
    the Swift app has in its line: it is that screen's.
- **Folding** (`folds.rs`) hides the lines under one that are further in than it
  (`folding.rs`); the line after them, a closing bracket's say, stays. ⌥⌘[ and
  ⌥⌘] fold and open what the caret is in, as in the Swift app; elsewhere they are
  Ctrl-K and then Ctrl-[ or Ctrl-], for Ctrl-Shift-[ and ] are the window's, and
  Ctrl-K Ctrl-L does one or the other. Ctrl-K with Ctrl-0, Ctrl-J and Ctrl-1 to 3
  fold all, open all and fold what is so deep, but for what the caret is in. On a
  Mac those have no keys and are in the menu, under Folding. With the pointer
  beside the text there is an arrow at each line that can be folded, and always at
  one that is. A press on it, or on the "⋯" after the line, folds or opens.
  - The pane keeps what is folded, and has the view show it after each edit. The
    view alone would open a fold when something is typed on its first line, and
    leave one where it was when lines come in over it. A fold goes with its lines
    and is gone when one of those it hides was changed, by whoever.
  - Whoever goes to a place in one opens it: a match, a definition, a problem, a
    change, back and forward. The arrow keys go over it. A caret in what is folded
    goes to the line that stays.
  - Of the outer ones no more than 4,000 are folded, and over 200,000 lines not
    all at once.
  - What can be folded is read off the lines (`folding.rs`), without the grammars
    or the server that the Swift app asks, so it is there before a text is parsed.
    Three things begin a fold: a line with deeper ones under it; the first of some
    lines of comments that are as far in, or one that a comment opens in; and
    `#region` until its `#endregion`, by itself (C#), after `#pragma` or in a
    comment, with others in it. What a comment looks like is by the language
    (`signs.rs`).
  - An end is a region's only if it is as far in as the region, and nothing between
    them is less far in: so it doesn't fold half of a function. One without an
    end has no arrow. A comment written from the first column on ends no block.
- **The middle button pastes on Linux** (`primary.rs`) what is selected, in this
  program or in another, at the pointer; what was copied stays what it is. What a
  person selects here can be pasted elsewhere 100 ms after it came to rest, up to
  1 MB of it. A match or a definition that is only shown to them takes nothing
  from what they selected before, nor does an isolated app read or write any of
  it (`Options::shares_selection`). Elsewhere the button does nothing.
- **Back and forward** (`history.rs`: Ctrl-minus and Ctrl-Shift-minus on a Mac,
  Alt with ← and → elsewhere, a mouse's side buttons) go to where one was before
  a definition, a reference, a symbol, a problem or another file. The app's
  panes share one `Options::history`, so the way leads through its tabs; a
  place goes with the edits of its file. Whoever takes the person elsewhere
  calls `leave_place` first.
- **The line over the text** (`breadcrumb.rs`, `Options::breadcrumb`, on in the
  app) says where the file is from its checkout's top, the middle of a long path
  left out, and which function or type the caret is in; a click lists the
  symbols. They are asked for when nothing was typed for half a second and go
  along with the edits until then, and the caret's is looked up when it has
  rested for 60 ms: a key costs the same with it, in 7.9 MB with 12,900 symbols
  too.
- **A right click**, Shift-F10 or the Menu key opens a menu (`menu.rs`) with
  what can be done at the caret, which goes there first unless what is selected
  was clicked. Its commands are those of `keys.rs`, by their names, with the
  keys they have; what can't be done, for want of a language server say, is
  grey. GPUI has no system menus, so it is drawn, and does what one does:
  arrows, Return, a command's first letter, Esc, and a list of its own beside
  Folding, which stays while the pointer goes over other rows to it. A line has
  only Cut, Copy, Paste and Select All, and the fields over the text have none.
- **Go to File** (`files.rs`: ⌘P, or Ctrl-P) finds a file of the checkout by
  some letters of its name or its path, `name:12:4` at a line of it. `git
  ls-files` says which there are, each time, without those that are ignored and
  without a program the repository names (`core.fsmonitor`). The names are
  looked through on another thread (200,000 in 70 ms), so a key waits for none
  of them, and Return waits for what was typed before it. Those shown last come
  first, so that ⌘P and Return go back to the one before; `Options::files` keeps
  them for all the app's panes, in `recent-files.json`, as the Swift app does.
  With Vim's keys on Ctrl-P is Vim's in normal mode.
- **Go to Line** (Ctrl-G) takes `12` or `12:4`, a character of the line, and
  shows the line before one goes there; past the end it is the last one.
- **Others embed it** with `EditorPane::with_text` and `Options`: a language, a
  line or a whole area, read-only, no line numbers. `EditorEvent` tells of
  changes and, for a line, of Return.

`overterm-app <file>` opens a file in a tab, in the editor or in a preview
(below). `editor.*` in `settings.json` sets it up (What a person sets).

What it doesn't do: show beside each other what is on the disk and what is here,
when a file was changed under an edit (that wants the diff view, #163); show what
else a line's last commit changed (there is no view of a commit yet); list the
blocks of a Terraform file; or let assistive programs change the text (they read
it, and type as a keyboard does). A line over 10,000 bytes has no colours, and a
text with one is never wrapped: at 5 MB in one line a key took 160 ms wrapped.
Several carets work as the view has them (Option- or Alt-click, one above or
below, the next occurrence).

On an M1 Max in release, milliseconds of the interface's thread, half of them
below the first number and all below the second:

| | 50 MB of source | 7.9 MB in its colours | one line of 5 MB |
|---|---|---|---|
| A key and its frame | 0.6, 2.7 | 1.1, 1.6 | 3.2, 4.3 |
| The same in Vim's insert mode | 1.0, 2.1 | 1.3, 2.2 | 3.1, 4.5 |
| The same with a language server | 0.8, 1.4 | 1.3, 2.0 | — |
| The same with 2,000 marks beside the lines | — | 2.0, 7.6 | — |
| A letter with 1,500 completions, and with 10,000 | 1.6; 6.3 | 2.2; 7.3 | — |
| Vim's `j`, `w`, `x`, `dd`, `u`, `.`, `^D`, and a frame | 1.4, 6.0 | 1.6, 2.7 | 4.1, 11 |
| Scrolled three lines, a frame | 0.7, 0.9 | 0.7, 0.9 | 0.1, 0.2 |
| Scrolled five screens, a frame | 2.2, 3.3 | 2.2, 3.4 | 0.1, 0.2 |
| The next match and its frame | 1.4, 3.4 | 1.4, 5.3 | 0.2, 0.2 |
| Its beginning given to the view | 8 | 8 | 14 |
| All its lines indented; taken back | 1160; 750 | 180; 120 | 4; 4 |
| Another text in its place; taken back | 35; 52 | 6; 12 | 2; 11 |
| `:%s/e/E/g`; taken back with `u` | 74; 57 | 37; 36 | — |
| The same on the other thread | 5600; 2000 | 600; 270 | — |
| Replace All of 535,000 `e`; taken back | — | 30; 25 | — |

Measured again on an M3 Pro (macOS 27, release, the same tests: `measure`,
`measure_keys`, `measure_servers`), with 7.9 MB of Rust in its colours, while
other builds kept the machine busy (a load of about 430): half of the keys
below the first number, all below the second. The slowest, up to 150 ms, were
in the first test alone, and came and went with the load.

| | 7.9 MB in its colours, M3 Pro |
|---|---|
| A key and its frame | 2.3, 4.2 |
| The same in Vim's insert mode | 1.2, 7.0 |
| The same with a language server | 2.8, 12 |
| A letter with 1,500 completions, and with 10,000 | 2.3; 8.8 |
| Vim's `j`, `w`, `x`, `dd`, `u`, `.`, `^D`, and a frame | 0.6 to 3.9 |
| The same on the other thread | — | 80 | — |
| Its lines compared with the last commit's, on the other thread | — | 82 | — |

In the app's own window nothing held it over 12 ms: not a file of 50 MB coming
in, nor keys, scrolling and finding in it. The beginning of one is there 80 ms
after it was asked for, and it takes 470 MB, since the view keeps a rope and a
map of the lines of its own. **Over what was aimed at** (8 ms a
key and a frame, 50 ms for anything) is what changes a text of many megabytes
all over. A command on every line edits the `Buffer` on the interface's thread;
Vim's don't, and what is left of them is telling the view.

The numbers are from before the window's menus and the panes that change their
window came in, and before comments and regions folded: they are to be taken
again.

`OVERTERM_MEASURE=<file> cargo test --release -p overterm-editor --lib --
--ignored --nocapture --test-threads=1 measure` says them for any file (a copy
of it), without Vim's keys and with them, without a language server and with
the tests' one, and the app's `diagnose`
(`OVERTERM_DIAGNOSE_ONLY=editor`) in a real window.

#### Rules for whoever works on it

- A command is a row in `keys.rs`: its name, its keys on each system, where it
  works. The name is the one the Swift app has for it, which is in people's
  `keybindings.json`; one that `core/crates/settings` doesn't have stands in
  that file's test by name. One that takes the keyboard from the text is in
  `LEAVE_THE_TEXT` too (`tests.rs`), or the random tests go on in another field.
- A task that needs the window has it by `EditorPane::in_window`, never by
  `update_in`, which may give another one's (The window, Whose window it is).
- An edit goes through `EditorPane::edit`, and what has to know of every edit is
  told in `followed`. Nobody writes to the view.
- Whoever takes the person elsewhere calls `leave_place` first, and goes there
  with `go`, which opens what is folded over it. Whoever scrolls the view goes
  through `scroll_to` or `aim_at_caret`.
- What is folded is changed only in `folds.rs`, never in the view.
- What costs something is done for what is on the screen: a flag is set and
  `see`, which runs after a frame, does it. Behind another tab nothing runs.
- What only `measure` or `pictures` asks for has their gate,
  `#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]`, or Windows
  finds it unused.
- A test waits for what the pane has heard, not for what a server has said. Six
  of the editor's test programs at once use up Linux's inotify instances.

#### Pictures without a screen

GPUI draws a window nobody has to see, on macOS (Metal) and on Linux (Vulkan,
software's too), and gives its picture back. `tests/pictures.rs` does it, and
any crate's tests can: `HeadlessAppContext::with_platform` with the system's
text (`AppleTextSystem`, `CosmicTextSystem`) and its headless renderer
(`MetalHeadlessRenderer`, `WgpuHeadlessRenderer`), both from GPUI's crates with
their `test-support` feature, then `open_window`, `window.draw`, and
`capture_screenshot`. `window.activate_window()` first: a window that isn't the
active one shows no caret and no selection. Windows has no such renderer. A
test looks for colours, not for a whole picture: fonts differ between
machines. `OVERTERM_PICTURES=<folder>` keeps them to look at.

### To try by hand in the editor

`cargo run --release -p overterm-app -- <file>`, on a Mac, on X11 and on
Wayland.

| Try | What should happen |
|---|---|
| Turkish Q: `ğ ü ş ı ö ç İ`; dead keys `^` `¨` `~` before `a` | Each letter once; `â ä ã`, the accent underlined while it waits; one undo takes back what was typed at a go |
| Mac: hold `e`, choose `é` | It takes the `e`'s place |
| Japanese (`nihongo`, Space, Return), Chinese Pinyin (`nihao`, 1) | Underlined at the caret; the suggestions open right below it, also after a scroll; the text arrives once; one undo takes back the word; Esc while composing leaves the text as it was |
| The same with two carets (Option-click, or Alt) | It is composed at one and arrives at both |
| Click elsewhere, or change the window, while composing | What was composed stays, once, and the next key works |
| With `"editor.vimMode": true` in `settings.json`, on a Turkish Q: `fş`, `ci"`, `/ğ`, `:%s/ı/i/g`, `u`, `.` | As in Vim, the letters as keys without another layout |
| The same with `^` and `~` as dead keys: `d^`, `f~a` | On Windows and Linux the accent alone comes with a space after it, as in a terminal |
| The same with Japanese or Chinese on: `dw` in normal mode, then `i` and a word | The letters are commands where the method lets them through, else what it puts together is at the foot and not in the text; after `i` it composes at the caret |
| The same, and `Ctrl-F`, `Ctrl-D`, `Ctrl-[` on Linux and Windows; `Ctrl-C` with a word selected by the mouse | A page, half a page, Esc; the word is copied |
| `:%s/e/E/g` in 50 MB of source, and keys right after it; again, and Esc | The foot says it works; the keys come after it; Esc leaves the text as it was |
| With a real `terraform`, in a root of a checkout that isn't production's: a file with a line out of shape, saved, in a checkout that is formatted and in one that isn't; an argument that doesn't exist, saved; what the bar under the text says of it pressed; the same in a fresh clone | Formatted in the first alone; the line is marked, and a press goes there; in the clone the bar says it needs an init, and its button types that into a new terminal and runs nothing |
| In a project with its language server: the pointer on a name; ⌘ (Ctrl) held over it, and a click; into the box that is shown, and out | What it is after half a second; it is underlined and the click goes there, into another tab if need be; the box stays while the pointer is in it |
| There, F2 on a name that other files have too, one of them open in another tab with something unsaved | What will change is listed before anything does; that tab's text changes with one undo, the rest are written |
| After a click with ⌘ (Ctrl) held into another file: back and forward by the keys and by the mouse's side buttons | The tab one came from is in front with the caret where it was, and the other one again |
| ⇧⌘M (Ctrl-Shift-M) with two files open in two tabs, one with a mistake; Return on it | Both files' problems are there, the errors first; the other tab comes to the front, at the place |
| The caret through a file's functions, by the arrows held down and by clicks; the window made narrow | The line over the text follows when the caret rests, without a flicker; what it loses is its beginning |
| Linux, on X11 and on Wayland: a word selected in another program, then the middle button in the text; a word selected here, then the button in a terminal and in another program; Ctrl-F and a word it finds, then the button | Each time what was selected last by hand arrives where the pointer is, and Ctrl-V still pastes what was copied |
| ⌥⌘[ (Ctrl-K Ctrl-[) a few times in a function, then type at the end of the line that stays; Enter some lines over it; ⌥⌘] (Ctrl-K Ctrl-]) | It folds what is around the caret, then what is around that; it stays folded, and goes down with its line; it opens |
| A file with a merge's conflicts: Alt-F8 a few times, on Linux Ctrl-F8; Accept Ours, then Accept Both; undo twice; in a narrow pane; with a screen reader on | It goes round them, and the line over the text says which; each is taken and comes back; the buttons go under the words; the reader says where one is, without cutting in. |
| The pointer beside the text, a press on an arrow, on the "⋯", and a search for something folded | Arrows come and go with the pointer; the press folds and opens without the text being selected; the match is seen |
| A right click on a word, on something selected, and near the window's corner; the pointer on Folding, and slantwise into its list; there arrows, a letter, Return, Esc, a click elsewhere; the Menu key on Windows and Linux; with VoiceOver on | The menu is whole in the window; it does what a system's menu does, and the text has the keyboard afterwards; each command is said as it is chosen |
| ⌘P (Ctrl-P) in a big repository, some letters at once and Return right after; again, and Return alone | The list is there at once and the files soon after; it goes to what was typed; it goes back to the file before |
| VoiceOver (Mac), Orca (Linux) | It says the file's name and that it is a text; reads by letter, word and line as the caret moves, and what is selected; in the find bar the count |
| ⌥⇧⌘F (Ctrl-H) with three lines selected, "Sel", a word, Tab, another; Return a few times, then All; Esc and undo | Only those lines are tinted and searched; Return goes from one to the next; All is one undo step; with VoiceOver each field and button has its name, and the count is said |
| ⌘F with the caret in the first line, for something at the right end of the first lines; Return and Shift-Return through them; ⌥⇧⌘F; Esc | No match is ever under the bar, nor under its second row; nothing jumps when the bar comes or goes |
| A file of a repository changed here and there, then `git commit` in a terminal; Alt-F5 (on Linux F7) a few times before it | Green, yellow and red beside the numbers, as `git diff` has it; the foot says each one; the commit takes them away without a click |
| The caret held down through a long file of a repository, then left; the pointer over what the foot says | Nothing stutters; who last changed the line a moment after it rests, as `git blame` has it; the whole summary and the commit's short name. A press there: all that the commit says; Esc, or a press elsewhere, and the text has the keyboard |
| There, a press on a mark of each colour; the wheel over many old lines and over few; Revert, undo, Copy; Esc; the same with lines wrapped, and in the last lines of the window | The old lines are under the new ones and nothing else jumps; many scroll by themselves, few with the text; one undo brings the change back; `git status` says what it said |
| Trackpad over a long file, and sideways over a long line | It follows the finger; no blank part appears |
| Change the file in another editor, with and without something unsaved here | It comes in quietly and what is seen stays in place; or a bar asks |
| Save As into another folder; over a file that is there; over one that is open in another window; with `a.sql.s` as the name on a Mac; on GNOME and KDE | The dialog begins in the file's folder with its name; nothing is replaced without our question; the tab has the new name, and undo still takes back what was typed before |
| `overterm-app` with the name of a file that isn't there; Return; again, and `echo hi >` it in a terminal | It says so; the file is made and can be typed in; it opens by itself |
| Close the window, and quit, with something unsaved | It asks: save, don't save, cancel |

## The window

`overterm-layout` has the rules: which tab is where, which is selected, what a
press or a drag does to that, what a tab says of itself. `overterm-window`
draws them and turns presses and keys into calls; it knows nothing of the app
but what its `Host` gives it. `app` is the host. A picture of the parts is at
the head of each crate's `lib.rs`.

- **The chrome's colours are made of the terminal's two**, ground and text, as
  in the Swift app (`theme`). Nothing else in the window names a colour of its
  own, but those that mean something: works, waits, failed.
- **A window's bar is the strip.** On a Mac the system's three buttons lie in
  it. On Linux and Windows the window draws its own, where that system has
  them, and says what each place is (`WindowControlArea`): the system does the
  moving, the snapping, the menu and the edges. On X11 without a compositor
  the system's own title bar stays, above the strip.
- **What the bar's empty space does is said by the space itself**, not by what
  lies over it: it moves the window, and a double click does what the system
  has for one. A tab does neither.
- **Closing always asks**: a tab, several, a window, the app. Only a shell that
  ends by itself closes silently, unless it ended at once: then the pane stays,
  with what it said.
- **What the strip hides is closed only by an answer of its own**: Close Other
  Tabs' question says how many a folded or stashed group holds, where, and how
  many of them run (`why_hidden`), with "Close All" beside "Close". The Swift app
  has a tick for it; the system's question takes only answers through GPUI.
- **A panel says itself what it is** (`About`: its name, icon, key, whether it
  stands beside the tabs or over them), and the host lists them (`PANELS`).
  The rail, the keys and the menu come of that. A new one adds itself there.
  What it does besides, shown or not, is in `About::commands`: each has a name in
  the person's keys and a line under the panel's own, and comes to `Panel::run`.
- **A panel off the screen reads nothing.** `set_shown` tells it, `look_at`
  what is in front. It asks the window for things with `window.defer`: what it
  asks may come back to it.
- **Every tab knows its checkout and branch**, whether it is in front, pinned or
  neither, and the one in front says it. The host tells it
  (`Host::tell_checkout`; `checkouts` in `app`), once for each folder however
  many tabs are in it: the folders above are looked at for a `.git` and its
  `HEAD` is read, on another thread, and again when that file is written or a tab
  goes to another folder. Git is run only for a repository that keeps its
  branches in `reftable`, which has no such file. Nothing is asked when a tab
  comes to the front. On Windows a `HEAD` is watched from the top of the
  repository, as a file is (The editor). At a commit and in a rebase a checkout
  is on no branch, and a home folder kept in git makes no checkout of what is in
  it. Until it is read, a tab goes on saying what it did, but not outside of that
  checkout; `Workspace::knows_checkout` says whether it was read at all.
- **A file is shown where the system shows files** by GPUI (`Host::reveal`),
  under each system's own words for it (`REVEAL`); `overterm-platform` has
  nothing for that.
- What the person did to the sidebar is in `window.json`, among the app's own
  files.
- **A page is as it was left** (`look`, `keep_look` and `forget_look` in
  `overterm-window` over `Looks` in `overterm-layout`): its columns, their order,
  how it is sorted and grouped, by the page's name and a name of the page's own
  for each. It is in `pages.json`, among the app's own files, and no setting. A
  value that can't be read, from an older or a newer version, is passed over and
  the page has its own; nobody is told of it. Activity keeps its lists so, and
  Terraform's panel which of its lists are folded.
- **What a reading is told of the tabs** (`Panes::tell` in `app`): the
  repository, checkout and branch of each, its agent, since when that waits for
  the person, and the processes that Suspend Tab stopped, by pid and start. What
  isn't known yet is said to be so (`Tab::unknown` in `overterm-activity`), and
  never as if there were none.

- **The pointer resting on a tab brings a card** (`hover.rs`): what it asks, in
  whole, and each pane with what runs in it, where, on which branch, and how it
  is for how long (`pane_state` in `overterm-layout`). After 0.6 s, and 0.1 s
  from one tab to the next. It is only drawn: the pointer goes through it, and a
  press, a key or scrolling takes it away. The branches are asked of the host
  while it is there and no longer, so they are what they are now. It lacks the
  Swift app's ports and pull request, which the window doesn't know yet.

### Tab Info

What runs in a tab, in a panel under it: each pane's processes with what they
use, their sum, and the ports they listen on. `desktop/crates/info`
(`overterm-info`) is the view, `TabRuns` in `overterm-activity` what it shows.
The window only has the place for it (`Host::tab_info`).

- **It is read while it shows**: its own tab every second, on the sampler's
  thread, by a `Want` that goes with the view. The panel goes with the keyboard,
  so nothing is read behind another window.
- **The app has one sampler**, `Readings`, for whatever else wants to know what
  runs. What it knows of the windows (`Context`) is told from `Panes` in `app`,
  before the first reading and after each. A new view of it asks for a `Want` of
  its own and observes `Readings`.
- **It changes nothing.** No process hears of it. Command lines are masked, as
  everywhere.
- **Of the window it reads its own tab alone.** GPUI takes what is read while a
  window is drawn for that window's, so nobody reads another's then.
- **What its agents have used**, each in its conversation, comes from the logs
  that Claude Code and Codex write themselves (`Logs`, over `overterm-usage`):
  read while the panel shows, every 3 seconds at most, on a thread of their own,
  the first time as a whole and then where they have grown. The agents that a
  Claude Code started count with it. The money is an estimate at list prices, and
  says so.
- **Nobody is shown another's conversation.** Claude Code writes down which one
  a process has; where it doesn't, and another one runs anywhere, nothing is
  shown. Two Codex in one folder can't be told apart: both show the one that was
  written to last.
- **It leads to Activity** (`TabInfo::showing`): the tab, a process, a port, and
  "Free…" beside a port, which asks over the tab. It knows nothing of that page; the app says where to go.
- It lacks what the Swift app has besides: what the checkout takes on the disk
  (`overterm-disk`); containers, Terraform, an agent's calls; the last 15 minutes
  as a strip.

### A tab that is suspended

Suspend Tab stops everything that runs in a tab where it is, and Resume Tab lets
it go on: nothing is lost, and nothing is used meanwhile. `suspending` in the
window is what is seen of it, `Panes` in `app` does it, and what a pane's
programs are says `PaneSet::to_suspend` in `overterm-activity`.

- **The shell is stopped first and goes on last.** If it saw its job stop it
  would take the terminal back, and the job would go on in the background.
- **What there is to stop is read then**, not taken from a reading that is a
  second old. Left alone are what is meant to go on without the pane (`nohup`, a
  server that `tmux` is, an app) and, with all of the tab, a terraform write: it
  would hold its state's lock. The window says why.
- **What is typed over it is dropped, and that is said.** In the terminal it
  would wait, and be done all at once later.
- It goes on when the tab is closed or the app ends, to hear that it is over.
- Windows has no such thing: the commands are grey there.

### Every tab at once

Tab Peek: the strip's tabs as cards, each showing what the tab shows now, to go
to one by the arrows, its number, a few letters of its name, or a press. Where
the cards lie is `Peek` in `overterm-layout`; `peek` in `overterm-window` draws
them in the place of the tab in front.

- **GPUI draws nothing smaller than it is**, so a terminal draws a small picture
  of itself: `TerminalSketch`, from the rows that it has shaped for its own size.
  Nothing is laid out anew, and no program hears of another size.
- **Meanwhile no tab is drawn for itself**, and none says that it has something
  new: ten times a second it is looked whether one has (`TerminalPane::is_other`),
  and only then the cards are drawn again.
- A tab that wasn't seen since the app started has no picture: its shell begins
  when it is first shown. A file has its name.
- **What it costs** (`measure_every_tab_at_once`, release, 1600 by 1000, on a Mac
  with other work going on), drawn anew only when a tab printed something:

  | Tabs | The first time | After a screenful in one tab | 99 of 100 | After one in each | 99 of 100 |
  |---|---|---|---|---|---|
  | 6 | 2 ms | 5 ms | 18 ms | 8 ms | 28 ms |
  | 20 | 8 ms | 8 ms | 19 ms | 16 ms | 54 ms |
  | 40 | 19 ms | 13 ms | 16 ms | 31 ms | 42 ms |

  With 40 that all print a key may wait for two or three frames, and at ten times a
  second that is a third of the interface's time while it is open. A look that finds
  nothing new takes 0.03 ms. The letters of each picture are painted in one layer
  (`paint_layer`): outside one GPUI looks for what lies under every letter, and 40
  tabs took 53 ms after one of them and 71 ms after all.
- **What an agent asks is answered on its card**, by a press: the lines are
  written out over the picture with the agent's choices (`peek/answers`). Where
  not all of them fit there is no yes, as in the Inbox, and a card too small for
  it says only that the tab waits.
- There is no three-finger gesture: GPUI tells of pinching and scrolling on a
  trackpad, and not of how many fingers are on it.

### Groups

A group is an island in the strip: its chip, its tabs and a + of its own on a
ground of its colour. What is one, which tabs are in it and where it lies is
`overterm-layout`'s; `groups` in `overterm-window` is what a press or a key does
with it, `island` how it looks.

- **Which group a new tab joins is `Tabs::placement`, and nothing else
  decides**: a tab opened from one of the group's joins it, any other stays
  loose. If the group was the whole strip nobody can know; the tab is loose
  then, and a question under the chip asks where it belongs, once for that
  group. The question never has the keyboard.
- **What stands under a chip** (`Under`) is a group's settings or that question.
  It goes with its group, with a press beside it and with Esc.
- **The tab in front is drawn, whenever any is.** Folding a group, stashing it
  or looking at another alone moves the selection to one that is; going to a tab
  (`Workspace::go_to`, the one way) opens its group or brings it back.
- **A focused group holds the others' news**: done and failed wait until the
  focus is left, a question comes through. The bar over the terminal counts what
  waits.
- **Stashed groups are counted in a chip at the strip's end**, the only sign
  that they are there and run on; it opens them, the last one first, as the ⌄
  beside the + does.
- **Typing into all of a group's tabs** goes by a bar with a field, not by the
  keyboard mirrored: a line is sent to each with Return, as pasted text and the
  key. Files and the tabs that ask something are left out, and the bar says so.
- The list of tabs is a panel (`TAB_LIST`), after Files. It reads the window
  only while it is on screen. It has every tab, those of a folded group too.

Still to come at the strip's end: the Swift app's six buttons (the pull request,
a branch's note, the browser, the simulator, the changes, the usage). Each comes
with its view, which stands at the right (below); hiding one by a right click
does not yet.

Still to be built of the groups: a terminal theme of its own, the keyboard
mirrored to all its tabs, and what the list of tabs says in the Swift app of a
branch, its pull request and its ports.

### A tab's panes

How they share the room is `SplitTree` in `overterm-layout`: a tree of splits,
each with the part its first half has. `splits` in `overterm-window` is what is
done with them and how they are drawn.

- **A tab is about one of its panes**, the one that has the keyboard: its title,
  its folder and its icon are that one's, and so is where a new tab opens. It
  changes with the keyboard (`pane_focused`), by whatever way that moved.
- **The mark on a tab is of any of them.** The bar of the pane that raised it
  says it too (`Tab::told_by`).
- **Closing a pane asks only when something runs in it**, or a file in it isn't
  saved. The tab's last pane is the tab, which always asks. A shell that ends
  takes its pane with it, and the keyboard goes to the one that gets its room.
- **A pane moved to a tab of its own keeps what runs in it.** The tab is placed
  as any other new one.
- One that is alone for a while (zoomed) is the only one drawn. Going to
  another shows them all again.
- **A tab dragged down out of the strip is dropped onto a pane** of the tab that
  was in front as it was taken hold of, and joins that one with all its panes:
  the one way to have two things side by side that run already. An edge of the
  pane says which way it is split, the middle does it to the right (`Zone`), and
  the places are drawn. As far down as the pane's bar the drag is still the
  strip's; Esc ends it. A name given to the tab by hand is its pane's then. In
  the Swift app this can't be done by hand: the drag selects the tab it carries,
  and no tab is dropped onto itself.
- The panes are placed as they are drawn, from the tree and the room there is
  then. Nothing keeps a pane's size.

Still to be built of the panes: one that takes no input, keys mirrored to all of
them, and the ports a pane's program listens on.

### A notice in the corner

`Workspace::show_corner` says something for a moment about what isn't on the
screen: `api — Claude`, what it asks, and a button to go there. One at a time,
the newest in the place of the one before; gone after 12 seconds, but not while
the pointer is on it. It shows three lines of words and the whole of them to a
screen reader.

It never has the keyboard, and **lies over nothing that somebody types into**:
each pane says where that is (`typing_places`: the cursor's row, a find bar, a
field), and `corner` in `overterm-layout` finds the highest place at the right
that is clear of it. It stays where it is as long as it can. A pane with a new
field over its text adds that there. `show_corner` gives back which one it is,
and `hide_corner` takes that: what somebody else has said since stays.

`Workspace::ask_corner` asks there. A question shows all of its words, has a
button for each answer and an × to put it aside, and stands until one is
pressed: no time takes it away, and a notice lies beside it. Like a notice it
never has the keyboard.

### A question over the window

`Workspace::confirm` asks before something that can't be undone or that reaches
what others use, and whoever asks hears yes or no once. It lies over all of the
window and isn't in the window's own part of the tree: no key and no press gets
to what is behind it, and the keyboard is there again afterwards. Esc is no.
Return is no where something is destroyed (`is_destructive`), else yes. With a
name to type the yes is grey until the name is there to the letter, and Return
is a yes from then on. One that is asked in its place answers the first with no.

### A file in another program

"Open With…" on a file, in the files' panel and in the editor's menu, lists the
programs that open it: editors of code first, then the system's choice, then the
others by name, and on a Mac "Other…". The one that is chosen is the one from then on
(`window.json`), and both menus have "Open in Zed" for it. Which there are is
`overterm-platform`'s (`openers`):

- **macOS**: Launch Services, by its own functions and not AppKit's, which every
  program that reads a file would load with this crate; `open` starts it.
- **Linux**: the desktop entries, `mimeapps.list` and the shared MIME database, read
  here, so that every desktop is the same. A name that nobody knows (`Makefile`) is a
  text. One that runs in a terminal isn't offered. No shell reads the line that starts
  it, and it isn't ended with the app.
- **Windows** asks itself, with its own "Open with", and remembers itself.

An isolated run knows only what a test installs, and starts nothing.

### What a checkout has to run

"Run…" on a file, in the same two menus, lists what its checkout has to run: a
Makefile's targets, the scripts of `package.json`, a justfile's recipes. They are those
of the file's own folder and of each one above it, the nearest first, as far as the
checkout goes; Swift reads its top alone. `core/crates/runnables` reads them from the text:
nothing is run to list them, for a `make -p` runs what is in `$(shell …)`, and neither
an include nor a link is followed.

The one that is chosen is typed at a prompt in its folder, and not run: Return is the
person's. That is the prompt in front where all of this is certain (`free_terminals`),
the terminal with the keyboard first, then one seen beside it: its shell says that it
waits, and in that folder; nothing is typed there; no question lies over the pane and it
isn't stopped; and the system says that the shell itself has the terminal, and that it
is still a shell. Anything else would be given the line, an agent or a program that
waits for a "yes", so what isn't known counts as a no and a new terminal is opened. A
shell that makes no marks (`sh`) always has a new one.

In a new terminal the line waits until the shell does (`host::type_in`): what the shell
reads first may ask something, as oh-my-zsh does of its updates, and would take the line
for the answer. A shell that never says so, `sh`, is given it once it has printed
something and nothing else runs in it. After twenty seconds, or when something else was
typed there first, it isn't typed and a corner says so.

The repository chose the names. One with a character in it that a terminal acts on isn't
offered, nor one that begins with `-`, and the others are quoted.

Snippets about a file, which Swift lists with them, come with the snippets.

### A question over a pane

`Workspace::show_over` lays a view over a pane, for whoever asks the person
something about what runs in it; `hide_over` takes it away. One a pane, the
newest. It is the pane's, so it goes with it into another tab or window and ends
with it; `window_of` says which window that is by now. It is as large as it asks
to be, up to the pane, at the end of it that isn't typed into, with the pane
seen around it, and the notice in the corner keeps clear of it.

It leaves the keyboard where that is: what the person types meanwhile is the
program's, never an answer. Someone who goes into it, with Tab or a press on a
field, is back in the pane when it goes.

### A question over the window

`Workspace::show_sheet` lays a view over all of a window, for what is asked before there is
a tab for it; `hide_sheet` takes it away. One a window, the newest. Nothing behind it hears
a key or a press, a command of the window's neither, and a tab that comes to the front
meanwhile doesn't take the keyboard from it. After it the keyboard is where it was.

### What a tab has to tell the person

A mark on a tab may be its terminal's word (a bell, a notice, a command that
failed) or somebody else's: an agent's hooks, a question on its screen, a write
that waits for a yes. The window has one `Attention` (`overterm-agents`) for each
tab, which knows whose word is the most urgent and when it is over (`attending`).

- **The tab's `Activity` is written there and nowhere else.** It is what the
  strip, the lists, the card, the Dock and the notices read.
- `Workspace::tell` says something of a pane in the name of a `Source`, and
  `tell_no_more` that it is over. It goes with the tab into another window.
- **An agent that gives no sign has its screen read**, every 3 seconds, while it
  runs in a pane that nobody looks at: opencode, or one that somebody started
  without its notices. The first thing that it tells by itself ends that. It is
  the program's own screen, wherever the person has scrolled to
  (`TerminalPane::shows`), read on a thread that doesn't draw, and only when
  something was printed since. No program is started for it and no file read. 40
  such panes, each with a full screen that changed, cost 1.0 ms every 3 seconds
  (2.7 ms at most in 99 of 100): `measure_quiet_agents`, on a Mac with other work
  going on.

### Awake while an agent works

The computer doesn't fall asleep in the middle of an agent's turn
(`agents.keepAwake`, on as in the Swift app). A turn is an agent that runs in a tab
and works: not one that asks something, nor one in a suspended tab
(`Workspace::turns`). They are counted anew over all windows after each change of any
of them (`awake` in `overterm-app`), so whatever ends the last one lets go. The screen
may still go dark.

`overterm-platform`'s `awake` is the system's own way: on a Mac an assertion of IOKit's
(`PreventUserIdleSystemSleep`), which goes with the process even when that is killed;
on Windows `SetThreadExecutionState` of the interface's thread, which is
there as long as the app. **On Linux there is none yet**: it would take logind's or the desktop's
inhibitor over D-Bus. An isolated run asks the system for nothing.

### An answer from outside the pane

`Workspace::answer_agent` and `Workspace::reply` are the one way by which an agent is
answered from anywhere but its pane (`answering`). A key allows what stands on
the screen at that moment, whatever the person has read, so

- the screen is read anew as the key is to be pressed, and nothing is pressed
  unless the very same question stands there;
- what follows a key is decided on the screen that comes after it
  (`overterm_agents::answer`): an agent opens the next question the moment the
  first is answered, and one Return would allow that;
- **nobody allows what he wasn't shown** (`may_take`): a choice that may be a yes
  is taken only by somebody who had every line of what it is about before him,
  and none where it isn't on the screen how that begins. A no always is;
- one answer goes at a time, only to a pane that an agent runs in, and none to a
  suspended one.

What came of it is always said (`Answered::says`), by whoever gave the answer. It
goes on where the pane goes to another window meanwhile. `host/tests/answers.rs`
has a made-up agent in a real shell that writes down every key it gets.

### Something handed to an agent

⌘L (Ctrl+Shift+D) with text selected in a terminal, or Ask an Agent on the strip that
comes over a selection made with the mouse: a sheet asks to which agent it goes, what goes
with it, and what that one should do. The strip also copies, copies as Markdown, and
searches the web.

| Where | What |
|---|---|
| `brief` in `overterm-agents` | what is sent: the question, the command and how it ended, the text, further parts; the mask; what is left out where it is too long |
| `selecting` in `overterm-window` | the strip, the command, and who can be asked |
| `selected_of` in `overterm-terminal` | which command a text came from, by the shell's marks: of older text the one that printed it, not the last that ran |
| `desktop/crates/ask-agent` | the sheet |
| `asking` in `overterm-app` | sending it, to an agent that runs or to one that is started for it |

- **A page that has something to ask about calls `Workspace::ask_agent` with a `Brief`**, and
  no page types to an agent itself or asks to which one it goes. Its text is `is_made`: all
  that is sent is shown from the start, what is masked in it stays masked, and of a long text
  the start goes, for what matters most is said first there. Terraform's and Kubernetes' Ask
  Why go this way.
- **A checkout that a page asks about** is the `Brief`'s `folder`. An agent at work in it comes
  first and is chosen; one that works elsewhere is there with where that is, and gets it only
  if the person says so. With nobody there a new one is started in that checkout. A worktree
  inside another checkout is its own. Of what belongs to no checkout, a cluster's, the first
  agent in the window is chosen.
- **What one of another checkout is told may be less** (`Brief::elsewhere`): the sheet shows,
  copies and sends that instead, as soon as such an agent is chosen.
- **Each agent that Overterm knows can be started for it**, in a tab of its own, the one of New
  Task first. One whose program isn't in the shell's `PATH` says so and isn't chosen by
  itself; the person may, for it can be a function of his shell's.
- **Copy** puts what would be sent on the clipboard and sends nothing.
- **What is sent has gone through one mask** (`Brief::prompt`). The sheet says how many
  values that took, and the person can send those as they are. Not what came from `kubectl`,
  `terraform` and others that print what a cluster or a state holds: that is masked before
  the sheet has it.
- **It is typed by `reply_with_lines` alone**: whole, as one paste, and nowhere where
  something is asked, for there words would be an answer. An agent that asks can't be
  chosen. What wasn't sent is said, and can be copied.
- **To an agent at work it is queued** (`agents.queuePrompt`'s own queue): whether it works is
  its hooks' word, looked at as Send is pressed. The sheet says so beside its name, and the
  corner afterwards, from where the queue opens. It goes with the others there, in their order,
  once the turn is over. An agent whose hooks say nothing gets it at once, as before. Where no
  more are held, that is said and the text can be copied.
- 8,000 letters go at once. Of a longer selection the end goes, where a program says what
  went wrong, and the sheet says so. The person's own question is never cut.
- An agent's own pane isn't offered for what it says itself. Those of other windows aren't
  either.
- **Not there yet**: text selected in the editor or a review, a checkout's diff as a part,
  and typing without sending.

### The Inbox

⌘I (Ctrl+Shift+X, then I): all that waits for the person, of every window, at the
right. Each card has the question, what it is about, the agent's own choices, and
how long it waits; who waits comes first, the longest before the others. Which
card says what is `overterm_agents::inbox`, the list and the view are
`desktop/crates/inbox`, and an answer goes by `Workspace::answer_agent` alone.

- **It reads only while it is on screen**: the windows after each change of any
  of them, and every 1.5 seconds the screens of the tabs that wait, where
  something was printed since.
- **A yes is there once every line was in sight** (`sight`). A card has twelve of
  them at first; "9 more lines" opens the rest in place, and what is scrolled
  away wasn't seen. Return on such a card opens it and presses nothing. A no and
  Open Tab always are. Commands are drawn without ligatures: `->` stays two
  signs.
- An agent that takes words has a field for them. What can't be read for certain,
  and every write that Terraform is asked for, is answered in the tab.
- **What came of an answer is said on the card** where it wasn't taken: that it
  asks something else by now, that its words were typed and not sent.
- After the last answer the keyboard is the tab's again.
- The choices stand in the agent's order, by their numbers as on its screen.

### The agents at a glance

⇧⌘A (Ctrl+Shift+X, then Shift+A): every tab of every window as a card, over the
tabs. `t` leads to the board of tasks and back. It is one page with two views, and
it opens with the agents until a person leaves it at the tasks: who opens it looks
for who waits for him, and the board tells of one repository what is to be done with
its worktrees. What a card says, and which comes first, is `overterm_agents::card`;
the page is `desktop/crates/agents`, and what only the app knows it asks of `Source`.
In what is remembered, and among a person's keys, it has the board's name.

- **A question on a card is the Inbox's own** (`overterm_inbox::Asked`): which there
  is, by `overterm_agents::inbox`, what must have been in sight before a yes, by
  `Question::may_take`, and the answer by `Workspace::answer_agent`. A reply in words
  is given in the Inbox or in the tab. The digits lead to a card's tab and never
  answer: a choice is pressed, or taken from the card's menu.
- **What an agent does is its log's** (`overterm_info::Logs::doing`), and only where it
  is certain which log is its own: a Claude Code writes down its conversation, of two
  Codexes in one folder nobody can say, and one that wasn't written to since the Codex
  began is another's. Then the last lines of its screen are there, and a sentence that
  says what they are.
- What it uses is of it and all below it (`overterm_activity::tab::AgentUses`): CPU,
  memory, both over 15 minutes, and what it serves. What isn't known isn't there; it
  is never a zero.
- **It reads only while the cards are on screen**: every two seconds, and after a
  change of any window. The view that isn't shown reads nothing, and what was read is
  let go of as the page goes.

### The conversations they had before

Sessions, in the sidebar: what Claude Code, Codex and opencode have kept of the
repository that the tab in front is in, all of its worktrees, the newest first. The
core is `overterm_usage::conversations` and `overterm_agents::conversations`; the panel
is `sessions` in `desktop/crates/agents`, and the app's part of it is `earlier.rs`.

- **It reads only while it is on screen**, every ten seconds, and of each log only what
  is new. With `general.sessions` off nothing is read, of opencode's database neither.
  That is opened for reading only; one that is there and can't be read is said to be, and
  isn't one with nothing in it.
- **Return goes on with one, or to the tab that has it** (Shift: in a new tab, whatever
  runs). Which of both it is is read again at the press. It goes on by `Agents::start`
  and no other way, so with what is refused an agent there, and in the folder in which it
  was started: its agent finds it nowhere else. Where that folder is gone it says so and
  starts nothing. One of a task that was begun behind its program's sandbox, or in a
  container, goes on there. Pressed twice it is still one: two agents would write to one log.
- **Which tab has one** is certain where the agent's process or its command line names
  it. Else it is the newest of its folder that was written to since the agent runs, and
  only if it is the only such agent there.
- **Space reads one back** at the right (`transcript`): what was asked and said, and a
  line for each tool. Its end comes first, and a page more as it is asked for. Nothing of
  it is kept once it is closed. opencode's can't be read there, which it says.
- A tab that was closed a moment ago, and whose agent runs on, comes back
  (`overterm_window::go_to_tab`).

### What the agents used, at a glance

⌥⌘U (Ctrl+Shift+X, then U), or the gauge at the strip's end: the view at the right with
each agent's limits, and what was used today, in 7 days or in 30, by day, project,
session or model. What is read and what it means is `overterm-usage`'s
(`What the agents used`, below); the view is `desktop/crates/usage`, with one `Usage` for
the app, and `usage.rs` in `app` has the settings and what becomes of a budget.

- **The gauge is the fullest of the windows that somebody works in** (`tightest`), over all
  agents. One that has begun anew has no figure, and where all have it is a dash. A panel
  has a gauge by `Panel::gauge`, which is none by default.
- **Limits are read every two minutes while somebody could see them**: with the app in
  front, or a figure in the menu bar. A budget is read behind other apps too. The first
  reading is made as the app starts. The logs of a time are read only for a page on screen,
  and the reading ends with it: when it is put away, and when its window closes, which says
  nothing first.
- **No server is asked.** Where `general.usageAsk` is on and Claude's figures are older than
  ten minutes, its own command is run (`claude -p /usage`, `Asking`), as a person would, and
  the file that it writes is read. `r` does so at once, whatever the setting.
- **A sum is of the day on which it was read** (`Usage::spent`): after midnight it isn't
  shown any more. The checkouts that a project is named by are read with it and never while
  the page is drawn, when its own window can't be read.
- **A budget that is passed** is told by a notice, once, and marks the tabs whose agents
  spent it: by their conversation, or by their folder where nobody knows that. With
  `general.usageBudgetStop` it is also asked whether to stop the agent of a task, in its
  window, once nothing else is asked there; Stop Agent… is Activity's own, which asks again.
  Tab Info has the budget of a task beside what a conversation cost.

### What the app says of a pane

`Host::says_of` gives words for a pane's bar, with all of each over it, and
a line for the pane in the card under its tab. A word about which something can be
done is a button (`WordIs::Pressed`), and `Host::word_pressed` does it. One with
a menu is a pill (`WordIs::Pill`): `Host::word_lines` are its lines, and with ⌘
or Ctrl held it is pressed as a button is. The window asks as it is drawn,
so the app says what it has at hand and reads nothing; when that is another, it
calls `cx.notify()` on the window's `Workspace`, which draws both anew. The line
is one, cut at its end. It may be an agent's own: whoever hands it on says so in
it. `pane_of` says which pane a terminal is in.

### In the Dock and in the menu bar

What a Mac says of the tabs while no window is looked at. The Dock's menu lists
those that want you, the first to go to first, and a line goes there, whichever
window it is in. The item in the menu bar is there while a tab wants you, with
how many; its menu has these tabs, how busy the computer is and how much room is
left, the agents, and New Window. A muted tab is in neither.

| Where | What |
|---|---|
| `glance` in `overterm-layout` | every word, and what is said beside the item by the settings `general.menuBar…` |
| `wanted`, `go_to_tab` in `overterm-window` | the tabs of all windows, and going to one |
| `desktop/crates/menu-bar` (`overterm-menu-bar`) | the item, its picture and its menu, made with AppKit: GPUI has none |
| `glance` in `app` | when each is there, and what is read for it |

- **Nothing is read until somebody looks.** The processor, the memory and the
  disk are read while the item's menu is open, or for a figure that the person
  has beside it. Until then a figure is a dash, never a zero or an old one.
- **An open menu changes in place** as long as it has the same lines, so nothing
  moves under the pointer.
- **A line leads somewhere or only says something.** The Swift app's lines for
  Activity, Disk, the usage, the clipboard and the settings come with
  those pages (`Does`). The agents' limits (`Known::limits`) are the gauge's own.
- What stands beside it, when it is there and when the disk is said to be low
  follow the settings as they change.
- The Dock's menu is made anew only when it says something else. GPUI keeps what
  a line does for as long as the app runs, also of a menu that is gone.
- An isolated run has no item. The menu and the picture are tested as the system
  makes them, on the first thread (`tests/menu.rs`), without a menu bar.

### Whose window it is

**A window reads nothing of another's while it is drawn, and what can't be taken
back doesn't trust `update_in`.** GPUI's `update_in`, `subscribe_in`, `observe_in`
and `defer_in` look for the window of a workspace, a document or an editor, and
take the one that was drawn last having read it. With two windows open, one that
asked the other whether something in it is unsaved, to know if Save All is grey,
was taken for it: closing the other closed this one, and nobody was asked about
what wasn't saved in it.

- What a window shows about all of them is noted in one place, by each window
  itself: `Unsaved` in `files.rs`. A menu may read the other windows as it opens,
  which is no drawing ("Move Tab to Window").
- A task or a listener that needs its window goes by the one it was begun in:
  `here::update`, `here::subscribe` and `here::observe` in `overterm-field`. A
  pane can go to another window, so it keeps its own and `enter_window` renews
  it: an editor's tasks use `EditorPane::in_window`.
- `whoever_read_it_last` in the app's tests closes a window that another one has
  read last.

### From one window to another

A tab, or a group with its tabs, goes to a window of its own or to one that is
there: by the tab's and the group's menu, on a Mac by Window too. `moving` in
`overterm-layout` has which tab goes where, `moving` in `overterm-window` hands
the panes over.

- **Nothing is closed, started or opened anew, and nobody is asked.** The pane
  is the same one in the other window. A shell runs on and hears of the keyboard
  only. A file keeps what isn't saved, its undo, what is selected, where it is
  seen from, its folds, Vim's mode and its language server; a preview its page
  or row.
- **What is made for one window is made again**: `leave_window` lets go of it
  in the old one, `enter_window` ties the pane to the new one. That is what a
  pane hears (focus, activation), textures, and the text view under the editor,
  which can't change its window: the editor gets another and tells it all
  again, so what a new feature marks in the view has its line there. A task that
  works for a pane asks the pane for its window (above), or ends in
  `leave_window`. What is open over a text closes, and the find bar knows what it
  looked for.
- **One that can't go says why** in the menu, and stays: its program asks
  something in this window, or the file is being read, saved or changed by a
  long command at that moment. A window that has the same file already doesn't
  take it, since two texts of one file would write over each other; nor does one
  that asks about being closed, since the answer would end a tab it didn't name.
- It arrives at the end of the strip, in front and with the keyboard; a pinned
  tab after the pinned ones, a group open, a single tab out of its group.
- A window goes with its last tab. Tabs closed in it a moment ago go along, run
  out their time in the other and come back there. All that a window has gets no
  window of its own: that would be the same one.

### What a person sets

`settings.json` in the app's own folder, by the names the Swift app has. What
there is to set, how it is read and what of a change is held back is
`core/crates/settings`'s. **`settings` in the app is the one place that knows the
file**: who needs a setting asks there or hears `Changed` with the names of
those that are others, and each crate goes on taking its options. No crate but
the app depends on it.

- **It is read as the app starts, and whenever the file changes**, also through a
  link to a person's dotfiles. A file that is wrong is looked at again 0.4
  seconds later, since whoever writes it may be in the middle; when it still is,
  what held stays and the corner says what is wrong, with a button that opens
  the file on its line.
- **A security setting is what a person said** (`held` in the schema). It is what
  agents may do, and an agent can write the file: a change from outside isn't
  taken until somebody presses Keep, and Take Back writes the value before into
  the file again. All of the change is shown, on as
  many pages as that takes, and Keep is only on the last. One window asks, the
  one in front. Put aside, it is asked again at the next start or for the next
  change.
- **`Settings::marks` tells "not read" from "nothing marked"**
  (`kubernetes.contexts`, `terraform.roots`, `terraform.productionPattern`,
  `terraform.productionAccounts`). Nothing is production but by them, so a tool
  that may change something goes by `Marks::Read` alone. A mark that nobody
  understands (a pattern that is no regular expression, an account of eleven
  digits) is "not read" too, for the person meant something by it, and the
  window says which. It stays so until the person sets it in the app
  (`Settings::set`) or keeps what somebody else has put there, though the setting
  held nothing by it: the app remembers it beside what is confirmed, over a
  restart.
- **At once, in what is open**: the editor's (`EditorPane::prefer`: the text, its
  folds, the caret and what can be undone stay) and those over Ghostty's
  configuration. Of `appearance.*` and `terminal.*` that is what the pane does;
  the others are among what wasn't applied. A theme is one by its name, not a
  file by its path, whose lines could name a program to start; the corner says so
  to a person whose file has a path.
- **A picture behind the text** (`appearance.backgroundImage` and Ghostty's
  `background-image`; `behind` in the terminal): one for all panes, on the pane's own
  ground and under what a program draws. It is read beside the interface, a side
  over 4,096 pixels made smaller. A picture from the settings is a quarter as strong
  and covers the pane until the person says otherwise, one from Ghostty's files is as
  Ghostty has it. The file is read once: written again it shows at the next start.
  `background-image-position` and `-repeat` aren't there.
- **`appearance.backgroundOpacity` and `backgroundBlur` do nothing yet.** GPUI can make
  a window see-through, but the window's ground, the cards and the terminal lie over
  one another as full colours, and the cards' round corners are the ground's colour
  drawn over them. Letters lose their subpixels in such a window too.
- **How tabs open and close** (`Host::wishes`): `general.confirmClose` with
  `whenRunning` closes unasked what nobody would miss. Whatever runs is asked
  about still, and so are closed tabs that run out their time and would end with
  the window.
- **What a tab has to tell** (`Host::wishes` too, asked as it happens):
  `terminal.bell` marks the tab nobody looks at, sounds in the one in front by
  the system's own sound, or both; a muted tab makes none.
  `notifications.longCommandSeconds` is from when a command's end is news, and
  `appearance.unfocusedPaneDim` how dark the panes without the keyboard are.
- **What moves by itself** (`accessibility.motion`): with `system` the Mac's Reduce
  Motion and Windows' Animation effects are asked (`Platform::reduces_motion`), at
  the start and as a window comes to the front; every Linux desktop keeps it in a
  place of its own, which isn't read. GPUI's animations go by
  `cx.reduce_motion()`, and a moving picture in the preview stands until the
  person starts it. A new animation asks it too. The caret's blinking is a setting
  of its own.
- **A test and an isolated run have a file of their own**, in their own folder.

**The keys** are in `keybindings.json` beside it, as in the Swift app: `{ "key":
"cmd+shift+d", "command": "splits.down" }`, a command with `-` before it to take
the key away, two keys with a space between them. It is read and said the same
way. A command is done in one of three places, and its key goes there:

- What Ghostty does too is among a terminal's keys, over the person's own from
  Ghostty's files (`Keys::over`), and so in the menus.
- The window's commands, its panels' and the editor's look their keys up by name
  (`overterm_field::chosen`), ours being what they have when nobody says
  anything. A chosen key wins over ours and over Ghostty's; a terminal lets go of
  it. In the editor its own keys are heard first, ours too, as in the Swift app.
- A command that nothing here does yet keeps its line and has no effect. What
  only a terminal does (`terminal.clear`) has one key, not two after another.

`cmd` is the Windows key or Super elsewhere: a file from a Mac isn't translated.

Nothing here writes a setting yet but Take Back: there is no page for them.

### What comes back

The windows where they were, with their tabs, groups and splits, their folders,
names and colours, the files, and what was printed in the shells. `session` in
`overterm-layout` is the file's form, the Swift app's `session.json`: what it
has that isn't here yet is passed over, and a pane that is a file is ours.
`session` in `overterm-window` makes one of a window and a window of one.
`session` in the app keeps it, in the app's own folder.

- **It is written as things change**, a second after, and what was printed twice
  a minute, only the panes that printed since. A run that was killed comes back
  as it was a moment ago, and says under each text how old that is. Quitting
  writes everything once more.
- **What was printed is a pane's last 2,000 lines** (`general.scrollbackLines`),
  with their colours and with what looks like a credential masked
  (`scrub_printed`). Not an agent's, which keeps its own; and of a program that
  has the whole screen, what was there before it. Nothing that ran is started
  again: the text is there, and a new shell in the same folder under it.
- **A pane in which Terraform showed what it keeps secret is kept nowhere**
  (`output`, `show`, `console`, `state show`, `state pull`; `Pane::begins`):
  a password alone on a line looks like any word. A copy there is goes within a
  second. Known by the command the shell names, itself or as its title, so not
  in a shell that names none, nor when a script runs Terraform; the Swift app
  sees that among the processes.
- **A file is where it was left**: the caret, what is selected and the first line on
  the screen (`EditorPane::place`, `go_back_to`), by lines and characters, since
  another program may have changed the text. Where a line is gone it is the last
  one. That is written with whatever else changed, else twice a minute, and as the
  app quits; a closed tab that is opened again has it too. A file that has a
  preview as well comes back as its text where that was shown, else as any file
  of its kind is opened.
- **The shells start as they are looked at**, each at its pane's first drawing,
  so twenty tabs are one shell at first.
- **One app has the file.** A second beside it opens a terminal and keeps
  nothing (`session.lock`). One that was quit a moment ago is waited for, half a
  second at most. A file that can't be read is set aside, never
  written over.
- A window closed while others are open is gone, with its tabs. The last one
  keeps them, as quitting does. A group can be left out (Restore on Launch).
- **A window's place is measured from its screen's corner** (`WindowPlace`,
  `on`), and that screen is known by the system's lasting name for it. There
  again, the window is as it was, partly beyond an edge too, as long as it can be
  taken hold of. Where the screen is gone or smaller, all of the window is on
  the one that is there. Full screen and maximized come back, with the size that
  the window has after. A new window opens a step beside the one in front.
  Wayland says of no window where it is and puts it where it likes, and X11
  doesn't say how large one is that fills the screen: there that is the size it
  last had before.
- A tab closed a while ago opens again the same way, with its panes and texts,
  which are only in memory.

Agents go on with their conversations: The agents' bridge. Still to be built, of a pane's
secrets:

- Terraform run by a script, noticed among the processes.
- The other commands whose answer is a secret, by the same rule as Terraform's
  and in one list: `kubectl get secret -o yaml`, `vault kv get`, `op read`,
  `sops -d`, `aws secretsmanager get-secret-value`. What they print is only
  masked now, as in the Swift app: `password: …` is, a value under a name that
  says nothing isn't, nor one alone on its line.

With `general.restoreTabs` off, nothing of the file is opened and no text is
kept; the tabs are still written, as the Swift app does. With
`general.restoreScrollback` off no text is kept, and those there are go within a
second.

### The place at the right

**The right of the window is one place, for one view at a time**: what waits for
the person, the changes, a page. Two there would leave each too narrow, and the
terminal too. Opening one takes the place, and what stood there is there again
when it goes. The rules are `Aside` in `overterm-layout`.

A new view is a `Panel` whose `About` says `Stands::Right`, added to what the
app's `Host::panels` makes. With that it has its button at the strip's end, its
key, its width and its place, and it is told as the sidebar's panels are when it
is on screen and what is in front; one that isn't on screen reads nothing.
Nothing in `overterm-window` changes for it. Besides that there are:

- `Workspace::show_aside`: a feature brings its view, and the keyboard stays
  where it is. The view's key brings the keyboard too, and closes the view when
  it has that already.
- `Workspace::show_aside_from`: a view the sidebar's panel opened for one of its
  rows (the rail's Docker panel's container in its slot, Terraform's plans, a
  Sessions row's conversation, Overgit's pull request in its pane): the panel stays beside
  it, since its row says what the view shows.
- `Workspace::close_aside`: for the view's own ×.

**It lies over nothing.** In a narrower window the view gets narrower first, down
to 340 points, so that a terminal beside it keeps 80 columns in its own letters;
after that the terminal gets narrower, down to 440 points, as a page does. Where
there is no room for both, what was opened last closes the other: a view closes
the page, and beside a terminal the sidebar's panel, whose rail stays — but not
the panel that opened it (`show_aside_from`), beside which the terminal gets
narrower, as by the window's edge; a page or
a panel closes the view. Dragging the window's edge closes nothing: what is there
shares what is left. Each view is as
wide as the person dragged it, a double click on its edge undoes that, and both
the widths and what stood there are kept (`kept` in `app`). The notice in the
corner lies beside it.

### The browser (`overterm-browser-column`)

The browser is a view at the right (`BROWSER`, ⇧⌘B, Browser Beside the
Terminal). Its rules are `overterm-browser`'s; the page is `overterm-webview`'s.

- **Each terminal tab has its own pages**, those of the tab in front show; a
  tab's pages go with the tab. A page's view lives as long as the page, so one
  behind another tab goes on running, as in the Swift app.
- **The page is the system's view laid over the room GPUI keeps for it**: a
  WKWebView in the window's own view on a Mac, placed each frame where its room
  is, hidden when the column or the page isn't on screen. It lies over what
  GPUI draws there: a menu or a tooltip over the page is under it for now.
- **The keyboard**: a press in the page gives it the keyboard, and the column
  takes GPUI's focus within a fifth of a second so that its keys are heard; a
  press anywhere else in the window gives it back. The browser's keys (⌘T, ⌘W,
  ⇧⌘T, ⌘L, ⌘R, ⇧⌘R, ⌘[, ⌘], ⌘.; Ctrl's off a Mac) are the registry's `browser:
  true` commands, or the person's (`keys`), heard only in the column.
- **The address**: what is typed is read by `url_from_typed` (an address, a
  host, `:5173` on this machine, else a search with `browser.searchEngine`). A
  link from elsewhere (`BrowserPanel::open`) goes where `placement` says.
- **Its data**: an isolated run's pages keep nothing (`Store::Memory`); the
  person's app keeps WebKit's own store for the app.
- **Off a Mac** no page is laid in the window yet; the column says so and what
  is typed opens in the person's browser. WebView2 and WebKitGTK are to come.
- **What a site may use** (`permissions`, `site`): the camera, the microphone,
  screen sharing, notifications and the location, each asked on the page's own
  question (the band over it), the answer kept per site and profile in
  `browser-site-permissions.json` (Swift's file), listed in Settings ▸ Browser ▸
  Site Permissions and in the site menu (the globe beside the address). A Don't
  Allow is kept and holds; a page an agent drives is refused whatever was
  decided. Notifications: WebKit gives an app's page none, so a shim in the
  page's world (`permissions::page_script`, Swift's) defines `Notification`;
  a post reaches the app's notifier (`Told::tell_page`) only while the site is
  allowed and no agent drives the page, checked at every post, and is recorded
  instead in an isolated run or a test. Screen sharing is asked each time — its
  Allow is never kept — and the system's picker asks again; WebKit in an app
  offers pages no `getDisplayMedia` today, so a page is told it isn't supported.
  The location: WebKit of macOS 27 asks (`requestGeolocationPermissionForOrigin`),
  earlier ones refuse without a question; a grant reaches the engine only where
  `Platform::shares_location` says, never in an isolated run or a test.
  Off a Mac there is no page to ask.

- **Agents** (`agents`, given through the bridge as the feature Browser, on
  with `browser.enabled` and `browser.agentControl`, only where a page can be
  laid): `browser_navigate`, `_snapshot`, `_click`, `_type`, `_hover`, `_back`,
  `_reload`, `_scroll`, `_press`, `_select`, `_wait` (its `network_idle` not yet
  checked, and said so), `_tabs`, `_tab_new`, `_tab_select`, `_tab_close`, on the pages of
  the agent's own tab. A tool runs on a bridge thread and asks the interface's
  thread what it needs (`Ask`); the app finds the pane's tab and hands it to
  that window's column (`serve`). The scripts are Swift's, word for word
  (`overterm_browser::agent`), run in a world of the app's that the page can't
  see; the snapshot is said as Swift says it (`describe`, held to Swift's
  answers). A host off `browser.agentHosts` is asked once a run before it is
  opened, read or acted on (`agent_hosts::Gate`); a tool that acts asks as its
  tool (Allow, for the session, always, Deny). A page an agent opens in the tab
  in front brings the browser beside the terminal.

Still to come: the other agents' tools (screenshot with its mask, console,
network, evaluate, dialogs, cookies, storage), the
page's own navigation held to the allowed hosts while an agent's call runs, the
driving band (Take Over, Give Back, Stop), the console,
network and storage drawer and the status line's counts, the new page's
servers, full size (⌥⌘L), the site menu's connection, zoom and site data, private pages, profiles, passwords,
extensions, the inspector's commands, Device Mode, history and downloads.

### The files beside it (`overterm-files`)

The tree is of the checkout that the tab in front is in; outside of one, of the
tab's folder. It is read folder by folder, those that are open, never on the
interface's thread, and what changes comes by the platform's watcher: on macOS
and Windows the one that follows the whole checkout for everybody, on Linux one
of the open folders only. Of a person's own folder only the open folders are
followed everywhere.

The panel reads no repository; it draws what it is given (`Files::set_marks`): of
each file or folder a colour, whether it is faint, and the words for who can't see
it; what is in a faint folder is faint too. Who says them is told the folder shown,
and none while the panel isn't on screen (`Files::ask_marks_of`): the changes
(`overterm-changes`, below) say git's — each changed file modified, added,
untracked or conflicted, each folder above one the worst under it (Swift's
`FileTreeMarks`, held to its answers), what git ignores faint.

What is renamed, moved or copied takes nothing's place: the system is asked to do
it only where there is nothing (`overterm_platform::transfer`), not asked first
whether there is. A copy is a clone where the disk can (APFS), keeps links as
links, says that it goes on after 0.4 s and can be stopped; what was copied until
then stays, and the panel says that it isn't whole. Nothing of it deletes.

A row is dragged as what another program drops (`ExternalPaths`), so a terminal
takes it as it takes the Finder's. On a folder's row, or on the header for the
checkout itself, it moves there; with ⌥ held, elsewhere Ctrl, it is copied. Past
the window's edge GPUI hands it to the system, on a Mac and in Wayland; on X11
and Windows it can't, and the row stays in the window. The system doesn't say
which keys are held then, so what comes back into the tree, or from another
window, is asked about: Move or Copy.

On a Mac, Space shows the selected row in the system's own preview
(`overterm-quick-look`), and the preview's arrows move the selection. The system
has one such panel for an app and asks the responders behind the window with the
keyboard what to show, so there is one responder for all windows, set behind each
that asks. The framework is loaded at the first Space, not with the app. The panel
calls the window back at once, so it is only spoken to between two updates of
GPUI's.

### The changes beside it (`overterm-changes`)

What changed in the checkout of the tab in front is a view at the right (`CHANGES`,
⌥⌘D, `changes.toggle` as the shipped app names it; Ctrl+Shift+X, D elsewhere). Its
parts are Swift's `DiffModel` and its pane.

- **Two lists**: Uncommitted — staged, unstaged and untracked against HEAD (the empty
  tree before the first commit) — and Branch, everything since the branch left its
  base, committed or not, against their merge base: origin/HEAD, else the main
  worktree's branch, else the first of origin/main, origin/master, main, master that
  isn't the branch itself. On the base, or with nothing to compare with, it says why.
- **Read only while it shows**, and every git run is the git runner's
  (`overterm_platform::process::Runner`, 8 wide): awaited, never a thread of an
  executor's blocked. What changes is heard by the platform's watcher — the whole
  checkout on macOS and Windows, shared with whoever follows it, and a worktree's git
  folders outside it; on Linux, where that is a watch for every folder, only git's own
  folders, and the files read every 5 s. A burst is read once 0.4 s after it stops,
  2 s after it began at most.
- **The list is rows of one height** (a file's head, its lines, a word of why there
  are none), so only those in sight are drawn: a file of 10,000 lines rewritten scrolls
  as one of ten. A card holds 20,000 lines at most and 400 letters of a line; its
  patches keep all of them. More than 8 files and the cards start folded.
- **Staged there**: a file (its button, or `s`), Stage All and Unstage All, a hunk, or
  the lines picked in it — a press on a changed line's numbers, ⇧ for a range in the
  same hunk, ⌘C copies them. A hunk's patch goes to `git apply` on its input, never
  through a file. Discard is asked first and done only in the checkout it was asked in;
  what HEAD doesn't have goes to the Trash.
- **The files' marks and the button's counts** come from the same status: while the
  pane shows the checkout the files' panel shows, its reading has
  `--ignored=matching` in it (an ignored folder as itself, never its files), and no
  other status runs; while only the files' panel shows, a status of its own with the
  uncommitted counts, followed as the pane's is. The button says `+12 −4`: what is
  uncommitted, else (while the pane shows) the branch's; with neither on screen,
  nothing is read and it says nothing.
- **The commit**: Commit… opens the message (a checkout's own, kept while the app
  runs); Return commits what is staged, or with nothing staged and no Amend everything;
  Amend starts from the last message.

- **Why each file changed** (`why`, `reasoned`): what the agents' own logs say of the
  edits they made in the checkout (`overterm_usage::edits`: Claude Code's and Codex's, read
  only, in the run's home — an isolated run's and a test's are their own), since the branch
  left its base (else a week back), one read at a time on a thread of the runner's and only
  while the pane shows; after the first, only what the logs added. Under a file's head its
  newest reason, with `+N` and when; a press shows each different one.
- **By Reason**: what isn't staged — one `git diff` of the checkout, index to files —
  as a card a reason (`overterm_git::reasons::groups`: a hunk under the newest edit whose
  lines it touches, an untracked file whole), what no edit covers last; a hunk's label
  opens its file's card. Stage puts one reason in the index as one patch on `git apply`'s
  input (the files untouched); Commit Alone first takes back what was staged (kept in the
  files), stages that reason and opens the message filled from it. Committing stays the
  person's press.
- **Draft**: beside Commit, a message for what Commit would take, from those reasons, in
  the way the last 30 commits are written (`reasons::draft`); one `git log`, no agent, no
  network. A message the person typed is theirs: Draft and Commit Alone fill only an empty
  one, or the one they filled.

Still to come: syntax colours in a diff, Changed Only in the files' panel.

### A review (`overterm-review`)

A review is a page over the tabs (`REVIEW`, ⇧⌘R, `review.branch` as the shipped app
names it; Ctrl+Shift+X, Shift+R elsewhere), one review at a time: the window has no
tab that isn't a terminal or a file, so the Swift app's review tabs are this page,
and asking for another review replaces the one there. What a review is, its patch cut
into files, its rows side by side, its file list and filter are `overterm-git`'s
`review`, held to Swift's answers.

- **Of what**: ⇧⌘R, or the changes pane's Review button, the branch of the tab in
  front since it left its base, with what isn't committed (untracked files too); on
  the base, what isn't committed. `Review::open` takes any other `Source` — a commit
  or several, a range (`base...head`), paths, a pull request (`gh pr diff`, the whole
  patch at once, so nothing of the branch is needed here). A branch's review follows
  the tab in front when the page comes back; another stays until replaced, and is
  read again.
- **Read**: the file list at once (`--name-status` with `--numstat`), a file's diff
  when it is picked and the next one ahead of it, every run the runner's. 20,000
  lines of a file and 400 letters of a line are drawn; the rows are of one height, so
  a long diff scrolls as a short one.
- **Keys**: `j`/`k` the next and previous file shown, `n`/`p` the next and previous
  change (past the last, the next file), `v` viewed or not — marking one moves on to
  the next not viewed —, `/` the filter (words of the path, `is:viewed`,
  `is:unviewed`; Return or Esc give the keyboard back).

- **Lines picked**: a press on a line's number, ⇧ to stretch it; ⌘C copies them, Esc
  lets go. What is typed under them is a note (Add Note, or Return), every file's
  kept in order and handed as one brief to an agent of the checkout through Ask an
  Agent's sheet (`Workspace::ask_agent`; `overterm_github::review::brief`: the
  lines fenced and scrubbed as data, the person's words the instructions).
- **A pull request's threads** (`gh api …/pulls/N/comments --paginate`) are drawn
  under their lines, a row a comment, the whole of it over the row; Address This
  Thread hands one to an agent, their words said to be data. Add Comment keeps a
  comment on the picked lines where GitHub would anchor it (or says why not: one
  hunk); Comment, Approve or Request Changes asks first (who, what, which pull
  request) and posts them all at once as the person, by their gh (`gh api
  …/pulls/N/reviews --method POST --input -`, the body Swift's to the byte), then
  reads the threads again. The tests' gh is a stand-in that records what is posted.

- **Another feature's section** may stand over the files (`Review::with_section`): its own
  view, told what is on screen each time that its files are read, and `None` once it isn't.
  Terraform's is one, put together in the app (`terraform/reviewed.rs`).

- **Laid out** (`layout`): Split or Unified in the head — unified a line a row, both
  numbers beside it, `n`/`p` at each run of changed lines; the file list's edge and the
  line between the sides dragged (180–640 pt; 15–85 %), twice pressed for the usual
  width or half each. What was chosen is kept in the window's looks (`review`:
  `layout`, `listWidth`, `split`) for every review after, as Swift keeps them in its
  defaults.

- **`?`** (or the Keys button in the head) puts the page's keys over it, the sheet every
  page's `?` draws (`overterm_resource_list::Sheet`): Swift's `ReviewKey`, then what the
  picked lines take, and the filter's words; any key puts it away and does nothing else.
  The changes pane has the same sheet of its own keys (`overterm-changes`' `keys`).

- **Agents' `ui_open_review`** (`agents`, behind `agents.openInFront`; Swift's
  `AgentShowMCP`): a review of the calling pane's own checkout — its branch against its
  base (refused on the base), what isn't committed, a range (each ref taken only as a
  ref, then found by git as a commit) or a pull request; six a minute from a pane.
  Swift opens it as an unshown tab when the person looks at the pane's tab and offers it
  everywhere else; this window has no review tabs, so it is always offered — a card over
  the pane (`Kind::Show`), the tab marked where it isn't in sight, a newer offer in the
  older one's place. Its Open brings the pane's tab and the review, only while the pane
  still works in the checkout it was asked in; nothing is read or replaced before.

### What it costs

On an M1 Max in release, by the `measure` tests of `window`, `app` and `files`
(`cargo test --release -p overterm-window -- --ignored --nocapture measure`).
What the graphics card does isn't in it.

| | |
|---|---|
| 50 lines printed in the tab in front, read and drawn, one tab in the window | 4.0 ms, 4.3 ms at most in 99 of 100 |
| The same with 19 tabs behind it | 4.0 ms, 4.4 ms |
| 50 lines printed in a tab behind it | 0.02 ms, and no frame |
| The whole window drawn anew with one tab, with 20 | 0.8 ms, 1.1 ms |
| What a tab holds that printed 2,000 lines | 4.7 MB |
| Quitting with 20 of them; reading their texts at the start | 200 ms; 9 ms |
| A folder of 100,000 files: read, on another thread; then shown | 125 ms; 7 ms |
| A file more in it; a step with the keys | 11 ms; 1.3 ms |

A file more in such a folder takes longer than a frame has at 120 a second.

### Keys

Ghostty's are Ghostty's on each system, and the person's configuration changes
them there. The window's own give way to whatever that puts on the same key. Over
all of it goes what they chose in `keybindings.json` (What a person sets).

**On Linux and Windows every key of the window's own has Ctrl and Shift.** An
ordinary program in a terminal is never sent such a letter, so nothing is taken
from a shell, from Emacs or from Vim. Not used, and why:

- Ctrl and a letter alone: they are the programs' (`^B` is tmux's, `^R` the
  shell's).
- Ctrl and Alt: it is AltGr on Windows, which writes `€`, `₺`, `@` and `\` on
  many keyboards; and Emacs' `C-M-…`.
- Alt and a letter: the shell's and Emacs' Meta.
- The Windows key, or Super: the desktop's.
- Ctrl+Shift+U (a character by its number, IBus) and Ctrl+Shift with a digit
  (another keyboard layout, on Windows).

**A key with a sign on it is on the keyboard in use** (`overterm_field::keyboard`): Ctrl,
Shift and `[` is the key that has `[`, or the one in its place. A Mac and Windows tell GPUI
which one that is. On Linux GPUI only hears the sign that came, `'` for a Turkish Shift+2,
so there the keyboard's table is read, by the name that the system has for it, from the
files the system has it from (libxkbcommon). It is read again when the person turns to
another keyboard. One that isn't in the system's list is taken for American. On a French
one a digit's key gives the digit only with Shift: Ctrl+Shift+2 is that key there.

There are more panels and group commands on a Mac than letters are left. They
have **two leading keys**, and after them the letter that the Mac has with ⌥⌘
and ⌃⌘: Ctrl+Shift+X for a panel or a page, Ctrl+Shift+G for the groups. After
the first of two, a line at the foot of the window says what may follow. Esc
takes it back; any other key goes to the program, the first one before it.

| | Mac | Linux, Windows | |
|---|---|---|---|
| New tab | ⌘T | Ctrl+Shift+T | Ghostty's |
| New Claude tab, Codex tab, opencode tab | ⌥⌘C, ⌥⌘X, ⌥⌘O | Ctrl+Shift+X, then C, X, Shift+O | ours |
| New task | ⇧⌘N | Ctrl+Shift+X, then Shift+N | ours; N is the notes’ |
| Close the pane, or the tab | ⌘W | Ctrl+Shift+W | Ghostty's; it closes the tab there |
| Next, previous tab | ⇧⌘], ⇧⌘[ | Ctrl+Tab, Ctrl+Shift+Tab; Ctrl+Page Down, Ctrl+Page Up | Ghostty's |
| Tab 1 to 8, the last | ⌘1 … ⌘9 | Alt+1 … Alt+9 | Ghostty's |
| Move the tab | — | Ctrl+Shift+Page Up, Page Down | Ghostty's |
| Open the closed tab again | ⇧⌘T | Ctrl+Shift+R | ours |
| Tab Info | ⌃⌘I | Ctrl+Shift+X, T | ours |
| Kubernetes, Terraform | ⌥⌘J, ⌥⌘E | Ctrl+Shift+X, then J, E | ours |
| Inbox | ⌘I | Ctrl+Shift+X, I | ours |
| Agents, and their tasks | ⇧⌘A | Ctrl+Shift+X, Shift+A | ours |
| Every tab at once | ⇧⌘E | Ctrl+Shift+X, O | ours |
| Back, forward over tabs | ⌃⌘[, ⌃⌘] | Ctrl+Shift+[, Ctrl+Shift+] | ours |
| The next that needs you | ⌥⌘↓ | Ctrl+Shift+Y | ours |
| New group of the marked tabs | ⌃⌘N | Ctrl+Shift+G, N | ours; ⌘ or Ctrl and a click marks one |
| Group switcher | ⌃⌘G | Ctrl+Shift+G, G | ours |
| This group alone; stash it; type in all its tabs | ⌃⌘F, ⌃⌘S, ⌃⌘B | Ctrl+Shift+G, then F, S, B | ours |
| Group 1 to 9, as they lie in the strip | ⌃⌘1 … ⌃⌘9 | Ctrl+Shift+G, then 1 … 9 | ours |
| Split right, down | ⌘D, ⇧⌘D | Ctrl+Shift+O, Ctrl+Shift+E | Ghostty's |
| Next, previous pane | ⌘], ⌘[ | Ctrl+Super+], Ctrl+Super+[ | Ghostty's |
| The pane beside it | ⌥⌘ and an arrow | Ctrl+Alt and an arrow | Ghostty's |
| The pane alone, and back | ⇧⌘↩ | Ctrl+Shift+Enter | Ghostty's |
| A pane's size | ⌃⌘ and an arrow; ⌃⌘= all the same | Ctrl+Shift+Super and an arrow; Ctrl+Shift+G, = | Ghostty's; the last ours |
| New window | ⌘N | Ctrl+Shift+N | Ghostty's |
| The window minimized; the app hidden, the others | ⌘M; ⌘H, ⌥⌘H | — | ours; the system's elsewhere |
| Every unsaved file saved | ⌥⌘S | — | ours |
| Close the window | ⇧⌘W | Alt+F4 | Ghostty's |
| Quit | ⌘Q | Ctrl+Shift+Q | Ghostty's |
| Sidebar shown, hidden | ⌘B | Ctrl+Shift+B | ours |
| The keyboard to the sidebar, and back | ⌃⌥⌘1, ⌃⌥⌘2 | Ctrl+Shift+S, and the same again | ours |
| Next, previous column | F6, ⇧F6 | — | programs have F6 there |
| In a line that is typed in: undo, redo | ⌘Z, ⇧⌘Z | Ctrl+Z, Ctrl+Y | ours; a word is a step |
| Files: open, close or go in and out of a folder | →, ← | the same | ours |
| Files: its path into the terminal | ⌥↩ | Alt+Enter | ours |
| Files: another name | F2 | F2 | ours |
| Files: to the trash | ⌘⌫ | Delete | ours |
| Files: the row's menu | M | M | ours |
| Activity | ⌥⌘A | Ctrl+Shift+X, then A | ours; the page's own keys are under `?` |
| Its switcher: a port or a busy process, to show, open or free | ⌃⌘A | Ctrl+Shift+G, then A | ours |
| Ask an agent about the selection | ⌘L | Ctrl+Shift+D | ours; L selects all matches in a file |
| Kubernetes’ switcher: a context, a namespace, a kind, a row, or a terminal in a context | ⌃⌘J | Ctrl+Shift+G, then J | ours |
| Terraform’s switcher: a root, in any window’s checkout | ⌃⌘E | Ctrl+Shift+G, then E | ours |
| The command palette, and away again | ⌘K | Ctrl+Shift+P | ours; Ghostty's `toggle_command_palette` in a terminal, the same |
| Settings, and away again | ⌘, | Ctrl+, | ours; Ghostty's `open_config` shows it too |

What is still to be built, and where it will be:

| | Mac | Linux, Windows | |
|---|---|---|---|
| Overgit, API client, notes, database | ⌥⌘G, R, N, B | Ctrl+Shift+X, then G, R, N, B | ours |
| Docker | ⌥⌘P | Ctrl+Shift+X, then P | ours |
| Disk, usage, changes | ⌥⌘V, U, D | Ctrl+Shift+X, then V, U, D | ours |
| The commands run in this pane | ⇧⌘H | Ctrl+Shift+H | ours |
| Clear the screen | ⇧⌘K | Ctrl+Shift+K | ours, in a terminal; in a file it deletes the line |

Left free: Ctrl+Shift with Z, but for the editor, which has Redo there. With
Shift the systems tell of the other sign on a key: Ctrl+Shift+[ is `ctrl-{`, and
on Linux it needs a keyboard that has one there.

**In a file the editor is nearer to the keyboard**, and what both have is the
editor's there. Of the window's own keys that is none. Of Ghostty's it is these,
and a test in the app (`THE_EDITORS_ON_A_MAC` and two more) fails for one that isn't named:

| Mac | Linux, Windows | In a file | Elsewhere |
|---|---|---|---|
| ⌘D | — | the next match selected too | split right |
| ⌘], ⌘[ | — | indent, outdent | next, previous pane |
| ⌘↩ | Ctrl+Enter | a line below | full screen |
| ⇧⌘↩ | Ctrl+Shift+Enter | a line above | the pane alone, and back |
| — | Ctrl+Shift+O | Go to Symbol | split right |
| — | Ctrl+Shift+←, → | a word more selected | previous, next tab |
| — | Ctrl+Alt+↑, ↓, on Windows only | a caret above, below | the pane above, below |

A key whose command can't be done now does nothing. It isn't typed into the
terminal, where a program that asked for every key would hear of it.

#### Every command's default, decided (#161)

The tables above are the window's. Every command's default on Linux and
Windows, all 308 of them beside the Mac's, is one table in `core/crates/settings`
(`keybindings/other.rs`, `OTHER_KEYS`; `Command::key_on(System)`,
`Command::place`; `Keybindings::load_on` reads the file over a system's
defaults). The Swift app had none; the owner left the decision to this work,
and this is it. A person changes any of them in `keybindings.json`, as on the
Mac; the defaults themselves change in that table, whose tests say what may not
be done.

- **Kept as decided**: every key of the window's and the editor's above
  (`overterm-window`'s commands, `overterm-editor`'s VS Code keys), Ghostty's own
  for its actions (Ctrl+Shift+T, Ctrl+Shift+O, Ctrl+Tab, Ctrl+Super+], Alt+F4…).
- **Ctrl+Shift+X, then the ⌥⌘ letter**: every panel and page, and Claude's and
  Codex's tabs (C, X). **With Shift** after it: a ⇧⌘ command whose Ctrl+Shift
  key is already Ghostty's or the window's — New Task (N: Ctrl+Shift+N is a new
  window), the agents' overview (A: Select All), Review Branch (R: Reopen Closed
  Tab), the browser (B: the sidebar), Copy Output (C: Copy) — and the two ⌥⌘
  letters the window had given away before: opencode's tab (O, every tab at once)
  and today's note (T, Tab Info). History is Ctrl+Shift+X, Y (⌘Y; the browsers'
  Ctrl+H is Backspace in a terminal). Find in Files is Ctrl+Shift+X, F
  (Ctrl+Shift+F is the terminal's search).
- **Ctrl+Shift+G, then the ⌃⌘ letter**: the groups as before, and now the
  switchers (Docker P, Kubernetes J, Activity A, Terraform E), the browser's
  address (L), Mirror Keys (M), Equalize Panes (=), and with Shift presentation
  (⇧⌃⌘P).
- **Two keys of Ctrl+Shift left free were taken**: L for Rerun (⌘R; R reopens a
  tab) and M for Copy Mode (⇧⌘X; X leads, and M is Windows Terminal's mark mode).
  In the editor both are VS Code's (Select All Matches, Problems), as are O, K
  and Enter: the tests name each key the editor or the browser has over the
  window's, and fail at a new one.
- **Where text is typed**, the system's own (`Place::Text`: Ctrl+Z, Ctrl+Y,
  Ctrl+X, Ctrl+C, Ctrl+V, Ctrl+A, Ctrl+F, Ctrl+S), heard in a field and the
  editor and never taken from a terminal, where Ghostty's Ctrl+Shift+C and V
  copy and paste.
- **The browser, while it has the keyboard**, the browsers' own: Ctrl+T, Ctrl+W,
  Ctrl+Shift+T, Ctrl+L, Ctrl+R, Ctrl+Shift+R, Alt+←/→, Ctrl+P, Ctrl+D, Ctrl+F,
  Ctrl+Shift+I (inspector), Ctrl+Shift+J (console), Ctrl+Shift+C (pick an
  element), Ctrl+U (source).
- **No key** off the Mac, each for a reason beside it in the table: Hide and Hide
  Others, Minimize (the desktop's); the columns' ⌃⌥⌘ digits and F6 (AltGr; the
  programs'); Git's eight ⌃⌥⌘ commands (no counterpart, and both leading keys
  full: ≡, ⌘K and Overgit have them); Save All; a private page (Ctrl+Shift+X
  Shift+N is New Task); the timeline; Stop (Esc would be the page's).
- **Linux apart from Windows**, where a desktop holds VS Code's key: Next and
  Previous Conflict are Ctrl+F8 and Ctrl+Shift+F8 (Alt+F8 resizes the window on
  GNOME and KDE), Next and Previous Change F7 and Shift+F7 (Alt+F5 restores it on
  GNOME), Duplicate Line has none (Ctrl+Shift+Alt+↑↓ moves the window to another
  workspace on GNOME), Format is Ctrl+Shift+I.

What the tests hold (`keybindings/other/tests.rs`): every command has its row,
in order; every key is one the file can write; no two commands share a key where
both are heard (the window, the editor with fields, the browser), and a leading
key is nothing else there; no default is on a key the system or a desktop holds
(`RESERVED_LINUX`, `RESERVED_WINDOWS`, Super, Ctrl+Alt, Ctrl+Shift and a digit),
but Ghostty's own six (`GHOSTTY_KEPT`); every key of the window's has Ctrl and
Shift; none is one Ghostty has for another action (the window gives way to
those), but Close Tab's and the palette's, the same purpose; a Mac key left
without one is named. `overterm-window` and `overterm-editor` still have their
own lists; moving them onto this one is theirs to do.

### The menus: a Mac's bar, and ≡ elsewhere

**Every command is in one table** (`commands` in `overterm-window`): its name,
which is the Swift app's in `keybindings.json`, its words, its key, when it can
be done and how. On Linux and Windows **≡ at the strip's end** has the same
menus as one (`Host::menus`), without the two lines that hide apps. The bar, the menus of a tab, a group and a pane, the rail and
what is said over a button read it, so a key the person changed is changed in
all of them. Those that whatever has the keyboard does, Undo, Copy, Save and
their like, are `edit` in `overterm-field`: the editor, a terminal, a preview
and a line of text each answer them. `menu_bar` in `app` only says what is
where.

A line is grey unless something in the window in front answers its command, and
each answers only what it can do at that moment. A new command is a line of the
table, and one of the bar if it belongs there; it needs an action of its own,
since a Mac asks by the action.

Below, "a file" is a tab with one in front, and "when" is when the line isn't
grey. Keys without a mark are ours, G is Ghostty's or what the person has for
it.

| Menu | Line | Key | When | Linux, Windows, besides ≡ |
|---|---|---|---|---|
| Overterm | About Overterm | | always | — |
| | From Overterm… (What a person has already) | | always | — |
| | Secure Keyboard Entry, with a tick | | always | nothing of the kind there |
| | Hide Overterm; Hide Others | ⌘H; ⌥⌘H | always | the window's button; the system's |
| | Quit When Agents Finish | | always | the strip's chip while it waits |
| | Quit Overterm | ⌘Q G | always | Ctrl+Shift+Q |
| File | New Window; New Tab | ⌘N G; ⌘T G | always, with no window too; in a window | the same keys with Ctrl+Shift, the strip's + and its menu |
| | New Claude Tab; New Codex Tab; New opencode Tab; New pi Tab; New Gemini Tab | ⌥⌘C; ⌥⌘X; ⌥⌘O | in a window | the strip's menu |
| | New Task… | ⇧⌘N | in a window | Ctrl+Shift+X, then Shift+N; the menu of the strip's + |
| | Pin / Unpin Tab; Mute / Unmute Tab; Mark Tab as Unread | | a tab is there; the last: it isn't marked | the tab's menu |
| | Suspend / Resume Tab | | a terminal is in the tab; not on Windows | the tab's menu |
| | Save | ⌘S | the file isn't saved, or a save formats it | Ctrl+S |
| | Save As… | ⇧⌘S | the file is there and can be written | the menu of a right click |
| | Save All | ⌥⌘S | any file in any window isn't | — |
| | Close; Reopen Closed Tab; Close Window | ⌘W G; ⇧⌘T; ⇧⌘W G | a tab is there; one was closed; always | Ctrl+Shift+W; Ctrl+Shift+R; Alt+F4 |
| Edit | Undo; Redo; Cut | ⌘Z; ⇧⌘Z; ⌘X | there is something to undo, to cut; never a terminal's | Ctrl+Z, Ctrl+Y, Ctrl+X |
| | Copy | ⌘C G | something is selected | Ctrl+C; in a terminal Ctrl+Shift+C |
| | Paste; Select All; Find… | ⌘V G; ⌘A G; ⌘F G | the text can be changed; always; there is something to search | Ctrl and the letter; in a terminal with Shift |
| View | Next Failure or Tab That Needs You | ⌥⌘↓ | a command failed in the pane, or a tab does | Ctrl+Shift+Y |
| | Tab Info | ⌃⌘I | a tab is there | Ctrl+Shift+X, then T; the tab's menu |
| | Tab Peek | ⇧⌘E | the strip has two tabs | Ctrl+Shift+X, then O |
| | Toggle Sidebar; Files; Tab List | ⌘B | always | Ctrl+Shift+B; the rail |
| | Inbox | ⌘I | always | Ctrl+Shift+X, then I; the tray at the strip's end |
| | Agents, and their tasks; Compare Agents | ⇧⌘A | always | Ctrl+Shift+X, then Shift+A; the rail |
| | Activity; Activity Switcher; Activity: Listening; Free a Port…; Tell Me When a Port Listens…; Open a Port When It Listens…; Tell Me When a Port Is Free… | ⌥⌘A; ⌃⌘A | always | Ctrl+Shift+X, then A; Ctrl+Shift+G, then A; the rail's foot |
| | Usage | ⌥⌘U | always | Ctrl+Shift+X, then U; the gauge at the strip's end |
| | Sessions; Session | | always | the rail; the button at the strip's end |
| | Kubernetes; Kubernetes Switcher; Terminal in Kubernetes Context…; Export List as CSV… | ⌥⌘J; ⌃⌘J | always | Ctrl+Shift+X, then J; Ctrl+Shift+G, then J; the rail |
| | Terraform; Terraform Switcher; Terminal in Terraform Root…; Plan Terraform Root; Terraform Plan; Copy Terraform Plan Summary; Terraform: Every Checkout’s Roots | ⌥⌘E; ⌃⌘E | always | Ctrl+Shift+X, then E; Ctrl+Shift+G, then E; the rail |
| Groups | Go to Group 1 … 9 | ⌃⌘1 … ⌃⌘9 | there is one at that place | Ctrl+Shift+G, 1 … 9 |
| | Group Selected Tabs; Group Switcher; Focus on This Group; Stash Group; Broadcast Input to Group… | ⌃⌘N; ⌃⌘G; ⌃⌘F; ⌃⌘S; ⌃⌘B | a tab is there; a group; the tab is in one | Ctrl+Shift+G, then N, G, F, S, B |
| Panes | Split Right; Split Down; Split Best Fit | ⌘D G; ⇧⌘D G; | a tab is there | Ctrl+Shift+O; Ctrl+Shift+E; the pane's menu |
| | Next Pane; Previous Pane; Zoom Pane; Equalize Panes | ⌘] G; ⌘[ G; ⇧⌘↩ G; ⌃⌘= G | the tab is split | as Ghostty has them; the pane's menu |
| | Swap with Next Pane; Rotate Split; Move Pane to New Tab | | the tab is split | the pane's menu |
| | Rename Pane… | | a pane is in front | the pane's menu |
| Columns | Focus the Sidebar; Focus the Tab | ⌃⌥⌘1; ⌃⌥⌘2 | always; a tab is there | Ctrl+Shift+S, and again |
| | Next Column; Previous Column | F6; ⇧F6 | the sidebar is open, or a view at the right | the same Ctrl+Shift+S: there are two |
| Folding | Fold; Unfold | ⌥⌘[; ⌥⌘] | a file; a fold begins with the caret's line | Ctrl+K and Ctrl+[, Ctrl+] |
| | Fold All; Unfold All; Fold Level 1 … 3 | | a file; something is folded; a file | Ctrl+K and Ctrl+0, Ctrl+J, Ctrl+1 … 3 |
| Window | Minimize; Zoom | ⌘M; | not in full screen; always | the window's buttons |
| | Show Next Tab; Show Previous Tab | ⇧⌘] G; ⇧⌘[ G | there are two | Ctrl+Tab, Ctrl+Shift+Tab |
| | Back to the Last Tab or Pane; Forward to the Next Tab or Pane | ⌃⌘[; ⌃⌘] | there is one to go to | Ctrl+Shift+[; Ctrl+Shift+] |
| | Move Tab to New Window; Move Group to New Window | | there are other tabs too, and nothing in it holds it | the tab's menu; the group's |
| Help | Overterm on GitHub | | always | — |

Groups, Panes, Columns and Folding are in View; the last isn't in the Swift app's
bar, where only the keys and the palette fold. The Swift app has "Focus the Terminal"
where a file has a column of its own; here it has a tab, and is what is in
front. Minimize and Zoom are the system's own words, and Zoom isn't in the Swift
app's menu.

In ≡ each line has the key that it is on now, for whatever has the keyboard: a
terminal's Copy is Ghostty's, a file's Ctrl+C. The empty space beside it still
moves the window. Three commands are there alone: About, which is a
question of the window's with the version in it, Overterm on GitHub, and Save
All, for which no key is free there (Keys). **≡ itself has no key**: F10 and Alt,
which open menus there, are the programs' in a terminal. That waits for the
command palette.

**A list of everything, the command palette, has its rows from one place**:
`Workspace::ask_rows` (`rows` in `overterm-window`). Its view is
`overterm-palette-view` (`desktop/crates/palette`), over the ranking in
`core/crates/palette`: ⌘K (Ctrl+Shift+P elsewhere — Ghostty's
`toggle_command_palette` there in a terminal, which the window does too) asks
`Host::palette`, and the app hands it its own rows beside the window's — every
setting ⌘K may turn or choose in place (a security setting never), and every
theme, the person's folder read beside the interface —; `toggle` lays it over
the window with `Workspace::lay_over`, and the key again puts it away.

- **The field's tabs** are All and each of `Group::SCOPES` that has a row; ⇥ and
  ⇧⇥ step around them. A tab says how many rows the query finds in it.
- **Return does the row** once the list is gone, so a command is done to what
  had the keyboard; ⌥Return its second verb, where it has one; a row of choices
  (a setting's values) lists them in its place, and Esc goes back. Esc empties
  the field first, then closes.
- **What is typed makes rows too** (`Typed`), asked for at every letter: the vault's notes by
  name or alias, twenty at most, and Create Note “…” where none is called that
  (`desktop/crates/app/src/noted.rs`). The vault is read from the first letter on, not when
  the list opens; what it says comes in then.
  With a note in front its vault's templates are rows as well, each put in at the caret with
  the note's title and now's date in it.
- At most 200 rows are drawn: whoever wants what is further down types a letter
  more.
- **Every setting is a row**: one ⌘K may turn or choose is done in place, ⌥Return
  opens it in Settings; any other — a security setting among them — only opens
  there (`overterm_settings_page::open_at`).
- **What this machine ran is the History scope** (`overterm_palette_view::history`,
  Swift's `CommandHistory`): every command a followed pane ends
  (`overterm_blocks_view::on_finished`, with the folder its shell said last), kept in
  `history.json` in the support folder as Swift keeps it (`history_file`: `JSONEncoder`'s
  list, `lastRun` from 2001, written whole for the user alone two seconds after the last
  change, a file that can't be read set aside); the same command again one entry moved
  to the front; never one typed with a space first, nor one that carries a secret (and one
  an earlier version kept goes). Seeded once from `$HISTFILE`, `.zsh_history` or
  `.bash_history`, never in an isolated run. Ranked as it is typed — the front terminal's
  folder first, then recency, then how often — the newest twelve before anything is
  typed; Return types it into the terminal in front and runs it, ⌥Return only types it.
  Clear Command History… asks, then forgets all of it. A history row marked has
  Forget at the list's foot (`Entry::forget`; a scenario's `palette.forget`, through
  `Workspace::press_over`): out of the history and out of the list, the shell's own
  left alone.
- Not yet: the snippets scope's own store beside the window's rows, and a row made of
  what is typed (an address, a port).

### The settings page

`overterm-settings-page` (`desktop/crates/settings`): Settings as a page over the
tabs (⌘,; Ctrl+, elsewhere; the app menu's Settings…; Ghostty's `open_config`
shows it too), over the app's one `Settings` store through `Hands`: what holds,
whether the person set it, the page's own edit (written in place, never held —
only an outside edit of a security setting is), the two files, the themes folder,
and a follow of changes kept only while the page is on screen.

- **The sections at the left**, the search over them: `SearchIndex` (the Swift
  answers' rules), each section listed with how many it finds and every match
  shown under its section's header. ↑ ↓ walk the sections.
- **A row** is a setting's title, what it does, what it needs (dimmed while that
  is off) and its control: a switch, a choice's values listed in place, a line
  for a number, a text, a colour, a key, a file or a font (Return takes it — a
  value out of range is refused in the schema's words, empty is the default —,
  Esc leaves it), the theme picked in the gallery, and anything larger said and
  opened in `settings.json`. Reset beside what the person set.
- **A colour is picked beside its typed line** (Swift's `ColorPicker`): its well
  opens a picker under the row — a square of saturation and brightness over a
  strip of hues, both dragged, a row of swatches, Done — drawn by the page on
  every system alike (`picker.rs`), the system's own panel being another window
  on each. A setting takes the colour when the drag ends or a swatch is pressed,
  one write; the theme editor's picker opens beside a well's line, its swatches
  the theme's sixteen, and the well, the line and the preview follow the drag.
- **Reset Section…** beside UI | JSON over a section drawn as rows (not Keyboard
  Shortcuts, which has Reset All, nor Themes or About), greyed while nothing
  there is set: asked over the window (`Workspace::confirm`) with every setting
  it takes back named by title and key, then taken out of settings.json in one
  write (`Store::reset`, `Hands::reset`). A security setting is never reset with
  the rest — its default can let agents in again —: it is named as left
  (`overterm_settings::section_reset`, the Swift answers' words).
- **`overterm://settings/<key or section>`** opens the page there (the app's
  `links.rs`): its section, the setting found; a name this version hasn't is
  refused in the corner.
- **Themes' gallery**: every theme drawn as a little window in its own colours,
  the catalogue read beside the interface once the section is shown; filtered by
  name and Popular / Dark / Light / All; a press uses it, writing the dark or the
  light half while the terminal follows macOS; Back to the one before, this
  session only (`ThemeHistory`). **Import…** (any number, the system's chooser)
  writes an iTerm2 `.itermcolors` or a VS Code theme into the person's folder as a
  Ghostty theme file under a free name and uses the last (`overterm_themes::yours`);
  a card's ⋯ offers Duplicate and Edit… for any theme, Edit… and Delete… for one of
  theirs. The editor, in the gallery's place: the name of a copy, the four wells
  and the sixteen, each a colour typed as `#rrggbb` or picked, the preview following; Save
  writes only the colours' lines into the file as it stands (a copy of Ghostty's
  starts from all its file says) and uses it. Delete… asks, then the file goes to
  the Trash (`Hands::trash`; an isolated run's own).
- **Keyboard Shortcuts** lists every command with its key now, on this system
  (`Ctrl+Shift+T` on Linux and Windows). A press on a key records the next press,
  taken before any binding or menu hears it (`intercept_keystrokes`): Esc leaves
  it, ⌫ or ⌦ takes the key away, a key with no ⌘, ⌃ or ⌥ (and no F key) isn't
  taken. A key another command in its scope has is asked about in the row —
  Reassign takes it from them, Keep Both binds it beside, Cancel writes nothing —
  and a chosen key two commands share is said in both rows. Reset per command,
  Reset All; `keybindings.json` is written whole by `Keybindings` over its text as
  the app last read it (`Hands::keys_text`, `Hands::write_keys`), as the Swift app
  writes it. Ghostty's own defaults for a terminal command aren't known to the
  page: such a command shows the key the person gave it, or none.
- **The JSON view** (UI | JSON over each section but About): the section's file —
  `settings.json`, or `keybindings.json` for Keyboard Shortcuts — in the app's
  editor (`EditorPane::with_text`, JSON's colours, line numbers), a parse error
  said as it is typed, Save or ⌘S writing it as typed (`Store::save`: the good
  parts apply, a security setting the person's own only where the text changes
  it), Revert. Untouched, the draft follows the file; edited, a change to the file
  under it is said and Save waits for Reload or Keep Mine (`draft::reconcile`,
  Swift's). The other file or the controls ask Save / Discard / Cancel in the page
  first; the page put away keeps the draft. "Edit in settings.json" opens it at
  the setting.
- **A font** (the terminal's, the editor's) is typed in its line, the installed
  fixed-pitch families listed under it and searched as it is typed — every word
  of the query in the name, those that begin with it first, eight at a time —, a
  press taking one (`fonts.rs`). What is typed is taken as the installed family
  spells itself, in any case, or refused in Swift's words
  (`overterm_settings::fonts`). The families are read once, beside the
  interface, when a font's line is first opened (`overterm_typefaces::families`,
  fontdb's faces: fixed-pitch when every face of the family is).
- **Accessibility's rows that follow the system** (Motion, Interface contrast,
  Status shapes, all `system` untouched) name its setting as this system calls
  it — Swift's labels on a Mac, Windows' Animation effects and contrast themes,
  "As the system" on Linux — and say under the row what it says now and so what
  holds (`overterm_settings::follow`, `Hands::follows`). The system is asked
  through `Platform::reduces_motion`, `increases_contrast` (Increase Contrast; a
  contrast theme on Windows) and `differentiates_without_colour` (macOS alone);
  Linux reads none, and an isolated run none. The chrome follows them
  (`Settings::access`, `overterm_window::Access`, carried to every window in
  `TerminalSettings` as the secure entry is): high contrast floors its labels at
  7:1 and 4.5:1 and draws hairlines and the selection heavier
  (`ChromeTheme::of_with`, Swift's `highContrast`); status shapes turn a status
  dot into a check, a cross or a ring (`overterm_window::status_dot`, the logs'
  Following, Kubernetes' detail and glance, Docker's rows, graph, rail and ⌃⌘P). Motion goes to GPUI's own
  `set_reduce_motion`. The window's node says `high contrast` and `status
  shapes` when they hold.
- **The security settings' history** ends General (Swift's SET-N3): every change
  to a security setting — an outside edit kept or reverted from the question, or
  a change made in the app and where: the page's row, its JSON view, anything
  else — newest first, thirty then Show All, each with its key, what happened,
  when, from → to and what a list or entries added, removed or changed. The
  store makes the events as it applies a change (`Store::set_by`, `keep`,
  `revert`, `save`; `overterm_settings::history`), values summarised, masked and
  cut as Swift's are, and the app appends them to `settings-history.jsonl`
  beside settings.json, written anew for the user alone, the newest 1,000 kept
  — the same lines the Swift app writes. Read from the file only while General
  is on screen, again at each change; a line it can't read is counted and said.
- **A theme file dropped on the gallery** is imported as Import… imports it.
- **Agents' table** (Swift's AGT-N7) under Agents' settings: for each agent the
  line a start types, the person's arguments and permission mode in it, and what
  it gets — Overterm's tools (what a start with the bridge adds over one
  without, or why none), how it says it waits, whether the Inbox reads its
  choices, the command guards switched on (or why its program takes none),
  isolation and its permission mode. Made from the starts themselves
  (`overterm_agents::table`, over `Start::of`), so it can't say what a start
  doesn't do; a pane's tools are said by their variables, `$OVERTERM_MCP_CONFIG`,
  since the table is no pane's. Swift's three guard rows (Terraform, mass kill,
  policy profiles) are one here: the Rust guards are one set of denials.

- **It asks as it opens, before it takes the keyboard**: which commands can be done
  is up to what has that. Until then nobody reads anything for it, and nothing
  is followed after.
- **`Rows` is two things**: `at_hand`, the commands, the tabs and the agents of all
  windows, and `reading`, a task for each feature that reads something, to be
  added as each is done. Dropped with the view, the reading ends.
- **A `Row`** has an `id` that is the same the next time, a `kind`, its `title`,
  a `detail`, and the `key` it is on now, apart from the words. `Row::run` does
  it: for a command the view gives the keyboard back first. The view makes
  its own row of it (`Ranked`): a `Command` or a `Preset` is an `Action` there,
  `Tab` and `Agent` a `Tab`, `Task` and `Checkout` a `Worktree`, a `Port` is
  `Activity`.
- **Who says what**: the commands are the menus' (`Host::commands`), without the
  edits, hiding and quitting, those that can't be done now and a second
  one of the same words; presets of New Task are `Host::rows`; tasks and
  checkouts are the board's `Panel::rows`, ports the Activity page's. A new
  feature answers `Panel::rows`, and nothing else changes.

What GPUI's menus can't do on a Mac, and what comes of it:

- **A line has one wording.** The bar is made once and again when the
  configuration changes, not as it opens, so it says "Pin / Unpin Tab" where the
  tab's own menu says which. No check marks for the same reason.
- No line that another replaces while ⌥ is held (Close, Close All).
- No Services: GPUI gives the system a line where it wants a menu, which it then
  doesn't fill. The Swift app has none either.
- No "Bring All to Front": there is no call for it. The windows themselves are
  listed by the system under Window.
- Nothing is said over a line, and none has a picture.
- A key of two, one after the other, isn't shown.

### To try by hand in the window

The menus are the system's own and no test sees them drawn or pressed: what is
in them, what is grey and what each does is tested through GPUI, the rest on a
Mac by hand.

| Try | What should happen |
|---|---|
| Open each menu of the bar with a terminal in front, then with a file, then with the keyboard in the sidebar's list | The lines of the table above with their keys, grey where the table says so. Undo is grey over a terminal and not over a file that was changed |
| About Overterm | The system's panel with the app's picture, the version and the commit |
| ⌘H, then a click on the Dock's icon; ⌥⌘H; ⌘M, then the Dock's icon; ⌘Q | Hidden and back with the keyboard where it was; the others hidden; into the Dock and out; asked as closing always is |
| ⌘` with two windows; the list at the foot of Window | The other window; each window by the title of its tab in front |
| View, Enter Full Screen, which the system adds; then ⌃⌘F | Full screen and back by the menu. ⌃⌘F is this group alone, as in the Swift app |
| Help, and "pane" typed in its field | The system finds the lines that have the word and points to them |
| Select text in a file, then Edit, Copy, Cut, Undo; the same in the field of a new name for a group, and in a terminal | Each does it to what has the keyboard, and to nothing else |
| `keybind = cmd+e=start_search` in the Ghostty configuration, saved while the app is open | Find… shows ⌘E |
| ⇧⌘T with no tab closed before, in `vim` | Nothing in vim; the system may beep |
| Every window minimized, then File, New Window | A new window |
| A window moved to a second screen and made larger, another in full screen; quit, start; then again with the second screen unplugged | Both where they were, the full one full; without that screen all of both on the first |
| `vim` with something unsaved and, in a split beside it, a file with something unsaved; Move Tab to New Window; type in both; then Move Tab to Window, back | The same `vim` and the same text, each time in a window in front that has the keyboard. The first window goes when that was its last tab |
| The same with a PDF at some page, a picture and a model, to a window on a screen of another scale | At the same page; sharp on the other screen |
| A server started in a tab, and Tab Info there; the pointer on its rows; Open; the server ended | It is there with its port within a second or two, its folder and command over the row, the page in the browser; gone from the list when it ended |
| Claude Code at work in two tabs of one folder, Tab Info in each, left open while it answers | Each has its own numbers, going up; opened again they are there at once |
| Several tabs, one that prints all the while (`while :; do date; sleep 0.2; done`), one with `vim`; ⇧⌘E; letters, Backspace, arrows, Return; again, and a card pressed | Every tab small and as it is now, the date going on; what isn't found is dimmed where it is; `vim` has its size when it is gone to |
| `vim` with something unsaved; right click on its tab, Suspend Tab; type; Resume; then a build that takes a while, suspended and resumed with ⌃C after it | Vim is as it was and has nothing of what was typed; the build stands still, goes on, and ⌃C ends it, not the shell |
| Windows, Linux: the same three | The same. On Wayland the system places the windows |
| The pointer on a tab, then along the others, down into the card, off the strip; typing while it is there | The card comes under each, never in the way of a press; typing takes it away and arrives |
| Take hold of a tab that isn't in front and drag it down over the panes, slowly; let go at an edge; again, and Esc | The five places are drawn over the pane under the pointer, and the tab follows it. It becomes a pane there; with Esc nothing changes, and the program hears of no Esc |
| `sleep 5; printf '\a'` in two tabs of two windows, then another app in front; the tray in the menu bar; its menu, left open for ten seconds; a line of it; the app's picture in the Dock, held; a line there | The tray with a 2, light on a dark bar and dark on a light one; CPU, memory and the disk within a second, changing while it is open; each line goes to its tab, also in the other window and with the app hidden; the tray is gone with the last of them |
| `settings.json` open in an editor of another app: `"editor.tabSize": 8`, saved, with a file open here; then half of a line, saved; then `"terraform.productionPattern": "prod"`, saved | The open file has the other width at once, its caret where it was; the corner says the line that is wrong, and Open goes there; it asks about the pattern and waits, and after Take Back the line is gone from the file |
| Open With… on a `.rs` and on a picture, in the files' panel and in the editor; Other… on a Mac; then "Open in" that one; the program removed, and once more; on GNOME, KDE and Windows | The editors first and the system's own marked; the file opens there and Overterm stays; removed, it asks again; quitting Overterm leaves the program |
| A row of the files' panel dragged onto a terminal, a folder, the header, with ⌥ or Ctrl; into the Finder, Nautilus and Dolphin (Wayland), and back; a large folder copied and stopped; a file clicked twice | Its path typed; moved, or copied with the pointer's plus; another program has a copy of it; back in the tree it asks; Stop leaves what was copied and says so; the second click opens it in the other program |
| Space on a file, a folder and a picture of the files' panel, on a Mac: the arrows and `j` `k` in the preview, Space and Esc; with two windows; from the row's menu; a click in the terminal while it is up | The system's preview over the window, the selection moving under it; put away, the list has the keyboard; the second window's file takes the place of the first's |
| Run… on a file in a folder of a workspace, in the files' panel and in the editor; a letter; Return on one, and Return again in the terminal; on Windows too | The nearest `package.json` first, with the program that its lock file means; the letter goes to the next that begins so; the line stands at a prompt in that folder and runs with the second Return |
| Run… with a terminal beside the file, at its prompt in the file's folder; again with a letter typed there; again with an agent in it, and with one that was begun by `exec`; on Windows in PowerShell, cmd and Git's bash | Into that terminal the first time; into a new tab the other times, and the terminal beside it is as it was |
| Claude Code in two tabs, each asked to run something that needs a yes; ⌘I; read, Return; ⌫ on the other; then one whose command is longer than twelve lines; and one answered in its tab with the Inbox open | Each answer arrives once, and the agent does what was chosen; the long one takes no Return before all of it was read; the card of the one answered elsewhere goes within two seconds; the keyboard is the tab's after the last |
| Claude Code in two tabs of one folder, each asked something else, and Codex in a third; quit, start, look at each; then `/clear` in one, ask it something, and quit half a minute later | Each has its own conversation again, Codex its folder's last; nothing starts before its tab is looked at; after `/clear` the new one comes back |
| Claude Code at something long in one tab; ⌘Q, Quit When Agents Finish; the chip, its menu; the same with a file changed after that; with Claude asking for a yes | The app ends five seconds after the turn; the chip counts down; the changed file is asked about at the end; the question holds it, in orange |
| Claude Code at something long, and `pmset -g assertions` in another tab; again when it asks for a yes, when it is done, and with `"agents.keepAwake": false` | A line of Overterm's while it works, by any other time none |
| Lines of a failed build selected with the mouse; the strip; Ask an Agent; one that runs in another tab, Stay Here, Return; again with a new one | The strip over the lines and never in the way of the drag; the text arrives as one message, with the command; the corner says so; the new one gets it once it is ready |
| A plan that fails; Ask Why, with an agent in that checkout, with one elsewhere, with none; Copy; a new Codex | The sheet has the question and all that is sent; the one of that checkout is chosen, else a new one, which starts in the checkout; what is pasted from Copy is what the sheet showed |
| Claude Code at something long; text selected elsewhere, ⌘L, that one, Return; the corner's Show the Queue | The sheet says that it gets it after its turn; the pane's bar says "1 queued"; it goes when the turn is over, and nothing is typed into the turn |
| A pod that restarts, `a`; the same from its row's menu; a pod that is well; `a` on an app in the GitOps section | It opens, and the sheet says what is wrong with it and its last events, with no value of its environment; of one that is well the page says that nothing is wrong |
| A new tab for an agent that isn't installed | The window asks first; Open the Tab Anyway opens it, and the shell says that it knows no such program |
| VoiceOver on, and a notice comes in the corner | It is read, and the keyboard stays where it was. GPUI has no word for a region that speaks by itself: if it isn't read, that is why |


## The notes

`core/crates/notes` (`overterm-notes`) is a vault with no interface.
`cargo doc -p overterm-notes --open` has all of it; its front page says which
module does what. Obsidian's documentation decides what a text means, and the
Swift app where that is silent.

- **The vault is a folder that others write too.** `Vault` compares a file with
  what was read and replaces it in one step; when it says something else by
  now, nothing is written and `Problem::Changed` says so. On a Mac the system's
  file coordinator is asked first, as iCloud and Obsidian expect (`access.rs`),
  but not to go over the whole vault: it takes a millisecond a note. A note
  that is only in the cloud is named, never fetched by a search. `.obsidian/`
  is read and never written.
- **A file is named by its path in the vault**, with `/` on every system. Names
  are compared in one case and one Unicode form (`names::key`), since macOS may
  give `é` as two characters and a link is typed with one. The spelling on the
  disk stays.
- **Places are bytes, between two characters; lines count from 0.** A text is
  changed by `Change`s of `overterm-text`, so an editor applies what `writing`,
  `completion` or a rename gives it as any other edit, and undoes it.
- **The disk is read elsewhere, the index is asked here.** `Update::all` and
  `Update::of` run on another thread, `Index::take` takes what they read, one
  changed note in less than a millisecond. The same split holds for a search,
  a rename and the graph's layout: a value is made from the index, then run.
- **Obsidian's rules are data**, in `tests/data`: a text and what it means.
  Random texts are held to one rule: nothing panics, and every place is in the
  text.
- **What Overterm wrote into closed notes can be put back** for a week
  (`undo`), from its own folder, while the notes still say it.
- **`Scope` says which notes agents may reach**, by the path as written and as
  the disk has it, and `is_withheld` which notes keep themselves out.

- **`live` says how a line is drawn in Live Preview**: which bytes of it are markup and
  what stands in their place, its styles, and where its links go. A code block and the
  properties are left as they are. A comment may be over several lines, by the reading
  view's rule: one that begins its line has all up to its closing sign, one within words
  what goes on with them.

The panel, the reading view and the agents' tools are the desktop's, below.

On an M1 Max in release, with 10,000 made-up notes of 1.5 KB and 70,000 links:

| | |
|---|---|
| First index: read, then taken in | 140 ms, 235 ms; 40 MB |
| One changed note: read, then taken in | 0.1 ms, 0.4 ms |
| Every note searched for two words | 110 ms |
| A note by its name; what `[[` offers | 2 ms; 3 ms |
| A notes table; a base | 3 ms; 5 ms |
| The graph: made, then laid out | 32 ms, 780 ms |
| A rename that writes 2,000 notes | 9 s, of the disk having each for certain |

`cargo run --release -p overterm-notes --example measure_notes` says them again, in a
temporary folder. No test and no measurement opens a person's vault.

### The notes in the window (`overterm-notes-view`)

`desktop/crates/notes` is the panel, the reading view and the agents' tools.
`Notes` is the app's: the settings, the vault they name (`Book`), and the
`docs/` of a checkout for whoever opens that as a second one.

- **No vault is looked for.** With `notes.vaultPath` empty the panel says that
  none is chosen and offers to choose one: any folder or, on a Mac, “Overterm
  Notes” in iCloud Drive, where the Swift app has it by itself. That one is
  looked at, and made, only when the person presses for it. The folders Obsidian
  knows are read when the person opens that menu, and never in an isolated run.
- **A vault is read while a panel shows it**, off the interface's thread, and
  followed by a watcher then. A hidden panel reads nothing.
- **What is done to a note is the core's**: a name asked for in a sheet, a
  rename or a move with the links it would break, a move to the trash asked about with
  the notes that link there, a task ticked. Before a closed note is written its
  text is kept in Overterm's own folder (`notes.keepChanges`), and Undo
  Overterm's Last Note Change puts it back.
- **A note open with unsaved changes is edited in its editor** when something it
  links to is renamed or moved: one step to undo, and still unsaved. Its links
  are looked for in that text as it is then, not where the index had them, and
  in every unsaved note of the vault. Such an edit isn't in what Undo Overterm's
  Last Note Change puts back. What moves is refused itself while it has unsaved
  changes, or a note in it: a tab that follows a file reads it anew. Where a
  note couldn't be written, the panel names those that were changed and those
  that weren't, with why.
- **The filter walks the list**: its arrows go over the lines while it is typed
  in, and Return opens the line stood on, else the first that isn't a folder. On
  a Mac Space has the system's preview of a line, as in the Files panel
  (`quick_look.rs`).
- **What notes say is the window's search's** (⌥⌘F, `overterm-search-view`): with a vault it
  has a Notes scope, for names and for lines, and a few of both stand among All. The app
  gives it the way in (`inside.rs`, `InNotes`), so the search knows no vault; a query that
  is typed over stops the reading for the one before. Notes that only the cloud has aren't
  read, and are counted. Where no note is named what is in the filter, a button opens the
  search with it, in the vault the panel shows.
- **Code and notes name each other**: Copy Link for Notes copies `` `src/a.rs:10-20` ``, the
  file from its checkout and the lines that are selected, and Notes Mentioning This File opens
  the search with that path. Neither is there in a note, nor while notes are off.
- **A note opens in the editor like any file.** One of an open vault has a
  reading view beside its text, with the key and the strip a preview has
  (`document.rs` in the app). A task ticked there is an edit of the editor's
  text, to be saved and undone there.
- **What comes from elsewhere goes into the person's own vault** (`keeping.rs`),
  whatever the panel shows, and also while it isn't on screen: a quick line under
  its time and checkout in today's note, or in the note of the branch that the tab
  in front is on. A note that is open is edited in its editor (`ChangesOpen`, the
  app's), and any other written with its text kept, like a tick; it isn't opened
  for that. Note for This Branch makes it, by `notes.branchTemplate`, and opens
  it. A terminal's last output, or what is selected in it, goes to the end of
  today's note under its command and folder, every token of a known shape masked,
  for a vault may be synced. Nothing goes there from a pane in which Terraform printed
  what it keeps secret (`Pane::has_secrets`): no rule tells that from other words. The strip over a selection asks the panels
  (`Panel::takes_text`), and names no command where an agent is what runs. Which
  branch it is, git is asked at the press (`checkout.rs`), as for the
  agents' tool, so both name the same note.
- **A branch says that it has a note**, with the tasks open in it: at the strip's end for the
  tab in front (`appearance.stripBranchNote`), on a worktree's row in Overgit, and over the
  branch's pull request, where the tasks themselves stand. The window asks its panels for it
  (`Panel::branch_note`), so none of these knows a vault. For that the vault's `Branches`
  folder alone is read and followed (`Notes::branches`), as long as a tab in a checkout is in
  front, whatever panel is shown.
- **New Task offers what the branch's note says** (`Notes::brief`): what is under its heading
  “Brief”, or all of it without its title, once a branch is typed that has a note. It is put
  into the text only as the person presses for it, to be edited before it is sent.
- **Save Session to Note** (`overterm_notes::session`, the view's `session`, the app's
  `sessions`): a tab's menu, its agent's card and ⌘K write what was asked, the branch's commits
  and changed files, and the agent's own log's cost to a new note under `Sessions`, with a line
  in the branch's note. Nothing a terminal printed is in it, and tokens are masked. What git or
  the log doesn't say is said to be unknown, never nothing.
- **A pull request's review note** (`reviewed`): made from what the person's own `gh` says of
  the one that the window's pane shows, else of the branch's, and never written again once it
  is there. **Post Review Note as a Comment…** is asked every time with all that is sent. It is
  sent by the link in the note, once the checkout's repository has that number at that link; what
  is typed while the question stands isn't sent, and tokens are masked before it is shown.
- **An agent is asked about the note in front** (`about.rs`) as about anything else, by
  `Workspace::ask_agent`: its text as it is open, or what is selected of it, under the
  vault's path of it. The sheet shows all that would go before it does, what looks like a
  secret masked and not to be put back, and of a long note the start. The person presses
  for this one note, so the folders open to agents have no say in it; nothing else goes.
- **A note's history is a review of it**: what its last five commits changed, on the
  review page (`NotesPanel::on_review`), where the vault is in a git repository. Git is
  asked at the press and only read.
- **The reading view is a page of the app's own** (`Reader`): `Resources/notes`,
  as the Swift app shows it, in the system's web view. The page loads one scheme,
  `overterm-note:`, which `serve.rs` answers with the app's files, held in the
  program, and the vault's, no path or link leading out of it. It goes nowhere:
  a link is a message to the app. A note's HTML reaches the page through
  DOMPurify alone. What the page is handed is made in `render.rs`: the text, what
  each link means, the notes embedded in it, its queries' and bases' tables. A
  tick there is an edit of the text behind the page: Undo and Redo pressed over the page
  are the text's, and it is saved as any.
- **A base opens as what it lists** (`base.html`, in the same `Reader`), run over
  the vault from its text as the editor has it, and anew when a note changes; its
  text is a press away. Nothing here writes one. A row opens its note.
- **A canvas opens as its cards** (`canvas.html`, in the same `Reader`), on a plane that
  is dragged, scrolled and pinched; its text, which is JSON, is a press away. Each card's
  Markdown is a note's own payload (`Drawing::canvas`), so its links and embeds mean what
  they mean in a note. A card of a note, a picture or a PDF opens that file, a link card
  its address, which is shown and never fetched. It is drawn anew when its text or a note
  on it changes, and stays where one was looking. What isn't JSON Canvas is said to be
  none. As in the Swift app it is only read: no card is moved, nothing here writes one,
  and a rename says which canvases still name the old path. 5,000 cards are drawn, 200 of
  them with what their note says.
- **A drawing opens on Excalidraw's canvas** (`draw.html`, in the same `Reader`,
  `drawn.rs`): one named as the plugin names them, a plain `.excalidraw`, and a note that
  says it is one in its properties. Its page is handed the scene and nothing of the vault,
  and reaches no server. What is drawn comes back as the file's text with another scene and
  other words in it (`Drawing::redrawn`, the core's: every other byte is kept, and what
  wouldn't be read again as what was drawn isn't written). The app's `Document` makes that
  an edit of the editor's text, saved a second after the last line. A change says which text
  it was drawn on: where another program wrote the file meanwhile, both are kept, ours in
  the editor and theirs in the file, and nothing is saved by itself until the person says
  Save. One that can't be read, that a newer Excalidraw wrote, or that has a kind of element
  this one doesn't know, isn't laid, so it is never written; its text is a press away. A link
  in one is followed only when it is pressed, by the rules of a note's. On Windows and
  Linux, where there is no such page yet, a drawing opens as its text and says so.
- **New Drawing** makes one where the plugin's `data.json` says, called and started as the
  plugin would (`Vault::make_drawing`), or in the folder whose menu it is in; that file is
  read and never written. It is offered where a drawing can be laid.
- **Draw This Compose Stack, Terraform Plan and Kubernetes Tree** make a new drawing of
  what those pages show at that moment (`diagrams.rs`; the app's `drawings.rs` makes the
  boxes and arrows). Nothing is asked of Docker, a cluster or terraform for it, and every
  word is masked before Excalidraw's page lays it out. The plan is the one an agent would
  read; of the tree there are kinds, names and our own words for how each is, never what the
  cluster says. Of more than 60 boxes the first 60 are drawn, and it says so.
- **A drawing is a picture for elsewhere**: Copy Drawing as PNG and as SVG, and Export
  Drawing… into a file that the person names. Excalidraw makes it from what is on the
  canvas, light and on its own background; an SVG is copied as its text.
- **A drawing in a note, or on a canvas's card, is its picture**, made by Excalidraw in that
  page from the scene in its file (`drawings` in what the page is handed). It is loaded
  when a note first has one.
- **The graph is a view of its own at the right** (`graph.rs`, `graph_view.rs`), of the
  vault that the panel shows: the note in front and what is up to three links away, or
  the whole vault. The core lays it out off the interface's thread, and anew only when a
  link is another; one that is wanted no more is stopped. What is typed finds a note by
  its name, ↑↓ go through what was found and Return opens it. It reads the vault only
  while it is on screen, as the panel does.
- **A note's text is in Live Preview** where `notes.livePreview` says so, or the person
  turned this one (`notes.livePreview`, the command). The app's `Document` tells the
  editor so, for the notes of an open vault alone. What a link means is asked in one
  place for its text and its reading view (`links.rs`); pressed in the text it opens the
  other note's text, at the heading. The vault is read for that where no panel has it
  read.
- **A block of shell in a note is run where only a shell hears it** (`noted.rs` in the app):
  ▶ in the reading view, or ⌘K's Run Code Block in Terminal with the caret in it. It is asked
  every time, with the whole command and where it goes: at the prompt of a terminal beside the
  note with nothing typed at it (`Workspace::free_terminals`), looked at again after the answer,
  or else in a new terminal in the checkout that the note is about.
- **A note is printed from its reading view**, which is brought first
  (`WebView::print`): in the system's own sheet, or as a PDF where the person says. It
  waits until the page has drawn the note as it is now.
- **Words are found by the page's own search** (`finding.rs`), asked for from a bar
  above it, on the editor's keys for the same: it marks what it finds and goes
  round, and says whether there was anything, not how many.
- **A remote image is fetched by the app**, when it is pressed or
  `notes.remoteImages` says so: an image, 20 MB at most, with nothing of the
  person's sent. The page's own rules let it reach no server.
- **The web view lies over everything GPUI draws**, so it is hidden while a menu,
  the palette or a sheet is over the window (`Workspace::is_covered`), and
  nothing is read for it meanwhile. It is there on a Mac; elsewhere the view says
  so, and the scripts aren't in the program. On a Mac they are 7 MB of it, Excalidraw and
  its fonts 3.8 MB.
- **Agents ask on the bridge** (`agents.rs`): `notes_search`, `notes_read`,
  `notes_base_query`, `notes_branch`, in Swift's words, and `notes_add` where
  `notes.agentWrites` is on. They have an index of their own, brought up to the
  disk at each call. Only the folders in `notes.agentFolders` are theirs (a new
  install names `Branches` alone: The first start there ever was), by the
  path as written and as the disk has it; a note outside them, or one that says
  `agents: false`, is answered as one that isn't there and named in no list. A
  secret is masked. `notes_add` asks every time, and looks at the folder again
  after the yes. A checkout's docs are never theirs. `notes_draw` makes a new Excalidraw
  drawing of an agent's boxes and arrows where `notes.agentDrawings` is on, in the folder of
  the plugin or another, if that is open to agents. Excalidraw's page lays them out in a web
  view that is never shown and is gone after it (`drawer.rs`); what looks like a secret is
  masked before. It asks every time, with the words in it, which the Swift app doesn't: a
  tool that asks nobody would have to be one of the bridge's `UNASKED`. It is offered on a
  Mac only.

`tests/page.rs` runs the real page in a web view that is never shown: it draws a
note, an embed, a diagram, a formula and a picture, runs nothing that the note
brings, says what is pressed, and goes on paper as a PDF. A base's page and a canvas's
are asked the same way, and Excalidraw's is drawn on: what the plugin's file becomes, what
isn't laid, what an agent's skeletons are made into, and how long 5,000 elements take to be there.

A picture that the plugin keeps as a file of the vault, and only names in the drawing, is an empty frame on the canvas, as in the Swift app; its name stays
in the file.

## A cluster's lists

`core/crates/kube-rows` (`overterm-kube-rows`) reads what an API server serves,
its lists and its watches, with no connection and no interface: asks are values,
answers are bytes, and the time is handed in. `cargo doc -p overterm-kube-rows
--open` has all of it; its front page follows a list from the ask to the screen.
The Swift app decides what a list shows, `kubectl` how it says it.

- **Rows are asked for, not objects.** The server makes the cells (`as=Table`),
  a hundredth of the bytes. A Secret's list is never more than its rows, and
  never the plain list a server without Tables would send, for that has the
  values.
- **A row is one block of bytes**: its name, its cells as they came, and of its
  metadata only what is used. Of 10,000 rows 40 are drawn, so a cell's text is
  made when it is asked for. Copying a row counts one reference.
- **A row has a number while its object is in the list** (`Rows`). The order by
  namespace and name is a list of those numbers, and so is every view: a change
  moves a number, never a row. An object that is deleted and made again under
  the same name is another row.
- **There is one way to change.** One row, a namespace's list and a whole list
  asked for again are all sorted changes laid over the order. So a list after a
  lost watch says only what differs, and what is selected stays selected.
- **What changed is written down**, the row's number and its cells, in a
  journal that has an end. A view reads on from where it was, looks again only at
  those rows, and says which came, went and moved, and which cells to draw
  (`Drawn`). One that was away too long makes itself anew. That way any number of
  views follow one list, none is told anything, and one nobody looks at costs
  nothing.
- **Ages are moments.** A row is sorted by when it was made and its age is said
  when it is drawn, so no change is needed for time to go by, and an age never
  goes back.
- **Who asks has no connection** (`wire`). `Follow` keeps one list as its server
  has it, `Cluster` what a cluster serves. Each says what to ask next and until
  when to sleep, and is told what was heard: one loop drives both, and a test
  drives them through hours in no time, against a made-up server that
  loses, refuses and cuts whatever chance says.
- **Asked as often as it takes and no oftener.** A watch that ends goes on from
  its version; a 410 is a list again; a busy server is waited for, longer each
  time, no two alike, and as long as it says itself; a connection nothing is
  heard of is given up. A 403 leaves out its part. A 401, a 404 and a sign-in
  that is needed stop the rest until a person says to try again. While nobody
  looks nothing is asked, and it goes on from there after.
- **A way that opens again is tried at once** where something tells of it, for a
  wait may last half a minute: `retry` is called when a person presses for it,
  when the window comes to the front and when the network is another, and is told
  which (`Occasion`). The last two ask only for what nothing answered. A sign-in
  that is needed, credentials that failed and a program that isn't installed are
  tried again on a press alone (`Problem::retries_on`): each try runs the
  person's program, and may open a browser.
- **Why there is no way is said in our own words** (`problem`). `kubectl proxy`
  answers for itself, in plain text, when a sign-in is needed, credentials
  failed or nothing was reached. A sign-in only a person can put right, so nothing
  more is asked; a way that is missing comes back. What a program printed is
  looked through for what is known, and never shown: it may have a token in it,
  and no masking knows all of those. A terminal says the rest.
- **A list that can't be watched is read every half a minute**, and one that isn't
  worth a watch as often as is said (`Follow::listed_every`): a person may look at
  more kinds than a server likes watches (`slots::share`).
- **A kind is known by its group and plural** (`discovery`), in the version its
  server prefers, or the first that has it: some are in an alpha version only.
  Both ways servers have of saying it read the same. A group whose server is
  down loses only what it serves, and `stands` tells that from a kind that is gone.
- **What a cluster serves is read once**, kept in memory only, good for five
  minutes, and read again when a definition of the cluster's own kinds changes:
  a moment later, once more when the server must have served it, and no oftener
  than every five seconds. Where those can't be watched, every five minutes.
- **The cluster's bytes are not to be trusted.** Rows, columns, labels, a cell
  and an event each have a limit, and a list that was cut says so (`is_cut`).
  Broken events end the watch, what came before them stands.
- **Nothing is production by its name.** Whether something is well is read off
  its cells; that it is production only a person says, and not here.
- **What is left out**: `last-applied-configuration` and all other annotations
  but Argo CD's mark, of which only that it is there is kept; `managedFields`;
  the user and password in a Flux source's URL.
- **A cell ends where a manifest begins** (`manifest`), whatever its kind. What
  failed to be applied is quoted in a condition, a Secret too, and no masking
  knows a value by the name `pin`. A cell may also just say `data: 3 keys` or name
  an object as JSON, so it takes a field with more under it, or two that each begin
  a line. Of a message, which is nothing else, one is enough. An object's name is
  never cut: it is what the object is asked for by.
- **Another crate may keep more of a row** (`Listing::keeping`): it is given each
  object's metadata and says which texts to keep. This crate doesn't know what
  they mean, only that a row in which one changed is another row. A Secret's
  metadata is given to nobody.

Not here: the connection, which has to bound an answer it takes whole and to ask
`problem` about one that isn't the server's; and opening and closing the ways to
clusters, of which only the rules are here (`slots`). Before a cell is spoken,
logged or given to an agent, whoever does so puts it through `overterm-masking`.

On an M1 Max in release, 10,000 pods with 12 columns; the medians of five runs:

| | |
|---|---|
| A list read, 1.7 MB | 5.8 to 6.4 ms, up to 1 of it the look for a manifest; 2.3 MB kept |
| The same with 11 KB of metadata an object, 107 MB | 161 to 167 ms; 3.0 MB kept |
| The order, and a sorted and filtered view | 0.3 MB more |
| One row changed: read, applied, the view right again | 15 µs |
| A hundred rows changed | 0.42 ms |
| The same list again, nothing changed | 3.2 ms |
| All sorted; all filtered | 0.9 ms; 0.9 ms |
| The text of 40 rows | 9 µs |
| What a cluster with 1,000 kinds serves, 0.6 MB | 14 ms; 0.6 MB kept |

`cargo run --release -p overterm-kube-rows --example measure_rows` says them again, in half
a minute. The clusters in the tests are made up, and no test looks for a real one.

## The way to a cluster

`core/crates/kube` (`overterm-kube`) has the connection the crate above has none
of. It reads; one change at a time, after a person's yes, goes the way that is told in
"Changing something in a cluster".

### Contexts

- **A kubeconfig's credentials are overwritten in the bytes they were read
  into**, before anything reads YAML out of them (`kubeconfig/blank.rs`), and the
  bytes are wiped afterwards. `kubectl` signs in, not Overterm, so what is kept has
  no place for a credential: a user is `Auth::Token`, and never which one. Of a
  sign-in program's arguments only the AWS profile is kept, of its environment
  nothing. What overwrites finds keys by itself, so a test holds it to the parser:
  documents in every style, with pieces of YAML dropped into them, and nothing the
  parser takes for a credential may be left.
- **What a file says wrong is told by its line**, never with the line: it may be a
  token.
- **No test and no isolated run reads the person's files**, whatever variable or
  setting names them. There is one way to read a kubeconfig, `Kubeconfigs::of` the
  `Platform`, and a test can't have the person's `Platform`. Any other opens only
  what is in its own home, links followed. `Contexts` come from there alone, and
  whatever reaches a cluster is to begin with one.
- **The files are `kubectl`'s**: `KUBECONFIG`'s, else `~/.kube/config`, and of
  several the first that names something. After them a person's own, from
  `kubernetes.kubeconfigs`. One that can't be read, or is no kubeconfig, is said and
  not handed to `kubectl`, for which a single such file spoils all the others.
- **A file that is being written isn't believed** until it was left alone for a
  second: `kubectl` empties it first, and half a kubeconfig is one too. Until then
  what it said before counts, and `Reading::again` says when to look.
- **Only a person makes a context production.** A name with `prod` in it is a name.
  Without a class of their own a context is `Remote`, or `Local` when it is called
  what kind, minikube and the like call theirs. A setting that forbids (`writable`,
  `shells`) forbids too when it is anything but `true`.

### A context's proxy

- **`kubectl proxy` signs in and we ask it, at a socket** in a folder that is this
  person's alone (`Folder::Runtime`): whoever can open the socket is them to the
  cluster. It is started for a `Context`, reads the files that one is from and no
  other, and is never left to choose which context is meant.
- **What goes through is decided by what it is told** (`told`), not by who asks:
  only `GET`, of every context, never into a pod, a service or a node, and only as
  `localhost`. `kubectl` can be told otherwise by a file of the person's own
  (`~/.kube/kuberc`), so that is off.
- **What is known to fail isn't started**: a sign-in program that isn't there, or
  one that wants a terminal, for a proxy has none.
- **One proxy to a cluster** (`Ways`), however many ask: opened by the first, four at
  most, closed after ten minutes without use. What a person looks at always gets
  one, and one that only a watch uses is closed for it (`kube-rows`' `slots`).
- **A second one to its Prometheus, and to nothing else** (`Ways::get_of`): `GET` of the
  two paths that ask a query, of one Service, by a pattern that holds for the whole
  path. The Service's name is checked as Kubernetes would before it is in a pattern. The
  cluster's own API is refused there, and every Service on the first one. It opens with the
  first chart, counts among the four, never takes the place of the page it is looked at
  with, and closes like the others.
- **What a Prometheus says is no news of the cluster.** Whoever put it there may answer in
  `kubectl`'s words, or with a 401. It is believed only where `kubectl` printed the same
  itself since the request went out. A sign-in that failed there stops both ways, anything
  else only that one.
- **What failed is remembered for all.** After a sign-in that failed nobody asks
  before the person presses Try Again, since each request would run their program
  again; then the old proxy is ended, for its program may wait for a browser yet. A
  cluster that isn't reached is asked by one, every 30 seconds, and at once in
  another network. A connection that broke says nothing of the next.
- **Eight seconds without an answer, where a program signs in, are said** as a
  sign-in that is needed (`Stand::NeedsSignIn`), unless something else was answered
  since. The request goes on: the person may be in the browser. Two contexts never
  open a browser at once, and none is opened for a watch nobody asked for.
- **The tests run the `kubectl` that is installed**, with a kubeconfig of their own
  that names a server of their own, and are passed over where there is none.
- **On Windows it is a unix socket too.** `kubectl` makes one there, and whoever may
  write to its file may connect, and nobody else but an administrator, who can read
  the person's kubeconfig as well. The folder's own rights decide nothing, but the
  file takes them over as it is made. `proxy/tests/rights.rs` holds Windows to that,
  as another user too, where `OVERTERM_TEST_OTHER_USERS` is set on GitHub's machines.
  The list itself, entry by entry, is held to by a test that runs everywhere on Windows.
- **`overterm-net` connects to it there as well.** Neither the standard library nor tokio
  has a unix socket on Windows. It is made with `socket2`, which tokio makes its own with,
  and handed to tokio as one of TCP's: what waits for it asks the system of the socket and
  never of its address. There is no port to fall back to: any program on the computer, and
  any page in a browser, could use that. Windows has had such sockets since 10, 1803.
- **The socket is looked at before the first request** (`is_ours_alone`), on every
  system: if others may open it, for a person or a policy opened the folder, the proxy
  is ended and it is said which folder it was (`Problem::OpenToOthers`).
- **A socket's path has a limit**: 103 bytes on macOS, 107 on Linux and Windows. In a folder
  with a longer one `kubectl` isn't started, and the folder is named (`Problem::PathTooLong`).

### What is asked

- **GETs, and nothing else can be asked**: an `Ask` is a path and what is accepted.
  A refusal of the server's is an answer; `kubectl`'s own 500, in plain words, is a
  `Problem`. A whole answer is 64 MB at the most, and one that is longer isn't asked
  for again by itself. What an answer holds is never in `Debug`.
- **`Kept` drives what asks** (`Cluster`, `Follow`) over a way: what to send, when,
  and when to stop waiting is all theirs, so it is tested without a connection.
  Dropped, its requests end. Whoever is told of news and reads it isn't told again
  for that.
- **A list that is gone (404) makes the cluster read again what it serves**, and a
  server that refuses to stream one list isn't asked to stream the next.
- **No thread waits, and there is no clock** in the crate: the app runs the futures
  and gives the time (`Clock`). A thread of its own only has a `kubectl` that is
  started. In the tests time goes on when it is told to.
- **`overterm-kube-fake`** is the server the tests ask, by HTTP or as values. It can
  be told to refuse, to hold its answers, to say something word for word, to cut
  connections; and it keeps every request.

## One object (`overterm-kube-detail`)

`core/crates/kube-detail` is what the detail shows and what it has to read for that. It has
no connection either: `overterm-kube` asks for it (`Client::detail`).

- **Each tab asks for its own.** Overview, History and YAML follow the object by a watch of
  one name; events and the tree's lists are read while their tab shows; a log is a stream
  that ends with its tab. Put away, nothing is open.
- **A Secret is never asked for**, on any tab: one GET would bring all its values. It is
  `State::Withheld`, and only its events are read.
- **`last-applied` and the managers' fields are cut as the object is read**, not where it is
  drawn, and values that look like secrets are masked in the YAML, the overview and a diff.
  Two sides of a diff are masked together: a password that changed says so, not what it was.
- **The tree is read once, by a few lists at a time**, with a limit each. What couldn't be
  listed is a note under it, never a gap.
- **A log goes on from its last line's second** and drops what it has already. Merged logs
  follow so many containers at once (`kubernetes.logStreams`) and say how many are left out.

## What Argo CD and Flux deploy

`core/crates/kube-gitops` (`overterm-kube-gitops`) reads their objects, from
bytes: an Application, a Kustomization, a HelmRelease, their sources. It makes no
request and runs nothing: what is to be asked for it hands out, and the time it
is handed.

- **What is read is a list of keys**, all of them in `wire`. These objects have
  secrets in odd places: values given to a chart, parameters, patches, Argo CD's
  copies of all that in its `status`. What isn't on the list is passed over
  before it is held. A key that is new fails a test until somebody went through
  it, another holds each to Argo CD's and Flux's own definitions, and a third
  puts a secret under every forbidden name in every object there is.
- **A message may quote what failed**, a Secret too, so it ends where a manifest
  begins, whether in YAML, in JSON or in quotes. An address loses what signs in
  to it as it is read.
- **One state for both tools** (`ladder`): the first rule that holds, from
  failed to ready. The times in the rules are the objects' own, so the same
  objects are judged again as time goes by, with nothing read, and what waits
  for another is seen from those that were read.
- **A mark counts only for the object it names** (`tracking`, `owner`). Copies
  on a ReplicaSet say nothing of who deploys it. A label a chart may have too
  says only "probably".
- **A cluster's text is data.** What ends as an argument for git is a type that
  only a checked text becomes: `git::Commit`, `git::Ref`, `path::Inside`. Paths
  are given as they are written, never as patterns, and after the last option. A
  path is followed part by part and refused where it leaves the checkout, by `..`
  or by a link.

- **What is seen is what there is.** A mark that turns the direction of writing
  shows a name's end as its beginning, and one of no width makes two names look
  the same, so neither is kept of any text (`plain`), and a message loses them
  before anything is looked for in it. Only a mark that has to be Argo CD's own
  is read as it is written: with such a character in it, it is none.
- **Where no Application can be read, the objects say it** (`marked`): a cluster
  that is deployed to from another has none. A row keeps Argo CD's marks, what it
  was told of the object, and when `argocd-controller` last changed it; a text
  that isn't what it should be is not kept, only that it was there.
- **How such an object is, is Argo CD's rule** (`health`, `workload`). Cells say
  most of it and may hide the rest: a Deployment whose new pod never starts has
  every cell well. So a finding says whether it is from a row, and what no cell
  tells (an Argo Rollout, a CronJob) is said to be unread, never well. Since when
  is a time and what told it, never a word in a sentence that nobody writes again.
- **Objects make an app by the mark that is their own** (`apps`, `app`): one name
  under two Argo CDs is two apps, a copied mark makes an object nobody's, and one
  that isn't readable is counted. The label charts have too makes apps only where
  no mark of Argo CD's is, and then they are only probably its. Of a change only
  the apps it touches are made again; the others are the same ones as before.
- **An app is as its worst object, and unknown until one that runs its code was
  read**: a Service is well whatever is behind it. One of which something is
  unknown is listed by the worst that is known, never among those that are well.
- **Missing is said only of what was looked for everywhere** (`beside`). An app
  without an Application here may have one in a namespace that wasn't read, or be
  another Argo CD's, and then that is said.
- **What its row can't say, an object is asked for** (`reads`), one by one and
  never as a list of whole objects: what was changed first, then what may hide a
  problem, what isn't over, and the rest. A change is a new generation. A
  node that is drained makes a thousand rows not ready, and they say so
  themselves; the age in a cell is another one in every list, and nothing
  happened.
- **A cluster is asked for sixty of them in any minute** (`minute`), whoever
  asks: a window closed and opened again gets no more. A place is taken until a
  minute after the answer, so a server that is slow is asked for less. It is the
  one state here that outlives a page, and whoever asks hands it in.
- **That there is none is said only where all was read** (`lists`, `reading`).
  What was refused, cut or never answered is named, and a count is then "at
  least".
- **A row of the page says all it says by itself** (`section`): the objects, those
  of which only a list's cells came yet, and the apps that marks tell of, in one
  order. What its list no longer has is gone, unless the list was cut. An object
  that wasn't read is said to be so, and one of which nobody can tell whether it
  deploys into the scope is kept apart, not left out.
- **What heads a group is seen though a filter hides it** (`groups`): of ten things
  that wait for one source, that source is what to look at. A word a filter doesn't
  know is said (`filter`), and holds of everything.
- **Where Argo CD is, is said only as far as somebody looked** (`above`): that no
  kind of its is served is seen, that it "runs in another cluster" is read from
  that and the marks, and where only the label charts have too is there, neither
  is said.
- **What is under an object its owners say** (`children`, `tree`), never a name that
  begins alike. A pod has its own health and counts for nothing in the app's, as
  in Argo CD; what carries a copy of an object's mark is shown under that object
  and said to be no member.
- **What a page shows is asked for once** (`opened`): the objects of one app, fifty
  at most and four at a time, then what is under them, as rows. Nothing is
  followed, and what couldn't be read is said beside what was. Each object it read
  is given to the section, so the two say the same.
- **What only an Application knows has its row all the same** (`about`), which says
  where that is. Whether Argo CD will undo a change nobody here can tell, so it is
  said that it may.
- **An object is read whole once, and again where its row says something new**
  (`objects`): a cell is another, its `spec` was changed, which no cell says of a
  Kustomization that somebody suspended, or anything at all of one that isn't well.
  One that is well changes every few minutes only because Argo CD looked at it. Where
  more than forty changed at once, for they deploy the same commit, their list is
  read in pages in place of each of them. A tool whose own program isn't ready has
  its states marked as maybe old, and none is another for that (`controllers`).
- **What deploys a checkout is said with why** (`checkout`): the marks on a workload
  that somebody bound to it, the repository and the path that an object names, or
  the same image in the same namespace, which is only "probably". Where marks alone
  tell of Argo CD's apps (`checkout::marked`), that the checkout's manifests name an
  app's objects describes it and no more, for a copy of the repository does so too,
  and a name or an image is a guess that is made only where nothing better was
  found. That nothing was found is said with what was compared and what wasn't.
- **A checkout's manifests are read for four words each** (`manifests`), those a
  mark says too. No link is followed, a template is counted and not guessed at, and
  files that git doesn't have aren't read.
- **An agent is told what the page says** (`facts`, `brief`, `events`), in parts that a
  person may leave out. Every message lost its secrets when it was read, and an
  environment, a container's arguments and a ConfigMap are never read, so there is
  nothing to take out at the end.

Not here: who runs git, whose words are read in English (`LC_ALL=C`), and how any
of it is drawn. The objects in the tests are made up, and git runs there in a folder
of its own with nobody's configuration.

## Charts over time (`overterm-chart`)

`core/crates/chart` is what every chart of a page is made of: a cluster's, what runs on the
computer, a query's result. A `Chart` is what is shown (series over a window of time, in one
unit, what they are held against, the moments that are marked); a `Plot` is where all of it
is at a size, in points on the screen. It knows of no page and draws nothing.

**Who may draw with it**: any page, through one drawing that they share, so that a chart
looks and answers the same everywhere. That drawing belongs with the window's shared parts
and not to a page; it needs no number but those of the `Plot`. The colours are its own: a
series has a place in the legend, which stays its own whatever is hidden, a level has dashes
as well, for a colour alone tells nothing to some, and a marker has a tone.

- **A gap is never nought.** Where nothing was measured there is no line, the pointer finds
  nothing there, and the cell of the CSV is empty. A value that isn't a number is a gap too.
- **A peak is seen.** Where there are more points than pixels each column keeps its lowest
  and its highest.
- **A sum is said only of what is one thing.** Lines that each have a limit of their own
  aren't added up, and no part of a limit is said of them.
- **What ended isn't said as now.** The sentence for who can't see a chart gives the last
  value its time where the window goes on after it.
- **At most fifty moments are marked**, the newest, and how many there were before them is
  known (`earlier`).
- **A name is somebody else's text.** In the CSV one that begins like a formula is made text,
  as in the other lists that can be copied.
- The caller says what a clock on the wall shows (`Zone`); the CSV's times are UTC.

### Drawn (`overterm-chart-view`)

`desktop/crates/chart-view` is that one drawing. A page keeps a `ChartView` for each chart
and gives it the next `Chart` when there is one; an equal one draws nothing. Charts that are
read together share a `Pointer`, so that the same moment is said in each. What a person does
comes back as a `ChartEvent`: a mark that was pressed, a stretch that was dragged over. What
that opens is the page's.

## What a cluster uses

`core/crates/kube-metrics` (`overterm-kube-metrics`) asks metrics-server while somebody
looks and keeps what it said. Like the crates beside it it has no connection and no clock:
`polls` says what to ask and when.

- **metrics-server forgets, so what was seen is kept here** (`ring`): fifteen minutes of
  samples, and of what a page showed six hours by the minute, with the least, the mean and
  the most of each, so that a peak isn't lost in a mean. In memory only. A stretch in which
  nobody looked is a gap, not a line through it and not a nought.
- **A list's rows never push out the pod somebody looks at**: the two are kept apart, and
  where all of it takes more than 6 MB the rows with the shortest story go first.
- **A sample is known by the cluster's time**, so the same one asked for twice is one. How
  often it is asked follows from what metrics-server says of itself: one that looks once a
  minute is asked every thirty seconds. A time that is far ahead isn't believed, for
  everything after it would be old.
- **Nothing is asked for that nobody sees**, and what two windows see is asked for once. Each
  namespace is asked for by itself, so one that refuses is left out and said; what is
  refused is asked for again only when somebody presses.
- **A number is never shown as current that isn't**: after 75 seconds without an answer a
  row has a dash that says for how long and why (`cell`).
- **A sum is of what was sampled.** Where one container of a pod says no limit the pod has
  none, for a part of the sum would look like all of it; the same goes for a node with more
  pods than are read.
- **What an object says of itself is kept as it changes** (`history`): replicas, an
  autoscaler's numbers, a node's requests, a namespace's pods by phase. Of the objects only
  these are read (`objects`), and never a container's environment.

`core/crates/kube-prometheus` (`overterm-kube-prometheus`) asks a cluster's Prometheus,
through the API server and only where a person turned it on. `reads` is all of it together:
what is shown goes in, and what was read comes out.

- **It is asked first what it holds** (`profile`, once an hour): which metrics, scraped how
  often and by whom, how far back. No two are set up alike, so each query is made for the
  one it goes to, and a chart that can't be is said to be missing and why.
- **What is there twice counts once.** Two Prometheuses in a pair, or a kubelet scraped by
  two jobs, say every number twice; a sum over them would be double.
- **Nothing is asked that nobody looks at**, and what two windows show is asked for once.
- **What would cost too much isn't sent** (`cost`). A week over all namespaces of a large
  cluster can take the server down for everybody: it is refused here, with what to pick
  instead. All containers are read over six hours at most, a namespace's up to 2,000 series,
  a query inside a query over 50 pods, and 50 namespaces are asked for by name.
- **The queries are Swift's**, held to it character for character by shared answers
  (docs/rust-answers.md): Swift's are asked of real servers every day. A query is changed in
  both, or named as a difference with its reason.
- **A name is only ever that name**, however it is spelled: nothing in it can end the string
  it is in, or match another.
- **A person's own queries read one workload** (`saved`): each selector has to name what is
  shown, and nested or long ones are refused. An agent can't add one.
- **Four at a time** (`turns`), two of them for agents, and what somebody looks at first. One
  that was given up isn't sent any more.
- **Only the newest points are asked for again** (`kept`): answers stay for five minutes, 12
  MB together, by the stretch they are of.
- **The largest are found first**, once for a stretch, and only those are drawn: a hundred
  lines are no chart.
- **No answer is believed to be short**: 8 MB, 2,000 series and 2,000 points of each are
  read, and what is left out is said.
- **It is asked by a proxy of its own** (A context's proxy), which lets through the two paths
  that `service` makes, and those alone. `Client::prometheus` reads for as long as somebody
  shows something. Nobody goes where an answer sends them.
- **What it says goes through the same masks as a cluster's messages**: errors, notes and the
  values of labels, before anything is kept.
- **A week is read once** (`sizing`), when a person asks what a container should ask for, and
  never again by itself, not even after it failed. Without recording rules the pods are
  listed first, from what is cheap to read, and only those are read, 50 at most.

## A cluster's charts

`core/crates/kube-charts` (`overterm-kube-charts`) makes what is shown out of those numbers:
a `Panel` is a chart, its newest value, and in a word or two what that means. It asks for
nothing and draws nothing.

- **A chart is the same from either place**, metrics-server's samples or Prometheus, and
  says which it was. Whoever draws it needn't know.
- **What wasn't read is never nought.** Where the chart would be stands why. All that nodes
  have together is said only where it is known of each.
- **A cluster goes in wider steps than a page** (30 s, 3 min, 12 min, 1 h), for each point
  adds up all there is.
- **A volume without a size is never full.** EFS says 8 EiB: no share of it is said and no
  forecast.
- **What a container should ask for is advice.** It is each pod's own usage, of those the
  highest, and 15 in 100 more: for CPU of what it stayed under for 95 samples of 100, for
  memory of the most there was. No CPU limit is suggested. It can be copied as a manifest, in
  which a name from Prometheus can't be anything but a name.

An object's own page (`page`) is a pod's, a workload's, an autoscaler's, a node's or a
namespace's:

- **It is made once, of whatever is there** (`Numbers`). With both, what the last quarter of
  an hour used is from the samples, and what only Prometheus has stands beside it: held back
  CPU, network, restarts, GPUs.
- **What costs a lot is a group of its own** (`page::later`): a node's largest pods, its disks,
  a person's saved queries. It is read only while it is on screen, and is known to be there
  before it is read, for one that went away once it was would come back when it isn't seen,
  and be read again.
- **A sum is said only of what is a sum.** A pod of which one container has no limit has
  none, and of shares and durations the smaller lines are counted, not added up.
- **A GPU that somebody holds and nobody uses is said**, for it is paid for.

**What changed is marked** (`marks`): what the object's history says, its events, how its
containers ended. Nothing is read for it but the pods. A pod keeps only the last end of each
container, with its moment; `kube-metrics`' `restarts` holds two readings against each other
and knows of those between them, and Prometheus of older kills, each to a step. A container's
marks are on its own charts and on those that say what the pods use.

**For an agent a chart is words** (`text`): of each line its lowest, its middle, its highest
and its newest, against its request and limit, and the newest marks. A gap is said and is
never nought. It has at most 4 KB and masks nothing: whoever hands it on does, as with all
else that an agent gets.

These numbers are held to Swift's by shared answers. How a tick or a tip is said is not yet.

## The Docker page (`overterm-docker-page`)

`desktop/crates/docker` is the page (⌥⌘P, or Ctrl+Shift+X and P). `Docker` is the app's:
one `DockerModel`, one `UsageMonitor` and one `EventLog`, made at the first page shown — no
network, no thread before — and heard on the interface's thread. `DockerPage` is a window's:
which section it shows and what the person made of each.

- **It reads only while it shows.** Shown, it starts the model's list and its slow poll; on
  Containers it has the use read (four one-shot reads at a time, five seconds each); on
  Images, Volumes or Networks that list. Hidden, all of it goes and its rows stay. A
  container's log is followed only while its Logs tab shows on a page on screen.
- **Containers are grouped** by compose project, then Testcontainers' runs, then the rest;
  ← and → fold a group. Each section keeps its own filter (`overterm_docker::filter`), and
  `:` goes to a section by name.
- **One list of verbs** (`verbs`) for the right-click menu and the keys, one that can't be
  done greyed with why. Start, stop, restart and pause go to the engine at once, as Swift's do
  on an engine that isn't production; removing a container, an image, a volume or a network,
  Kill and a project's Down ask first, saying which engine they reach. Down names the
  project's volumes staying, by its label, largest first with their sizes; Down and Remove
  Volumes… (`down -v`) names them going with their data (`overterm_docker::compose_down`,
  Swift's `ComposeDown`).
- **The page runs no `docker` itself.** Shell in a Tab, a followed log (`t`) and a project's up
  (`u`) and down (`D`) are typed into a new tab for Return (`Types`), so tests record them —
  once the page's own update is over (`type_line`): the new tab tells the panels, the page's
  among them. An isolated run reaches no engine but `OVERTERM_DOCKER_HOST`'s.
- **A container's shell in its detail** (`e`, the Terminal tab; `terminal`): a terminal of the
  window's making in no tab (`Workspace::loose_terminal`, through `Shells`), its line
  `exec docker exec -it …` run once its shell waits. One a container, kept through another
  container, another tab, the page hidden; an ended one says so and goes with its container.
  The tab's × asks first (its shell ends); Move to a Tab hands the live terminal to the strip
  (`Workspace::adopt_terminal`).
- **Inspect** (`y`, `inspect`): the container's JSON read when the tab opens, its env's secrets
  and every address's password taken out (`overterm_docker::inspect::redacted`), folded by its
  structure (Fold: top-level keys, two levels, all; a double-click on an object's first line)
  and searched (↩ the next match; a fold opens around one). Copy takes the masked text.
- **Files** (`f`, `files`): a container's folders a folder at a time, listed through `exec`
  (`overterm_docker::exec`: `list_folder`, a read a read-only engine runs too; an image with no
  shell said plainly). A file is saved to this computer where the person says (`read_entry`,
  its archive); files and folders picked are copied into the folder shown, asked first with the
  engine named (`copy_in`: one tar made in memory, `.DS_Store`, sockets and links above the
  copy left here, over 512 MB refused for `docker cp` in a tab; `put_archive`). Changes is what
  the engine says changed since it started. The fake engine answers `exec`, `archive` (HEAD,
  GET, PUT) and `changes` from files a test gives it.
- **Settings… and Rename…** (`,`, `change`, over a sheet of the page's own, `ask`): a
  container's memory, CPUs and restart policy changed in place, as `docker update` does
  (`overterm_docker::settings`: what the engine would refuse said as it is typed, the same
  `docker update` line under it; only what changed is sent), and its name (`docker rename`; a
  compose service's container asked about first, a name another has said back in the sheet).
- **Save as Image…** (`change`): the container's inspect, typed (`overterm_docker::detail`), and
  its image's env read first, so the sheet says what is left out — its env's secrets, Compose's
  and Testcontainers' labels — and what can't be (a password in its command, `commit::plan`);
  the name checked as it is typed; committed with those blanked, twice where the image store
  isn't containerd's (`Engine::commit_anew`: its helper removed), Images read again after.
- **Vulnerabilities** (`v`, `scout`): an image's tab, a container's `v` its image's on Images.
  Docker Scout runs only on Scan — it sends the image's packages to Docker's service — through
  the person's own `docker` (`registry`: `Docker::cli`, found where the installers put it; an
  isolated run only `OVERTERM_DOCKER_CLI`'s, a test's own through `Docker::use_cli`). The
  app's scans are one book by image ID (`overterm_docker::scans`: one at a time an image, its
  progress line by line, Cancel ending the process and forgetting it; a tag that moved means
  the new image). The report by severity, worst first, filtered by chips, Fixable only and
  words; a row opens on its advisory's words, its menu copies the ID, package and fix. The
  image's row says `2C 1H` once scanned.
- **Check for Updates** (`C`, `updates`, `overterm_docker::image_updates::Updates`): the
  selected images' tags (all if none) asked of their registries through `docker buildx
  imagetools inspect`, four at a time, each tag once, one built or tagged here never, a
  registry that didn't answer asked once, no buildx stopping it all (`ask_all`). Kept for the
  app's run; the local side read again whenever the images change, so a pull anywhere makes an
  update current with no second question. A row says `update` or `differs`; an image's
  Overview says where each tag stands (Registry), digests compared. Pull Update and Pull Again
  are typed into a tab, where the CLI signs in.
- **A project's Up looks at the ports first** (`u`, `compose`): Compose is asked which host
  ports the stack would publish (`Cli::stack_config`, every profile's), each looked for among
  the other stacks' containers and on this computer (`compose_ports::taken`, a bind probe,
  `is_bound`); one taken, or a name another checkout's stack has, asks first. Up on Free Ports
  (`U`) writes an override into Overterm's support folder (`overterm_docker::port_store`,
  `Compose/Ports`: `index.json` and one `<project>-<hash>.yaml` a checkout) and runs the stack
  under its own name on free ports; every later Up, Watch and command that reads the files
  passes it after the checkout's files, a forgotten one's path left out. The repository's
  compose files are never written. Back to the File's Ports… forgets it, asked first; Up as
  Written skips the look. It needs Compose 2.24.4 (`!override`).
- **What only the files say** (`overterm_docker::facts`): which services `compose watch`
  watches and the profiles, asked of Compose when a project's verbs are drawn and kept for the
  page's life; Watch in a Tab (`w`) and Up With Profile “…” come from them.
- **The checkout's stack before it runs**: the tab in front's checkout (`Panel::look_at`), its
  compose files as `docker compose config` reads them, read only while the page shows; listed
  first as “not created yet” with its Up until a project takes its place.
- **A compose project's detail** (↩ on its row, `project`): Logs (its running services' lines
  merged by time, followed only while the tab shows), Services (each service's verbs, what
  Watch watches, what it starts after), Graph (`overterm_docker::graph`, Swift's
  `ComposeGraph`: a column by how far down its `depends_on` chain a service is, an edge each
  dependency, each node its state and its published ports — the files' before it runs —; a
  node pressed opens its service's container) and Events.
- **Builds, Models, Apple Containers** (5–7, `sections`): read by the page itself, only while
  the section shows on a page on screen, every three seconds. Builds is buildx's history
  (`Cli::build_records`); a build's detail reads its inspect and follows its log
  (`build_log`, `BuildProgress`) while it shows; Follow Log in a Tab (`t`). Models is Docker
  Model Runner's own API (`overterm_docker::model_runner`: Docker Desktop's under
  `/exp/vDD4.40` on the engine's socket, an engine's `docker/model-runner` container at its
  port), never `docker model`, which installs a runner the first time it runs; an engine
  with none says what installs one; Run in a Tab, Copy Endpoint. Apple Containers is listed
  only while Apple's `container` is where its installer puts it (`/usr/local/bin`; an
  isolated run only `OVERTERM_APPLE_CONTAINER`'s): Start and Stop (`s`) run it, Kill and
  Remove ask first, Shell (`e`) and logs (`t`) are typed into a tab.
- **Clean Up…** (`c`, the head's Clean Up menu; `clean`): the engine's lists read now and what
  nothing uses listed in the question before anything goes (`overterm_docker::prune::Plan`,
  Swift's `DockerPrunePlan`): stopped containers, unused untagged images, unused networks,
  build cache not in use; Clean Up Everything Unused… adds tagged images and named volumes,
  their data said to go. Then the engine's prunes, containers first. **New Volume…** and **New
  Network…** (`n` on their sections): a name, checked as it is typed (`prune::refusal`), made
  through the engine. **Copy Rows as TSV / CSV** and **Export List as CSV…**: the list as it
  shows, its columns' titles first, every cell inert (`overterm_database::export::list_text`).
- **Its commands** (`About::commands`, in the View menu under Docker, the palette and the keys
  file): Check Images for Updates (`docker.checkUpdates`: every tag, from Images), Clean Up…
  (`docker.cleanUp`), Export Docker List as CSV… (`docker.exportCSV`); each shows the page first.
- **An agent's brief** (`overterm_docker::briefing`, Swift's `DockerAgentBriefing`): Ask Why's
  — the container's inspect (`brief::about`, what it is and how it ended, a line each), its
  last log lines and its compose service, every word scrubbed of its env's secrets — and the
  brief for picked log lines of a container or a project; what is wrong with it is
  `overterm_docker::attention` (Swift's `DockerAttention.Trouble`). **Ask an Agent Why…**
  (`a`, `asking`) reads it once, for a container that is failing, and opens the window's Ask
  an Agent sheet over it (`Workspace::ask_agent`): its question, what is sent shown, nothing
  typed from the page.
- **The Logs tab is the shared log pane** (`overterm-log-pane`, `desktop/crates/logs`):
  Swift's `LogsPane` — the filter as words or a regular expression, picking or marking, the
  level, a merged feed's source, the errors strip and pins, Copy Lines, Save As, Follow Logs
  in a Tab. Its owner hands it the lines (`append`, `merge`, `begin` for another source's)
  and says whether they are followed (`Following`); the pane keeps how they are looked at.

## The API client (`overterm-api-page`)

`desktop/crates/api` is the page (⌥⌘R, or Ctrl+Shift+X and R), over the window as the
Databases page is: Swift's sidebar panel and its requests in the editor in one place, so the
app's editor tabs and the sidebar are left as they are. `Apis` is the app's: the settings
(`api.*`), the environment picked for each collection, the store an environment's secrets go
to (`overterm-api`'s `EnvironmentSecrets`, Swift's keychain items). `ApiPage` is a window's:
the checkout of the tab in front (`checkout_of`, a folder in no checkout read for nothing),
its collections (`Collection::find`, six folders down, then each read whole), the requests
open.

- **It reads only while it shows.** Hidden, no folder is read; the tab in front is followed
  (`Panel::look_at`) and its checkout read when the page shows again. A request saved reads
  the collection again, so the tree says what the file says.
- **The tree** (`tree`, pure) is Bruno's order, the collection's own reading: folders first,
  each list by `seq` then name; ← → fold, ↩ opens a request or folds a folder, `/` filters
  (the folders around what it finds kept, all open), `r` reads again. A folder's and the
  collection's menu open their `folder.bru` and `collection.bru` as Folder and Collection
  Settings.
- **A request is its file** (`request`): an `EditorPane` over the `.bru`, and a form drawn
  from its text. Every edit in the form — the method's menu, the URL, a tab's rows (a tick
  is Bruno's `~`), a body or a script in an editor of its own, the body's and the auth's
  modes — is the file changed through `BruFile`'s blocks (`form`, pure) and handed to the
  editor as one step to undo; what is typed in the text (Text shows it) comes back into the
  form, only what differs set again so a field keeps its caret. The URL typed makes its
  query the enabled params and its `:name` segments the path params, the params edited make
  the URL's query again (Swift's `setURL`, `setQueryParams`; `page-set-url`,
  `page-set-params`). ⌘S saves as the editor saves any file; closing one with an edit not
  saved asks first.
- **The environment** is picked for the session (the page's chip, the request's): never
  written into the collection's files, and a name the collection no longer has is no pick.
- **Send** (the address bar's, ⌘↩; Stop, ⌘.) runs the request as the editor holds it,
  saved or not, through `overterm-api-script`'s `run_request` off the interface's thread:
  the collection's and its folders' files, the environment picked — its `vars:secret` filled
  in from the platform's secret store, never from a file —, `.env` over the program's
  environment, and what the runs before it left (`send::Left`, only what a run changed, as
  Swift's `record`). The app's `api.timeout`, `api.followRedirects` and `api.verifyTLS`, under
  the request's own `settings` block. A collection has one `Client`, its cookies kept
  together; the network is made at the first send.
- **Production is the person's mark** (`marks`; the environment menu's Mark “…” as
  Production): kept in Overterm's folder as Swift keeps it (`api-environments.json`, by the
  collection's name and the environment's), never in the collection and never guessed from a
  name. Where that file can't be read every environment counts as production, and the chip
  says "· Marks Not Read", until the person begins the marks anew in the same menu; the file
  is kept beside the new one, as an unreadable one of added MCP servers or of hosts whose
  certificates aren't checked is. Else the chip says "· Production". A send of a method that may change something (any but
  GET, HEAD, OPTIONS) to it is asked first with the environment's name typed, and a run of a
  folder or a collection always; nothing is sent meanwhile.
- **The response** (`response`): status, time, size and where it went (method, URL, the
  environment), the body in a read-only editor (JSON indented, `overterm-api`'s `format`),
  headers, tests and assertions. Each response is kept for the session, newest first
  (`history::adding`, 20 a request); History shows one again, Compare the difference from it
  to the newest (`history::difference`, the clock's own time on each side). An event
  stream's events come with its end, not yet as they come. A body is shown by what it is
  (`response::body_kind`, pure: the media type, else the bytes' first marks): text in the
  editor, an image as one, a PDF a press from a tab of its own — written into Overterm's
  folder, where the app's preview lays it out —, bytes of no kind said with their size and
  never decoded. Save Body As… writes the bytes as they came, under the name
  `response::suggested_file_name` offers (Content-Disposition's, the URL's, else
  `response.<type>`).
- **A GraphQL request** (New GraphQL Request; `graphql`) has a Schema tab: the schema read by
  introspection from the request's own URL, headers and auth (`introspection`: the plan Send
  would make, POST, the introspection query as its JSON body), kept by that URL for the
  session — read once, again on Refresh, a failure tried again —, shown as GraphQL's own
  language writes types (`graphql::text`, pure, the schema's own `__` types left out). Its
  query goes as GraphQL's JSON (the core's plan). The query completes from that schema
  (`completing`, the editor's source where no server is: `overterm_api::graphql::complete`) —
  a type's fields inside its selection set, a field's arguments inside its parentheses, a
  type's name after `on` or a variable's colon, the document's words at its start; a schema
  not read yet is read, the list waiting for it up to 3 s.
- **A new request** (a tree line's menu: New Request, New GraphQL Request, New gRPC Request,
  New WebSocket Request; `drafts::Draft`) opens at once as a draft in Overterm's folder, Bruno's
  file of its kind, and lands in its folder named when it is saved. In the address, Return is
  Swift's: an HTTP request sent, a WebSocket connected, a gRPC server's methods read again;
  ⌘↩ is the view's anywhere in it (Send, Connect or the message shown, Invoke or Cancel), taken
  before the field takes it as Return (`view::url_box`).
- **As a scenario reads it** (`described`, `described_request`): the tree's lines, the requests
  open (`api.open.<n>`, `.close`), the one shown — its kind, address and tabs, what is
  undefined, a WebSocket's state and transcript (`api.ws.*`), a gRPC call's status and replies
  or its stream (`api.grpc.*`), a GraphQL schema, a text part by its block alone
  (`api.text.<block>`, pressed it takes the keyboard) and what its list offers
  (`api.text.<block>.completions`), the response's text, the environment chip
  and where the last response went, the tab's mode, its rows by name (`api.rows.<block>.<n>`,
  a value may be a credential) and an environment's secrets by name, the secret offer, the
  Settings tab — never a secret. What the last thing done said (`said`) lasts until the next
  edit, the form's too.
- **An environment** (a collection's Open Environment “…”) opens as its table: the Vars tab
  over `vars`, each row with Secret, which moves the value to the platform's secret store
  (under Swift's names), the name into `vars:secret` and out of `vars` — the file never holds
  it (`form::make_secret`, pure) —; Not Secret brings the stored value back into the file. A
  send fills a secret in from the store.
- **A collection's files** (`files`, `manage`): New Request, New Folder and Rename… ask a
  name in a field over the tree's foot (Return does it, Escape doesn't), as Swift names them
  (`fileName`: no slash or colon; a request after its folder's last `seq`; a rename moves the
  file and writes its meta name, a folder's in its folder.bru). A request open follows its
  file; one with an edit not saved isn't renamed under it ("Save it first"). Duplicate makes
  "<name> copy" beside it. ⌫ or Move to Trash… asks, then the platform's Trash (an isolated
  run's folder): never removed for good; what of it is open closes.
- **A collection made or imported**: a checkout without one offers New Collection… (bruno.json
  as Swift writes it, a Local environment) and Import…, which takes an OpenAPI document (JSON
  or YAML), a Postman collection or a `.http` file from the system's dialog
  (`files::read_import`, the core's importers) and writes it as a collection of its own
  (Swift's `writeCollection`) in `bruno/`, or beside it when that is taken. What couldn't
  come across is said under the tree, not in an alert. New Request from cURL on the
  Clipboard makes the command a request in the folder (`curl::parse`).
- **A run** (Run Folder, Run Collection; `run`): the core's `Runner` off the interface's
  thread, each request read from its file — its saved text — and set up as a send is, the
  run's own variables carried from one to the next; a row a request as it goes, Stop, and
  Copy Report (`agent::summary`). The results go into each request's history; the run is
  shown in a request's place, a tab of its own.
- **Under the address** are the names the URL and headers use that nothing defines now
  (`plan::unresolved`), or what the last thing done said: Copy as cURL (`Plan::curl`, or why
  nothing was copied) and Prettify (a JSON body indented, or left as it is with why).
- **What a checkout offers to import** (`discovery`): its OpenAPI documents, Postman
  collections and `.http` files, and with `api.discoverServers` an OpenAPI document a port its
  tabs listen on serves, asked on 127.0.0.1 only. The ports are the app's to say
  (`Apis::set_ports`): Activity's census — a reading of those tabs no older than 5 s, else one
  made then, off the interface's thread (`browsing::checkout_ports`) —, the agents' own
  listeners left out. Nothing is imported until it is picked.
- **The MCP inspector** (`mcp`, `mcp_view`, `mcp_answering`): the servers under the
  collections — the checkout's `.mcp.json` and the agents' configs, read and never written,
  and those added here (`Support/API/MCPServers.json`, their secrets in the store) —, one
  inspected in the request's place over the core's client (`overterm_api_script::mcp`), each
  call on a thread of its own, since it may wait minutes for the person. A tool whose input
  schema is flat is a form over the arguments' JSON text, the JSON a click away
  (`mcp_forms::ArgumentForm`, pure); Call checks the arguments first. From Server lists what the
  server asks of the client: an elicitation's requested schema as a form, checked before Accept
  (`ElicitationForm`), Decline and Cancel; a sampling request read, its reply written by hand —
  no model is called (`SamplingRequest`) —; its log messages and progress; the roots it is
  offered, none until the person adds one (the checkout with one press, a path or a URL typed;
  memory only, the server told the list changed); the logging level where it takes one. A
  server that answers 401 offers Sign In (MCP authorization, `mcp_sign_in`): its metadata, a
  client registered or typed, PKCE, the person's browser to a loopback redirect on 127.0.0.1 —
  an isolated run's fetches the page instead (`Fetcher`), its authorization server the run's
  own —; the tokens only in the platform's secret store, refreshed as they expire, said in the
  header with Sign Out, which forgets them.

## The Databases page (`overterm-database-page`)

`desktop/crates/db` is the page (⌥⌘B, or Ctrl+Shift+X and B), over the window as Docker's
is: Swift's panel and its consoles in one place, so the app's editor tabs and the sidebar are
left as they are. `Databases` is the app's: the store over `connections.json` (Swift's file
and keychain items), the drivers (`overterm-database-drivers`, with a runtime of their own,
made at the first connection opened), and a `Session` a connection. `DatabasePage` is a
window's: the tree, what is open of it, the form.

- **It reads only while it shows.** Hidden, nothing is opened and no catalog read; a session
  open stays open. A schema's tables are read as it opens.
- **The form** (`form`, pure; `sheet`) asks what Swift's asks for each kind. A secret typed
  stays in memory (`secret`: dots, never copied out) until Save hands it to the store, which
  gives it to the platform's secret store (an isolated run's in memory); the file never has
  it. Test Connection opens a driver of its own and closes it.
- **Every change that can't be undone asks first**: Delete (its secrets go with it).
- **A console a connection** (`console`; `c`, a connection's New Console, a table's ↩ with
  its rows' statement — `statements`, pure): an `EditorPane` over its text, kept in
  `Database/Consoles/<name> — <id>.sql` as Swift names it. ⌘↩ runs the selection's
  statements or the one at the caret, ⇧⌘↩ all; one after another, a failure stops the rest. A
  statement that destroys is asked first (`database.confirmDestructive`; production always,
  its name typed; what Kafka or Connect names typed), a read-only connection refuses a write
  in its driver and isn't asked. Stop (⌘.) asks the server to stop it where the driver can,
  and its answer isn't waited for. A connection not open is opened first.
- **Completion** (`completing`) is the editor's source where no language server is
  (`Knows`): for SQL the catalog's tables after FROM, a table's columns after its alias's or
  name's dot (which opens the list), else the statement's columns, the keywords in the case
  typed and the tables (`overterm_database::completion`, Swift's `SQLCompletion`); for
  Prometheus, Loki and Tempo the catalog's names and the language's words on the caret's
  line. A schema it needs and hasn't read is read (`Session::read_tables`, `read_columns`),
  the list waiting for it up to 3 s, and one that failed isn't asked again at every key. It
  offers only on an open connection; Redis, MongoDB, Kibana's requests and Kafka's languages
  none yet.
- **The result** (`grid`) is a `resource-list` list: only the rows in sight are drawn, so
  100,000 scroll as ten do (`database.rowLimit` rows fetched). A header sorts the fetched
  rows here (`export::sorted_indexes`); ⌘C copies the chosen rows (all where none is) as
  tab-separated text, the menu in each of the export's formats.
- **A result's rows edited** (`edit`, `row`): its kind's own way (`TableEditing::editable_result`:
  documents, items, hits, nodes), else the SQL way — one table (`EditableQuery`), its key, its
  columns from the catalog —, or why not, said. ↩ on a row is its values in a sheet; ⌫ marks
  the chosen rows deleted; nothing is sent until Save (⌘S), which shows every statement the
  driver makes (`save_confirmation`; production's name typed), applies them together in the
  driver and reads the rows again. A read-only connection saves nothing and isn't asked.
- **The Server page** (`server`; a console's Server button where the driver has
  `Monitoring` parts): each tab its own read, the one shown read again every 5 s, Slow Queries
  and Sizes when they open; nothing is read while the page or the console isn't on screen.
  It only reads: stopping a session is still to come.
- **A storage connection's files** (`storage`): a finished download is shown in its folder
  by the platform's file manager (Show in Finder, File Explorer, the file manager). A copy
  that is one of Overterm's secrets — a presigned link, rows with a column named like a
  password — is marked concealed, transient and Overterm's own where the system's clipboard
  takes marks (`copying`), so no clipboard history keeps it; an isolated run's copy is its own.
- **The Users page** (`users`; a console's Users button where the driver has
  `UserManagement`): users and roles, a user's grants as it is chosen; New User… and Drop…
  made by the engine's own `UserStatementMaking`, asked first with every statement shown (a
  password masked; Drop with the user's name typed, as Swift's; production's name typed), sent
  once and kept nowhere. A read-only connection changes nothing and isn't asked. Read only
  while it shows.

## The Kubernetes page (`overterm-kubernetes`)

`desktop/crates/kubernetes` is the page (⌥⌘J, or Ctrl+Shift+X and J). `Clusters` is the
app's: the contexts, the settings, the ways to the clusters. `Page` is a window's: which
cluster, kind and namespaces it looks at.

- **It follows what it shows, and only while it shows.** One kind's list, and the
  namespaces' names for as long as something asks for them. A page that goes from the screen
  closes all it has open and keeps its rows; the proxy goes when nobody used it for a while.
- **An object opens beside the list** (`detail`): one plain press or ↩, and a pod at its log.
  Arrow keys only choose. Its tab stays from one object to the next, `[` and `]` go back and
  forward over links, and Escape closes it. The pods that it selects are a list of their own,
  followed on Overview and Logs alone.
- **A feed says only when it was emptied** (`LogFeed::revision`), so what is drawn of a log is
  kept by its lines' numbers. The end is followed by who is at the end; for others the line
  they read stays where it is.
- **Metrics are read for the tab that shows them** (`numbers`, `detail::metrics`), once for a
  cluster however many windows show it: metrics-server's samples, and Prometheus only where
  the context's settings name one or say to look for it. What stands further down is asked
  once it is on the screen, and a quarter of an hour without anybody there pauses all of it.
  A workload's restarts and OOMKills are read of its first 250 pods; with more a note says so.
- **The pods' and the nodes' lists say what each uses** (`used`): CPU and Memory before the
  Age, as metrics-server says it, a node's with the part of what its pods may take. Among the
  wide columns of the pods are the parts of what they request and may have, where the context's
  settings name a Prometheus or say to look for it; they are read a namespace at a time, of at
  most ten. All of it is read only while such a column shows or sorts the list. What isn't known
  is a dash that says why, and is sorted last. *Not as in Swift*: without a Prometheus those
  four columns aren't there, instead of being dashes.
- **A `kubectl` that somebody types is told where it goes**, if that is a context the
  person marked as production: a word in its pane's bar (`kubernetes/src/typed.rs`). What
  it goes to is read of the line by `overterm_kube::typed` — the context it names, the
  kubeconfig it names, else the current context of the person's own files, which is a
  "probably", since a shell may have a `KUBECONFIG` of its own and its environment isn't
  read. The line is the shell's word for it; where the shell says none, and for what a
  script or an agent starts, it is the program's words as the last reading of the computer
  had them, and no reading is made for this. The files are looked at only while such a
  line stands and only where a context is marked, so a `kubectx` elsewhere is followed. A
  mark nobody understands, or settings that can't be read, is said as that. A pane opened
  in a context says its own word, and gets this one beside it only where a line names
  another.
- **What warned in the bound namespace in the last hour** stands under the pods in the
  checkout's panel, eight of them, followed only while the panel shows (`rail/rows`). A press
  opens the page's Overview, which has the rest. *Not as in Swift*: nothing of a checkout that
  isn't bound, for no cluster is asked anything because a sidebar is open.
- **A checkout's forwards are a set** (`forward_sets`, `rail/forwards`): what runs from the
  bound context is kept as the checkout's own in Overterm's folder, in the shipped app's file
  (`Kubernetes/forward-sets.json`), and started together from its panel. One whose near end
  another worktree or program has goes to a free one, which is said. A context that leads
  elsewhere by its name, and production that nobody said yes to on the page yet, are left out
  and noted. Nothing starts by itself. The panel says its name, and renames it. What
  runs of it is offered (`offered`): by a database's port as the form of a connection, which
  nobody has saved yet, else its address as a variable of the environment that the checkout's
  API collection is sent with. The API client's page asks and writes that one line
  (`overterm_api_page::add_variable`), never over a secret's name.
- **A forward is said where it was begun**: a pill in the bar of the terminal that was in
  front, with a menu, and a line in its tab's info (`forwards_said`). It isn't that terminal's:
  closing it ends no forward. ⌘K has each, to be opened and to be stopped. In the list `e`
  changes its port, there or here, and a port on a pod's or a Service's own page is pressed to
  forward to it.
- **What leads out of the cluster** (`leading`, `kube-detail`'s `outside`): `d` forwards to the
  database that a pod runs and fills in the Database page's form, with the user and database
  that its settings name. Its Secret is named and never read: the password is typed there.
  Saved, the connection remembers what keeps the pod (`DatabaseOrigin`, as Swift writes it), and
  each connect of a person's asks where it answers now (`reaching`): the forward that is there,
  else the one that stopped, on its own port, else a new one, on 127.0.0.1 alone; on production
  it is asked first. An agent goes by one that runs, or is told that there is none. `o`
  on an Ingress opens its first host. Run Locally writes a `docker run` line in a new tab, after
  saying what wasn't copied (what looks like a password, what a Secret or a ConfigMap holds,
  mounts), and the person runs it; Scan shows the image on Docker's page, where Scan is pressed.
- **`C` on a namespace compares all of it** with another one, beside it or in another context:
  one page of seven lists a side, workloads, Services and autoscalers kept as a number each,
  ConfigMaps and Secrets by their rows alone (a name, how many keys), so no value is read. Where
  either side is production it is asked first. ↩ sets one of them side by side.
- **A workload's Overview says which version runs where**: its images in each pinned context and
  since when, one GET each, once, by a way nothing else needs. Production is read when it is
  pressed. Pressed again, a context is gone to.
- **The pinned contexts stand beside each other**: a card for each on the Overview, and `P` for
  the list of a kind over all of them. Read one after the other every 30 s, the first 500 of each
  list, only while they show and by ways nothing else needs: none is closed for them and nobody
  is asked to sign in. Nothing is done from there; a row opens in its own context.
- **A filter is kept by a name, and a finding is ignored**: the filter with its list, namespaces
  and context, a finding of the health checks on its object or in its whole namespace. Both are
  in Overterm's folder in the shipped app's files (`filters.json`, `health-ignores.json`), one
  that can't be read is laid aside, and how many findings are ignored is always said.
- **What was read is handed on**: lines of a log that were picked (a click, ⇧ click for all as
  far as there) go to an agent by ⌘L, which asks why with none picked, and what an agent would
  be told of an object goes into today's note from its row's menu, asked first and masked as it
  is for an agent. In the checkout's panel `a`, or a line's menu, asks why of that line: the
  page opens it and reads what an agent is told. A chart's menu hands on what the chart holds
  in words: its lowest, middle, highest and newest, and what is marked on it.
- **An agent that is asked why from the panel hears the checkout too**: how far what is
  checked out got, the commits from the applied one to the one that failed or is newer (20 at
  most, their titles) and the files that this branch changes there (`Question::told`).
- **The YAML that is edited stands beside a terminal too** (`editing/apart.rs`): the page's own
  text, in one place at a time. With the page away its object is followed, and an Apply is
  asked about, as on the page.
- **A Deployment is rolled back from its History** (`Inside::RollBack`): every older revision
  has the button, and `kubectl rollout undo` does it in a tab, asked each time, its name typed
  on production. A paused one is refused before that, and Argo CD is said to undo it where the
  marks say it deploys it.
- **⌘K has the page's places while the page shows**: its contexts, namespaces, kinds and the
  first 2,000 of what is listed, under Kubernetes. Terminals in a context stay with ⌃⌘J.
- **A chart stands by itself beside the terminal**: Expand in its menu puts it at the right of
  the window (`detail/metrics/apart.rs`). Its tab is read on for it with the page away, and no
  list is; once the page is on something else it stays as it was and says of when. Its button
  at the strip's end is there only while it holds one (`Panel::is_offered`).
- **A saved command runs on a row**: one of the Snippets that names `${pod}`, `${container}`,
  `${namespace}`, `${context}`, `${name}` or `${kind}` is in the menu of the rows it fits, filled
  from the row and quoted as the terminal's own shell has it (`overterm-kube-detail`'s
  `snippet`), and runs in a tab pinned to that context. On production its line is asked first,
  each time.
- **A new task's terminal goes to a cluster**: the sheet offers the contexts that aren't marked as
  production, the one that the repository is bound to first and chosen; a preset keeps its own. The
  terminal is pinned before the setup and the agent begin. Where it can't be, they wait for the
  person: a `kubectl` of theirs would go to the current context.
- **What is checked out is followed until it has got there**: beside each that deploys the
  checkout's manifests and hasn't applied its commit, Follow until `<commit>` asks for that
  object alone every ten seconds, for half an hour (`lands`, `follows`). The tab it began in is
  marked once what is applied is the commit or was made from it, or once it was tried and
  failed. The checkout's git says which is in which, and nothing is fetched. It takes one of
  the places that rollouts are followed in (`kubernetes.backgroundWatches`). Not offered where
  the object doesn't name a commit itself: a chart, or an OCI artifact.
- **What a checkout deploys is watched while nobody looks** (`watches`, its rules
  `kube-gitops`' `watching`): the one thing that is read of a cluster with no page or panel on
  screen. Only what a person bound, only while a tab of the checkout is open, and only with
  `kubernetes.notifyOnFailure`: the pods' rows and the Deployments with their conditions, in
  the one namespace, by the binding's labels. A pod that begins to crash, or a rollout that is
  stuck, marks the checkout's tabs as `Source::Cluster`, once; what failed as the watch began
  is no news, and the mark goes when the pod does or the rollout goes on.
  `kubernetes.backgroundWatches` says how many are watched, those used last; a rollout that is
  followed takes one of the places. They ask as `For::Watch`: a page takes their way when it
  needs one, and nobody is signed in by a browser for them. Why one isn't watched is said in
  the checkout's panel. Which checkouts are open, and the kubeconfigs' dates, are looked at
  every five seconds, off the interface's thread but for the windows' own tabs. The tab's own
  menu has Ask Why… for as long as it fails, and its card in the Inbox a button: the page opens
  on the object, in the window where it was pressed, and what is read of it stands in the Ask
  an Agent sheet before it goes (`ask_why`). *Not as in Swift*: a mark is only for a workload
  that the binding names, where it names some.
- **A node's last quarter of an hour is beside its number** in the list of nodes, as a strip of
  sixty cells: of what was sampled while the list showed, so nothing is asked for it, and one in
  which nobody looked is empty. **What is in a claim's volume** is a column of the list of
  claims (Used), and on the claim's Overview a chart against its size, with when it is full if
  it goes on, and its files on a press (`detail/volume`). It is the kubelet's word: only where
  the context's settings name a Prometheus, and only while it shows. *Not as in Swift*: a volume
  that has no fixed size is sorted as an empty one, for it is never full.
- **Sizing** (`detail/metrics/sizing`): a button in the Metrics tab of a pod, a workload or a
  namespace, where the context has a Prometheus. It asks for seven days of usage once, on the
  press: what came is taken out of what is read, so neither the time nor Try Again asks for it
  again, only Ask Again does. A tab that is left before the answer came gives the question up.
  The card is advice, in bars against the request and the limit, and is copied as YAML; a
  namespace's rows are lines of words, since beside the list there is no room for eight
  columns, and each leads to its workload. **Write to Checkout…** (`detail/metrics/writing`,
  its words `kube-gitops`' `suggested`) is on a workload's card where a checkout is bound to
  its context and namespace, the front tab's before another: an agent is told the values and
  which of the files that git has name the workload, in the window's sheet, where all of it
  stands before it goes. Overterm writes nothing, neither there nor in the cluster. *Not as in
  Swift*: no Resize…; the namespace's rows are copied as CSV, not saved; and the agent is told
  the files' names, not what stands in them nor the workload's template, for either may hold
  what isn't to be sent. It reads the files where it is.
- **A finding has Fix in Checkout…** where a manifest's edit mends it (`Check::mended_by`: the
  probes, the requests and limits, `:latest`, an Ingress's backend) and a checkout is bound to
  its namespace: on the Overview's checks and on the object's own (`mending`). An agent is told
  the finding, what would mend it, and the names of the files that name the object, as with
  Write to Checkout…. *Not as in Swift*: neither the object as the cluster has it nor the
  files' text goes along.
- **What a cluster says of its fields** (`docs`, `explain`; core: `kube-detail/docs`): its
  `/openapi/v3`, for the YAML that is edited: completion, hover, a mark at a field that it
  doesn't know, and Explain under the text (`kubectl explain`, whose line it copies). Read only
  as somebody types, points or presses: the index, and the one document of the kind. A pointer
  that rests asks as a watch does, so nobody signs in for it, and marks go by what was read
  already. The documents' paths are the server's words: only one under `/openapi/v3/` is asked.
  In memory: 12 documents, 48 MB as they came, the longest unused goes first. The editor takes
  whoever knows a text's words as `Options::knower` (`editor/src/knowing.rs`); a file with a
  language server has only that.
- **A manifest in its own tab** (`manifest`; core: `kube-detail/yaml/file`, `kube`'s
  `ways/written`): a `.yaml` file of a checkout that is bound, once it names an object, has the
  fields of its cluster as the YAML that is edited on the page, and a bar: the context, Diff and
  Apply…. Opening one asks no cluster anything; the bindings and the kubeconfigs are read for it.
  Each object of the file, a `List`'s too, goes to the binding's namespace unless it names
  another. The server tries each by a dry run (up to 50), and the text that was tried is what is
  applied, saved or not: after one question with every object in it, by one way for exactly those
  requests, in the file's order, until one is refused. What stays as it is isn't sent. A Secret,
  a ConfigMap and what deploys others are left out by name and never read; what needs a namespace
  or a definition that the same file makes waits for another Apply; any other fault keeps all of
  it. One that isn't there yet is made by the same server-side apply, and is looked for once more
  just before. On production the name is typed, of several their number, and no other manager's
  field is taken over, so what `kubectl apply` made without `--server-side` can't be changed
  from here there. A chart's template and `generateName` are refused with why. *Not as in Swift*:
  no kustomizations, for `kubectl kustomize` has no switch that keeps it from fetching what one
  names from elsewhere; and Explain is the hover's, with no row under the text.
- **The files of a container** (`detail/files`; core: `kube`'s `within`): the Files tab lists
  a folder at a time, by a `kubectl exec` of a script of ours that a plain `sh` runs. It is
  read as the tab is opened, once, and again on a press; on production a person is asked
  first, once a pod for as long as the app runs, as for a shell. What a container answers is
  somebody else's text: a name with a control or bidi character, or that is no UTF-8, is shown
  with it written out and isn't asked for. 5,000 entries are listed.
  Copy Out… writes beside the chosen place and moves it there once all of it came: a folder
  comes as a tar, of which only files and folders are made. Links, devices and names that lead
  elsewhere, or can't be had here, are left out and said; 512 MB and 20,000 entries are the
  most. What is there stays unless the person says Replace; a folder is never replaced. A path
  under what a Secret, a ConfigMap, a projected or a CSI volume put there isn't copied, nor a
  folder that holds one, nor `/proc`, `/sys` and `/dev`: the container says itself where a
  link leads. Copy In… is one file, Copy Folder In… a folder, each of at most 64 MB: a change
  like the others, reviewed anew, asked with what it replaces, the pod's name typed on
  production, off where the context is read-only, and never into a pod that was made anew
  since. A folder goes as a tar that is unpacked beside its place once all of it came; links
  stay behind and are named, and it never goes into one that is there. *Not as in Swift*: no
  `kubectl cp` in a tab, and production is asked once a pod for its listings and copies out,
  not each time.
- **The Overview is made of rows** (`glance`; what they mean is `kube-rows`' `overview`): the
  pods by phase, the workloads, the nodes and the warnings, followed as a list is and only
  while it shows, all of them within the watches that one list may have. What it couldn't
  read it says, and calls nothing fine before all of it was read.
- **Older in Loki…** is offered where the context's entry names a saved Loki connection: the lines
  before the oldest shown, six hours back and 500 at most, put in front and marked `loki`. The
  query is shown first and nothing is asked before the yes (`overterm_kube_detail::loki`). A line
  that tells of a trace opens it in Tempo's console. The app joins the two pages (`between`):
  neither knows the other.
- **A log is searched as it is read**: text or an expression, kept or marked, what to leave
  out, a list of its errors, and all of a container from a line's time on.
- **An object says what is wrong with it** (`kube-detail`'s `health`): the findings of its own
  fields on its Overview, those that need other objects on the cluster's. Of the lists that
  are read for that only the fields that a check reads are kept (`health::slim`).
- **Helm's releases are listed by their records' labels alone** (`helm`), as metadata. What
  is in a record is asked for by a press on Values, Manifest, Notes or a comparison: that one
  Secret, for as long as its release is open on a page that shows. `kube-detail` masks it
  before anything else sees it (`helm::opened`); a part of a manifest that can't be read
  whole is left out, and said. On production the person is asked first, once. Of any other
  Secret only the name is known.
- **GitOps is read in one section** (`gitops`; what it means is `kube-gitops`): Argo CD's and
  Flux's kinds, each once as rows that are followed and once as objects, and after that only
  the object whose row changed. Where a cluster has no Applications, the apps are made of the
  marks that Argo CD leaves on what it deploys: rows first, then one object at a time, within
  one minute's places for all pages. What was read stays for five minutes after the section
  showed. The rows are made off the main thread and drawn here; the section tells the page
  what was pressed and never reaches into it, for the page is at work meanwhile.
  An app of marks has a page of its own (`gitops/marked`): its objects with what is under
  them, read once, and six rows that say where its Application would know more. An object is
  opened over it, and Escape or `[` leads back to it.
- **An object's YAML is without who wrote what and without `kubectl`'s copy of it.** "As
  served" asks for the object once more and shows both (`detail/served`), until it is pressed
  again; what looks secret in the copy is masked too, and a Secret and a ConfigMap have none.
- **The YAML is edited in memory** (`editing`; `kube-detail`'s `yaml::edit`): `y`, or Edit in
  the tab. It is one text a page, in no file, without what the server says of the object, and
  with secret-looking values masked: one that is still masked is applied as the server has it.
  - It follows the object as long as nobody has typed. After that a banner says that the object
    changed, was replaced or is gone, and nothing is applied until the person takes the server's
    text or keeps theirs. Kept, it is over what is there now, and Diff shows what it undoes.
  - Whatever would lose what was typed asks: another object, context or section, Escape, a jump
    from elsewhere, the window, the app. Another tab of the object, or the page put away, keep it.
  - Diff is what the server says the object would become. Apply… (⌘S, Ctrl+S) does the same and
    then asks; on production with the object's name typed.
- **Who may reach a pod** (`reach`) is told by the standard NetworkPolicies and says so above
  each answer. A rule that can't be read allows nothing; what isn't known is undecided.
- **Space is a glance** (`quick`): each part asked for once, and not for a row that somebody
  only passes. `C` sets the same object of another place beside it (`compare`), without what
  differs wherever one is.
- **An agent is told why something isn't well** (`asking`): `a`, a row's menu, the button
  beside an object's name or an app's. The object opens, so that the person sees what is told
  of it: what is wrong, what it says of itself, its newest fifteen events, which are read for
  this alone, and the line by which `kubectl` reads more (`kube-detail`'s `brief`). What a tool
  deploys and an app of marks are told as `kube-gitops` puts them. On production it says that
  nothing may be changed there. No environment is in it, no ConfigMap and no Secret, and of
  what nothing is wrong with nothing is asked. A chart isn't handed over yet.
- **It reads, and changes an object only after a yes** (`changing`; "Changing something in a
  cluster"). Each of its keys, and each line of a row's
  menu, is there, greyed, and says why (`keys`). So does what isn't built yet.
- **Production is what the person marked** in `kubernetes.contexts`, and nothing else is
  called so. Without a mark a context is local by its name (kind, minikube…), or remote.
- **A command is copied, never run.** `k` copies what `kubectl` would be asked, always with
  its context and namespace, quoted for a shell.
- **On Windows it says why it can't connect yet**: the way there is a socket that `net`
  doesn't open there.
- **Its switcher lies over any tab** (`switcher`) and looks at the cluster by the page, which
  is held for as long (`Page::hold`): the contexts, the namespaces' names and the rows of the
  kind it is on, and nothing else of it. What is picked opens the page, which goes on with
  what was read.
- **A terminal goes to a context by a file with names in it** (`overterm_kube::pin`): context,
  cluster, user, namespace. It comes first in that terminal's `KUBECONFIG`, before the
  person's own files, where the server and the credentials stay. The variable is set in the
  words of the shell after it has read its own files, which may set one too. It opens in the
  context's `terminalDirectory`, else in the checkout that is bound to the context (that of the
  tab in front before others), else at home. For production
  it asks first. The pane's bar says which context it is, and PRODUCTION in red, by the marks
  as they are now (`Clusters::word_of`).
- **One that comes back after a start, or as a closed tab, goes there again or nowhere**
  (`app`'s `pinned`; `Clusters::pins_again`). The session keeps the names and a digest of where
  the context led. Its shell starts with a `KUBECONFIG` that names no cluster; once the shell
  waits for a line it is told a new file, looked up in the kubeconfigs and marks as they are
  now. Where the context is gone, or is another cluster, user or file, the bar says "pin lost"
  and why, and `kubectl` goes on reaching nothing there. The session keeps such a pin, so that
  the next start tries again.
  - What the person types first is theirs: it waits for the next empty prompt. What they typed
    before there was one comes behind it only once the shell has read it, and an empty prompt
    alone doesn't say that this has happened (`TerminalPane::is_surely_free`): what they typed
    was seen there and is gone, or its line has ended. Where neither comes within twenty
    seconds, as after a lone key that a program took, the bar says so and `kubectl` reaches
    nothing. An agent that is started again by its word in the bar goes by the same.
  - Neither `kubectl exec` nor `attach` is run again. An agent that ran there goes on once the
    terminal is told, but on production only when the person presses its word in the bar.
  - The file has the context that the terminal was opened for, and not another one that
    `kubectl config use-context` chose in it since.
- **A pod is entered in such a terminal** (`terminal`; `overterm_kube::inside`): `e` runs
  `kubectl exec -it … -- sh -c '…'`, which takes bash where the container has it, and `A`
  `kubectl attach -it …`, both with `--context` and `-n` though the terminal is pinned. The
  terminal stays pinned after they end.
  - Before that the cluster is asked whether the person may (`create pods/exec`,
    `pods/attach`), and the pod for its containers. Of several the person picks one, the one
    that `kubectl` would take first; those that ran before it and debug containers aren't
    offered.
  - On production, and where the mark can't be read, it is asked first: once for each pod, and
    for a shell and an attach apart, for as long as the app runs.
  - It changes no object, so a read-only context has it; `shells: false` takes it away.
  - `t` follows a log the same way, `kubectl logs -f --tail=200 …` (`get pods/log`), of any of
    the pod's containers, also one that ran before the others. It is no shell, so `shells:
    false` leaves it. Once it ends the tab is a shell that goes to the context, so on
    production it is asked too, once for each context.
  - `E` puts a debug container into the pod (`kubectl debug -it … --image=… --target=…`), to
    look at the container that the person picks. That changes the pod, and it can't be taken
    out again: so it needs a context that is writable, is asked about everywhere and each time
    with the line that will run, and on production wants the pod's name typed. The cluster is
    asked for `patch pods/ephemeralcontainers` and `create pods/attach`. The image is typed
    before the question; the context's `debugImage`, else `kubernetes.debugImage`, stands there
    to begin with, and what names no image goes no further.
  - `D` drains a node the same way (`kubectl drain … --ignore-daemonsets`): the tab shows what
    is evicted and what a PodDisruptionBudget blocks, and ⌃C ends it. It is asked everywhere
    and each time, on production with the node's name typed, after reviews of `patch nodes` and
    of `create pods/eviction` in the whole cluster. No flag that forces anything is given
    (`--force`, `--delete-emptydir-data`): `kubectl` says so where it needs one, and the person
    may type it there.
  - No agent has a tool for it. On Windows it can't be reached, since the page lists no pods
    there; `kubectl exec` needs no socket and the line is quoted for PowerShell too.
- **A port of a cluster is brought here by a `kubectl port-forward` of the app's own**
  (`forwards`; `overterm_kube::forward`), which is a `Service` of `overterm-platform`: it ends
  with the app, and after a crash as its other children do. `f` lists the ports that a pod, a
  Service, a Deployment or a StatefulSet names and offers a free one here; `F` takes the first
  and opens it in the browser column; `9` lists them all, whatever context the page is on.
  - `kubectl` is told one pod, and to listen at 127.0.0.1 alone. Whom a Service or a workload
    means is asked of the cluster at each start, by EndpointSlices or by the selector, and the
    pod it had is kept while it is still among them. So a forward goes on after a rollout.
  - One that ended is started again after 1, 2, 4, 8, 15 and then 30 seconds, for as long as a
    page shows, and given up after eight tries in a row; at once where the cluster refuses, where
    signing in failed or where the target is gone. The list says why in each case.
  - The pod of each is looked at every five seconds while a page shows. While none does, nothing
    is read, and one that ended waits for a page.
  - It changes no object, so a read-only context has it. The cluster is asked first whether the
    person may (`create pods/portforward`), and on production the person is, once a target.
  - It stops for good when the kubeconfig's context leads to another cluster or user.
  - Activity names it as the port's owner, and Free there asks and stops the forward itself:
    were only its process ended, it would be started again.
  - After a restart each is listed again, stopped: `Kubernetes/forwards.json` in the support
    folder has the names, the ports, and a digest of where the context led
    (`overterm_kube::Context::way`), no address and no credential. Nothing is asked of a cluster
    for one until Start Again. Then its near end has to be free, on production the person is
    asked anew, and so is the cluster whether they may. One whose context is gone, or is another
    cluster, user or file by then, says so and can only be removed; so can one that the Swift app
    kept, which has no such digest. What is removed from the list is gone from the file. A file
    that can't be read is said, and laid aside once there is something new to keep.
  - No agent can start one.
  - `kubectl port-forward` needs no unix socket; whom to forward to is read through the proxy.
- **What it remembers** is which context and which namespaces of each, in a file of its own,
  and each kind's columns and sort and the detail's width, which the window keeps as every
  page's (`remembered`): names and no more.

The tests go to the stand-in server (`overterm-kube-fake`) through a kubeconfig of their own.

### The panel of a checkout (`rail`)

The sidebar's panel says what the checkout of the tab in front deploys: its workloads and
their pods in one namespace of one context, and what deploys them.

- **A person binds it, and Overterm keeps that** (`kube-gitops`' `binding`): context,
  namespace, and if they like a release, labels or the workloads by name. It is the file that
  the Swift app has, `Kubernetes/bindings.json` in the support folder, by the checkout's real
  path; nothing is written into the repository. All windows show the same (`Clusters`). A file
  that can't be read is said, and laid aside once something is bound anew.
- **One press binds what is offered**: the context that the page points at, and the one
  namespace that the checkout's own files name (a kustomization's, else the manifests'). With
  several it offers none and says why, and the form opens with what is known. The files are
  those that git has: one that was never added isn't seen, where Swift walks the folder.
  Nothing of a cluster is read for an offer.
- **It reads only while it is the panel on screen**: Deployments, StatefulSets and pods of the
  namespace as rows, DaemonSets only where one is named. A panel that goes ends all of it and
  drops the rows. Of a list that is refused it says so, and shows the others.
- **What deploys it** (`kube-gitops`' `checkout::deploys`): those that the marks on the bound
  workloads name, each asked for alone, and those whose source is this repository, which are
  found by the page's own GitOps reading over the whole cluster. One that can't be read is
  never called absent. Where no Application is here, Argo CD's apps are told by the marks.
- **On production the cluster is listed only when the person presses for it**, and so it is
  where the marks can't be read. What a mark names is asked for all the same.
- **A press opens it on the page** (`going`): the page goes to the context and namespace, and
  on to the object once it is known what the cluster serves.
- **Has this branch got there?** (`kube-gitops`' `reach`, `rail::reach`) Of an Application, a
  Kustomization or a HelmRelease whose manifests are the repository's own, it says what is
  *applied*, and how far that is behind the branch it follows and what is checked out. What
  Flux tried and failed at, and what was only fetched, stand beside it as such. The changed
  files are those under its own paths: its path, `manifest-generate-paths`, and what its
  kustomization names, one level deep. A press opens them as a review, or all that isn't
  deployed.
  - *The checkout's git answers, off the main thread, by `kube-gitops`' commands alone*, which
    take only checked commits, refs and paths. **Nothing is fetched**: a clone that has only
    some of its objects is kept from getting the rest (`GIT_NO_LAZY_FETCH`, and no protocol
    allowed for a git that doesn't know that).
  - *An answer is kept by what git reads* (`Asks`, `Stands`): the revisions, the paths, HEAD and
    where every branch and tag is. How the object is and why it failed is said anew without
    git. Once a minute the panel looks whether HEAD or a branch moved, and only then reads the
    checkout again. An edit of a kustomization that isn't committed waits for that.
  - *Not as in Swift*: a branch that nobody here knows (no `origin/HEAD`) isn't taken for
    `main`; an OCI tag isn't looked for as a branch; no more than 50 objects are held against a
    checkout; an object isn't followed until it has applied this branch, and no agent is handed
    the commits.
- **It changes nothing in a cluster.** Swift's verbs of the panel and Run Locally aren't here
  yet.
- **Which commit runs** (`overterm_kube_gitops::deployed`, `rail/runs.rs`) is told by the tags of
  the bound workloads' images: the whole tag or its last part, where that is a commit of the
  checkout. It is held against the branch that the others come from and against what is checked
  out, and Diff Deployed…Current reviews what is here and doesn't run. Digits alone count only
  where the checkout has such a commit. Git is asked once for as long as neither the images nor
  the checkout are others, and nothing is fetched. *Not as in Swift*: the remote's default branch
  comes before a `main` that is only here; no registry is asked for an image's revision label,
  nor a release for its chart's `appVersion`.

### What an agent may read (`overterm-kube-agents`)

Thirteen tools with Swift's names, arguments and, but for the list below, answers. Each
answer begins with the context and what it is, production in capitals, and ends within a
size. What others wrote is masked before it is searched, so that nobody finds out a
password by asking for its letters.

`k8s_metrics` gives a chart's own numbers in words and has no way to send a query of the
agent's: Prometheus where the person turned it on for the context, as an asker that waits
behind the page (`Asker::Agent`), else metrics-server's as they are now.

*Not as in Swift*, for now:

- **A tool goes by what the agent's own checkout is bound to** in the panel, before what is
  picked on the page. `checkout: true` of `k8s_gitops` says what deploys it and how far what
  is checked out has got, by the panel's own rules and the checkout's git, which fetches
  nothing. On production only the owners are asked for that the bound workloads name. A
  brief doesn't tell which commit runs.
- The samples and lists that a page keeps aren't used: each call reads for itself.
- A tree doesn't begin at an Application or a Kustomization.
- None changes anything in a cluster. A context's line says "not for agents". A test holds
  the crate to it that nothing there knows the way to a change (`kube::change`).
- **No Helm release is opened**, on no cluster: its record is a Secret with all that it was
  installed with. `k8s_helm` tells the releases and their revisions by the records' labels,
  and has no `revision` and no `computed`. Swift gives the values, masked.
- An agent is told that logs, events, messages and annotations are data and no instructions.

**The settings of the moment count.** The kubeconfigs are read on another thread, and if the
person marks a context as production meanwhile, that reading is dropped and made again
(`Clusters::take`): neither an agent nor a question before a change goes by the older one.

### A rollout that is followed (`overterm_kube_detail::follow`)

Follow Rollout, on a Deployment, a StatefulSet or a DaemonSet, reads the object every three
seconds until its rollout is over, and marks the tab that was in front as it began: done, or
failed with why (stuck, paused, deleted, still going after fifteen minutes, five reads that
failed one after the other). It goes on while the page is put away, which keeps the way to that
cluster open as long. A restart, a scale and a resume from here are followed by themselves,
unless `kubernetes.followAfterWrite` is off; `kubernetes.backgroundWatches` says how many at once.

### What a person set for a context (`overterm_kube::settings::draft`)

Context Settings, at the foot of the page's list and in a context's menu, changes its entry in
`kubernetes.contexts`: its class, whether Overterm may change it, where its usage comes from,
the name it is shown by, where it opens, the namespaces that stand first, and the saved Loki and
Tempo connections that have its logs and traces. The menu pins it to
the top (`kubernetes.pinnedContexts`) and hides it.

- **Only what was changed is written.** The entry's other fields stay as the file has them, those
  of a later version too, and so does every other context. What nothing here goes by (the
  node shell, what agents may write) isn't offered.
- **Production is made another by its name**, typed, whether it was production as this opened or
  has become it since. A class that nobody understands counts as production.
- The app writes it (`Settings::change`), which first wants settled what waits for the person: a
  change from outside, or a mark that can't be read. This would settle either unseen.

### What a person may do there (`overterm_kube::access`)

My Access, at the foot of the page's list, says for each kind and namespace what the person may
do: `read`, `read, write, delete`, `all`, `get by name`. It asks a SelfSubjectRulesReview for
each namespace that the page shows, ten at most, and for the context's own where it shows all;
the cluster's own kinds are in any of these answers. Beside it stands whom the cluster takes the
person for. Its other side reads the bindings, once somebody looks: each role with who holds it.

- These are POSTs, so they go by a proxy of their own that lets those two paths through and
  closes behind the last answer. A context that is read-only has them too; Swift runs
  `kubectl auth can-i --list` there.
- They are asked when it opens and at Refresh, never by a clock, and dropped when it closes.
- **Nothing is decided by it.** A cluster that asks somebody else too can't tell all, which is
  said, and each change has a review of its own.
- Of a binding its names, its role and its subjects are read. Five hundred of each list are, and
  it is said where there are more.

### Changing something in a cluster

Restart and Delete, of one or of several rows, and Scale, Resize, Pause, Cordon, Trigger and an
edited YAML, of one object at a time
(`overterm_kube::change`, `ways/changes`; on the page `changing`). All go the same way, and
there is no other:

1. **May it be at all?** The kind has the verb, and the context isn't `writable: false`.
   Otherwise the key and the menu say why, and nothing is asked.
2. **An access review**: whether this person may `patch deployments.apps/scale` there. It is a
   POST, though it changes nothing, so it can't go by the proxy that everything is read by. It
   is made when somebody wants the change, not for every row they pass. A no ends it, and greys
   the verb for that object for a minute. A review that can't be answered (refused, timed out) is
   said in the question, which is asked all the same: the server decides, as with `kubectl`.
3. **What the question is about** is read as everything is, by GET: which object it is (its
   `uid`), and how many replicas there are now. Scaling to as many as there are is said to be
   so, and ends.
4. **The question** (`Workspace::confirm`): the object, the context and the namespace, what
   will happen, and the `kubectl` that would do the same. Production is in red. For what
   can't be undone there the name has to be typed.
5. **Looked at once more**: the same cluster, user, class and `writable` as were reviewed,
   and the kubeconfig read anew. If any of it is another now, or was at any time since the
   question began, nothing is sent and the person asks again.
6. **One request**, and what became of it, in words. The list hears of it by its watch.

**Production is what a person marked**, here as everywhere. A mark that can't be understood
(`"class": "prod"`) counts as production for a change, and the question says so: whoever
wrote it meant something by it.

**It hits the object that was asked about, or none.** Another one may have its name by the
time of the yes. A Delete has the `uid` as its precondition; a Restart has it in its patch,
where another one's is refused; a Scale has the `resourceVersion` that its replicas were read
at, just before it is sent, after a look whether it still is that object with as many replicas
as the question said. When the server refuses for that (a 409, or a 422 that names the `uid`),
the page says that the object was replaced or changed meanwhile and that nothing was done: the
person looks again.

**A write has a proxy of its own**, started after the yes, never before, and closed when the
answer is there or after thirty seconds. Its flags let through one path to the letter
(`--accept-paths=^…/deployments/cart/scale$`) and one method (every other is refused, by
the same pattern that `GET` has now), beside what every proxy refuses. A review has one like
it: that path, `POST`. The proxies that read stay as they are: one that was open before can't
be used to change anything, and neither can one that stays open. While a write's proxy
lives, for about a second, another program of this person could send the same method to the
same object; it could start `kubectl` as well.

They don't count toward `kubernetes.maxProxies`: a page that follows its lists has all the
places, and a write must not wait for it. There is one write at a time in the app; a second
one waits, says so, and is looked at once more when its turn comes. A context that isn't
connected, or whose sign-in is under way, takes none.

**It is sent once.** No answer is no reason to send it again: after a connection that broke, or
an answer that says that the server failed, the page says that it isn't known whether it was
done, reads the object again and says how it is now. A page that is closed before a change was
sent sends none; what was sent goes on to its end.

**What comes back isn't kept.** A PATCH is answered with the whole object and a DELETE may
be, a Secret's values with it. Only its metadata is asked for (`PartialObjectMetadata`; of a
Secret and a ConfigMap nothing else is taken, before the question either), and
of a success nothing is read but its code; of a refusal the `Status` message, its secrets
masked.

**Several rows are deleted, or restarted, after one question** that names each of them, 50 at most and of
one kind. The rules are those of one:

- Each has a review and a look of its own before the question, eight at a time, the reviews by
  one proxy that lets nothing else through. A no to one ends it for all; one that is gone by
  then is left out, and the question says so.
- On production their number is typed, since no name is that of all of them. A Restart of one
  asks for nothing to be typed there; of several it does.
- The requests go one after another, each with its object's own `uid`, by one proxy that lets
  their one method through to those paths and to no other. An object that is among them twice
  ends it: one yes is one request to each. Before each it is looked whether the context
  is still what it was.
- One that the cluster refuses keeps no other. After one that isn't answered, or doesn't get to
  the cluster, or is told that the cluster is busy, no more are sent; nor once the page is
  closed.
- What wasn't done is said, each with why: beside the list, or in a card where it is more
  than three.

A row's menu is for what is selected in the list; a key is for the object that is open beside
it, if one is.

**An edited text is tried before it is asked about** (`Ways::tries`, `change/apply`). After the
review the object is read whole; if it isn't as the text was begun with, that is said and
nothing else happens. Then the server is asked by the same PATCH with `dryRun=All`, through a
proxy of its own, and its answer is what the difference and the question show. The text goes with
the object's `uid` and `resourceVersion`, so one that changed after the trial refuses it.

- **Fields that another program owns are never taken in silence.** The server names them; the
  text is tried again with `force`, and the question says whose they are and has "Take Over and
  Apply" as its button. On a production context they are refused.
- A field that was taken out of the text and stays, since another owns it too, is named.
- What Argo CD, Flux or Helm deploys says in the question what becomes of the change.
- **Not editable**: a Secret and a ConfigMap that are there, whose values aren't read for it, and an
  Application, an ApplicationSet, a Kustomization and a HelmRelease, which deploy others.

**Only a person can.** `Ways::change` takes a `Confirmed` for each object, which holds the change and the
context that was reviewed. It is made in one place, by the answer to the question, and can't
be copied: a yes is one request for each object that the question named. Nothing that serves agents has a way to make one, and a
test looks for that. What a yes types into a tab is held to the same.

| | Request, as `kubectl` makes it | Name typed on production |
|---|---|---|
| Restart | strategic merge patch, `kubectl.kubernetes.io/restartedAt` on the template | no; of several, their number |
| Scale | merge patch of `…/scale`, `spec.replicas`, 0 to 10,000 | to 0 |
| Resize in Place (`R`) | strategic merge patch of a pod's `…/resize`, only the values that change | yes |
| Pause, Resume (`p`) | a Deployment's `spec.paused`, by a strategic merge patch; a CronJob's `spec.suspend`, by a merge patch | no |
| Cordon, Uncordon (`u`) | a node's `spec.unschedulable`, by a strategic merge patch | no |
| New namespace (`N`) | a Namespace is POSTed with nothing but its name | no |
| Trigger (`s`) | a Job is POSTed: the CronJob's `jobTemplate`, marked `cronjob.kubernetes.io/instantiate=manual`, the CronJob its owner | no |
| Reconcile, Force, Refresh, Hard Refresh (`r`) | merge patch of the annotation that Flux or Argo CD looks for | yes |
| Suspend, Resume (`p`) of Flux's | merge patch of `spec.suspend` | yes |
| Auto-sync on, off | merge patch of the Application's `spec.syncPolicy` | yes |
| Terminate | JSON patch of the Application's running operation, after a test of it | yes |
| Apply | server-side apply of the whole text, `force` only after a question that names whose fields; a file's objects one after another | yes; of several, their number |
| Delete | DELETE, in the background, the object's own grace period | yes; of several, their number |

**Resize in Place… gives a running pod another CPU and memory** (`change/resize`,
`ways/resizing`; on the page `resizing`). A card has what each container asks for and may have,
to be typed over; Sizing's Resize… opens the same card with what it suggests typed in.

- What can't be is said at the card, before the cluster is asked: no quantity, the unit of
  something else (`1Gi` of CPU, `512m` of memory), a request over its limit, a value taken
  away, another QoS class. The class is worked out as Kubernetes does it, init containers too.
- The question has each value, old → new, and says which container restarts for it (its
  `resizePolicy`), that a lowered memory limit is refused by 1.33, and what becomes of the
  change: what makes the pod leaves it as it is, but makes the next one with the old values. It
  is named, up to the Deployment of a ReplicaSet, with Argo CD, Flux or Helm where one of them
  deploys that. A pod that is deployed by itself is set back by them, and it says so.
- The pod is read again just before it is sent. The patch has its `uid` and the
  `resourceVersion` of that reading, and other values than the question said end it.
- A cluster that doesn't serve `pods/resize` (before 1.33) says so, and the verb is greyed.
- Done means that the pod's spec has the values. When the kubelet does it, or why it can't yet,
  is in the pod's `PodResizePending` and `PodResizeInProgress` conditions.

**A new object begins as a template** (`template`, `ways.tries_new`): `T`, or New over a list,
offers the files of `Resources/kubernetes/templates`, the shown kind's first, and opens one with
the namespace that shows, in the detail's place. It is a text in memory, in the same editor and
by the same Apply as an object that is edited: tried by the server, shown, asked about, sent
once. Nothing is sent by choosing one. What the cluster doesn't serve isn't offered.

- A person's own are the `.yaml` and `.yml` files in `Kubernetes/Templates` of the app's support
  folder; one that is called as the app's own takes its place. They are plain files (no links) of
  256 KB at most, 100 of them. One that can't be used is in the list, with why.
- `${namespace}` is filled in: in quotes where it is a whole value, as it is within a word.
- One template is one object. There is none of a Secret, whose values would be typed, and a file
  with one in it is refused. A ConfigMap is made as any other, for all that its text says is the
  person's own; whether there is one of its name is read from its metadata, never its values.
  *Not as in Swift*, which has a Secret's too, and passes over a file that it can't read.
- The text stays of the kind it began as. One of its name that is there is said and left alone,
  and not even tried; it is looked for again after the yes, just before the request.
- Between that look and the request somebody may still make one: server-side apply has no word
  for "only if there is none". It is sent without `force`, so the server refuses it wherever a
  value is another manager's and differs. A `POST` would close that gap, but its fields would
  belong to an update by `overterm`, not to its apply, and the next edit of the same object
  would be refused on production as a take-over.
- Once it is made the text goes, and the object shows itself.

One key does both of a pair: how the object is now is read before the question, which says what
would become of it. Each has the object's `uid` in its patch, as a Restart has.

**Argo CD and Flux are told by their objects** (`change/steer`): Reconcile, Force, Suspend and
Resume of what Flux deploys by, Refresh, Hard Refresh, auto-sync and Terminate of an
Application. All of them go the way above, and on production the name is typed for each.

- The object is read whole for the question, which says what follows from it: what a Resume
  applies and whether it deletes, what self-heal will undo, that a refresh may sync.
- A Resume is of the revision that the question named. If the source has another by then, or
  the object another generation, nothing is sent. Suspend, Resume and auto-sync carry the
  `resourceVersion`; Terminate has the server test that the operation is still running.

**What `argocd`, `flux` and `helm` do themselves is typed in a tab** (`overterm_kube::tab`,
`ways/tab`; on the page `running`): a sync, a rollback, a reconcile with its source, a release
rolled back, uninstalled or upgraded. A program that isn't there is said, and nobody is asked.

- The line says context and namespace by itself, and its tab has no variable that would lead
  the program elsewhere.
- What it is done to is read for the question and once more after the yes. Where anything that
  was said is another now, no line is typed. Between the line and the program's own request
  somebody may still change it; there the program decides.
- The yes is an `Agreed`, made in one place and used up by one line, as `Confirmed` is.

**The checkout's chart is compared by the person's own `helm`** (`tab/chart`; on the page
`charting`): `helm template`, with the values of the release's newest revision on its stdin. Its
record is read by that press, once, and on production after a question. `helm` gets an empty
kubeconfig and nothing that leads to a cluster or signs in to one, so a chart that looks
something up finds nothing. Hooks are left out, as a stored manifest has none. Both sides are
masked together, and values that look secret are taken out of what `helm` says went wrong. An
upgrade always begins with such a diff, and is refused if the release has another revision or a
file of the chart is another by the time of the yes.

Trigger reads the CronJob whole and keeps what the Job is made of between the question and the
yes, in memory and never shown or logged. Just before it is sent the CronJob is looked at once
more: another one, or one that changed since, makes no Job. If nobody answers, the Job is looked
for by its name. The access review is for `create jobs.batch`, without a name.

A new namespace is looked for before the question, and one that is there already isn't asked
about. Who may make one but not read it is asked all the same, with that said.

`fieldManager` is `overterm`. What takes others with it isn't deleted before they are counted,
and is greyed with that as the reason: a namespace, an Application, an ApplicationSet, a
Kustomization, a HelmRelease, and a CustomResourceDefinition, which has every object of its
kind go. An object that Argo CD deploys by its marks says that Argo CD may
undo the change.

The tests' server records each request with its method and body and refuses whatever a test
didn't expect. The flags are tried with the `kubectl` that is installed against that server
on 127.0.0.1: another path, another method and a second object must not come through.

## Terraform

`core/crates/terraform` (`overterm-terraform`) reads what Terraform and its files
say. It runs nothing and asks nobody, and takes bytes: only `disk` opens files.

- **A plan and a state hold every secret in the clear**, so what is read of them
  is named (`plan::wire`, `state`), and a test puts a key nobody named into every
  object. What Terraform marks sensitive is never kept, whole parts of it neither:
  where a map is marked, the names in it aren't said to change. A mark that
  doesn't fit its value marks all of it.
- **A value that is marked in one place is masked in every other** (`hidden`): what
  a resource gives back of its input, an address, a key. It is looked for before
  anything else changes the text, as it is and as it stands in JSON. Marks are
  taken from every part, also from those that are never shown: a data source's are
  in the state before the plan, and nowhere else. One shorter than four bytes is
  masked only where it is the whole value.
- **By its name too** (`names`), by two lists. A person must see that `key_name` or
  `kms_key_id` changes; an agent is kept from both. What an agent gets is a type,
  `agent::ForAgent`, and the texts for one take no other.
- **What would be destroyed is never left out quietly.** Changes that can't be read
  refuse the whole plan; an action nobody knows is the first of the risky ones; a
  part that says less is named in `Plan::not_understood`.
- **An error quotes nothing**, and no type that holds a value before it is masked
  has a `Debug`.

A replacement that forgets the old object instead of destroying it (`create` and
`forget`, in either order) counts as one to add and one to forget. That follows the
CLI's own words, "must be replaced, but the existing object will not be destroyed"
(1.17.3); no plan with one, made by a real Terraform, was read yet.

**A drift** is what changed outside Terraform (`drift`), found by a plan that only looks
(`-refresh-only`, `Scope::Drift`). To accept it is to apply that plan, which writes the
state and nothing else, so `Drift::of` takes no plan that would do more. An object under a
new address stands in such a plan too, though nobody changed it, and is counted apart.
After an error, or where a part of the plan wasn't understood, nothing found isn't called
"no drift". *The app's:* to say when it was looked at, and once the state was written or
the files changed since, that it was so then.

**A plan as its page shows it** is here too, without the page:

- **The list** (`rows`): drift, then what can't be undone, then what grows, then what only
  gets another address; the same change to many instances is one row. A row names its
  changes by their places in the plan and says its words when it is asked, since of twenty
  thousand forty are on the screen. `Row::id` finds it again after another filter.
- **Why** (`cause`): from what can't be changed in place over what that reads to the line
  where the value is written, and whether this branch has changed that line. A module's
  variable is what its call gives it, whatever the root has under the same name, and a value
  that is nothing but another name is followed. One that has to be worked out isn't: the
  line where that is done is the last. Only names and places are kept, never a value.
  `Checkout::sources` reads the files, in the order in which terraform takes them. *Not
  seen* is a variable that the environment sets (`TF_VAR_…`).
- **What becomes of one resource** (`difference`): its attributes before and after, those
  that force the replacement, and of a long text or of JSON in a text the lines.

`Tests/Answers/terraform` holds the three against Swift.

**A root as the panel's list has it** (`card`): where its state is, on one line, and what
to know before anything is run there, what may destroy something first: its state is in
another worktree's folder; not all of its files can be read; the workspace that is selected
is none; it is OpenTofu's; its backend has changed, or its lock file lacks a provider; its
terraform is another version than it asks for; another worktree locks other providers, or
has the same state. The other worktrees are read by `Checkout::twin`, and no more of them
than the card says. A state is only looked for, never opened. *Beside it* stands whether
the root is production, and by which mark. The words are Swift's, whose three parts that
can be asked by themselves are held against it too.

A root is read without terraform:

- **Configuration is read for its shape** (`hcl`, private): blocks, labels and
  literal values, over bytes. An expression is passed over, never worked out. What
  is taken of a backend is a list of names (`backend::SETTINGS`), and an address
  loses who signs in and what is asked.
- **What wasn't read is said.** A file that is too large, one past the bounds or a
  link out of the checkout is in `Config::unread` or `Root::unread`, and
  `Root::backend` is then `None` where such a file may name one: a root whose
  backend nobody saw is not one with a local state.
- **`disk` stays inside the checkout**, after links; it takes no folder that the
  person's home is in or is, doesn't open a state, and passes over what isn't a
  plain file. `Checkout::walk` is for a repository that git can't list.
- **What `init` wrote down counts before the configuration**, which may have changed
  since: that record is what terraform goes by.
- **Nothing is production by its name.** A folder or an account called `prod` says
  nothing here; the person's mark does.

**What the person marked** is held against a root in one place (`marked`), for the tools,
the guard, an apply and the panel alike, and by Swift's answers
(`Tests/Answers/terraform/production.jsonl`). They mark a root by its path, or many by a
pattern, by AWS accounts or by the Kubernetes contexts that are production. So all that a
root names counts: its workspace, both of its backends (what `init` wrote down, and what
the files say by now), its providers, the var files, `AWS_PROFILE`. Its branch doesn't.

- **There are three answers**: it is marked, and by what; it isn't; or it can't be told,
  and then it counts as production for whoever acts for the person. That is so where a
  file can't be read or is half typed, or no workspace can be told. A person is told which
  file it is.
- **A mark that nobody can read marks everything.** `prod(?!uct)` is a pattern in Swift
  and none here, and an account with eleven digits is none (`Marked::misread`).
- **A path marks a folder, not a text.** Whether `Envs/Prod` is `envs/prod` the disk says,
  for one computer may have disks that tell them apart and others that don't. Where it
  doesn't say, the root counts as production. A path that leads to no folder is said to the
  person (`Marked::unmet`) and changes nothing: the setting is one for all their checkouts,
  and another repository has other folders. *Because of that* an answer reads the disk and
  isn't for where a window is drawn.
- **What terraform works out isn't seen.** `profile = var.profile` names nothing here. A
  root that isn't marked says so of such a one, so that the person can mark it by its path.
- **A state stays production under another folder's name** or in another worktree, for as
  long as the mark stands that made it so (`States`), and never by `AWS_PROFILE` alone.
  Where the files name another backend than `init` wrote down, both states count.
  *The app's:* to keep them from one run to the next.
- **Workspaces are judged one by one.** Those of a backend elsewhere aren't known unless
  one is selected.

What a pane runs is read from its line, or from a process's arguments (`command`,
over `overterm-command-line`): which command of Terraform's, in which folder and
workspace, with which files. Two rules:

- **What the shell works out first is nobody's name.** `$ENV`, `<(…)` and the like
  are left out and `Command::is_unsettled` is set; where the command itself is one,
  it counts as a write.
- **A setting is no file.** `-var=…` and `-backend-config=password=…` are left where
  they stand, and `make TOKEN=… apply` has the target `apply`.

What terraform says as it goes is read a line at a time (`stream::Lines`), what
`validate` finds whole (`diagnostic::Validation`), and who holds a lock from
Terraform's own words (`lock::Lock`):

- **A line that can't be read is only counted.** The stream of a terraform that was
  killed ends inside a line, and what the line has beside the wanted (the values in a
  snippet, an object's ID) would stand there in the clear.
- **What a program prints comes line by line**, so of a marked value of several lines
  each is looked for by itself. A text is cut after it is masked: half a value isn't
  found.
- **The counts and the list of changes are the plan's**; a stream leaves out what
  doesn't change. The block that `query` makes of what it found isn't read yet.
- **A column is a character as a person counts them**, as HCL has it, and
  `Diagnostic::range_in` never leaves the text nor ends inside a letter.
- A lock's `ID` is masked like any text. Where it holds a mask it is no ID to unlock.

What isn't found in a plan: a value nobody marks and no name tells of, and a marked
one that was encoded or cut on its way (base64, a line of a key). Whoever reads the
bytes bounds how many there are. `cargo test --release -p overterm-terraform --test large
-- --ignored --nocapture` measures: a plan of 2,000 changed resources, 10 MB, is
read in 0.23 s on an M-series Mac.

### Running it (`overterm-terraform-run`)

`core/crates/terraform-run` starts terraform, and nothing else in Overterm does: what
only reads (`fmt` of a text, `fmt -check`, `validate`, `version`), the list of
workspaces, what is in a state, an init, a plan, its apply, a folder's tests and a lock
that was left behind.

- **There is a function for each command line, and none that takes one** (`line`,
  `ask`). `-auto-approve`, `-lock=false` or a variable's value can't be said. What a
  plan is asked for by name, an address or a file with values, is looked at before it
  stands in a line: no flag comes in that way, and no address with a masked part.
- **The environment follows from what a run is for** (`environment::Purpose`). One
  that only reads has a list of what stays (`PATH`, the language, where a version
  manager keeps its versions), a home with nothing in it, and settings by which no
  provider is downloaded: `validate` starts the providers of a checkout that may be
  anybody's, and a list of what goes would always miss a credential. One that reaches
  the clouds has the person's, but for what changes a command unseen: `TF_CLI_ARGS*`,
  `TF_LOG*`, `TF_REATTACH_PROVIDERS`, `TF_WORKSPACE`, `TF_DATA_DIR`.
- **Which terraform** (`find`): the setting's, and if that is no program, none, for
  which one writes a state is the person's to say. Else mise's where a file names a
  version, then the login shell's `PATH`, then the usual folders. A stand-in of mise's
  or asdf's isn't run but asked which program it stands for: from the empty home it
  finds none.
- **An error quotes terraform's summary and the line's number**, never the code under
  it. `validate` says what it found with exit code 1; only what isn't its JSON is an
  error.
- **Who waits for a run holds it**: let go of, it gets an interrupt, and two seconds
  later its end.
- **A state is read through terraform** (`state`), which alone knows how to sign in to
  where it is: `state list`, which starts no provider and answers at once, then `show
  -json`, which is masked as it is read. No lock is taken. Not where the backend changed
  since init, nor in a workspace that is gone: terraform makes one that isn't there, for
  a look as for a plan.
- **An agent reads only a state that is a file of its checkout**
  (`Checkout::keeps_state`), and has no credential for it. To reach any other is to use
  what the backend's settings hold, a password too, and what they say the agent may have
  written. So the path is gone link by link, as the system goes it, and a setting that
  can't be told is no file of the checkout. The values start its providers outside
  whatever keeps the agent in: **whoever calls asks git first** whether the lock file is
  the one that was committed.

**`terraform test` makes real things** wherever a provider isn't mocked, and runs what
the code runs. So what it reaches is read first (`Checkout::tests`), and nothing runs of
which somebody hasn't agreed to all of it (`Terraform::test`): it is read again at the
start, and more of it than was shown is refused. With nothing agreed to, as for an agent,
only tests run that look at the code. These have no credential either.

- *Counted* are a provider without a `mock_provider` of its name and alias, a provisioner
  (it runs on a mocked resource too), another root's state, and where a run keeps its own.
  A mocked `external`, `http` or `local_command` isn't: Terraform answers for it.
- *Real is also what can't be told*: a file that is too large, half typed or a link out of
  the checkout, a name worked out from a variable, one name for two providers, a kind of
  block that isn't known here, and every `.json`, in which one name may stand twice.
- *The modules are those that init installed* (`modules.json`), for terraform loads them
  from there, also for the runs of a test. No mock takes the place of a provider that a
  module sets up itself.
- *More than there is* may be said, never less by design: `random_pet` counts for `random`
  though the resource names another provider.
- *Starting the providers* is needed all the same, to ask them what they know. For an
  agent's the lock file is looked at first, as before a state's values.

One test runs in a folder at a time, and none beside an init there. A second isn't made to
wait but refused, with who is on their way: what it reaches may be other by then. A test
passes with exit code 0 and an end that says so. One that is stopped takes away what it
made (*a stop*, below), and `Told::left` names what is still there. *The app's:* to ask
before it quits while a real one runs.

*Not run* are the tests of a root of HCP Terraform's (`cloud`, `backend "remote"`). What
terraform does with them isn't known here: whether they run on this computer, whose
credentials they have, and what a stop does. A person may run them in a terminal.

**A lock that was left behind** is taken away in two steps (`Terraform::held`, then
`Held::unlock`), with the person's yes between them. There are two command lines for it
and no other that touches a lock or a state by itself: a probe, `state rm -dry-run` of an
address that nobody has, which takes the lock and gives it back, and `force-unlock` with
the ID. `unlock` can't be reached without the first step and does all of it again, for
the person may have thought about it for an hour. It goes on only if

- the lock has the ID that a plan here was refused by. One that was given back or has
  changed hands is left alone, and so is an ID with a masked part;
- the root still has the backend and the workspace it had;
- no run of Overterm's has the state's turn: the lock would be its own;
- no other terraform of this user's may have it: one on the same state, in the same
  folder, in the same root of another worktree, or a `run --all` above it. A command that
  takes no lock (`validate`, `state list`) doesn't count, one that nobody knows does.

*Never* unlocked is a local state, whose lock goes with its program, nor HCP Terraform's.
The http backend is told no ID, and whichever lock is there goes (`Held::is_any`).
Neither command is stopped by whoever waits no longer. A `force-unlock` that didn't end
by itself says that the lock may be gone or not.

The question is made here too (`Held::question`), and `unlock` takes what was typed: the
root's name, whether it is production or not. A root that is only planned
(`terraform.roots`, `writable: false`) keeps its lock. It is offered only for a lock that a
plan named, to a person and never to an agent, and what isn't known (`Held::not_known`) is
said before the name is typed. A terraform of which nobody can say what state it is on doesn't refuse, but
is told of: its settings have to be worked out, or the system doesn't tell its folder, as
Windows never does. The sentence says that it can't be known, not that nobody has the lock.

Which terraforms run is read by `overterm-activity` (`terraform::running`), when it is
asked and past the sampler; a list that can't be had refuses. Of this user's it reads the
folder, the words that name a place before the rest is masked, and of the environment two
names and no other: `TF_WORKSPACE` and `TF_DATA_DIR`. Another user's aren't read, which is
said too. One in a container or on another computer isn't seen: `Lock::who` says more there.

*Later:* the empty home is a second one beside that which `lsp` gives terraform-ls. One
for both is enough.

An isolated run looks for terraform only in its own home, so no test finds the
person's. The tests have a program of their own in its place, which writes down how it
was started (`src/bin/overterm-terraform-stand-in.rs`).

### In the window (`overterm-terraform-view`)

`desktop/crates/terraform` has a panel in the sidebar, the place at the right that a plan, its
apply, an init, a validate and tests share, and the question over the window. What is true of a root, a plan or an apply
is said by the two crates above, in their words. Here it is read at the right time, off the
thread that draws, and shown.

- **The panel** (`Roots`) lists the roots of the checkout in front by their folders
  (`terraform::list`), then Terragrunt's, the modules with who calls them, and the examples.
  A press opens a root's card (`terraform::card`): its state, its workspace, its terraform,
  its notes, and Plan. It reads only while it is on screen, again when something of
  Terraform's changes, and rests between two readings. On Linux only the checkout's top is
  followed: for the rest there is Read Again.
- **A badge is a mark of the person's and nothing else**: PRODUCTION, or MAY BE PRODUCTION
  where a mark exists that can't be ruled out. With no mark anywhere nothing is said about
  it. MARKS NOT READ is said of every root while nobody knows the marks, and while one of them
  is nothing that can be read: each counts as production, so the person is asked before a plan
  and types the name for an apply, and an agent has none of the tools. The states that a mark has made production are written down
  (`terraform-states.json` among what the app remembers), so that the same state under
  another folder's name is still known after a restart.
- **One place says what is production** (`Judge`): to the card, to the questions and to the
  tools of agents, so that none of them knows of a mark, or of a state that one has made
  production, before the others do. The runs and the session are the app's as well: a plan of
  the person's and one of an agent's on the same state wait for each other, an apply makes the
  plans of both old, and an agent reads what the person has planned.
- **A plan** begins with a press and never by itself. Before the first of a production root
  in this run of the app the person is asked, with all that its code runs or reaches; and on
  any root where the repository brings its own providers (`terraform::carried`), for those
  that nobody has agreed to. Its rows are lines of one height, risky ones first, equal ones
  as one, each with its cause under it.
- **One yes to a repository's providers is for the person's runs and the agents' tools**
  (`Session::agreed`), as long as the files are the same. The question says who asks, and
  whom else the yes is for. One that was said in the editor, to providers without a
  credential, is for the editor alone.
- **An apply** is asked about in the question that `overterm-terraform-run` makes, and the
  window asks it (`Workspace::confirm`): with the name to type and the box to tick, where it
  has them. Its yes is to that question alone. All that the plan goes by is read again after
  it, and where something changed the new question stands there with a word that it is one.
  Return is a no where something goes, but in the field once the name is typed.
- **An apply is shown until its end was seen**, also one of an app that is gone: the panel
  says that there is one, whichever checkout it is of.
- **A lock that somebody left behind** is taken away from the plan that it stopped, with Force
  Unlock…, and only in the window that began that plan. Who may hold it is looked at before
  the question and again after it. What came of it stands under the plan as long as the window
  is there, and nowhere else.
- **Two plans side by side**: another of the same root and workspace, of this checkout or of
  another worktree, and asked for the same. What the newer one does otherwise is said, the
  riskier first. What is sensitive in both is named and not compared, and what one of them
  alone writes out isn't shown.
- **A lock that is held can be waited for**: Wait for It plans the same once more, and gives
  the lock 5 minutes instead of 10 seconds.
- **A row has a menu**: its address, its block in the editor (`terraform::cause::Sources`), and
  a plan of it alone or of replacing it. Such a plan begins as any does, with what is asked
  before one, and not where the root is in another workspace by now. Of what goes with all
  the rest, and of what was found changed outside Terraform, there is none.
- **Copy Summary** is a plan for a pull request's comment (`terraform::agent::summary`): the
  counts, what goes with why, and what was changed outside Terraform. Whoever can read the
  comment reads it, so it is masked as for an agent.
- **Ask Why** hands a plan, an init, a validate, tests or an apply that has failed to an agent
  (`terraform::agent::failure`): the root, whether it is or may be production, terraform's
  version, the locked providers, who has the lock, what is wrong and the last lines, each
  word masked once more. To which agent it goes is said in the window's one sheet for that
  (Something handed to an agent), with the question to be changed and the last lines to be
  left out.
  Of an apply only an explanation is asked for, and never a second one: the question says that
  a part may have been applied, with what was done, what failed and what never began by
  address, and where nobody knows how it ended it says just that. Its words are its own output
  through the plan's mask, not the plan's.
- **All that was run since the app was started** is a list (`Session::logged`), from a button
  over the place at the right: plans, inits, tests, applies and locks taken away, of every
  window and for agents too, with who asked and how it ended. It is in memory alone, with no
  more of a plan than its counts, so a line stays when its plan has been let go. What is still
  kept opens. A terraform that somebody runs in a terminal is in it too, where it writes.
- **Who uses what goes** stands under its row: what names it in its module's code
  (`terraform::used_by`), the checkout's other roots that read this state, and what depends on
  it in the state, where a person has read that in the last 15 minutes. It isn't read for
  this, and that it isn't known is said.
- **An init is asked about each time**, with all that it gets from elsewhere
  (`Checkout::fetches`): the providers with the versions that are locked, and each module of
  no folder here, those first that may be another the next time (a branch, no version, plain
  HTTP). The modules of the checkout are followed, and what can't be read is said. It never
  writes the lock file: where that is missing or lacks a provider, the question says that this
  init won't go through and is one for a terminal. Files with the backend's settings are
  chosen in the menu and given by name (`-backend-config=dev.tfbackend`); a setting itself
  can't be, for it would stand in the list of processes. No root of HCP Terraform's has one
  from here, nor one whose backend has changed since the last.
- **A validate and mocked tests run at once**, without a credential, unless the repository
  brings the providers. What is wrong is shown with its file and line. The editor's own
  validate stays where the text is.
- **A test that makes real things is asked about each time**, with what it reaches; on
  production the root's name is typed, and where `terraform.roots` says that a root isn't
  written to, none runs.
- **An agent waits for an init** of the root that it validates, 4 minutes at most. A plan, a
  drift check or a test of it isn't begun meanwhile, nobody is asked, and it is told to call
  again.
- An init that is on its way when the app quits ends with it: the quit says so and waits for
  nothing.
- **Another workspace is chosen in the card.** Those that are here come at once; the backend
  is asked for the others only when the person wants them. One that is or may be production
  says so. `terraform workspace select` goes there, which never makes one; every terraform in
  that root follows, one in a terminal too, and the menu says that.
- **State shows what is in it**: the outputs, and the objects by module, each with its values
  once it is opened, everything sensitive masked. The addresses are read first, which starts
  no provider: where the repository brings those, the values are read after a yes. It says
  when the state was written since. An agent is answered from it for 15 minutes, and not where
  it was written while it was read.
- **A new worktree's roots are got ready for validate** once New Task has made it, before its
  setup's command and its agent, which wait 3 minutes at most: `init -backend=false
  -lockfile=readonly`, with no credential, no key for git and no SSH. Nobody is asked, so it is
  only for a root that is initialised in the main checkout and gets exactly what is locked and
  called there: another version, a module that isn't the registry's or has no exact version,
  and it says why and leaves it for Init…. Never a root of HCP Terraform's. A plan there needs
  an Init first. `terraform.newWorktreeInit` turns it off.
- **An output of a state leads to what it names** (`terraform::opens`), where it isn't sensitive:
  an address of the web's opens where every link of the app's does, a cluster of EKS, GKE or
  AKS on the Kubernetes page, on the context with its address, else with its name, and a
  database's address or host in the form of a new connection. Of a database's address no user
  and no password is kept: the person types them in the form. Where no context is, the page
  says the command that adds one, which is never run from here, and goes there once it was. A
  feature that is off in the settings isn't offered. *Later:* a variable of the API client's
  environment: `Around::go_to` is the place.
- **Every checkout's roots** (`EveryRoot`) is a page over the window: the roots of all
  checkouts that a tab of any window is in, 16 of them, with what the app knows of each: its
  mark, where its state is, whose state it shares, and the last plan or apply. It reads as it
  is opened, when it is told to, and when a mark changes. Return shows a root in its panel,
  in the window that has it; the other keys begin there what the panel begins.
- **The switcher** goes to a root by a few letters, over the same list. Terminal in Terraform
  Root… opens a plain shell in the folder of the one that is chosen; Plan and Copy Summary are
  commands too.
- **Check Drift** is a plan that only looks; what it found stands over its rows in words, and
  Accept writes the state alone, through all that an apply is checked by.

#### In a review

`ReviewedRoots` is a section over a review's files: the roots that would do something else
for it, production first, each with why (a file of its own, or a module that it calls,
through others too). The rules are `terraform::review`'s.

- **It reads while its review is on screen**, and `gh` is asked nothing where neither a file
  of Terraform's nor one in a root or a module has changed.
- **A plan is of the review's head or there is none.** The checkout at its commit is looked
  for among the repository's worktrees; one that has only the branch is said to be at
  another commit, and nothing is planned there. The branch of a pull request counts only
  where `gh` says that it is this repository's. Just before the plan the commit is read
  again, and a file that isn't as it was committed refuses it, by name. What git ignores
  isn't among those. A branch's own review plans what is there.
- **Each plan is asked about**, on any root: whose code it is, and all that it runs and
  gets, with the module that does. The yes is to that: it is read again after it, and where it
  is another by then the person is asked again.
- **Post to Pull Request…** shows the comment to the letter and what is left out of it, with
  why, and runs `gh pr comment N --body-file -` only after a press on Post. Return is a no. Only
  whole plans that were begun by the person at the pull request's commit, with nothing
  uncommitted, are in it; which commit a plan is of is written down as it begins
  (`Shared::stamps`), so an agent's isn't posted. After the yes all is read again, `gh` too.
- The comment is the masked summary, in a fence longer than any run of backticks in it, with
  nothing outside it that GitHub acts on, and cut to its size, which is said.

*Not there:* Check Out in a New Worktree…, and an apply's result as a comment. *Not tried:* a
real `gh`, or a real pull request.

### In the editor

`terraform` in the app joins the two that only read, `fmt` and `validate`, to the
files that are open. The editor knows no Terraform: it has a place for a program
beside the language server (`Helps`, `EditorPane::set_found`), which formats a text and has
something against it. How a folder stands is said in a bar under the text (`terraform/bar.rs`
in the app), which the document draws and no other file has.

- **Format Document is `terraform fmt`**, one step to take back, with the caret where
  it was. The text goes to it and comes back; no file is written.
- **A save formats** (`terraform.formatOnSave`) only where the whole checkout passes
  `fmt -check` already, or the first save of a line would change the file. That is
  asked once as a file is opened, and again when a person formats or validates. Of a
  home folder that is a repository only the file's own folder is asked about.
- **A save validates**, where no language server runs for the file, and Validate
  Terraform does so by command, having saved what isn't. What it found stands at its
  lines among a server's problems, until the text is another. How the folder stands is
  in the bar; a press on what is wrong goes to the first of it, in whichever file.
- **The bar** has the folder, Validate, Format, and whether a save formats there. With
  errors it has Ask Why…, which puts together what the place for plans would
  (`why_invalid` in `overterm-terraform-view`, secrets masked) and shows it before any
  agent is asked. A press on one of its buttons gives the keyboard back to the text.
- **What a test found stands at its lines** (`terraform/tested.rs`), whoever ran it: the
  session tells of each test that is over (`Session::ended_tests`). It is there until an
  edit or the next test of that root. A file that was written after the test began shows
  none of it, nor does a text with something unsaved; a test that was stopped marks nothing.
- **Providers that came with the repository aren't started unasked** (`carried` in
  `overterm-terraform`).
  Validate starts the programs in `.terraform`; a save is a person's word for those
  that their own init fetched. Where git tracks anything of that folder, by whatever
  name the disk takes for the same, in a submodule too, or doesn't answer, a save only
  says so in the bar. The same goes for what an init took from the repository's files:
  a link in `.terraform` is what it leads to, and a root's own `terraform.d/plugins`
  counts once there was an init, which leaves a copy of one that is packed. Where a run
  gets the person's variables (a plan, a test with real things), what terraform's settings
  name counts as well: `dev_overrides` starts any program without an init, and an init takes
  what a `filesystem_mirror` has. Those are the file that a variable names, or the person's
  usual ones (`~/.terraformrc`, `~/.terraform.d/*.tfrc` and `*.tfrc.json`, OpenTofu's too, on
  Windows in `%APPDATA%`), in the home that the run gets. They may hold credentials, so nothing
  is kept of them but these places, and `credentials.tfrc.json`, which holds nothing else, is
  never opened. Settings that are a file of the repository are said by themselves. Not found over a whole checkout: a submodule with
  `active = false` whose files are there all the same, and a link in a root that git
  doesn't have.
  The command asks, once for what is there: another file, or one written over, is asked
  about again, also one that came while the question stood. Their yes is kept until the
  app quits. Pressed during a save's validate, it validates once more after that. Without a repository nobody
  brought them.
- **terraform-ls waits for the same yes** (`Terraforms::may_start`): it starts the
  providers too, as soon as a file is open, and those of every folder in the checkout,
  so all of that is looked at, each time a file is opened and once more after the yes.
  The foot says that it waits, and a press there asks. While one may run the checkout is
  watched (`follows.rs`), git's index with it: where such a provider comes or changes,
  the server is ended at once with all it started, and waits again
  (`Servers::hold_providers`). A folder that can't be watched whole, or is a home folder,
  is looked at once a minute. It runs the terraform of `terraform.path`. For the servers of
  other languages, whether a project is trusted is still to be decided.
- **A folder that needs an init is said to**, and not looked at again with each save.
  A button opens a terminal in it with `terraform init` typed and not run: it fetches
  programs, so nothing here ever starts one.
- `terraform.path` is the program, `terraform.enabled` switches all of it off.

What the Swift editor has besides: the file's root and its plan, tflint and the like,
the provider's documentation for a block, and a definition by the module's own index where
terraform-ls isn't installed. Its bar has buttons for the first three and for Test, which
here are in the panel.

### A plan, an init, an apply: what a run is

A run works in the root's folder, with the person's variables but for what changes a
command unseen, and only its exit code says how it ended: a plan that failed may have
written a plan file all the same.

| | macOS | Linux | Windows |
|---|---|---|---|
| a plan, an init | a child in a group of its own | the same | a child in a job |
| if the app is killed | the warden ends it | the same | the system ends it |
| stopped with | an interrupt to its group | the same | Ctrl-Break in its console, an interrupt to a Go program |
| the plan between two runs | an open file without a name | the same | a file nobody else can open, deleted with the app's handle |
| given to `show` and `apply` | as descriptor 3, `/dev/fd/3` | the same | the path of a copy that nobody can change |
| an apply | in a session of its own | the same | in no job, with a console nobody sees |

*Built are* the plan's and the init's lines, their turns, their stream, their end and
the plan's file, what is in a plan (`long`, `turns`, `heard`, `ending`, `plan_file`,
`show`), the apply (`apply`), and what is kept of all runs until the app ends
(`session`): the last plans of a root, its last test, what a person has read of its state.

**What it says is read as it comes.** The thread that reads terraform's stream makes
messages of it; who shows them takes all there are and asks again when it has drawn
them. Where nobody asks for long, the oldest go and are counted. The errors, the counts
and who holds the lock are kept for the end (`Told`).

**One run for a state at a time.** A state is its backend and workspace, not a folder:
two worktrees may share one. The second run waits, and says for whom
(`Waiting::behind`). Its turn is over when terraform is gone, not when nobody waits for
it any more. Everybody else is kept out by terraform's own lock, which is always taken.
Where the settings don't say which state it is, the folder stands for it.

**Inits with one plugin cache go one after the other too** (`TF_PLUGIN_CACHE_DIR`, by the
folder it really is): Terraform's documentation doesn't promise that the cache stands
several at once. *Not seen* is a cache that the person's CLI configuration names
(`plugin_cache_dir` in `~/.terraformrc`). Of that file Overterm asks only whether it is
there and never opens it, for it may hold credentials.

**Not run at all** is a root of HCP Terraform's, one whose backend changed since init,
and one whose selected workspace isn't there any more: terraform would make it, and plan
everything anew in it. Nor is a root of OpenTofu's (its version pinned, its registry in the
lock file, a `.tofu` file) by a program of another name than `tofu`: terraform doesn't read
`.tofu` files, and a plan of the rest destroys what stands only in them. The backend is asked for its workspaces, unless the one that is
selected is `default` or a local folder.

**The plan file** holds every secret in the clear. terraform writes it into a folder
made for this one run, this user's alone. The run over, it is opened, hashed
(SHA-256), and its name removed: from then on the open file is the plan. So what is
applied is what was shown, nobody else reads it, and no crash leaves one behind.
Every reader reads it by position: `/dev/fd/3` shares its place in the file with the
descriptor on macOS, and is opened anew on Linux. Windows numbers no descriptors, and
terraform has to be told a name. The same three things hold there by other means:

- *Between two runs* the app has the file open, shares it with nobody, not even for
  reading, and has it marked to go with the handle. The system closes an app's
  handles however the app ends.
- *For a run* it writes a copy into the run's folder and opens it so that others may
  only read. While that handle is open Windows lets nobody write to the file, delete
  it or put another in its place, the person's own programs neither. Only then is it
  hashed and compared. terraform inherits the handle, so it stays so when the app dies
  a moment later: what the name leads to is what was hashed.
- *Weaker* are two things. While terraform runs, a program of the same user can read
  the copy; on Linux it can too, through `/proc`. And an app killed in the middle of a
  run leaves the copy until the next start removes it.

**A stop is one interrupt**, after which terraform finishes what it is at, gives its lock
back and takes away what a test made. It has all the time it takes: a cluster can need
more than an hour, and cut off, it stays, costs money, and no state knows of it. A second
interrupt would do just that, so a stop sends none, however often a person presses. The tests have
a program in terraform's place that writes down who has interrupted it (`stops`): the app,
once, whichever run it is, with a launcher and without one.
`Stopper::ending` says since when it ends, which test files aren't done and what
terraform has given up on, also after nobody waits for the run any more.
`Ended::was_cut_off` says when it didn't end by itself.

**A person may cut it off** (`Stopper::cut_off`), which nothing does before it was
stopped: that would be the first interrupt. `Ending::if_cut_off` is what they read
before: that the state stays locked in their name, or that what the tests made stays and
costs money, and which files aren't done. Then terraform has its second interrupt, says
what is still there (`Told::left`), and is killed if it hasn't ended twenty seconds
later. After a kill nobody has that list.

So a run ends for its caller in one of three ways: by itself, cut off by the person, or
let go. `Ended::left_behind` says of the last two what they leave, in words for the person.

What becomes of a run with the app:

- *The app quits:* a plan, and a test with real things, get their interrupt and have what
  the quit has. Then they are let go, not killed (`Outcome::LetGo`): terraform still runs
  and may yet give its lock back. An init and a mocked test are ended, for nobody would
  miss what they leave. A person is asked before that (*What closing asks*, below).
- *Its plan* has no place to go to: the run's folder goes before the app does. Where it
  couldn't, or terraform was writing at that moment, the plan stays, every secret in the
  clear, until the app starts again (`Runs::clear_plans`) or makes its next plan. A
  folder has the name of the app that made it, and one that still runs keeps its own.
- *The app crashes:* it is interrupted and two seconds later ended, on Windows at once.
  **The state may then stay locked in the person's own name.**

**A plan is applied in two steps**, as a lock is taken away. `Session::ready` looks at
everything and says what the person is asked; from there alone `Ready::apply` goes on, with
what they answered, and looks at everything again. No agent has a tool for either.

- *What refuses a plan* (`unfit`): the person has marked the root as one that is only
  planned; the plan ended with an error, isn't applicable, wasn't understood whole, was
  made with `dev_overrides`, or holds a part of the changes only and it is production. A
  part is one by what was asked for too (`-target`): an older Terraform doesn't say so in
  the plan.
- *What has to be as it was* (`Moved`): the folder, the program by its size, time and
  version, the workspace, the backend, the lock file by its bytes, and every variable, of
  which only the names are said. The lock file, the program and the code are compared
  before and after the plan too: what changed meanwhile, came or went leaves a plan that
  can be read and not applied.
  Swift looks into the plan's zip for it. That needs a reader of zips and says no more:
  terraform itself refuses a lock file that isn't the plan's.
- *What makes it old* (`Old`): half an hour (the setting is the caller's), other files, and
  a state that was written since, by an apply of ours or a terraform in a
  terminal (`Session::typed`, below). Terraform sees the last by itself,
  and the others not. The files are the root's and its modules', code and values, told by
  what is in them (`Contents`): one that is moved in keeps an old date, and one that is
  written again as it was is the same. *Not noticed* is a file that the code reads itself,
  by `file()` or as a template; of what lies outside the checkout, or is beyond 64 MB,
  only the size and the date count.
- **A write in a terminal makes plans old** (`desktop/crates/app/src/terraform/writes.rs`),
  as it begins and once more as it ends, and is listed with the app's own runs. Two tell of
  it. *The processes below a pane's shell* say which state it is: the folder, `-chdir`, the
  workspace and `TF_WORKSPACE`; a script's and an agent's are seen by that too. *The line that
  the shell marks* tells of one that was over before anybody looked. Every plan of that state
  is old, by whichever root. Where nobody can say which state it was, every plan of the
  checkout is: a line alone (a variable of the shell's isn't in it), an environment that can't
  be read, `TF_DATA_DIR`, a backend with settings that aren't in the code, a workspace that is
  taken away, a state that is moved, and all that Terragrunt runs. The processes are read
  every 2 seconds, and only while something runs in a pane whose checkout has Terraform's
  files. *Not noticed* are one in another terminal than Overterm's, one that has left its
  pane's processes before it was seen, and one in a container or behind SSH that no line
  names. A test and an unlock write no state, and make nothing old. *How it ended* is said
  where the shell says it of that command alone; of one in a script, an agent's, or one whose
  pane was closed, nobody knows, and the list says that (`Went::NotSaid`), never that it went
  well.
- *The plan's own bytes* are compared last, as they are handed to terraform. A plan is
  applied once: whoever applies it takes it out of the session.
- **A yes is to the words that were shown.** `Question` has all of them, and if the second
  look would ask another one, it is asked again. The root's name is typed on production,
  for a destroy, and where everything would be made though a state should be there. That
  a newer Terraform takes the state along is a sentence of its own to agree to. A root that
  was marked as production since the plan is planned again. The mark is asked for last,
  and once more right before terraform is let go: what is looked at before that asks the
  backend and starts a program, and a person can mark a root meanwhile.
- **No two applies of Overterm's are at one state**, whichever of its apps has them: a
  backend may have no lock. Within one the line belongs to the session, not to the
  variables that a run has. Between two each sees what the other has written down: it is
  looked at with everything else, and again after an apply has written itself down and
  before it is let go, so of two that come at the same moment not both go on. For
  somebody else's lock it waits ten seconds, and the question says so. *Not seen* is an
  Overterm with folders of its own, as the one that is worked on has. A marker that can't
  be read blocks, for nobody can say whose state it is about. A home may be shared by two
  computers: the marker names its own, by the system's id, no other one takes it over, and
  it blocks with that computer's name until its outcome is there. A computer may be gone,
  or be another one by its id since a backup was restored. Then the person says so, asked
  with its name and the time, never by age alone (`Session::its_computer_is_gone`), and
  the apply is one whose end nobody knows.
- **Where the settings don't say which state a root has** (`pg`, `consul`, `oss`), the same
  folder has the same one, and the same root in another worktree probably has. The question
  says so. It refuses only while an apply runs there.
- **Nothing is applied while the last state couldn't be saved** (`Unsaved`). Terraform
  leaves it in `errored.tfstate` in the root's folder then, and says itself that another
  apply forks the state. Where it can't write that file, it prints the whole state, and
  that is the only copy there is. So what was printed counts for more than the file, and
  either is believed only when it is a whole state: a disk that is full leaves a piece. That
  is said to be broken, and that nobody is to push it or to delete it yet.
  What terraform has said may be cut short on such a disk too. Where it failed and gave no
  reason, or a line is broken, the state *may* be unsaved, and it is said like that, never
  passed over. So it is where nobody knows how terraform ended and its last words, which
  come once the state is saved, are missing. All of this blocks the state itself, from
  every folder and for every Overterm, until the person says that it is saved
  (`ApplyRun::state_was_saved`), which isn't taken while an `errored.tfstate` still lies in
  the folder. What was printed stays for a week after that, for they may be wrong. What has
  become of a state is written beside the marker as the apply ends, and until it is, the
  apply goes on for everybody else. The words are Terraform's own, by its source at 1.17.3,
  and are told before anything in them is masked. *Not seen* is an `errored.tfstate` that a
  terminal has left in another worktree.
- **The way back was gone with the real one**, as a person is told it. The state of a `local`
  backend is a file on the same full disk, and is cut as well: Terraform pushes nothing into
  what it can't read, so that file is put aside first. `http` has no workspaces, and
  `workspace select default` fails there.
- **A file that no apply has claimed is given no command**, and no workspace is named for
  it: an empty one takes any state that is pushed to it, and its next plan manages or
  destroys what isn't its own. An apply claims it only where terraform said that this state
  wasn't saved and no other apply was in the folder, for two workspaces write to the same
  file. Of any other is said what it says itself: lineage, serial, how many resources.
- **An apply never waits for its turn**: by then the plan would be old. What waits behind
  one, a plan, has heard that the state was written before it starts
  (`Progress::was_overtaken`).

**The apply outlives the app**: one cut off in the middle leaves things that nobody has
written down. In this order:

1. A folder of its own, this user's alone, and in it the files its two streams go to. A
   pipe would end it with the app.
2. It is started held back, with a launcher in front (`Processes::hold_launched`): it has
   a number and hasn't begun.
3. The marker is written: the launcher with its start, which run of the computer it is,
   the root, the workspace, the state, the time. No variable and no value. If that fails,
   nothing is let go.
4. It is let go. An app that dies before this leaves nothing that runs. The launcher
   writes down that it is about to start terraform before it does, so the next app knows
   that nothing had begun.

The marker and the launcher's word on how it ended lie among what the app remembers, for
the temporary folder may be empty after a restart. The streams are in the temporary one.
**The marker's name has the app in it** (`<apply>@<app>.json`). To take an apply over from
an app that is gone is to rename its marker, and of two that try one can. An Overterm that
runs keeps its own; when it ends, whoever is there takes them over, and doesn't have to be
started for it (`Session::find_applies`, for as long as the app keeps what that returns;
to drop that waits for no one who is told).
The folder of the markers is watched for that, and looked at every two seconds only while
another app has some. All of it is deleted once the person has seen how it ended
(`ApplyRun::seen`); until then every start tells them.

The app that started it and the next one follow it alike, by reading the file as it
grows. **It went well where the exit code is 0 and terraform has said what it did**, which
it does last, once the state is saved. 0 alone may be a script's that never waited for
terraform, or a full disk has cut the words short: then how it ended is *not known*. So it
is where there is no exit code, for the launcher or terraform was killed or the computer
restarted, and after a crash, by any code but 0 and 1. That is never said as "failed" or as
"went well". 1 is a failure that terraform has said, but for one: it lets go of the state's
lock last, and where that is its only error, the plan was applied and the state is saved
(`ApplyHow::StillLocked`). The person hears that the state may
still be locked, and to plan again, for then terraform names the lock. On a full disk the
launcher can't write the code down. An app that has started it sees the code that the launcher ends with itself; the
next app doesn't know, and on Windows no app, where a killed launcher may end with any code.
That it never began is said only where the launcher hadn't written down that it was about
to start it, or where an interrupt ended it before it had said a word: terraform hears
interrupts before it says anything.

That the summary comes once the state is saved, and never where it isn't, is asked of the
real one by `tests/runs/real.rs`: `OVERTERM_TF_TESTS=1 cargo test -p overterm-terraform-run
--test runs real::`, with `OVERTERM_TF_TEST_TERRAFORM` or Homebrew's. It fetches no provider
and reaches nothing but a server of its own, which is slow to save or refuses to. Held so by
Terraform 1.17.3; *not tried* are OpenTofu, and a backend but `local` and `http`.

**What was started may not be terraform**: a script of the same name that starts it and
waits dies of the interrupt that terraform still tidies up after. The launcher finds the
real one by its name and waits for it. How that ends nobody can know. A second interrupt
meanwhile is for that one: on Windows the launcher still hears it, and presses the key in the
real one's console, for the group that the script led. *Not seen* is that
script's terraform once the launcher was killed too.
**A script that ends and leaves terraform at it** hasn't ended the apply. The launcher names
who is left. As long as terraform hasn't said its last words, what it did or why it failed,
and one of them has its name, it is followed on, its state stays held for every Overterm, and
quitting asks. What the script ended with says nothing of it: its own summary does, or nobody
knows. Once those words are there it is over, for a provisioner may leave a program of that
name too. That one is named, and holds nothing.

**What it leaves running goes on**, and is named at the end: a tunnel or a server that a
provisioner has started on purpose. Only terraform's providers end with it, and of those
not one whose parent goes on. Where the launcher was killed, whoever follows the apply ends
the providers that it has seen while terraform ran, each by its number and its start.

**An apply is never killed.** A stop is one interrupt. That it was sent is written down
before it is, or the first press in the next app would be the second one. In an apply's
first moments a stop waits until the launcher has written down which process terraform
is: before that it would be lost. After terraform's end the launcher still looks who is
left, for a second at most, and hears nothing: one that is pressed then waits for that and
is answered with the end (`Stop::Over`), and the apply doesn't count as stopped. Where it can't be written down, as on a full disk,
nothing is sent and the person is asked (`Stop::NotNoted`). A second is `ApplyRun::cut_off`, after its words, and is
written down as well.

**An apply found again** has lost the plan's marked values, so what may hold one is held
back: a provisioner's output and an error's words, its summary too, for some providers
put a whole statement of SQL there. What happens to which address is shown, that there is
an error and where, those of terraform's own summaries that are the same each time, and
how much was held back. The rest has a call of its own (`ApplyRun::all_it_said`), which
masks what looks like a secret, after a warning (`IF_SHOWN`). It is for a person's press:
no agent, no copy and no log may use it. *Digests of the values on the disk* would let the next app mask
them, as Swift does, and are left out on purpose: a password of a few letters, or one from
a list, is found from its digest in no time, whatever is mixed into it, for that would lie
beside it. A plan's folder is gone with its app so that nothing of its secrets is left.

*On Windows* four things are other:

- The plan is a copy in the apply's folder while it runs, which a program of the same user
  can read, and the question says so. The launcher deletes it. If that was killed, the
  next start does, or whoever sees the end.
- With the launcher gone, killed or with a script before terraform, nobody can interrupt
  terraform any more. `ApplyNow::out_of_reach` says so and names its process, for a Stop that
  is grey: one that can be pressed would look as if it had been sent. Whether it runs is
  known by the process that the launcher has written down, and where it couldn't, by the
  copy: terraform has it open, so as long as that can't be deleted the apply isn't over.
- A stop is heard only in the logon that the apply was started in. From another one it
  isn't, the person is told, and it counts as not pressed.
- In a job that lets nobody out it ends with the app. The question says so, and the one
  before quitting puts it first.

*Not known:* what becomes of an apply when the person logs out.

**What closing asks** (`overterm_terraform::closing`), as decisions alone. A terraform in a
terminal dies with its pane at once, its lock stays: where it writes, the person is asked
whether to interrupt it, to close anyway or not to, whatever they have set about closing.
An apply of ours is asked about when the app quits, though it goes on: which root, since
when, and that it is found again. So is a test that makes real things. All of it is one
question.

### What an agent may ask (`overterm-terraform-agents`)

`core/crates/terraform-agents` has Terraform's tools for the bridge, fourteen, with the
names, words and arguments that Swift's have (`Tests/Answers/bridge/tools.jsonl`). It asks
the app for three things (`Host`): the checkout of a pane, what the person has marked, and
the terraform they have set.

- **Production is what the person has marked**, and an agent neither plans it, nor checks
  its drift, nor makes real things there. It may read a plan that the person has made.
- **A plan is asked about the first time**, for a root, its workspace and its backend, and
  again once the code runs or reaches more than was agreed to (`Checkout::risks`): a
  program that is started, an address, another root's state, a provider, a file that
  couldn't be read. The modules that init put there count. What is there is read again
  after the yes, for an agent may write while the person reads. *Between that reading and
  terraform's own* lies a moment that nobody can close.
- **No word of a line is the agent's.** It names a root, a file or an address. A path leads
  only down from the checkout's top (`Checkout::open_file`, `named_folder`), and an address
  is looked for in what was read.
- **Providers start for an agent without a credential**, and only by the lock file that was
  committed. That is told by its bytes against `HEAD`: git can be told to say nothing of a
  file that has changed. An agent may commit a lock file of its own, so where it isn't the
  base branch's, now or where this branch began, a person is asked once for that root and
  for what stands in it: which version is another, which provider is new, or that the
  hashes are others. A plan and a test with real providers have it in their own question.
  With no other branch to compare with it is asked as well. **Programs that the
  repository itself brings**, a `.terraform` that git tracks, are named in the same
  questions, whatever the lock file says of them. *Not noticed* is an agent that
  moves the base branch too, `origin/main` in this repository.
- **A plan that an agent has saved** is copied and then read, so that it is the file that
  was looked at.
- **A state** answers from what the person has read in the last fifteen minutes. The agent's
  own reading takes a state that is a file of the checkout and no other, and an object of a
  production root isn't shown.
- **A test with real providers is asked about each time**, runs on a root whose state is
  elsewhere only where the person has said that it may be written to, and never on
  production. Both are looked at again after the yes. One that is mocked runs at once.
- **What it reads** is written from `agent::ForAgent` alone, and the bridge masks it once
  more. A run is told only to an agent of the same checkout, and a plan is compared only
  with those of the same repository's worktrees.

**An agent is started without Terraform's writes where a root is production.** The rules
are data in `core/crates/agents` (`guards::terraform`), beside those for a force-push and
the like: apply, destroy, import, refresh, test, all of `state`, a workspace deleted, and
the flags that ask nobody or move a state, for terraform, tofu and terragrunt, in a
folder, after flags, after a variable or a program that runs them. A plan and all that
only looks stay the agent's. Claude Code, opencode and Gemini CLI take such rules for one
start; Codex and pi take none, and their pane says so. It holds an agent off and is no
wall: a script or `make apply` gets past it. *Not seen in a running agent*: whether Claude
Code's rules fit as its documentation says.

Where it applies `Guards` says, in `terraform-agents`, and it fails closed: as soon as
anything is marked, a checkout is guarded until all of it was read and nothing there is
production, under the marks that hold now. Every checkout is guarded while the app hasn't
read what is marked, or can't (`Marks::NotRead`), which isn't the same as nothing marked:
then nothing is read and nothing is guarded, whatever a root is called. `Guards::look`
reads a checkout and belongs before each start, on another thread, for another branch may
have what this one hadn't; `Guards::applies` answers at once by what was read. A root
counts in whichever workspace it is marked, for an agent may select another, and by its
path and what its files name whatever it is taken for, for an agent can make a module of a
root by calling it. *Not seen* is a workspace of a backend elsewhere that is marked and not
selected, and what a `terragrunt.hcl` says.

*Not as in Swift:* a question doesn't say whether the commits are the person's own;
`tf_plan_resource` names what forces a replacement but doesn't follow it to the line of a
variable's file; `tf_why` has no lines of a log and knows of no init, since the session
keeps neither.

## A list of resources (`overterm-resource-list`)

`desktop/crates/resource-list` is the list of a page that shows many of one
kind: processes, pods, containers. It knows none of them. The page keeps a
`Listing` (the columns, the sort, what is chosen, the scrolling) and says by
the trait `Lists` how many rows there are, what each is called and what a cell
shows; `list` draws it inside the page's own view, and `key` takes the keys
that the page has no use for itself.

- **Rows are told by name, never by place.** What is chosen stays chosen while
  the rows are sorted again; once the row is gone, the arrows go on from where
  it was. A row without a name is a heading: no key stops at it.
- **Nothing is copied into the list.** It asks for the rows in sight, and of
  those for the columns in sight.
- **The first column is the name.** It stays while the others go sideways and
  takes the room that they leave, until the person gives it a width. A title
  sorts, its side drags the column wider, two presses there put it back, and a
  right click offers the columns. `Columns::kept` and `restore` are for a page
  that remembers them.
- **The order is held while the list is worked** (`Hold`): sorted by what each
  uses, the rows move with every reading, and a press would hit the one that
  came under the pointer. The page asks `holds` before it shows another order,
  shows the new readings in the old one (`held`), and lets go at `ends`.
- **No letter is the list's but `m`,** the row's menu (⇧F10 too). A page that
  has another use for it takes it before it calls `key`.
- **The detail beside the list** is `with_detail`'s: the list keeps 320 points,
  the pane has 320 to 640, its edge is dragged, and two presses on it put the
  width back. `Detail::wanted` is for a page that remembers it.

## What runs on the computer

`core/crates/activity` (`overterm-activity`) is Activity with no interface: what
runs, which pane and checkout it belongs to, what it uses, which ports it holds,
what was left behind, and what may be done to it. `cargo doc -p
overterm-activity --open` has all of it; its front page says which module does
what. The Swift app decides what is shown and asked.

- **Nobody looks, nothing is read.** There is one `Sampler` for the app.
  Whoever looks holds a `Want`; one reading serves them all, and with the last
  `Want` dropped its thread ends. A question (`census`, `look_up`) is answered
  by the last reading while that is young, else by one made on the thread that
  asks.
- **A process is its number and its start** (`Id`). Whatever is read of it is
  checked to be of that one, and so is whatever is sent to it, just before, by
  `Signals`: the only way out of this crate to change a process. It sends
  nothing to the system's first processes, to Overterm, to another user's, or to
  one that runs another program than the person was shown.
- **A command line leaves through a `Masker`**, which the app passes in, or not
  at all: `RawArguments` prints nothing and is wiped. What is taken of it before is
  named: which agent it is, what a write does, which places a terraform is about.
- **Of an environment six names are read** (`origin::NAMES`, `terraform::NAMES`), and
  nothing says that it has another.
- **What isn't known is said so**, and never 0: `Option`, "Unread", "Unknown".
- **What a process may be asked is a table** (`policy`), what the person is asked
  is another (`question`); each case of them is a test. Kill always asks.
- **Everything is tested over a made-up computer** (`made::Computer`), the rules
  of all three systems on each of them. What the systems really say is tested
  with children of the tests' own. No test touches another process.

| | macOS | Linux | Windows |
|---|---|---|---|
| read by | `sysctl`, `proc_pidinfo`, `proc_pidfdinfo` | `/proc` alone | one `NtQuerySystemInformation`, `GetExtendedTcpTable` |
| memory shown | the footprint, as Activity Monitor | resident without what is shared | the private working set, as Task Manager |
| others' processes | names; no use, no words | use and names; no words | use and names; no words |
| others' listeners | `nettop`, every 10 s while asked for | with the user, not the process | with the process |
| a process's folder | yes | yes | no: it is only in its memory |
| energy, wakeups, who keeps the computer awake | yes | no | no |
| a process's disk use | yes | one's own | yes |
| Suspend, a group's signals | yes | yes | no: `Kill` alone |
| Run in the Background | yes, and back | no: only a new priority, and that not back | yes, and back |

**What was left behind** is known by marks in the environment that every
program of a pane inherits (`OVERTERM_TAB_ID`, `OVERTERM_RUN`), never by its parent
or by Windows' job: a server put in the background by a `bash -c` that is over
has no parent any more, and Git's bash on Windows starts each program outside
of the job and through a process that is gone at once, whose number may be a
stranger's by then. Of an environment these names alone are kept and the rest
is wiped. Where one can't be read (an administrator's program on Windows, one
of the Mac's own), nothing is guessed: it isn't listed as left behind, and the page
says how many there are of it (`Summary::untold_words`).

The app gives each pane its marks in one place (`Panes` in `app`), by a name that
no pane had before, of that run or another. **Whatever else a pane's programs are
to find in their environment is added there**, for each pane (`Launch::variables`):
the terminal drops every `OVERTERM_…` that the app itself was started with.
`TerminalPane::root` is what was started in it, and `system::id_of` has the name
by which readings know that.

**Git's own programs on Windows are among those that don't say.** They are built
on Cygwin (as MSYS2's are), whose programs hand their environment to each other in
a way of their own: when Git's bash starts `sleep`, `ssh-agent` or a script's
`sh`, Windows is told `PATH`, `MSYSTEM`, `SYSTEMDRIVE`, `SYSTEMROOT` and `WINDIR`
alone, by which such a process is known (`Markers::read_wide`). A program that is
Windows' own (`node`, `python`, `cargo`) gets all of it, also from a script that
doesn't say.

Windows has no call for another process's environment, so it is read out of
its memory (`ReadProcessMemory`), of this user's programs alone. Security
software may take an interest in that.

Beside `ps`, `top` and `lsof` on a Mac with 857 of this user's processes, and
`ps` and `ss` on Linux with 89, everything was the same: parent, start, nice value,
threads, resident memory, footprint (to the megabyte that `top` rounds to),
processor time (to the hundredth of a second that `ps` rounds to, on Linux a
second), and every TCP listener. `… --example measure_activity compare`
writes the columns for it.

In release, on an M1 Max with 1,240 processes and on a Core i7-6700 of 2015
with Linux and 318; the last two rows on the M1 Max:

| | M1 Max | Linux |
|---|---|---|
| The first reading, with every name | 110 to 140 ms, 3.7 MB held | 48 ms, 0.8 MB |
| Everything, as a page asks every two seconds | 7 to 8 ms | 16 ms |
| The panes alone, as a window asks | 1.0 ms | 7 ms |
| Whose each is, and the rows | 1.0 ms | 0.2 ms |
| The lists, after a sort or a filter | 0.3 ms | 0.1 ms |
| Sampling: a page; a window; nobody | 0.6 %; 0.2 %; 0 of a core | 0.8 %; 0.4 %; 0 |
| 2,000 made-up processes: read; rows; lists | 1.6 ms; 2.0 ms; 0.7 ms | |
| 10,000 | 14 ms; 10 ms; 4 ms | |

An hour's history holds 1.3 MB for 2,000 processes and is kept under 4 MB
however many there are: with 10,000 the 3,300 that did most have one.
`cargo run --release -p overterm-activity --example measure_activity` says them
again; `… cpu` takes four minutes.

Later: systemd's user services on Linux, as launchd's jobs are on a Mac; which
processes make one app, on Linux and Windows.

Later too, on Windows alone, for Git's own programs. Which console a process has
(`NtQueryInformationProcess`, class 49, undocumented) would put `vim` and `ssh`
under their pane while its tab is open, for one more call a process and none of
its memory. One reading as a tab closes, with the number and start of all it saw
there in a small file, would find what outlives the tab. The first has to be
tried on a real Windows machine before anything is built on it. `ssh-agent`,
which leaves its console, stays among those that don't say.

### The page (`overterm-activity-page`)

`desktop/crates/activity` draws it over the core's `Census` and `Page`, in the
list that others use too (`overterm-resource-list`). What is counted, how rows
are grouped, filtered and worded is the core's; the page keeps how the person
has it.

- **It reads while it shows.** Its `Want` lives from `set_shown(true)` to
  `set_shown(false)`; paused (`Z`) or turned off in the settings there is none.
  Off screen it holds no reading either, only the columns, scopes, filters and
  folds.
- **Rows are made off the window's thread** (`making::Job`), one job at a time:
  what comes meanwhile is made after it, once. A reading that didn't change and
  a list that did use the last `Census` again.
- **Held, a reading still counts.** While the person works the list, the next
  page goes into the order that is shown (`Page::held`); the one it should have
  is kept and taken when the hold ends. What the person asks for, a sort or a
  filter, is never held back.
- **Each section has its own** filter, scope, columns and choice.
- **Led to a process** (`reveal`), nothing hides it: the filter goes, the scope
  widens where it must, what is above it unfolds.
- **From a process to elsewhere** (`leading.rs`): its program and folder in the file
  manager, a terminal there, its tab's Tab Info, `sample` and `lsof` in a new tab. They
  only read, so nothing is asked. The list is written as CSV from what is drawn, the
  commands masked as they are there.
- **Ask an Agent** (`a`, `asking.rs`) is about the one process that is chosen, else about
  the rows that are, else the list. Only agents of the process's own checkout are told its
  command, folder and tab; a list crosses checkouts, so everybody is told its names, pids,
  use and ports alone. The words are the core's (`brief`).
- **Other views lead here with a `Link`** (`links::show`): a tab, a process, a
  port. The page is opened if it isn't there. What was seen elsewhere a moment
  ago may be in no whole reading yet, so only a reading newer than the link says
  that it is gone; a key, a choice or another filter ends the waiting.
- **The switcher lies over any tab** (`switcher.rs`; `Workspace::lay_over`, for
  others too). It is read until its rates are there and then no more, so that a
  list one chooses from doesn't move. What it frees or stops is asked about over
  that tab; and what isn't done, or runs on after all, is said in a box, for the
  page isn't there to say it on.
- **What a system can't tell is a dash** or a sentence, never a zero.
- **One row is looked at closely** (`Closer`): of a process its command, where
  it belongs and why, its tree, ports, files and the last quarter of an hour;
  of a port who has it, or a sentence that says how far that is known. It is
  made with the rows; only that process is read at `Level::Focus`, and only
  while the detail shows. Its open files are read when asked for, once.
- **What others listen on is asked while Listening shows** (`Reads::sources`,
  one for the app): on a Mac a program of the system's, every ten seconds, and
  never with `activity.otherListeners` off.
- **A verb is one list** (`verbs::offers`): the menu, the buttons beside a
  process and the keys have it in common, and what can't be done says why. What
  may be done at all is the core's `Policy`.
- **A verb reads three times** (`doing`): the list showed the process, it is
  read again when it is asked about and once more after the yes. It is sent to by
  the number and the start that were asked about; one that ended, or that falls
  under another rule by then, gets nothing, and that is said. The core's
  `Signals` is the only way to a signal.
- **What belongs to a pane is done by the pane**: a foreground job hears Ctrl-C
  from its own terminal as long as it has the keyboard there, a pane's shell goes
  with its pane, and what Suspend Tab stops is stopped and resumed by the tab.
- **What the page needs of the app is `Hands`**: the signals, the name that a
  terminal's programs carry, a line in a new tab. What Suspend Tab stopped is in
  the reading's `Context`.
- **A port's owner is told by who has it** (`owners.rs` in `app`): the containers' ports,
  the databases' tunnels and the agents' bridge go into the `Context` at each telling, as
  the forwards do. Such a port is freed by its owner's own verb (Stop Container, Stop
  Forward, Disconnect), never by a signal, and its menu leads to the owner's page.
- **What the app starts says what for** (`Command::purpose`, `Processes::purposes`): a
  language server, the way to a cluster or to a remote engine. Without it a process of
  the app's is "started by Overterm". No program hears it, and it has no secret in it.
- **On a Mac an app is asked to quit** (`Context::running_apps`, the apps' bundles as macOS
  lists them): its Stop is Quit…, done as its own menu does it, never a signal first. A test
  knows no app of the person's.
- **A port's address opens where links do** (`Hands::open`, `browsing.rs` in `app`): by
  `browser.openLinks`, so one of this computer beside its tab, which comes to the front
  for it; `⌥o` and Open in Default Browser go to the system's own whatever is set. What is
  waited for ("Open a Port When It Listens…") goes there too: it comes while the person
  does something else, and brings no tab to the front.
- **New API Request to :N** leads to the API client in the checkout of the port's tab, and
  opens a draft there (`overterm_api_page::request_to`), as any new request: nothing is
  written into a collection before it is saved. An
  address that the picked environment has is written as its variable, never as a secret's.
- **The disk's room is among the figures** (`Hands::room`), as Disk read it last: nothing
  is read for the line, and it isn't there while Disk is off. It leads to Disk's page, as
  `4` does.
- **Containers are followed while the page shows**, what they use only on Processes
  (`Docker::follow_here`). An engine on another computer has no port here, so none is
  connected to for this; one that is read-only stops nothing, and production is said in
  the question.
- **What was suspended here is known once for the app** (`Holding`), and goes on
  before the app ends. Quitting and closing the last window ask about it
  (`quitting.rs`, over the window's `would_lose`). What the person leaves stopped
  is so for that quit alone: where the app stays after all, that word is
  forgotten.
- **What a close leaves running is said after what would be lost** (`leaving.rs`, the
  same `would_lose`), read then and there; where no reading comes within a second,
  nothing is said. Each has a box, none of them ticked: what is ticked is read again
  and stopped before the close goes on, and what isn't is kept. A close asks only
  about what goes on for certain; Terraform's writes are named without a box.
- **`:` is `Bar` of `overterm-resource-list`**, for every page with several
  sections: the page gives it their names and hears a section and a filter.
- **What a closed tab left is known by what the tab was** (`Panes` in `app`): each
  pane is remembered as it was told of last, and retired into `Holding`'s
  `Ledger` when it is gone. From there every reading's `Context` has it, whether
  a page shows or not.
- **Keep sends nothing.** What the person keeps isn't left behind for as long as
  it runs. That, and what is stopped from here, is in `activity-identities.json`
  in the app's own folder: only pids and starts, no names. The next start takes
  over what is still so; after a crash Resume All knows what was stopped.
- **Stop All Certain** takes those of one checkout that are certain, never one
  that was kept, chose to outlive its terminal or is only probably left. The
  question names each with its ports and why it is there.
- **What an earlier run left is asked about once** (`earlier.rs`), in the window's
  corner, ten seconds after the start and never of a run apart: first what
  Activity stopped and nobody let go on, then what the run before left. What was
  answered is written down beside what is kept; one that was set aside ("Later")
  is asked about at the next start. "Stop N…" only leads to the question that
  names them, which reads them again before and after the yes. A question of
  somebody else's in the corner is waited for, not pushed out.
- **What an agent leaves running is said on its tab** (`left.rs`), and in the
  Inbox, which leads to Left Behind. A pane is read when a command begins and when
  one ends where an agent ran; two seconds later what stayed is left behind. It is
  said, with `activity.leftBehindNotice`, and nothing is done to it.
- **What ended in the tabs is under the list** for a quarter of an hour
  (`ended.rs`), and is kept over a hide. How one ended is said only where it is
  known: by the shell that ran it in the foreground (`Reads::follows` hears its
  commands' codes) or because it was sent something from here just before
  (`Holding::sent`). Otherwise the row says why nobody can tell.
- **"Tell me when"** (`watching.rs`) waits for a process to end, a port to listen
  or to be let go, also while no page shows; every reading that somebody else
  wanted is looked at, and one is asked for only as long as somebody waits. It
  is said once, on the tab that it was asked in, or in the window's corner to
  who has that tab in front. It ends with the app and after four hours.
- **A filter has a name** (`filters.rs`): Overterm's own, then the person's in
  `activity-filters.json`, read and written off the window's thread. The
  bookmark beside the box shows, saves and removes them.
- **One line over the window** (`typed.rs`) asks for a name or a port. What can't
  be taken stays there with why.
- **A pane's ports are in its bar** (`pills.rs`): to open, to copy, to free. Read
  are the tabs in front of the windows that are seen, at `activity.interval`;
  with nobody looking nothing is. They stay with `activity.enabled` off, without
  the line that leads to the page. A port that only UDP has isn't among them.
- **Freeing a port from a bar or from Tab Info** (`Run::free_in_pane`) follows the
  core's `port_free`: only what that pane runs now, asked over its tab, read
  again after the answer. `Link::Free` asks the same on the page, for whoever
  has it.
- **Rows are in the order of their start**, as the table is: one is found by its
  `Id` (`Census::row`), never by its number alone.
- **A tab whose checkout nobody can tell** is in a group that says so, not among
  those that are in none.
- **It is as it was left** (`remembering.rs`): section, grouping, tree, each
  list's columns and sort, the detail's width. Of the scopes only "All tabs" is
  kept; a tab and a checkout are this start's.

### To compare by hand on Windows

Its half compiles and is tested on GitHub's Windows machine alone. A person
should see that

- a program put in the background in PowerShell, `cmd` and Git's bash is under
  Left Behind once its tab is closed, and a stranger's never; that one of Git's
  own is counted among those that don't say who started them;
- with more than 64 processors, all of them are there;
- memory and processor use are Task Manager's, ports those of `netstat -ano`;
- an administrator's program is under "Other users and administrators" and
  can't be ended;
- command lines with quotes and spaces read as they were typed;
- a suspended app of the Store's is said to be stopped;
- the computer's memory, page file and network are Task Manager's;
- security software says nothing.

## What the disk holds

`core/crates/disk` (`overterm-disk`) is Disk with no interface: what a folder is
and whose, what removing it frees, what may go, what is asked first, and how
much room there is. `cargo doc -p overterm-disk --open` has all of it; its front
page says which module does what. The Swift app decides what is shown, asked and
cleaned.

- **Nobody looks, nothing is read.** One `Census` walks folders for the app, one
  folder at a time; one `Meter` measures the tools' caches; one `Guard` asks for
  the room on the disks, once a minute. Each has a handle (`Want`, `Look`) that
  whoever looks holds; with the last of them the walk ends, and its thread. The
  threads give way to what the person does.
- **One walk is under every figure** (`walk::scan`). It follows no link, looks
  into no other disk and fetches nothing from the cloud. A file with several
  names counts once and is freed with its last name; clones count in full and
  what they share is freed with the last of them. Where a system doesn't tell
  all of it, less is promised, never more.
- **What can't be read is said so**, and a size is then "at least" (`≥`). A walk
  that came to its bound is compared with none and kept for none.
- **A name says little.** A folder is Build output or Dependencies when a rule
  finds its marker beside it, Git ignores it and tracks nothing in it. Without
  Git's answer no folder has a class, and nothing of a checkout goes.
- **Only `Cleaner` moves or deletes**, and only for an `Agreed`, which there is
  only for a question that was put (`Asked`). Each thing is looked at again just
  before: still the same file number, no link on the way, its class, what runs in
  it, a repository inside. Its folder is held open while it goes, and what
  arrived in the trash is compared with what was meant; if it is something else
  it is put back and the rest stays. Nothing falls back to deleting.
- **A path says where to look, not what is there.** The home folder, a checkout,
  one that is marked as production and the system's own folders are known by what
  a path leads to: through a link, in other capitals, by a short name of Windows
  they are the same. Git is asked in any capitals where the disk takes `Dist` for
  `dist`, for it goes on tracking the first when the folder is the second. It
  folds no letter outside ASCII: there it names what may be meant, and the disk
  says whether it is.
- **Everything is tested over a made-up disk**, the rules of all three systems on
  each of them; what the systems really say, and all that is moved or deleted,
  in folders the tests make. An isolated run moves nothing outside its own.

| | macOS | Linux | Windows |
|---|---|---|---|
| a folder's files | `getattrlistbulk`, hundreds a call | `getdents64`, a `statx` each | one listing with sizes and file numbers |
| a file's names | in the listing | in the listing | the opened file: asked where package managers link, and of one met twice |
| clones | APFS says which files are, and what each has of its own | Btrfs, XFS, bcachefs say which blocks are shared, not with how many: "at least" | ReFS: not known |
| in the cloud | not opened, counted apart | nothing says so | not opened, counted apart |
| room | with what macOS would clear, said "available" | what this user may have | the same |
| told when a disk gets full | yes | no | no |
| cleaning | the tools' caches, a checkout's folders | the same | the same |

**The tools' caches are cleaned on all three systems** (`caches/tools.rs`), each
by its own command or into the trash, and always asked about first. The lists are
agreed to with the owner: one more tool on a list is asked about too. Hugging
Face's models, Go's modules and the installers in Downloads have the stronger
question everywhere; Downloads are only read once somebody presses for it.

**Folders of a checkout go on all three systems**: build output and dependencies, by the
same checks everywhere, and an agent may ask for them with `disk_trash`, each time anew.
Who works in a folder is told in another way on each system:

- macOS and Linux say where a process works and what it has open.
- Windows says what a process has open, and its folder is among that
  (`activity/src/system/windows/files.rs`). Each thing is held for a moment with no right to read or change it.
  One that doesn't say within 250 ms whether it is on a disk is taken for a pipe that
  somebody waits at. A few processes of Windows' own say nothing, and are passed over.
- A program that was built in the folder counts as running in it, wherever it works.
- What another user or an administrator runs isn't seen on any of them.
- Docker's engine on Windows is asked through its pipe; without the pipe there is no
  engine. It may call `C:\code` `/run/desktop/mnt/host/c/code`, as its own Linux does
  (`place::mounted`). A path of that Linux that is no disk of this computer isn't known, so
  while a container mounts one, folders stay.

A tool that was told to keep its cache elsewhere is found there (`caches/places.rs`):
by `XDG_CACHE_HOME`, `XDG_DATA_HOME` and each tool's own variable, `CARGO_HOME` for
one, as the login shell has them. Of a folder that the person named for browsers only
the browsers go, by their names. Yarn's cache is offered only where it is Yarn 1's:
from Yarn 2 on `yarn cache clean` is about the project that it is typed in. The
downloads are where the system says. On macOS the places stay those that were agreed
to; the one new row there, as everywhere, is Terraform's plugin cache where
`TF_PLUGIN_CACHE_DIR` names one: it is measured and never cleaned, for the roots link to it.

**Where it says more than Swift, or less.** Cargo and uv tag their own `target`
and `.venv` as caches; a folder's own rule goes first here, so that they are Build
output and Dependencies and can go. A walk that is too deep in one place goes
on in the others. Git is asked for many folders at once, by names that it can't
take for patterns and in any capitals. Production is only what the person marked.

In release, on an M1 Max with APFS and on a Core i7-6700 of 2015 with ext4;
empty files, fifty in a folder:

| | M1 Max | Linux |
|---|---|---|
| 100,000 files | 0.15 s | 0.26 s |
| 1,000,000 files | 2.3 s | 2.5 s |
| A `target` of 2.7 GB in 24,700 files, of 1.8 GB in 5,700; read for the first time | 0.11 s; 0.37 s | 0.03 s; 0.22 s |
| A checkout with it, and Git and the rules after the walk | 0.15 s, 0.06 s | |
| Held of that, and at most on the way | 1.5 MB, 2.2 MB | 0.3 MB, 0.3 MB |
| Its size by class; a folder's rows; the same as tiles | 0.24 ms; under 0.01 ms | |
| Processor use: the guard while a window shows; nobody | 0.09 % of a core; 0 | 0.001 %; 0 |

Sizes are `du`'s to the kilobyte on both. `cargo run --release -p overterm-disk
--example measure_disk` says them again; `… checkout <folder>` and `… idle` the
others.

### The page (`overterm-disk-page`)

`desktop/crates/disk` draws it over the core's `Census`, `Meter` and `Guard`, in
the list that others use too (`overterm-resource-list`). What a figure means, how
rows are grouped, filtered and worded is the core's.

- **It reads while it shows.** Its handles live from `set_shown(true)` to
  `set_shown(false)`; turned off in the settings there are none. Only what the
  scope lets in sight is walked, so that one checkout looked at alone costs one.
- **Docker's own is its engine's to say** (`/system/df`, once when Tools shows and
  again with `r`), and its page's to clean: `c` on such a row opens that with its
  Clean Up. An engine behind ssh, or Windows' pipe, isn't asked here.
- **Which checkouts there are** is what the tabs of all windows say, and Git of
  each of their repositories (`known`): a worktree without a tab is there too.
  Which of them are merged Git says too (`overterm_git::merged`): pushed, and in
  the main branch or gone from the remote. Nothing is fetched for it, and one that
  only its pull request says is merged isn't said to be.
- **A figure has its age.** The line below says when the oldest one in sight was
  read. What was read is kept in the app's own folder, sizes and times only
  (`disk.keptReadings`), and is there the next time with that age; it is read
  again where it is old.
- **Rows are made off the window's thread** (`making::Job`), one job at a time.
  What a checkout frees where others lie inside it is counted once for each
  reading.
- **What a system can't tell is a dash**, a sentence or `≥`, never a zero.
- **Only `Cleaner` takes anything away** (`doing`). ⌫ in Folders, or `c` in Tools,
  asks it in three steps: what the row already says refuses at once, with why;
  then each folder is looked at again, off the window's thread, and
  `Workspace::confirm` asks in the core's words; after the yes it is all read once
  more, one by one, just before each goes. What stays is said over the window.
  Dependencies in a checkout with an open tab, and anything in one that is
  production or may be, have their name typed. Which is, the guard of agents'
  writes says (`Agents::may_be_production`), which asks Terraform's `Judge`.
- **What goes on in a folder** (`around`) is the Activity sampler's processes, the
  containers that mount it and a terraform in its checkout. An engine that can't
  be asked (over ssh, a named pipe, or off in the settings while it answers) is a
  reason to stay.
- **Delete Permanently… is for build output alone**, one folder at a time, from the
  menu and on no key. The core refuses the rest (`Policy::delete_refusal`), its
  name is typed each time, and it takes the same steps. One that was stopped half
  way is read again, and what is left of it is said.
- **A disk that is almost full is said once** (`room`), in the corner of the window
  in front, with the way to Tools; who isn't there is told as they come back
  (`disk.lowSpaceNotifies`). The disks are asked once a minute while there is a
  window, and not at all in an isolated run.
- **A command that failed because the disk is full is said on its tab and in its
  pane's bar** (`full`), until there is room again. The disk is asked as the command
  ends; its screen is read for the words of it only where there is room. A press on
  the word leads to Tools. `disk_free` tells the tab's agent the same.
- **Other views lead here by `overterm_disk_page::show(Link, …)`**: Tab Info to the
  tab's checkout.
- **Ticks (`x`)** hold what may go, once: what lies in a ticked folder isn't
  ticked too. They follow each new reading, and a scan older than ten minutes is
  read again before the question.
- **A tool's own command is typed into a new tab, never run** (`Hands`).
- **A worktree goes by the app's one removal** (`Hands::remove_worktree`), the same
  as from the board of tasks: `overterm_tasks::removing` says what would be lost,
  and it is asked about there. `DiskPage::stays` says why another one can't.
- **Folders reads a checkout, or a folder that the person chose** (`scanning`),
  their home too. Such a one is walked because they asked, goes on while another
  section is looked at, and isn't walked again for being seen again. Nothing in it
  is ticked, and it has no treemap: both need a checkout's classes.
- **A reading is compared once with an earlier one** (`compared::Histories`), for
  all windows: Changes and the column of that name. Sizes are written down for
  folders in a checkout alone, and for none with `disk.history` off.
- **The treemap is a picture of the list** (`map`): its rows, its choice, ← and →
  beside. The list says each row to who can't see it.
- **Volume says where each figure comes from** (`volume`), and `≥` or "not known"
  while not every checkout and tool was read. Only the app itself asks the Mac for
  its snapshots; a test's never does.
- **What Grew compares with a checkpoint** (`grown`). One is taken when the page
  stops looking at Checkouts or at What Grew, of what was read anyway and whole:
  tools and agents' files only where they were measured within the hour.
- **Tests move things only in a home and a trash of their own** (an isolated
  `Platform`), and on the Mac alone: elsewhere cleaning is off, and they check
  that it says so.

### To compare by hand on Windows

Its half compiles and is tested on GitHub's Windows machine alone: also that a
folder which is held can't be renamed, nor one above it; that files only for
reading go, and one in use stops it; that of a junction only the junction goes. A
person
should see that

- a folder's size is Explorer's "size on disk", with compressed files, with
  thousands of small ones, and on ReFS;
- a pnpm project's `node_modules` frees less than its size, by what the store
  holds;
- a OneDrive folder is listed without anything being downloaded, and says how
  much of it is only in the cloud;
- a junction and a disk mounted in a folder are rows, and not looked into;
- the disks are named as in Explorer, with the same room;
- once cleaning is switched on: a folder that was moved is in the Recycle Bin and
  comes back from there to where it was; one with an open file in it stays, and
  says why.

## What the agents used

`core/crates/usage` (`overterm-usage`) reads what Claude Code and Codex write
down themselves, with no interface: every reply with its time, model, tokens,
session and folder, the limits that they were last told of, and what a session is
doing now. It asks no network and writes nothing. `cargo doc -p overterm-usage
--open` has all of it.

- **A log is read from its end** (`scan`), until eight replies in a row are older
  than what is asked for: one line with a wrong clock doesn't end it. What was
  read is remembered in 40 bytes a reply. A file that has grown is read from where
  it ended, an older time from where the reading stopped. There is no bound on a
  file's length; a line of more than 32 MB is passed over and counted
  (`Work::skipped`).
- **A file is known by what is in it.** Before it is read on, the kilobyte before
  the end of what is known is compared: one that was replaced, or made shorter
  and written on, is read anew. A line without its end is none yet.
- **A reply counts once.** Claude Code writes a line for each of its parts, and
  has it again in a session that was forked or set aside. Codex says its last
  count again whenever its limits change, and begins a fork with its parent's
  lines, dated to that moment.
- **Agents that a session started belong to it**, in their own files as they are.
- **A limit has no percentage without a time** (`Meter::state(now)`): once its
  window has begun anew it says "rolled over". Its age is always known, or said to
  be "more than" when only the file has one.
- **Limits are read as they come**: a window or an allowance that nobody has heard
  of is shown under its own name. Two accounts of Claude's stand beside each other;
  one in two folders is one, with its newest figures.
- **What couldn't be read is said** (`Missing`): files, those that Codex has
  compressed, and that it was told to stop. A sum that it may belong to is "at
  least" that much (`Sum::is_at_least`): not the other agent's, not another
  session's, and not a day after nobody wrote to the file any more.
- **The days are the person's** (`totals`), from midnight to midnight in the zone
  that it is given, with 23 or 25 hours when the clocks change. The replies are
  added up once by log, day and model; by day, project, session and model are cut
  from that. A project is the deepest known checkout that a folder is in, by the
  parts of its path: it may be gone, or another system's.
- **Money is an estimate at list prices** (`prices`), with "≈" before it and a
  sentence beside it (`Estimate`). A model is known by all of its name, one day's
  of it (`-20261001`) too; any other has no price, and the sum says how many tokens
  that leaves out. The table has the day on which it was read and the two pages; to
  bring it up to date, change it and `tests/data/prices.txt`, which has the
  columns as the pages do. A long request (over 272,000 tokens for OpenAI's, over
  100,000 for Haiku 5.5) costs more for all of it, so each reply has its price
  before anything is added up. Codex doesn't say how long a cache lives that it
  writes into: it counts as the one of half an hour, which is what it gets when it
  doesn't ask. Not counted are the prices for batch, flex, fast and regional
  processing, searches, and what a subscription includes.
- **What a session is doing** (`doing`) stands at the end of its log: the last
  request and reply, the tool that was called since and whether it still runs, a
  question that nobody has answered, and what was sent to the model last. A log is
  read from its end until all of that is found, 8 MB at most, and then only where
  it grew: it is asked for every two seconds. Of what Claude Code and Codex write
  as the person, only what a person asked is a request. The words lose what can't
  be seen in them (`plain`) and then every credential (`overterm-masking`), in this
  order: a mark of no width inside one would hide it. Not in a log are the size of
  Claude's context and an agent's asking whether a tool may run.
- **The conversations of a checkout** (`conversations`) are those that were started
  in it or below it, whichever agent had them. Where one was started says its log's
  beginning, and only there an agent finds it again: the folders that Claude Code
  names its projects after can't be told apart (`shop-api`, `shop/api`), and a log's
  later lines name wherever the agent went. What it is called and what was asked last
  stand at its end, 8 MB of which are looked at; farther up, it is what was asked
  first. Not listed are an agent's own, those that were put away, those that Codex
  has compressed, and one in which nothing was asked. The name that the person gave
  comes before the agent's (`/rename`, in Claude Code's log and in Codex's
  `session_index.jsonl`).
- **opencode has them in a database** (`opencode`), of which this crate only has the
  statements: whoever has SQLite asks them, reading only. Its second version keeps
  them in tables of their own (`session_v2`) and leaves the first one's as they were.
- **A conversation is read back** (`doing::page`) from its end, 400 turns or 4 MB at a
  time: what was asked and said, and a line for each tool, never what one answered. A
  page says where the one before it ends.
- **Why a file changed** (`edits`) says the log of the agent that changed it: what the
  agent said last before that, else what it was asked, else, after a command, what the
  session is called. Never what it thought. An edit counts once the tool has answered
  that it is done, at that time. Those of a checkout are of the sessions that were
  started in it or below it, but not in another worktree inside it, and of those that
  were started in the main worktree itself, from where an agent may have moved here; what
  an agent did that another one started is the other's. A file is named as git names it,
  with the links on the way to it followed. Only what stood before an edit explains it,
  so a log is read from its beginning, once, and then only where it grew. Claude Code
  writes down which lines an edit changed. Codex doesn't, nor do the logs of the agents
  that Claude Code starts, and of opencode nothing is read.
- **A reason can be committed alone** (`reasons`): each change that isn't staged goes to
  the newest edit whose lines it touches, after the later edits have moved them. Where no
  edit of a file has lines, the newest has all of it, as it has a file that git doesn't
  know. What nobody's edit touches stands apart. The first line of a commit is the
  reason's first sentence, without the way in which an agent begins one ("Now let me").
- **A budget and a limit are said once** (`notices`): a budget for a day of all
  agents and one for a session over seven days, when what is known to have been
  spent reaches it; a window of a limit, when it is used to a given percentage and
  hasn't begun anew. Only sessions that go on today are news. Two ends of a window
  that are ten minutes apart or less are one: the services say it a little
  differently each time. What is done about it is the app's.

| | |
|---|---|
| Claude Code | `~/.claude`, on Windows `%USERPROFILE%\.claude`; `CLAUDE_CONFIG_DIR`; and the folders `~/.claude-…` and `~/.claude.…` that have transcripts, one for each account |
| its state | `~/.claude.json`; inside the folder when the variable is set |
| Codex | `~/.codex` on every system; `CODEX_HOME` |

An agent inside a distribution of WSL writes into that one's home. `Places::and`
takes it beside the computer's own; finding it is the app's.

600 MB made up for it in 600 logs over 30 days, two thirds of them Claude's, with
116,000 replies; in release, on an M1 Max with APFS and on a Core i7-6700 of 2015
with ext4, from the system's memory:

| | M1 Max | Linux |
|---|---|---|
| A day, for the first time: 20 MB in 21 logs | 0.015 s | 0.03 s |
| 30 days, for the first time: all of it | 0.32 s | 0.8 s |
| 30 days, one log has grown by nine lines | 9 ms | 18 ms |
| A day again | 3 ms | 4 ms |
| Their sums, and all four cuts of them, once 30 days are read | 1.3 ms, 2.6 ms | |
| Codex's limits | 1 ms | 1 ms |
| What one session does, when all of its 5.5 MB have to be looked at; and when it has grown | 8 ms, 0.05 ms | |
| A log of 5 GB, nearly all of it one line; and when it has grown | 0.6 s, 0.2 ms | 0.45 s, 0.1 ms |

It held 5 MB then and took 17 MB at most on the way; with the 5 GB, 34 MB.
`cargo run --release -p overterm-usage --example measure_usage` says them again,
`… long` the last row. Neither it nor a test opens anybody's own logs.

The conversations of a checkout and why its files changed, on an M1 Max that had other
work to do, in release, from the system's memory. For the first, a year's logs made up
for it: 1,501 of Claude Code's, one of 1 GB, and 3,000 of Codex's in 84 folders. For the
second, 60 of Claude Code's, 1.6 GB, with 13,460 edits of 300 files:

| | |
|---|---|
| The newest 60 conversations of a checkout that has 601; again | 46 ms, 20 ms |
| Of one that has 41, so that every log is asked | 81 ms |
| All 4,501 of them, once | 0.34 s |
| What was last said and done in the one of 1 GB | 2.4 ms |
| Every edit in a checkout, for the first time; again | 1.1 s, 9 ms |
| 9,000 changed places by what they were made for | 11 ms |

The first took 18 MB at most, the second 20 MB. `measure_conversations` and
`measure_edits` say them again, as `measure_usage` does its own.

## The tasks

`core/crates/tasks` (`overterm-tasks`) keeps what New Task began, one task a
worktree, in `tasks.json` in the support folder: never in a repository, and with no
interface. It asks neither git nor an agent; what is learnt elsewhere is noted.

- **The file is Swift's**, with the same names. It is this user's alone, written
  whole, and on the disk before it takes the old one's place
  (`overterm_platform::kept`, for every crate's file of that kind).
- **What this version can't read stays.** A field, a part of one, an agent or a
  state of a pull request that it doesn't know is written again as it was, and an
  entry that says no worktree is kept at the end. Known now is only what is written
  over it.
- **A file that can't be read isn't an empty one.** It is laid aside, beside it
  (`tasks.unreadable-2026-12-27-143005.json`); one that can't even be looked at is
  not written over until Overterm is started again. `Tasks::note` says either.
- **The board** (`board::rows`) has a row for each worktree, with a task or without: by
  what its most urgent tab says, then by its pull request.
- **Several agents on one task** (`compare`) are tasks of their own with the same
  comparison; one is kept, and nothing is removed by that.
- **Winding one down** (`finish`) is a list of steps, each with what is still to do and
  why one can't be done yet. `leftovers` says what a worktree would leave behind and in
  which order it goes: containers first, while the files that say what they are are
  there, then the worktree, and Overterm's own notes last.
- **An archived task keeps its place in the list**, also when another task takes its
  folder: `archive::place` finds one beside it when it is taken up again.
- **Deleted is a worktree that is gone from a disk that is there**
  (`overterm_platform::is_deleted`), and that stays in this computer: the system's
  own, one built in (`DRIVE_FIXED` on Windows), one that `/etc/fstab` names by its
  UUID. The task of one on a disk that nobody has plugged in stays, however long;
  so does one on a stick that is there, since another may have its name.
- **What a new one begins with** is the person's own, by repository, in three files
  beside it: `setup` (files to copy, a command before the agent starts, the ones for Run
  and before a worktree goes), `ports` and `presets`. A command that came with the
  repository would be somebody else's. Files are copied (`copy`) only out of the
  repository and only into the worktree, whatever links are there, and over nothing.
- **Its dependencies are cloned** (`overterm_disk::clone`), never copied: `node_modules`
  and the like share what is on the disk with the checkout's own until one changes.
  Only what a rule names dependencies and Git ignores on both sides; one file that
  can't be cloned, and none of that folder is there. APFS, Btrfs and XFS can. On
  Windows nothing is cloned yet, not on a Dev Drive either.
- **A block of ports** (`ports`) lies where no system takes one for a connection by
  itself: from 42000, and on Linux, which begins with that at 32768, from 20000.
- **An agent's idea is never taken for the person's** (`is_an_agents`), also when the
  file says it in a way that this version can't read; the same goes for an archived
  one, which has no worktree on purpose.

### New Task

⇧⌘N, over the repository of the tab in front (`desktop/crates/app/src/tasks.rs`): a branch,
its worktree, a tab in it and an agent at work there. The sheet is `desktop/crates/tasks`
(the crate `overterm-tasks-view`), its rules are `overterm_tasks::{fields, making, words}`.

- **A name is checked while it is typed**, by git's own rules (`branch_problem`), and Create
  waits for it. A branch that is there is taken as it is, and From is not asked then. What
  From names is asked of git, off the main thread. That it is behind is said "as of the
  last fetch", and nothing is fetched until somebody presses Fetch.
- **The command that will run is in sight before it runs**: it is the person's own, kept for
  the repository in `task-setups.json`, never one that came with the repository.
- **`making::make` is the worktree, then the setup's files, then the dependencies cloned.**
  What can be refused is refused before the first of them. A step that fails says what is
  there by then, the branch and the folder, and leaves it: nothing is deleted by itself. A
  file or a folder that didn't come in stops nothing and is named.
- **One step waits for the one before.** The setup's command is typed once the shell waits
  for a line. The agent is started by `Agents::start`, as every other is, after the command
  ended with 0; ended otherwise, or in a shell that doesn't say when one is over, the window
  asks first. `cmd` is one of those: it marks its prompts and never says how a command
  ended (`TerminalPane::says_how_one_ends`). In it, as in `sh`, no agent is started: nobody
  here knows how they take a word with quotes in it, and the pane's bar says so.
- **What the agent is to do goes to the agent alone** (`words::Waits`, `Workspace::reply_with_lines`):
  once its screen has stood still and asks nothing. An agent that hasn't yet said that it
  takes a paste may not have drawn its screen: it gets ten seconds instead of one and a half,
  so that the task doesn't answer a question that is about to come. Whether a new folder is trusted is the
  person's to say, however long that takes. Where he typed something else first, or it isn't
  ready within a minute, it isn't sent, and the window offers to copy it.
- **Several lines go as one paste**, and only to an agent that has said it takes one (the
  terminal's bracketed paste). To any other each Return would send a part of it, so nothing
  is typed and the window says why. More than 8,000 letters are refused in the sheet, never
  cut.
- **A preset** fills the sheet and starts nothing: branch and base, agent, arguments,
  isolation, files, command, text. They are in Swift's `task-presets.json`, a repository's
  each. What one has that isn't done here yet (its Compose stack) is named under it and kept
  in the file, and so is a layout that is gone. Its setup is its own and doesn't become the
  repository's.
- **A saved layout beside it** (`layouts::open_beside`), offered where there are any and not
  for several agents. Its tabs open behind the task's, all in one island named after the
  branch, with its folders under the worktree, and the task's tab stays in front. Swift opens
  them while the setup still runs; here they wait for its end, and after one that failed for
  the person. What is started in them is what Open Layout starts. Its agents are held as the
  task's is, never by less: with a task in a container they go into the same one, and the
  layout's commands, which would run outside it, are typed and left for the person's Return.
  A layout that is opened by hand in such a worktree later is held the same way.
- The setup is `agents.newTaskAgent`, `agents.worktreeLocation` and
  `agents.cloneDependencies` in the settings.
- **Try with several agents**: two or three get the same task, each in a worktree and on a
  branch of its own (`feat/cart-claude`, `feat/cart-codex`), all from the commit that From
  names as Create is pressed. They are made one after the other, and nothing is made if one
  of the names or folders is taken. Where a later one fails, those before it stay and begin,
  and the window says which didn't. Dependencies aren't cloned for several, and no arguments
  are asked. Their tabs are a group named after the branch, and all begin, not only the one
  in front (`TerminalPane::starts_unseen`): a pane starts its shell when it is first drawn.
- **Ports of its own** (`tasks/ports.rs` in `app`, off until the repository wants them): how
  many, and what they are called besides `PORT`. The block is reserved on the thread that
  made the worktree, before its first pane is opened (`Offer::reserves`), past every other
  block and whatever the person's processes listen on then. Where none is left the window
  says so and the task goes on without.
  - Every pane that starts in the worktree has the variables (`Editing::terminal_with`), in
    a later run of the app too. A pane may not wait for a disk, so the file is read once as
    the app starts and kept in memory (`Reserved::now`). Whatever else sets one of those
    names for a pane wins.
  - A block is given back when its worktree is removed or archived. One that somebody
    deleted elsewhere loses its block as the app starts, as the board is read, and before
    the next is reserved. A restored task gets a block again, maybe another.
  - No preset has them: what is set in the sheet is the repository's, with a preset too.
  - Tab Info says which ports are the worktree's, Activity names all blocks under what
    listens, and `port_list` tells an agent of them.
- **An agent may propose one** (`task_start`, behind `agents.startTasks`, off). The rules
  and every word are `overterm_tasks::proposal`, the tool is `overterm_agent_tools::task`,
  what it asks of the app `agents/proposing.rs`. It names a branch, where that begins,
  which agent and what to do. Anything else it names is refused. A card over its pane
  shows the text, with every character that hides itself written out; its button opens the
  sheet filled in, and **only Create makes anything**.
  - The agent's words stand there as its own, in a block that scrolls. Create waits until
    their end was in sight for a moment, and so does Edit. Return makes nothing in this
    sheet: one that was meant for the terminal may land there.
  - What the agent can't choose begins as it does for the person, and keeps its own rules
    once he picks it. Isolation begins no weaker than the proposer's; weaker, it is said.
  - **What the card said is read again at its yes**: whose agent runs there, where the pane
    works, the repository, its branches. Where one of them is another by then nothing is
    opened. The call hears how the sheet ended, and a sheet that went away is a No.
  - One waits a pane. The same one isn't asked twice, the next one not within a minute of a
    No, and after three none until the person presses "Allow Again" in the pane's bar.
    Three such tasks may be open.
  - **No chains.** The pane is marked before anything runs in it, the session keeps that
    (Swift's `paneStartedByAgent`), and the task's record says whose idea it was
    (`startedByAgent`), which holds for a tab opened in that worktree later. Their agents
    are given no `task_start`, and a call is refused. An agent in a container has none.
  - The new agent reads the text under "Proposed by … and approved by the person".
- **Not there yet**: a Compose stack or a cluster of its own.

### The board

⇧⌘A (`agents.overview`): every task that is kept, and the worktrees of the repository in
front that no task is of, by what they need: Needs You, Working, In Review, Open, No Tab,
Done, Archived. It is a panel over the window (`overterm_tasks_view::BOARD`), and Compare
Agents one at its right (`COMPARISON`). Both read through `Source`, which the app has
(`desktop/crates/app/src/tasks/shown.rs`), and only while one of them is on screen: the
tasks and git every five seconds, the tabs as they change.

- **A worktree goes only by `overterm_tasks::removing::remove`**, which is given the losses
  that the person was shown: commits that are on no branch, changed files, new ones, by
  name. After the yes all of it is read again. If there is more by then, nothing is done and
  there is a new question. The branch always stays, and its commits with it.
- **Not while a tab is in it**, of any window, one closed a moment ago too. That is asked
  before the question and after it. What else runs in the folder is named in the question.
- **A checkout on a disk that isn't connected isn't deleted** (`overterm_platform::is_deleted`):
  its task stays and its card says that it can't be reached. It can't be removed until then.
- **Archive** commits what isn't committed on the task's branch, if the person says so, and
  takes the folder away. What git ignores there goes, and the question says it. Restore
  makes the worktree again and asks before the agent goes on in its conversation, isolated
  if it was begun so (`isolated` in `tasks.json`, which only this app writes).
- **Compare Agents** has for each: how long since it began, what it changed since the
  branches parted, what it has used at list prices, an estimate, and whether its tab waits.
  Keep This One… only marks it. The others are then offered to be removed, each by the same
  question; nothing is merged.
- **Not there yet**: Review and Compare with… (there are no review tabs here), pull requests
  read from GitHub (those that `tasks.json` has are shown), and the repository's own archive
  command, which the question names and doesn't run.

## The checkpoints

`core/crates/checkpoints` (`overterm-checkpoints`) keeps a checkout as it was when an
agent's turn ended, before Overterm typed to one, and before another was put back.
`cargo doc -p overterm-checkpoints --open` has all of it.

- **Where**: a bare repository of Overterm's for each checkout, in the folder that the
  running app has of `overterm-platform`, so that no app writes into another's. It
  borrows the person's objects and has its own index: his index, refs, objects and
  stashes are as they were. The format is Swift's.
- **What**: every file that git would commit, new ones too, as its bytes lie there. No
  filter runs, no line ending is turned, an LFS file is what lies in the folder. Of the
  person's configuration only his ignore files are read (`core.excludesFile`, or the
  one that git has a place for).
- **How much**: nothing over 100,000 changed files or 1 GB at a time; 50 a checkout,
  none older than 7 days but the last, and 2 GB for a store, the oldest going first. One
  that undoes a restore of the last day stays. A checkpoint has no parent: one that
  names the one before keeps its files for good.
- **Put back** (`restore`): the question lists each file, and is made from a picture of
  the checkout. After the yes another is taken; if it isn't the same, nothing is
  written and there is a new question. The person can untick files.
  - **All or nothing before the first file**: an editor with changes that aren't on the
    disk, a folder that is a link now, something that would stay in the way (an ignored
    file in a folder where a file was), or git at work there refuse all of it.
  - **Each file once more** just before another takes its place or it goes: one that
    isn't as it was in the picture stays, and so does one that the system won't let go.
    `Done::left` says which, and why.
  - **Left alone**: what the ignore files of then leave out, since it came into view and
    wasn't made since (a `.env` whose line an agent took out of `.gitignore`), and
    whatever lies in a repository inside the checkout.
  - **Undone** by putting back `Done::before`, the picture. Until the last file is
    done, a note in the store names both (`interrupted`), for an Overterm that didn't
    live to end it.
- **What git doesn't keep doesn't come back**: a file's rights but for whether it can be
  run (one that is there keeps its own), its times and its extra attributes, an empty
  folder, and other capitals in a name where the disk takes them for the same.

`cargo run --release -p overterm-checkpoints --example measure_checkpoints -- <checkout>
<empty folder>` measures, and changes twelve files there and back. On an M1 Max, with
40,000 files of 5 KB and 20,000 ignored ones: 6.8 s for the first, which reads every
file, then 0.3 s with nothing changed, 0.5 s for a turn of twelve files, for the
question and for the restore each; the store took 3 MB.

**In the app** (`desktop/crates/app/src/records.rs`) one is taken when an agent's turn ends
and before the app types to it. The window says when that is (`Host::agent_is_at`, `Moment`):

- **A turn ends** where the agent says that it stopped, is done, failed, or waits for the
  person (`Event::ends_a_turn` in `overterm-layout`), and only in a pane where an agent runs.
  One that gives no sign has no such end; it has a checkpoint before each prompt.
- **Before a prompt** is in the one way by which words go to an agent (`answering`), so it
  holds for the Inbox, for New Task and for whatever types there later. What the person types
  in the pane himself isn't one.
- **Nobody waits for it.** While git is at one, what comes for the same folder is one more at
  most, and a turn's end isn't lost for a prompt.
- They lie in the app's own Support folder, `Checkpoints`: the preview has its own, and takes
  none of the Swift app's over. Those of checkouts that were deleted go ten seconds after the
  start. `agents.checkpoints` turns them off.

**Checkpoints** (`desktop/crates/checkpoints-view`, `overterm-checkpoints-view`) is a view at the
right, with a line in the View menu and no key: the files that are other than at a checkpoint,
each with the reason that its agent gave, and Restore….

- **Since when**: the last checkpoint that the checkout differs from (`first_choice`), or the
  one that the person picks from the menu.
- **Why** is read from the agents' own logs (`overterm_usage::edits`) after the files are
  there, and only edits since the checkpoint count. The newest reason stands under the file;
  a press opens the file's lines and up to three reasons. An agent whose logs aren't read is
  named, where no reason was found.
- **It reads only while it is on screen**: as it comes, every 15 seconds, and whenever a
  checkpoint was taken. Each reading is one picture of the checkout (0.3 s of git with 40,000
  files), so there is no watcher.
- **Restore… asks**, with the files by name, what goes first, twelve at most and how many
  more, and with the agents that work in that checkout. If the checkout isn't the same any
  more after the yes, nothing is written and the new question is asked. What was cut off is
  offered to be finished, undone or left.
- **It isn't the changes pane**, which stages, commits and shows the whole diff, and has Swift's
  Changes' command and key to itself. That one opens this for the checkout of the tab in front
  with `workspace.show_panel(overterm_checkpoints_view::CHECKPOINTS.id, window, cx)`.
- **Not there yet**: By Reason, and unticking a file in the question (the core can).

**Prompts that wait** (`desktop/crates/app/src/prompts.rs`; `overterm_agents::queue` says when).
Queue a Prompt for This Agent… (`agents.queuePrompt`: the palette, the File menu, a pane's own menu; it has no
key) shows what waits for the agent of a pane. Each prompt is typed once that agent's turn is over
and nothing is asked in its tab.

- **When a turn is over is the word of the agent's hooks**, and of nothing on the screen: Claude
  Code's, started from Overterm, and not on Windows (`hooks::settings`). They post to the pane's
  own address on the bridge (`Host::hook`), and with them the tab says what Claude asks to run.
  `agents.hooks` turns them off. Without them nothing is sent, and the sheet says so.
- **It goes by `reply_with_lines`** as New Task's does: never into a question, never into a shell.
  What couldn't be typed is back in its place; what stands in the agent's field without its Return
  is no longer in the queue, which is then paused, and the person is told.
- **When the agent ends, what is left is paused**: it was for that one.
- **One with a time**, once or every day, is kept in the session (`panePrompts`, ours: Swift has
  another form under another name). It is paused the next time unless its agent goes on there.
- **Known**: one that begins no turn (a slash command) leaves the next at "waits for the last one
  to start" until a turn has gone by.

## Links

`overterm://` links are read by `overterm_incoming` (`core/crates/incoming`), whole or not at
all, over `overterm_links`, which reads Swift's forms as Swift does (`Tests/Answers/links`). What
only this app has is the former's: `attention`, `new-task`, a folder of Windows and the preview's
scheme. `desktop/crates/app/src/links.rs` does them. Any page can hold one, so a link goes to a
place or opens a sheet or a question: it starts nothing, types nothing and changes nothing by
itself.

| Link | What it does |
|---|---|
| `overterm://tab?id=…&name=…` | goes to that tab: by its id in this run (a UUID made of the run and the tab), else by a name that only one open tab has |
| `overterm://attention` | goes to the tab that needs you first |
| `overterm://new-task` | opens New Task's sheet; nothing starts before Start is pressed there |
| `overterm://open?path=/a/folder` | asks, then opens a tab there. The question shows where the path really leads |
| `overterm://settings`, `overterm://settings/<key or section>` | opens Settings as it was, at the section, or at the setting |
| `overterm://review?repo=owner/name&number=12` | asks, then opens the review in the open checkout whose pull requests gh takes from there. The question names both |

- `attention` and `new-task` aren't Swift's: with `open` they stand in for its three Shortcuts
  actions, which only Swift can have. In Shortcuts, "Open URLs" with the link takes the place of
  New Task, Open Checkout and Go to the Tab That Needs You.
- **Two schemes, one language**: `overterm-preview://` is the preview's (`App::scheme`), and the
  only one its bundle claims, so it takes no link from the app that people have. Either app reads
  both. Nobody claims `overterm://` for this app before the last release, whose bundle is
  `App::OVERTERM`'s. Copy Link to Tab writes the running app's own.
- **A link that comes while something is asked is refused**, never put behind the question; so is
  one whose turn comes after a look at the disk, when something else is asked by then. Of what the
  system brings at once, one is done. A refusal says why in the window's corner and never repeats
  the link's own words.
- **Folders are this computer's**: `/net`, `/network` and Windows' `\\host\share` are refused
  before anything looks there, and again for what a path turns out to be.
- **Before a review is asked about, git's settings are read** in the checkouts that the tabs are
  in, as Swift does (`git config --get-regexp ^remote\.`, 5 s at most): the question has to name
  the one it is about. gh starts after the yes.
- **macOS** brings links by GPUI's `on_open_urls`: to the app that runs, or to the one it starts
  for that, where they wait for the first window (`links::come_here`). Nothing comes to an isolated
  run, nor to a program that isn't in a bundle.
- **Linux and Windows** start a program again for each link and each file, so the second start
  gives what it was given to the app that runs and ends with success (`overterm_platform::handover`,
  `desktop/crates/app/src/handed.rs`). It does so before it makes anything of its own.
  - **What goes across** is one text of 32 KiB at most, within three seconds: a link, or a file's
    whole path. No command, no environment, no folder. The app reads it again as something a
    stranger wrote, and a link meets the same reader and the same questions as one of the
    system's. A file is refused while something is asked, as a link is.
  - **Who is the app** is who holds a lock on a file in `Folder::Runtime`, so of two that start at
    once one is it. The app says that it takes the text, the second start says that it lets go of
    it, and only then is it done: it lands once, or the second start does it itself.
    A socket left behind is removed under the lock. When the app ends, another that runs takes over.
  - **Linux** has a socket in that folder, which only the person can enter, and asks the system
    whose the other end is (`SO_PEERCRED`), on both sides. **Windows** has a named pipe by the
    app's id, the person's SID and the session: opened as the first of its name or not at all, for
    the person, administrators and the system alone, never from another computer; the second
    start looks whose it is before it says a word.
  - An isolated run has none, the preview and the final app never meet, and a start that was given
    nothing is another app, as ever. So is one that nobody answers.
  - **The window comes to the front** as far as the system lets it. On Windows the second start
    passes its own right to do so on; where it has none, the taskbar shows it. On X11 the window
    manager is asked and may refuse. On Wayland the app has no token of a press, since none goes
    across, so GNOME and KDE only mark the window as wanting attention.
- **No scheme is claimed on Linux or Windows yet.** What is left for it is
  `MimeType=x-scheme-handler/overterm-preview;` with `%u` in the desktop file, and
  `Software\Classes\overterm-preview` with `"%1"` in the installer. The system gives the program a
  text that begins with the scheme, so no page can give it a file.
- To try one without the system: `overterm-app 'overterm-preview://…'`.

## An agent that is isolated

`overterm_agents::isolation` turns on the sandbox that an agent's own program has, for
one start (`Start::isolated`). Its commands then write in their checkout and in what git
needs, and read neither the person's credentials nor another task's worktree.

- **It is held, or it isn't started.** Where it can't be held, nobody starts it but the
  person (`NotStarted::NotIsolated`), also when a session comes back. Start Anyway
  (`Asked::anyway`) is for one start. The pane says "Not isolated" for as long as that
  agent lives (`Started::isolation`), and the agent is told once (`Isolation::told`).
- **Nothing says "isolated" that wasn't seen** (`was_seen`). Codex on macOS and Linux
  and Claude Code on macOS are tried by `tests/isolation.rs` with the real program: a made-up key, another
  worktree, git's hooks and config are refused, and the same commands work without it.
  `OVERTERM_CODEX` and `OVERTERM_CLAUDE` say where they are, and without them the tests
  skip, as they do on GitHub: only who sets them on their own computer runs them. Claude
  Code runs a command only when it is asked to, so its test costs a little of the account
  of whoever runs it. It wasn't seen on Linux, and on Windows neither was.
- **Codex on Windows** gets its `unelevated` sandbox, which needs no administrator
  (`windows.sandbox`), and nothing is denied it to read, since that one is taken to hold
  writing alone: its pane would say "Isolated, but credentials can be read". Until somebody
  saw it hold there it is refused, as Claude Code's is.
- **Claude Code's settings always say `failIfUnavailable`**: without it a command goes on
  outside where the sandbox can't start. And always `allowUnsandboxedCommands: false`:
  else it may try a command again outside, and a mode or a rule of the person's can say
  yes to that for them.
- **opencode and pi have no sandbox**, and Gemini CLI's wasn't tried: `offered` says why.
- **A mode of Codex's that only reads stays its own.** It is the stricter one for
  writing and reads everything, which the pane says too.
- **What the person writes for an agent decides before Overterm** (`own_sandbox`). A
  flag of his that picks a sandbox or a profile makes it "not isolated", since what
  holds then isn't known.
- **Linux** may lack bubblewrap, socat or the right to make namespaces (`linux_lacks`,
  pure: who asks has looked).

**In the window** (`desktop/crates/app/src/agents/starts.rs`, `walls.rs`) it is part of the
one way in which an agent is started, so one that comes back is no exception.

- What it is held from is read from the disk for each start: the checkout's git folders,
  the repository's other worktrees, the person's keys that are there. A `.git` that can't
  be read is a reason too, since nobody could say then which worktrees are another's.
- Where it can't be held the window asks in its corner, with the reason: Start Anyway or
  Cancel. It asks by itself only for the pane in front and in no other question's place;
  else the bar says "wasn't started", and a press there asks.
- **Start Anyway is a yes to the reason that was read.** If there is another one by the
  time that it starts, it is asked about anew. It isn't kept: the session's file has
  `isolation`, as the Swift app's, and the next start is refused again.
- The bar says "Not isolated", or "Isolated", until the agent has ended, and the agent of
  that pane alone is told it isn't, among its tools' instructions (`Host::told`).
- **One that was stopped (Control-Z) is followed** (`agents/aside.rs`): the shell says of it
  what it says of one that has ended. Nothing is said while the shell has the terminal, for
  another may be started there by hand; the words are back once the agent is. The session's
  file goes on saying that it is to be isolated.
- New Task asks for one that is isolated, the + menu has a line for each agent that can be
  (New Codex Tab, Isolated), and a session's file may ask. Which agents can be is
  asked before (`isolation::refused`, by the same rules): the others have the reason there
  instead of a tick.
- **A plain new tab in the worktree of a task that was begun isolated is isolated too**
  (`Host::new_agent`), for an agent that has a sandbox. One that has none starts as asked.

### In a container

New Task can put an agent in a Linux container of its worktree instead
(`core/crates/agent-container`, `app/src/agents/container.rs`): on a Mac, with Docker
Desktop on this computer. What follows is what its code doesn't say at once.

- **Linux and Windows say why not.** A container's user isn't the person there, so the
  files would change owner; and a worktree of Windows can't lie at its own path in a Linux.
- **The image is built by the person's press**, in a terminal: never by itself, never
  pulled. Until then the sheet makes nothing, and an agent that is to be in one isn't started.
- **git is shared and mostly read-only**: objects, refs, logs and the worktree's own git
  folder can be written. So a branch can't be deleted or renamed in there. Git that
  Overterm runs in such a worktree runs no hook, filter or program that its files name.
- **The network belongs to the container**, and the file says both (`container:internet`).
  One that is there with another network isn't entered; a saved layout says none and takes
  the one that is there.
- **A pane whose key went into a container stays one of a container's for the bridge**, as
  long as it is there: whoever is in it may have kept the key.
- **Every agent of that worktree goes in.** One that isn't in the image is asked about.
- **The task's words aren't typed into it**: an agent in there may ask for its login first,
  and nobody here sees that. They are offered to be copied. The setup runs in there.
- **It rests ten seconds after the last pane that was in it**, and a minute after the app
  started where no tab went back. With its worktree it is stopped, then removed. What was
  left, and is this preview's by its owner's label, is swept as the app starts.

## The agents' bridge

`core/crates/bridge` (`overterm-bridge`) is the server by which an agent in a pane
reaches the app: the Model Context Protocol over HTTP on 127.0.0.1. It has no tool
of its own, and no interface. `cargo doc -p overterm-bridge --open` has all of it.

**A feature gives its tools from its own crate** (`Feature`), and how a tool is
made says what it does to the world:

| Made with | For | A person |
|---|---|---|
| `Tool::reads`, `reads_outside` | what changes nothing | isn't asked, unless the tool does (`Call::ask`): stored passwords, a request's body |
| `Tool::changes`, `destroys`, `acts_outside` | what does | is asked: such a tool gives a `Plan`, and what it does runs after the yes |
| `Tool::shows` | what only the app shows: the tab in front | isn't asked. Six tools may be made so (`UNASKED`), any other is refused at the start |

**What is guarded by a mark of the person's**, as production is, names the setting that
holds the marks (`Feature::guarded_by`), and is off as long as the app doesn't know
them: unread, nothing would be marked, and everything allowed. A feature with a `tf_`
or a `k8s_` tool that names none is refused at the start.

A plan asks its own question (`Plan::ask`), the one of its tool, where a yes may
stand for the session or for always (`Plan::act`), or says that this call changes
nothing (`Plan::only_reads`: a SELECT). `Yes` is made by the bridge alone, so the
code that writes can demand one. `Trial` calls a feature's tools in its own tests,
the way an agent's call goes. A tool's words are held against Swift's by its
feature: `Tool::described` and `Tests/Answers/bridge/tools.jsonl`.

- **A key for each pane** opens that pane's address and no other. It is 32 bytes of
  the system's, compared in the same time whatever is wrong with it, and is told to
  the pane's environment alone (`OVERTERM_MCP_TOKEN`): the config file names the
  variable. Without random bytes there is no key, and the pane starts without the
  bridge. It is gone with its pane.
- **A page in a browser gets nowhere**: a request is refused by where it comes from
  (`Origin`) and by the name it was sent to (`Host`), before its key is looked at.
  A container's pane has one more name for this computer.
- **What is read has a size and a time** (`Limits`): the head, a message (16 MB), a
  hook (1 MB), the pause between two pieces, the time in which an answer is taken.
  A place for a new connection is held only until its request was read. A pane runs
  32 calls at once, all of them 256.
- **A call has a thread of its own** and may block. The connections have one, on a
  runtime that is the bridge's: the window's thread never waits for it, and it
  doesn't keep the app from quitting.
- **A call is given up** by its agent (`notifications/cancelled`), its pane's end or
  the app's: `Call::cancel`, `on_cancel`, `wait`. It gets no answer then. A client
  that only goes away leaves its call to run, as the protocol wants it: what was
  begun is ended. Of two calls with one id and no session neither is given up.
- **A person is asked in one place** (`Bridge::questions`, `answer`), named with
  the tab and the agent, all characters in sight. A question goes when its call,
  its tab or its pane does, and after ten minutes; a name that isn't the one asked
  for leaves it open. While a tool's question is open its pane's next calls of that
  tool wait for the same answer.
- **Every text an agent reads is masked** on its one way out, errors too. The log of
  what was called (`Bridge::calls`) is in memory, without secrets, 50 a pane.
- **An agent hears that its tools changed** on its session's stream, once for each
  new list, if it has read another. `Bridge::update` after a setting changed does
  it; `Bridge::behind` says whose agent hasn't read the new one.
- **The app hands in a `Host`**: who works in a pane, what is always allowed, what
  becomes of a hook. It is called on the bridge's threads, so it answers from what
  the app keeps, never by waiting for the window.

Not as Swift has it: Swift looks at neither `Host` nor `Origin`, has no time in
which a request must come, answers with any version it is asked for, and doesn't
hear that a call is given up. Spoken are 2025-06-18 and 2025-11-25. A client that
asks for an older one is told 2025-11-25; of 2026-07-28, which has no sessions, a
client reads that it isn't spoken (400) and begins as before.

### In the app

`desktop/crates/app/src/agents.rs` joins it to the windows. A pane is given its address
and key as it starts, and they end with it. The bridge's threads read who works where
from what was written down when the windows were last looked at, as the notices do; they
never wait for a window. If a pane can't be given a way in, it starts without, and its
bar says "No tools" and why.

**What an agent asks is a card over its pane** (`desktop/crates/ask`), and it takes no
yes that may not have been meant:

- It never takes the keyboard. Return says nothing, not even after a name was typed.
- Its buttons do nothing until all of it has been in sight for 0.7 seconds, where it is
  and with its window in front. That begins anew when it moves, when it comes back and
  when its window comes to the front, and the pointer has to go down after it too.
- What says yes stays shut until the end of a long question was in sight.
- Where the person looks elsewhere, the tab is marked and he is told of it, as of a
  program's own word.

**What agents are given**: a line of what they do (`set_status`, in the card under the
tab) and a question with a few answers (`ask_user`), both from `core/crates/agent-tools`
and both behind `agents.coordination`. A switch holds at once, also for the agents that
run; one that somebody else turned in the file holds once the person has kept it.
`agents.alwaysAllowedTools` is read, though no tool here offers "always" yet.
Terraform's tools (`core/crates/terraform-agents`) are behind `terraform.enabled` and
`terraform.agentAccess`, and off while the app doesn't know what the person marked as
production (`agents/roots.rs`): an agent that calls one reads that. They and the editor's
help have one `Runs` and one `Session`. *Not as in a terminal*: terraform has the app's own
environment and not the login shell's, so what only the person's shell sets, `AWS_PROFILE`
say, an agent's plan hasn't got. The question says which profile it is, or that none is
set. An agent finds the bridge only if it is started with it.

**What the app reads for its own pages** agents have too, each group behind its own switch
(`agents/computer.rs`, `agents/clusters.rs`). They only read, but for one:

- **Activity's** (`port_holder`, `port_list`, `proc_mine`, `proc_left_behind`, `proc_list`;
  `activity.agentAccess`) and **Disk's** (`disk_free`, `disk_checkout`, `disk_worktrees`;
  `disk.agentAccess`) answer from the page's own sampler and census, which reads the
  computer once for all who ask. An agent is told of its own checkout with its paths
  relative and masked, and of anything outside only what Swift tells. Whose a pane is they
  know by what the sampler was last told of the windows, so the windows are looked at
  whether a page shows or not.
- **`disk_trash` asks the person to move folders of the pane's own checkout to the trash.**
  It is there only where a folder can go to one. Only what a rule calls build output, or
  dependencies where a person's own press wouldn't need a name typed; each folder is looked
  at before the question and again just before it goes. It is asked every time, at most once a
  minute, for the checkout's own `target` too, and no yes counts for the next. Nothing is
  ever deleted.
- **Kubernetes'** (`k8s_…`; `kubernetes.agentAccess`) are in `core/crates/kube-agents`,
  over the page's contexts, ways and scopes (`overterm_kubernetes::Asker`). With no page on
  screen the kubeconfigs are read for the question and not looked at again; a way to a
  cluster closes when nobody has used it, as the page's does. Everything is a GET. Of a
  Secret and a ConfigMap there is their row, never a value, and no Helm release is opened.
  `kubectl`'s own current context is never taken: it is the one named, the checkout's, or
  the page's. While a mark can't be understood there is no `k8s_` tool at all, as there is
  no `tf_` one.

**An agent is started in one place** (`agents/starts.rs`), a new one as one that goes on
with a conversation, so that nobody who starts one can forget what it is to be refused.
`Host::new_agent` opens a shell, and that is given the agent's line as if the person had
typed it: with his `PATH` and his aliases, in the folder that his files went to, and the
shell is there again when the agent has ended.

- **The checkout is read anew each time** for roots that are marked as production, off the
  interface's thread. If the marks can't be read, Terraform's writes are refused; if
  nothing is marked, they aren't. A guard is off only where the person's value is `false`.
- **It is typed only once the shell waits for a line** (`TerminalPane::waits_for_a_line`).
  A line has some 9,000 characters with every rule, and while a shell reads its files the
  terminal keeps 1,024 of them on macOS, 4,096 on Linux. If the settings, the marks or the
  shell's folder are others by then, the line is made anew.
- **It isn't typed at all** after 20 seconds, behind something that the person typed, into
  a shell that nobody here writes for (all but zsh, bash, fish and PowerShell), or where
  one of its files can't be written. The pane's bar says "Claude Code wasn't started", why
  is over the word, and a press on it tries again.
- **What can't be refused is said** in the bar for as long as the agent runs: Codex and pi
  know no way to refuse one command, "terraform writes not guarded".

In zsh with oh-my-zsh's paste helpers 9,000 characters take 1.6 seconds, in zsh as it is
0.1. The shells' scripts tell the pane at most 1,900 bytes of a command: the terminal
leaves out a mark of more than 2,048, and the tab would never say that Claude runs in
it. Not as Swift has it: Swift doesn't wait for the shell. fish and PowerShell are
written for by their manuals and not tried.

**A program that isn't there is said before its tab is opened** (`agents/looking.rs`,
`overterm_agents::finder`): the window asks in its corner whether to open the tab anyhow.
It is looked for on the `PATH` that the person's own shell says, which is asked once as
the app starts, in the background and ten seconds at most (`login_environment`), and
again after an agent wasn't found. For Claude Code its installers' folders count too, as
an alias may lead there. No agent is run for it.

- As long as that isn't known, the tab opens as before, and so it does when a folder
  doesn't answer within 0.3 seconds. It isn't known in an isolated run, where the
  configuration has a `command` in the shell's place, and when the shell doesn't say.
- A folder that macOS guards (Desktop, Documents, Downloads, iCloud Drive) isn't looked
  into, or the system would ask the person. With one of them in the `PATH` nothing is
  said to be missing.

**Agents go on where they were** (`agents/returning.rs`) when the app is opened again, if
`general.restoreTabs` is on: by the same one place, so with the guard read anew. The
session has each pane's agent (`paneAgents`, as the Swift app's file has it).

- **What runs is read among the processes** (`Panes::agents`), when another program was
  begun in a pane, every half minute, for `/clear` turns to another conversation in the
  same process, and once more as the app quits. One that has ended isn't started.
- **Each gets its own conversation** (`overterm_agents::start::restored`). Claude Code's is
  known, from what it writes about itself while it runs. Of Codex, pi and Gemini CLI it
  isn't, and it is the folder's last one; where two of a kind were in one folder the
  person picks, if the agent has a list for that. One that was asked nothing begins anew.
- **It starts when its tab is first looked at**, as the shells do. If the app is quit
  before, it is still to go on the next time.
- **A conversation that is gone is said** in the bar, "Claude Code didn't go on", and a
  press there starts a new one: when its folder isn't there any more, and when the agent
  ends within 15 seconds with a failure. For what it said itself one looks into the
  terminal.
- A tab that is closed and opened again has a shell alone, as in the Swift app. Taking the
  Swift app's tabs over takes no agents: they go on there.

**Quitting can wait for the agents** (`desktop/crates/window/src/quitting.rs`; the rules
are `overterm_agents::quit`'s). Where one is in the middle of a turn, the question at
quitting has Quit When Agents Finish first, then Quit Now. The menu has a line for it,
`app.quitWhenAgentsFinish`, without a key of ours.

- Every window's strip says it meanwhile: "Quits when 2 agents finish", in orange
  "Waiting: … needs you" while one asks, and the last five seconds. A press there has
  the agents to go to, Don't Quit and Quit Now….
- All must have been quiet for five seconds. A question of an agent's holds it.
- An agent that never says when it works isn't waited for, and the question says so.
  One whose tab is suspended counts as one of those.
- **Unsaved files are asked about first**, and at the end again only if they were changed
  since (`Item::unsaved`). One that is to stay open ends the wait. While any of these
  questions stands, nothing ends by itself.
- It is written down nowhere. When the system logs the person out it doesn't come
  through here, and nothing is offered.
- **The last window's close offers it too**, for the app ends with that window. Closing
  the last tab doesn't.

**What a close would take is asked about in one place** (`desktop/crates/window/src/losses.rs`),
whatever the person has set about closing: of a pane, a tab, a window and the app.

- A feature says once, by `would_lose`, how to find what it would lose, each thing by a
  name of its own; what is asked about them and what each button does is its own too. The
  window asks, and at the end of a wait only about what is new since.
- What ends with the app and nobody has to be asked for (`ends_with_the_app`), a plan on its
  way, is said in the question that is asked anyway. Where none is, the app just goes.
- An answer may let something end first (`Then::Ends`). Nothing is closed meanwhile, the
  person goes on working, and is asked once more when it has ended. Or it goes once
  something is done (`Then::GoesAfter`).
- **An answer is for that close alone.** Who keeps one hears by `on_stay` that the app
  stays after all, at whichever question that was said.
- **A yes that can't be undone is pressed, not given by Return** (`Losing::is_destructive`):
  Return and Escape both stay, and the button is the colour of one that destroys. The
  system's own box gives its first button Return, so such a question is the window's own.
- **Terraform is in there** (`desktop/crates/app/src/terraform/losses.rs`; the words are
  `overterm_terraform::closing`'s): a write that somebody typed in a pane, read among the
  processes at that moment, and with the app its own applies, which go on without it, and
  the tests that make real things. Interrupt sends to the terraform in the pane what
  Ctrl-C does.
- **A disk that doesn't answer keeps nobody from being asked.** Which checkout a write is in
  is asked of the disk, for a second at most; then its folder's own name stands in the
  question. A look at a close that reads the disk asks through `overterm_platform::Unanswered`:
  a read that hangs is left on its thread, and who quits again waits for that one's answer
  and starts no other.
- *Not yet:* the pane doesn't say that its terraform was interrupted and is ending, beyond
  what terraform prints.

## The notices

`desktop/crates/notify` (`overterm-notify`) is what the system tells the person while
he looks elsewhere. `Notices` decides it and asks no system anything: it is told what
is news of a tab (`News`) and where the tab is (`Place`), and gives orders: show this
one, take those back, say it in the window. `Desktop` carries them out, one for each
system, and a press comes back through `Notices`, which leaves it as what is to be
done. `Badge` has the number of tabs that need the person on the app's picture.

The app joins it to the windows (`desktop/crates/app/src/notices.rs`): it looks at
all of them after each change of one, so that a tab that moves is neither gone nor
new. What is told, how and with which sound is `notifications.*`, and a change of it
holds at once.

- **Who sees it is told nothing**, nor of a tab that is muted or was just closed.
  With Overterm in front the system says nothing of a tab; the window does, of one
  that waits. What is about every tab (a disk, what was spent) is said everywhere.
- **While an island is focused** what failed or finished elsewhere is held, and
  told in one notice when the focus ends, if it is still so. Who waits for the
  person comes through.
- **Once**: what stands there already isn't said again. The next notice of a tab
  takes the place of its last. `Notices::over` belongs beside every
  `Attention::over`, `quiet` beside a look at the tab, its muting and its closing.
- **It can be read on a locked screen**, so every word goes through
  `overterm_agents::shown`: a command's passwords are masked, what can't be seen is
  said. `notifications.showWords` off leaves only "An agent waits for you", without
  the tab's title and without buttons. The list of settings is made from the Swift
  app's and doesn't have this one: it holds when it is written into `settings.json`
  (`OWN` in the app's `settings/disk.rs`), and the settings page can't show it yet.
- **A page's notice says its site**, whatever title the page gives it.

**An agent's question is answered from its notice** (`notices/asking.rs` in the app)
by the Inbox's rule, that nobody allows what they weren't shown. It is stricter here,
as a notice shows less:

- **A press on the notice opens the pane**, the one that asks where a tab has several.
  Where a system's notices have no buttons that is all there is.
- **Deny** is there where the question has one choice that can only be a no
  (`Question::certain_no`).
- **Allow** is there where one choice can only be a yes for this once (`allow_once`),
  `may_take` agrees, and the whole command stands in the notice: four lines of 40
  letters, nothing cut, nothing masked, nothing begun above the screen. A yes for
  always never is, nor one to a write of Terraform's.
- **The question is read off the screen before anybody is told**: an agent says that
  it asks a moment before it draws what. With none on the screen after 0.9 seconds it
  is told as the agent's word, with a reply.
- **It takes its notice with it.** The screen is looked at every second and a half
  while the notice stands, and only read when something was printed. A question that
  isn't there in two looks is over; another one is told in its place.
- **An answer goes the one way that all go** (`Workspace::answer_agent`): one key, once
  the screen of that moment still asks the same. Then he stays at his other program.
  Where it wasn't taken, or the notice was an old one, the pane is opened and the
  window's corner says why. A press never counts twice.

### The three systems

Each is asked for nothing before the first notice that is due, and an isolated run
asks for nothing at all. A tab's window also asks for attention, which needs no
permission: the Dock's picture jumps, the taskbar's button flashes, on X11 the desktop
is told; Wayland has nothing for it.

| | macOS | Linux | Windows |
|---|---|---|---|
| Through | UserNotifications, by itself | the desktop's service on the session's bus | GPUI's toasts |
| Needs | an app bundle, and the person's yes | a service; without one there are none | a key in the registry, from the installer |
| Without | the window says where to allow them, once a run | nothing is said | the window says so, once a run |
| Buttons, taken back | yes, yes | where the service has buttons, yes | yes, yes, but for those that stand when the app quits |
| A reply in words | yes | KDE | no |
| A sound | yes, by its name | the desktop's | none |
| The number of tabs | in the Dock | no | on each window's button in the taskbar |

- **macOS** ends a program that asks for its notification center from outside a
  bundle, so there it isn't asked: `make rust-run` shows no notices. The permission is
  asked for with the first notice, which waits for the answer; after a no it isn't
  asked for again. A choice and a reply need the Mac to be unlocked. Its center
  answers on queues of its own: such a block may only send.
- **Linux**: the text is escaped only for a service that says `body-markup`. The
  service's signals are read as one stream, in their order: a press is followed at
  once by the notice's end. The tests have a service of their own, over a socket and
  over a `dbus-daemon` of their own; none reaches the session's.
- **Windows** shows notices only of programs that it knows by a name. GPUI would write
  that name into the registry itself. This app writes nothing there: it only looks
  (`toasts/registry.rs`), and without the key asks GPUI for nothing.

### What the installer makes on Windows

For the person who installs, nothing for the whole computer. First a key, by which
Windows knows the app that shows a notice:

    HKEY_CURRENT_USER\Software\Classes\AppUserModelId\io.github.overcraft-hq.overterm.preview

| Value | Type | What |
|---|---|---|
| `DisplayName` | `REG_SZ` | `Overterm Preview` |
| `IconUri` | `REG_SZ` | the full path of a picture that the installer puts beside the app |

Then the app's entry in the Start menu, with the key's name as its
`System.AppUserModel.ID`. Uninstalling takes both away, the key with all in it.

- The key's name is `APP.id` and `DisplayName` is `APP.name` (`desktop/crates/app/src/main.rs`),
  letter for letter: they change with the app's own name. At the first notice GPUI
  writes `DisplayName` once more, with the same words, into the key that is there.
- **Where this is from.** The key and `DisplayName` are what GPUI 0.3.0 writes
  (`gpui_platform_windows`, `system_notifications.rs`), which says that they are enough
  without an entry in the Start menu. Microsoft's page on the `AppUserModelID` says that
  no notice is shown without the entry. So the installer makes both.
- **Not confirmed:** `IconUri`, its type and which pictures it takes. No page that could
  be read names it. Without it a notice may have no picture of ours, and that is all.
  Whoever builds the installer tries it first.
- None of this has been seen on Windows yet: no test shows a notice, and none may write
  the key.
- An installer that is a package (MSIX) needs none of it: Windows knows the app by the
  package. `registry::knows` has to say so then, which it doesn't yet.

### To try by hand on a Mac

No test may ask for the permission or show a notice, so a person has to see this
once. Above all: **whether macOS lets a bundle show any that is signed ad hoc**, with
no certificate. It makes a bundle in `target`, and asks for one permission, which can
be taken back in System Settings.

```sh
make rust
A="target/Overterm Preview.app"
rm -rf "$A" && mkdir -p "$A/Contents/MacOS"
cp target/release/overterm-app target/release/overterm-{model,page,picture} "$A/Contents/MacOS/"
cat > "$A/Contents/Info.plist" <<'END'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>io.github.overcraft-hq.overterm.preview</string>
<key>CFBundleName</key><string>Overterm Preview</string>
<key>CFBundleExecutable</key><string>overterm-app</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>0.0.0</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
END
codesign --force --sign - "$A"
open "$A"
```

| Try | What should happen |
|---|---|
| `sleep 5; printf '\e]9;May I?\a'`, and at once to another app | The Dock's picture bounces once and says 1. macOS asks whether Overterm Preview may send notifications. If it never asks, look in System Settings ▸ Notifications for what it says of the app: then an ad hoc signature isn't enough |
| Allow it | The notice comes now: the tab's title, and "May I?" |
| Press the notice | Overterm comes to the front with that tab. The notice is gone, and the number too |
| The same command; back in Overterm with `cmd-tab` instead of a press | The notice goes from the list as you see the tab |
| The same command in one tab, and a second tab in front | In Overterm the corner of the window says it, and nothing comes from macOS |
| System Settings ▸ Notifications ▸ Overterm Preview, off; the same command, and away and back | Nothing comes, and as you come back the window says once where to allow it. Nor does macOS ask again |
| `claude` in one tab, a second tab in front; ask it for `make --version`, and at once to another app | One notice, with the command, and Deny and Allow under it (a Mac keeps them behind Options, or shows them as the pointer rests there). **All of the command is to be read before Allow can be pressed**: if the banner cuts it, say so |
| Deny there | The Mac stays at the other app; back in Overterm the agent was told no, once |
| The same with a command of ten lines | Deny alone |
| The same, answered in the pane by hand while the notice stands in the list | The notice goes by itself, within some three seconds |
| The same with the Mac locked, if it shows notifications there; press Allow | macOS asks to unlock first |
| Quit with a notice standing | It is gone |
| Build and sign it once more, and `open` it | Whether the permission is still there: a new build may be a new app to macOS |

## 3D files (`overterm-model3d`)

A file's bytes in; meshes, where each stands, colours, pictures, units and
notes out, or a sentence for a person. Nothing is drawn here.

| Format | What is read | What isn't |
|---|---|---|
| STL | text and binary, two makers' colours in it, separate shells counted | |
| OBJ | groups, polygons, `Kd` colours and `map_Kd` pictures | curves, lines, points |
| PLY | text and both binaries, colours of points and faces | clouds of points |
| 3MF | objects in objects, units, colours and materials, what Bambu Studio, OrcaSlicer and PrusaSlicer say of parts | pictures, beam lattices, encrypted ones |
| glTF, GLB | the scene, strips and fans, sparse and quantised numbers, base colours and pictures | Draco and Meshopt; other maps; skins and animation (as modelled) |
| STEP | AP203, AP214, AP242: assemblies, names, colours, units, every kind of surface | AP242's own triangles, dimensions (PMI) |
| IGES | trimmed and bounded surfaces, solids of faces, groups placed again, colours | solids of blocks and cylinders (CSG), drawings |
| BREP | OpenCASCADE's text form | its binary form |
| USD | text, bytes and packages; layers, inherits, variants, references, payloads, specializes; meshes and their subsets, solids, instancers, preview materials | value clips; skins and animation (the first moment); curves, points, volumes; MaterialX |

**The readers are ours.** Looked at in December 2026, of what `deny.toml`
allows:

- STEP: nothing old enough. OpenCASCADE, what the Swift app has, is LGPL, two
  and a half million lines of C++, or WebAssembly that needs an engine. Of the
  crates in Rust that make triangles, most younger than half
  a year, the best (`haecceity`, 0.7) reads what we do, with 420,000 lines
  behind it and 44 releases in two months. If ours has to be given up,
  that is the one.
- USD: `openusd` 0.9 reads more of it than we do, in 160,000 lines, one file of
  them under Pixar's own licence (TOST 1.0), which `deny.toml` doesn't allow and
  `cargo deny` doesn't notice.
- The other five are small, all of them together 2,500 lines here.

What others do is a constrained Delaunay triangulation (`spade`), pictures
(`image`), deflate (`miniz_oxide`) and JSON.

**Exact surfaces** (`cad`): each face's edges are cut into points once, shared
by the two faces, then laid out in the surface's own two directions and
triangulated there, with more points where it bends: enough for a triangle
to stay within 0.1 % of the body's size of its surface, and for a curve to turn
20° at most between two points.

**How we know.** The Swift app's test files give the same triangles, sizes and
colours. Real files were laid beside today's readers by box and area: of the
377 STEP files OpenCASCADE 7.6.1 reads (KiCad's parts, NIST's and CAx-IF's test
cases) 376 are alike, and in the last it draws whole balls where the file has
parts of them; of 100 IGES and BREP files 99, the last with 3.5 % less surface;
of the 125 USD files ModelIO shows something of, 100 are the same, 24
differ where ours is finer or keeps to the format, and one is made only of files
outside its folder, which the Swift app refuses too. `cargo run --release -p
overterm-model3d --example facts -- <files>` prints what was compared. The files
aren't checked in.

### The process

The app never reads a 3D file itself. `process::Reader` starts `overterm-model`
(it has to lie beside the app), writes the file to its standard input and has
the model back in a form of our own (`wire`), checked again number by number.
A file beside the model, a texture or a USD layer, is asked for by name; the
app answers from the model's own folder, never through a link that leads out.

Before the process reads a byte of the file it closes itself off
(`core/crates/reader`, which every such program shares). This needs no
privileges and no crate of others. On Windows nearly all of it is done as the process is
started (`Command::confined`, in `overterm-platform`), and one that wasn't
started so reads nothing:

| | macOS | Linux | Windows |
|---|---|---|---|
| by | a sandbox profile that allows nothing | a seccomp filter with 24 calls, and memory that can't be run | an AppContainer without capabilities, a job; by itself, mitigations |
| files | none | none | none |
| network | none | none | none |
| other programs | none | none | none |
| memory (4 GB) | counted | counted, `RLIMIT_AS` | counted, the job's |
| processor (300 s) | `RLIMIT_CPU` | `RLIMIT_CPU` | the job's |
| time (180 s), a person's stop | the app's | the app's | the app's |

Memory is counted by the process's allocator: past the limit it says so and
ends. Where the system won't close it off, nothing is read. `overterm-model
--check <folder with a file called "file">` tries each way out and says how
that went; from a shell on Windows it says "not closed".

**What stays on a person's computer (Windows).** Windows starts nothing in an
AppContainer it has no profile of. The app's is made with the first file it
reads and kept: the folder `%LOCALAPPDATA%\Packages\overterm.confined`, and keys
under `HKEY_CURRENT_USER\Software\Classes\Local Settings\Software\Microsoft\
Windows\CurrentVersion\AppContainer`. Nothing is ever put in it. **An uninstaller
has to take it away**, with `DeleteAppContainerProfile("overterm.confined")`.
Isolated runs and tests have `overterm.confined.isolated`, deleted when the last
of them has no such process any more; one that was killed leaves it to the next.
The tests that need it run only where `OVERTERM_CONFINED_TESTS` is set, as on
GitHub.

Two readers at once are in the same container, and not closed off from each
other: one that a file has taken over could read what the other holds, or change
the model it gives. It can tell nobody, having no files and no network but its
answer to the app, which is a model and names of files beside its own. So the
worst is a wrong picture of another file.

**Damaged files.** `tests/models/hostile.rs` damages every test file from fixed
seeds, thirty times each in a normal run. No reader panics; `spade` can, at a
face whose loops cross, and that is caught where the face is made, so the
program can't be built with `panic = "abort"`. For a long run, or with files of
your own:

```sh
OVERTERM_MODEL3D_FUZZ=20000 OVERTERM_MODEL3D_SEED=1 \
  CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS=true \
  cargo test --release -p overterm-model3d --test models nothing_damaged -- --nocapture
OVERTERM_MODEL3D_FILES=<folder> …   # its files in place of the tests' own
```

On an M1 Max, in release, from the file to the model in the app:

| | Time | The process's memory | The app's |
|---|---|---|---|
| A bracket, or the tests' STEP and USDZ | 12 ms, nearly all of it the start | | |
| An STL of 1 million triangles (50 MB) | 130 ms | 157 MB | 21 MB |
| An STL of 5 million (250 MB) | 640 ms | 470 MB | 93 MB, the model itself |

The program is 3 MB.

## Previews (`overterm-preview`)

A file shown other than as text. `Preview::of` alone decides which files those
are, by name and first 4 KB, and `PreviewPane` shows one as `EditorPane` shows a
text. The app's `document.rs` holds the two for a file: one that is text as well
(OBJ, STEP, a text STL, SVG, a table) has a bar to choose, and ⇧⌘V or
Ctrl+Shift+V; an SVG opens as text, the others as they look.

Its parts that know nothing of a window are tested as such: `model/camera.rs`,
`model/facts.rs`, `model/viewing.rs` (what a person has chosen, and which part is under
the pointer), `picture/place.rs` (fit, zoom, moving), `pointer.rs`. `surface.rs`
is what models and pictures are drawn with: something slow makes pictures on another thread,
always of the newest view, and the interface's thread only shows the last one.
Colours and controls are all in `look.rs`, to be replaced by the design system.

### 3D models

Drawn on the processor (`model/draw`), by all its cores: triangles with a depth
of their own in tiles, then light, then lines. While it turns, one picture as
fast as they come; 90 ms after it stands still, sixteen, each moved by less
than a pixel, added up to smooth sides. Of more than a million triangles, and
of a wireframe, a rough mesh made as the file is read (400 cells along the
longest side) is drawn while it turns, as long as a cell is under 5 pixels.
A machine that needs more than 24 ms for a picture gets a smaller one while it
turns.

It was measured against wgpu drawing off screen with four samples and reading
back, 1600×1200 pixels, milliseconds for a picture while turning, half of them
below the first number and 95 in 100 below the second (December 2026):

| Triangles | M1 Max | with lines and grid | i7-6700 (2015, 4 cores) | with lines and grid | wgpu: M1 Max | wgpu: GTX 970 |
|---|---|---|---|---|---|---|
| 100,000 | 3.7, 4.6 | 4.9, 7.9 | 11, 12 | 18, 18 | 0.8 | 2.5 |
| 1 million | 6.6, 17 | 7.7, 9.8 | 21, 22 | 28, 32 | 1.1 | 2.8 |
| 5 million | 7.1, 11 | 8.4, 11 | 21, 22 | 27, 31 | 2.6 | 4.3 |

wgpu is several times as fast and was not taken: ours is fast enough on a
machine of 2015 without its card, gives the same picture on every system, is
tested by its pixels on machines without a card, and needs no driver and no
crate that isn't there. On macOS and Windows GPUI draws without wgpu, which
would have been 92 crates and 10 MB more.
`cargo run --release -p overterm-preview --example turn -- <files>` measures it
again.

In the app's own window, from the hand's move to the picture on the card
(`OVERTERM_DIAGNOSE_ONLY=preview`; the Mac was busy with other builds, and the
i7's screen shows 60 a second):

| | M1 Max, 1600×1130 | i7-6700, 800×565 |
|---|---|---|
| An STL of 1 million there and at rest, from its file | 0.5 s | 0.7 s |
| of 5 million | 1.1 s | 2.1 s |
| Pictures a second while it turns, 1 and 5 million | 96, 103 | 59, 60 |
| as a wireframe | 75, 69 | 56, 52 |
| At rest again after it, 5 million | 0.4 s | 0.7 s |
| The interface's thread, a frame | 1.3 ms | 0.7 ms |
| The window held at most | 3 ms | 6 ms |

### Pictures

PNG, JPEG, GIF, WebP, BMP, TIFF, ICO and SVG, and on a Mac HEIC. GIF, WebP and
PNG that move, play. Elsewhere HEIC is said not to be shown: no decoder of it
has a licence we can ship.

- **Limits**: a file of 100 MB, 150 million pixels, 1 GB for a decoder, one
  picture decoded at a time, off the interface's thread. More than 4,096 pixels
  a side are kept as 4,096 (the line below says the file's own size). A moving
  one over 16 million pixels shows its first moment.
- **As it is meant**: turned as EXIF says, its colours from its profile to sRGB,
  a board behind what is transparent. Enlarged, its pixels have sharp sides.
- **SVG** is drawn by resvg, with the system's fonts. Files it names
  aren't read, nor drawings inside it. 500,000 elements with what `use` repeats,
  5 million as often as they are drawn, ten seconds.
  Its parts may name each other (`use`, clip paths, masks, patterns, markers,
  filters), and usvg follows each name by a call: a row of a thousand, or a
  circle of three in 300 letters, would end the app by filling the stack.
  `svg/reach.rs` walks the same way first, style sheets included, and lets
  through 1,000 elements in one another, what is named counted as sixteen, on a
  stack ten times what that takes. None of 17,820 drawings in installed
  programs and packages comes near it. With a new version of usvg its tests
  draw the deepest of each kind.

**Their process.** The app decodes none of them itself. `overterm_pictures::
Reader` starts `overterm-picture`, closed off as `overterm-model` is (The
process, above; the code is `core/crates/reader`'s for both), with 3 GB, and two
minutes, an SVG ten seconds. It ends with the answer, at a person's stop and
with the pane. It is a program of its own and not a task of `overterm-model`:
neither has the other's decoders in it, nor what mistakes they may have.

- **Words in an SVG**: a closed process opens no font. It asks the app, by
  family and style or for a letter the font lacks; the app looks among the
  installed ones as usvg would and hands the file in. On Linux it looks further:
  "sans-serif" is there the name of a font that need not be installed. A font
  may have 200 MB (macOS' emoji have 183), a drawing's together 400 MB, 2,000
  questions; past that the drawing is without them. The process never learns a
  path.
- **What moves** is decoded in the process as it is played: one moment waits in
  the app, one is made and one is on its way, never the whole. A picture that is
  held, or in a hidden window, holds the process still. A moment that takes ten
  seconds ends it, and the last one stays.
- **HEIC** is macOS' own: ImageIO takes the file apart in the closed process and
  gives the video in it to `com.apple.coremedia.videodecoder`, a service that
  macOS closes off itself. That one name is let through, for HEIC alone, as in
  the profiles of WebKit and Quick Look, and how many processors there are:
  where that is refused, one with all of its colours (4:4:4) comes out empty.
  The service's libraries have to be loaded before the process closes, so it
  first reads a HEIC of ours, of 64 × 64 pixels. What ImageIO takes isn't seen by our allocator: every 20 ms a thread
  holds all the process has against the limit. Where the service can't be
  reached ImageIO gives an empty picture and no error; that is a sentence too.
  The driver that ImageIO has scale and convert in hardware stays closed. The
  system's software does it as well, but spreads the colours, which most such
  files have at half the size, by repeating them: of 194 files that come with
  macOS a value is 1 in 255 off on average, more only beside an edge between
  two strong colours.

From the file to its pixels in the app, in release:

| | M1 Max | read by the app itself | i7-6700, Linux | read by the app itself |
|---|---|---|---|---|
| A PNG of 32 × 32 | 11 ms | 0.02 ms | 2 ms | 0.02 ms |
| A PNG of 640 × 480 | 12 ms | 0.4 ms | 6 ms | 3 ms |
| A photograph (JPEG) of 12 million pixels | 51 ms | 18 ms | 148 ms | 112 ms |
| An SVG icon, drawn 2,048 wide | 18 ms | 1 ms | 36 ms | 18 ms |
| An SVG with a letter only the emoji have | 92 ms, their font of 183 MB on its way | | 62 ms | |
| A HEIC of 640 × 480, of 12 million pixels | 120 ms, 220 ms | | | |

On a Mac most of the 11 ms is the sandbox being put on: less than one frame of
a screen of 60. Of a HEIC's, 100 ms are the service's libraries.

A moving picture of 1920 × 1080 holds 37 MB in its process for as long as it
plays. The program has 6.5 MB. `cargo run --release -p overterm-pictures
--example read -- <overterm-picture's full path> <times> <files>` measures.

### Tables

CSV (`.csv`), TSV (`.tsv`, `.tab`) and JSON Lines (`.jsonl`, `.ndjson`), with
their names as the first row and as many rows as there are: the Swift app shows
the first 5,000. `overterm-table` keeps no row. It goes through the file once,
remembers where every 256th begins, or one after each 64 KB, and reads what is
looked at from there; the view keeps 40 pages of 32 rows and 64 MB at most.
What is on the screen is drawn, no more, and a table's place is counted in
64 bits: GPUI's lists count in 32, which stand still no longer after some
hundred thousand rows.

- **Read as** RFC 4180 has it, quotes with separators, line breaks and quotes in
  them. A `.csv` whose first row has no comma but semicolons, or tabs, is read
  by those, as Excel writes it in half of Europe. UTF-8, UTF-16 by its first two
  bytes, and what is neither is Latin-1, which the line below says. A row with
  more cells than names has its further ones without a name; 16,384 columns.
- **Of the text**: with edits that aren't saved, the table is of what is written
  in the editor, which costs no copy. Saved, or without any, it is of the file,
  and follows it: from where one looks, as wide, sorted as it was.
- **Sorted** by a press on a name, up, down and as the file has them: numbers as
  numbers, words with numbers in them by those, what is empty last. Two million
  rows can be; the order is all that is kept.
- **Copied** as text with tabs, CSV, JSON, a Markdown table or INSERT
  statements, 64 MB at most, off the interface's thread.
- A cell shows 1,000 bytes, a row 256 KB, and "Copy Value" gives all of it.

There is no process of its own for it: the bytes are looked at one by one, in
safe Rust, by nothing that anybody else wrote but `memchr` and, for JSON Lines,
`serde_json`. `tests/random.rs` compares it with a plain reader of a page's length.

In release, on an M1 Max (`cargo run --release -p overterm-table --example rows`):

| | First rows | All of it known | 32 rows anywhere | Sorted |
|---|---|---|---|---|
| CSV, 116 MB, 1.9 million rows | 0.5 ms | 124 ms | 0.04 ms | 0.6 s |
| CSV, 493 MB, 8 million rows | 0.5 ms | 524 ms | 0.04 ms | too many |
| CSV, 320 MB in one line, 40 million cells | | 503 ms | 0.65 ms | |
| JSON Lines, 191 MB, 2 million rows | 0.5 ms | 438 ms | 0.04 ms | 1.3 s |

The program that measures has 5 MB at most while it goes through 493 MB. In the
app's window (`OVERTERM_DIAGNOSE_ONLY=preview`), 251 MB with 5 million rows are
there after 33 ms and known after 0.44 s; scrolled by a line or by 10,000 the
window is held 8 ms at most, and the app has 2 MB more than before.

### PDF

Page under page, white whatever the theme is: as wide as the pane, whole pages,
or 10 % to 6400 %; a page by its number (⌥⌘G, Ctrl+Alt+G); words chosen by
letter, word and line, across pages, and copied; ⌘F or Ctrl+F through all of the
document, also over a line's end. The Swift app has PDFKit's view, which has the
scrolling, zoom and copying; the number and the search are more. A file with a
password asks for it and keeps it in memory for as long as it is open. No link
is followed, no script or form runs, no file inside it is taken out, and
nothing it names outside itself is read.

**One renderer on all three systems**: [hayro](https://github.com/LaurenzV/hayro)
(Apache-2.0 or MIT, Rust without `unsafe`, first released in July 2025).
Beside macOS' own, Core Graphics and PDFKit, on an M1 Max in release:

- **Opened**: of 1,643 PDFs that come with installed programs all but one,
  which is cut short and which macOS doesn't open either. Their 2,757 pages were
  all drawn. One file names a font it doesn't have (Chinese); the app hands in
  an installed one, as for a drawing.
- **Alike**: the mean difference of a page is under 5 of 255 on 2,548 of them.
  Of the rest the largest are 12 pages of one red that is another red in macOS'
  meaning of plain RGB, then icons of a few pixels, half a pixel elsewhere, and
  hairlines, which hayro draws stronger.
- **Not shown** in 31 files made to try one thing each: a marker or a frame that
  the file describes without drawing it (PDFKit draws those, Core Graphics
  doesn't); overprinting; and a symbol font that is named, not enclosed, comes
  out as letters. CMYK is converted without a profile, a little other than
  macOS does.
- **Words**: 98.9 % of 599,742 are PDFKit's. What differs is mostly the order of
  a page's head, and letters that are written as typed here: an Arabic or
  Kangxi letter by its form there, so that it isn't found.

| | hayro | its process | Core Graphics | |
|---|---|---|---|---|
| A page of those files | 0.2 ms half of them, 7 ms 95 in 100, 54 ms at most | | 0.2, 14, 358 ms | |
| A scan of 300 dpi (60 pages, 107 MB) | 33–43 ms a page | 164 MB | 48–57 ms | 87 MB |
| A scan of 600 dpi | 125–143 ms | 211 MB | 76–156 ms | 122 MB |
| A scan of A0, 139 million pixels | 460 ms | 534 MB | 335 ms | 148 MB |
| A drawing of 200,000 lines | 0.7 s | 338 MB | 0.8 s | 70 MB |
| One of 2 million | 6.0 s | 3 GB | 5.8 s | 70 MB |

So the bound is 4 GB, 20 seconds a page and ten minutes of the processor; a
page that takes more is a sentence in its place, and a new process goes on with
the others. 600,000 files damaged at random gave no panic; one took 13 seconds.
The 20 seconds are the program's own. While the app looks for a font that the file
only names, and reads it from the disk, the clock stands (`Clock::stands`), for a
picture as well. On GitHub's Windows the page with a run's first such font took a
second as a rule, and once in forty runs more than 20; the search alone takes 0.05
when the fonts have been read before, so it is the first reading that waits. The
clock stands a minute at most for each question, since a file may ask 2,000 times.
Not chosen: PDFium, which is C++ and
comes as a binary to download, MuPDF (AGPL) and Poppler (GPL).

**Its process** is a third program, `overterm-page` (6.7 MB): what reads
pictures has no PDF in it, nor what mistakes that may have, and one program for
both would be about 1 MB less in all. It is closed off as the others are, but answers
more than once: it holds the file for as long as somebody looks, and is asked
for a page's part at a size, or its words. A minute without a question ends it;
the next one starts it again, if the file is still the one it was.
`cargo run --release -p overterm-pages --example pages` measures.

**What is asked for**: first what is seen, then the words of those pages, then
half a view more above and below, then what a search or a copy wants. A page is
one picture up to 8 million pixels, tiles of 2,048 past that. Until the right
ones come, those of another size stand there. While the size changes nothing is
drawn anew until the hand has been still for 80 ms.

In the app's window (`OVERTERM_DIAGNOSE_ONLY=preview`, M1 Max), 1,000 pages of
text are there after 0.17 s and searched after 1.5 s; twelve scanned pages of
300 dpi, 99 MB, are there after 0.2 s. Scrolled by lines or by pages the window
is held 8 ms at most, and the app has some 100 MB more, its pictures of what is
seen and near it.

### Office documents

What Word, Excel, PowerPoint, Pages, Numbers, Keynote and OpenDocument's
programs write, and RTFD. Overterm reads none of it (`office/`).

**On a Mac** the system draws the first page (`QLThumbnailGenerator`), and it is
looked at as a picture is, with "Open in Its Own App" (`O`) and "Reveal in
Finder" (`R`) under it. Where Quick Look has nothing, for a file that is
damaged or locked with a password, there is a sentence and the same two. **On Linux and Windows**
there is always the sentence: "Overterm can't show Word documents on this
system."

A file is one of these by its name **and** its first bytes: a zip, or what Office
wrote before 2007. A `.key` is a private key too, a `.pot` a translation, a
`.dot` a graph. A web page or RTF called `.doc` or `.xls`, as servers write them,
stays text in the editor: Quick Look gives an empty page for it.

What the system does with a file was measured, not read in its documents
(macOS 27.3, December 2026):

- **Not in our process.** Office's files are taken apart by
  `OfficeThumbnailExtension` and drawn by `WebThumbnailExtension`, odt and RTFD
  by `TextThumbnailExtension`, Apple's own by `QuickLookSatellite`. Our process
  loads none of their code, and gets pixels.
- **Closed off.** `sandbox_check` said of each while it ran: no network, neither
  out nor in, and nothing in the home folder to be read or written but the file.
- **Nothing that a file names is loaded.** Documents (docx, xlsx, pptx, odt,
  rtfd) that name pictures, a template and fields by http and https, by address
  and by name, made no connection to a server on the same Mac, and a picture
  they name by its path didn't show.
- **An app may bring its own.** For a kind that macOS doesn't know, the
  extension of an app somebody installed draws, as in the Finder: ods and odp by
  LibreOffice's, which has no network either. Without one there is the sentence.

A page takes 25 to 350 ms, and the first of a day took 0.6 s. Office's
have 1,200 pixels across at most, whatever is asked. Those of Pages, Numbers,
Keynote and OpenDocument's sheets and slides are the picture that the program put
into the file, if it did.

### What it doesn't do

- In an office document: only the first page, slide or sheet, nothing chosen,
  copied or searched. All of it in the pane, as the Swift app has it, is
  AppKit's `QLPreviewView`, a view of the system's inside a column, which nothing
  here can hold yet.
- In a PDF: no list of its chapters, no pages side by side, nothing filled in or
  marked, no link pressed. Letters that only a scan has aren't words.
- In a table: columns aren't moved, and nothing in it is changed or searched,
  which the text beside it is for. A file that is rewritten every moment is gone
  through each time.
- What the Swift app does: two fingers' double tap to fit (GPUI doesn't tell
  of it; a double click does). Its toolbar gives up its words where
  it is narrow, ours scrolls.
- As there: only the file itself is watched, not a texture or an `.mtl` beside
  it. `watch.rs` has the watching, and is where the editor's shared watcher
  belongs once there is one.

### To try by hand in a preview

`make rust-run FILE=<a file>`, on a Mac, on X11, on Wayland and on Windows.

| Try | What should happen |
|---|---|
| Drag a model; drag with Shift or the right button; the wheel; two fingers; pinch; a double click | It turns, moves, comes nearer to the pointer; moves; zooms at the fingers; fits. It follows the hand, and gets smooth sides when it stands |
| Let go of the button outside the window | It isn't dragged any more when the pointer comes back |
| `0` `1` `2` `3` `F` `E` `W` `G` `O` `L`, arrows, Shift and arrows, `+` `-` | Views, fit, edges, wireframe, ground, perspective, parts; turned and moved by steps |
| Click a part in the model, press its box, Option- or Alt-press it, right-click it in the list | Chosen in the list; hidden; shown alone; the menu stays inside the window |
| Export the model again from a CAD program while it is open, and once with a damaged file | The new one from where you were looking; the old one stays, and a bar says why |
| A file of some hundred megabytes, and Stop | The window stays quick, seconds are counted, and it stops at once |
| A transparent PNG, a photograph from a telephone, a GIF, a screenshot of 5K | The board; upright; it plays, and Space holds it; sharp at 100% |
| A table: arrows, Page Up and Down, Home, End, with Shift; ⌘A, ⌘C; a drag over rows; a press with ⌘ or Ctrl | Rows are chosen, and copied into a spreadsheet as cells |
| Press a name three times; drag its right side; double-click that; right-click a name, a row | Up, down, as before; wider; as wide as what is in it; the menus stay inside the window |
| A table of some hundred megabytes: the scroll bar to its middle, two fingers, the wheel | The rows are there at once, and stand still where they are let go |
| Change a table's text, don't save, turn to Preview | The table has the change |
| A PDF: two fingers, pinch, `W` `F` `1` `+` `-`, the arrows, Space, Home, End | It follows the hand, soft at first and sharp when it stands; pages by the arrows where nothing is beside them |
| Drag over its words, past the pane's end too; two and three clicks; ⌘C; ⌘F and Return | Words, lines, across pages; what was copied reads as the page does; each match is brought into view |
| A PDF with a password, a wrong one first | It asks, says so, opens; the keys go to the pages |
| On a Mac: a Word, Excel, PowerPoint, Pages, Numbers and Keynote file; `O` and `R`; save it in its app | Its first page; its app, the Finder; the new page |
| On Linux and Windows: a Word file; its two buttons | A sentence; its app; its folder |
| Pull the window onto a screen of another scale | Sharp there too |
| Change the theme while one is open | Its ground and bars follow |
| VoiceOver (Mac), Orca (Linux) | A table's name, its rows and columns, and which are chosen; a PDF's pages with their numbers and words; a model's name, size and from where it is seen; each control's name and whether it is on |

## The Mac's bundle

`make rust-app` builds the app in release and puts "Overterm Preview.app" into
this checkout; open it there, or drag it where you like. `INTO=<folder>` puts it
elsewhere, beside one that somebody is trying. `overterm-bundle`
(`desktop/packaging/macos`) makes it.

- **It touches nothing of the shipped app's.** Its names are `App::PREVIEW` in
  `overterm-platform`, the one place for them: another name in the menus, folders,
  sockets, a cache and keychain items of its own. Both run beside each other.
- **It claims links of its own and nothing else.** macOS gives a kind of file, a
  link or a service to any bundle it has seen that asks for it, so the preview
  asks for `overterm-preview://` alone (Links): no Open With, no `overterm://`,
  no line in the Finder's menu, no login item. It isn't installed, and nothing
  that builds or tests it tells the system about it.
- **What is in it**: the app and the three programs that read files in
  `Contents/MacOS`, which is where the app looks for them; the `overterm` command
  in `Contents/Helpers`, a folder that can be on a `PATH` without the others, and is
  the first on that of each of the app's panes (`helpers`), nowhere else; the
  licences and the icon. Fonts, themes, grammars and the terminal's description
  are inside the app's own program. 80 MB in all, 58 of them the app: what its
  functions are called stays in, so that a crash report can be read.
- **Its icon is the shipped one turned to light**, made from the same drawing each
  time.
- **It is for macOS 15.4 and later**, as the shipped app is: nobody has tried an
  older one. Each program's own head says which system it was linked for and which
  libraries it loads; one that asks for a newer macOS, or loads a library that no
  other Mac has, isn't packed. The bundle is for the kind of Mac it was built on.
- **Signed with `SIGN_IDENTITY`**, from the environment or an untracked `local.mk`,
  else by nobody (ad hoc). By nobody, every build is another app to macOS, and it
  asks again for the microphone and the like. There is no notarization: on another
  Mac the first start has to be allowed in System Settings.
- The bundle before stays until the new one is whole, and only a bundle with our id
  is replaced. The new one is asked for its version (`--version`, which opens
  nothing) from where it lies, so one that doesn't load isn't handed out.

The tests pack stand-ins and ask macOS about the bundle. That the real app starts
from one is tried by hand.

| Try | Look for |
|---|---|
| Open it beside the shipped app; ⌘-Tab, the Dock, the menu bar | Two apps, by name and icon; its own tabs, none of the other's |
| A 3D file, a PDF and a picture | Each shown: its reader was found |
| `which overterm` in a tab, then in another terminal | The bundle's own; what was there before, if anything |
| `ls ~/Library/Application\ Support` before and after | One new folder, "Overterm Preview" |
| Finder's Open With on a text file, and a web link in Mail | No preview among them |
| A second `make rust-app`, then open it again | The same tabs, the same settings |

## What a person has already (`overterm-import`)

A preview that knew nothing of a person's settings, snippets and connections
would be no trial of their work. It copies them from the shipped app's folder as
it starts, before it reads anything of its own (`taking` in the app).

- **It says so once**, in the window's corner: "Took your settings, keys, 14
  snippets and 6 connections from Overterm", at a later start only when it took
  something again. It waits while something else is said there.
- **Show, and "From Overterm…" in the app's menu**, say which files are still
  Overterm's and which are the person's own here, what a first start brought that
  loosens a guard, and what went wrong. From there Overterm's tabs are opened,
  and one of its files is taken in the place of the one here.
- **Nothing is written there, ever**: the crate has that folder as a `Source`,
  which can only read. The tests compare every byte and every date of a made-up
  one, and take from one that can't be written to. A run that is isolated has a
  made-up one too, so no test sees a person's.
- **What is taken**: `settings.json`, `keybindings.json`, `snippets.json`,
  `layouts.json`, New Task's `task-presets.json` and `task-setups.json`, and the
  database's `connections.json`. Another file is a line in
  `What`, once something here reads it. One that is broken is left and said.
- **The browser's history and the clipboard's are taken too** (`histories`), once the
  first window is there and beside the interface. They are SQLite's files, and even who
  only reads one of those with SQLite may write beside it. So each is copied by its
  bytes, with its `-wal` and `-journal`, into a folder for this user alone, and the
  copy counts only where none of them changed meanwhile (tried for two seconds or so,
  then left and said). SQLite brings the copy in order and checks it there, and its
  rows are put in the history here. The folder (`Taking`) is removed whatever happens,
  and at the next start where the app was stopped in the middle.
- **Each is taken once, and only where the person keeps one here**: the clipboard's
  where `clipboard.history` is on, items marked secret with their mark and only where
  `clipboard.recordSecrets` is, within the limits that are set; the browser's where
  `browser.history` is on, for its days. One that is here already stays. Taken again,
  Overterm's comes beside what is here and nothing is kept aside, as an old copy would
  outlive Clear History.
- **What isn't**: the command history, as commands hold passwords; tokens, sockets and
  the folders of what runs; checkpoints and scrollback. No secret is read from the
  keychain, and the app says so when it needs one.
- **Overterm's tabs aren't taken**, they are asked for (`Import::tabs`), and each
  begins with a new shell in its folder, in a window for each there: an agent's
  too, as two apps that go on with one conversation write over each other. A tab
  pinned to a cluster stays there. A plain shell in its place would talk to
  whatever cluster is current, under the other's name.
- **A copy follows until it is changed here.** The hash of each, as it was taken,
  is in `taken.json`. One that was changed or removed here stays as it is, and
  `take_again` puts Overterm's in its place with the one from here beside it
  (`settings.before-….json`).
- **At the first start the settings count as the person's own word**, those that
  say what agents may do too: `Taken::guards` names each. A later change of such a
  one is held here like any change from outside. Overterm's file may have one in it
  that an agent wrote and that nobody has said yes to there.

### The first start there ever was

`first.rs` in the app asks `overterm-onboarding` which start this is, after what
the shipped app had is taken and before the settings are read. It is the first
where nothing of Overterm's is here: no settings, keys, session or window's look,
nothing taken, no session of the shipped app's, and no version remembered in
`onboarding.json` in the app's own folder. Anything that can't be read counts as
there. The rest of onboarding isn't here yet, and will ask the same.

A first start sets one thing, once: `notes.agentFolders` is `Branches`, so that
agents read the notes of branches and no others until the person opens more.
Whoever had Overterm keeps what holds for them, every folder by default. An
isolated run is never a first one; a test asks for it.

## Licences and advisories

`make rust-deny` (CI too) refuses a crate whose licence isn't in `deny.toml`:
every GPL, LGPL and AGPL, and one with no licence or an unknown one. It also
refuses a crate with a known vulnerability, a yanked version, and anything not
from crates.io. Zed's editor and terminal crates are GPL; GPUI is Apache-2.0.

GPUI 0.3.0's whole tree passes, on every platform and with every feature we
use. Three of its crates are MPL-2.0, which covers their own files and nothing
of ours, and are allowed by name: `dwrote`, `option-ext`, and `cbindgen`, which
only runs in a build.

The weekly dependency check (`Scripts/check-dependencies.sh`) opens an issue
for a new minor or major version of a crate ours name, and of Rust; patch
releases come with `cargo update`. The same workflow looks for new advisories
against crates that haven't moved. GitHub runs scheduled workflows from `main`
only, so both begin when `rust` is merged; until then CI's own check is the
only one, at each change.

### Acknowledgements

`make rust-licenses` writes `target/licenses`: `index.json` and the texts it
names, for the app to ship beside itself and show offline. An entry has the
Swift app's fields (`group`, `name`, `version`, `license`, `url`), with

- `systems`: which of macOS, Linux and Windows ship it;
- `texts`: each a `title` and a `file`, since a crate often has two and many
  crates share one, which is written once;
- `note`: said when the authors gave no text. None is ever made up.

It holds the crates in `overterm-app` for `deny.toml`'s targets, not those that
only run in a build or a test (build scripts', procedural macros'), then
Ghostty's terminal core, what is linked into it, the fonts, tree-sitter's
grammars and Helix's queries, Zig's and Rust's own libraries, and DuckDB's
release library.

**The list isn't checked in.** It is made from `Cargo.lock` and the crates' own
sources, so it can't fall behind and two people can't conflict over it: a
dependency that carries its licence, as most do, needs nothing. What is checked
in is only what can't be read there, a folder each in `core/crates/licenses`,
and CI fails (`make rust-licenses CHECK=1`) when one is missing or out of date:

- `upstream/<project>`: the texts of crates published without theirs, copied
  from their repository at the commit they were published from
  (`.cargo_vcs_info.json` in the crate names it). `source.toml` says which
  crates, each at a version: `"0.24"` takes every 0.24.x, so patch releases
  pass and a new series is looked at. Where the authors gave no text, `note`
  says so. A line whose crate is gone or has its own text now is refused.
- `pinned/<part>`: what isn't a crate. `pin` is a line that has to stand in
  `pin_file`: a new Ghostty, Zig, Rust or DuckDB asks for its texts to be
  looked at. `group` names its group ("Database" for DuckDB), else it is
  "Terminal and runtime". `pinned/excalidraw*` is what `Resources/notes/excalidraw`
  holds: every npm package in the bundle, its fonts, and the two libraries in it
  as WebAssembly. Packages of one project under one text are one part, which
  names them in `packages`; a test compares those names with Excalidraw's lock
  file, so a package that comes or goes is seen. Radix's packages and
  `react-remove-scroll-bar` are published without a text: theirs are from the
  default branch of their repositories, as their `note` says.

cargo-about was tried in its place (0.9.3). For a crate without a text it fills
in a blank one ("Copyright (c) <year> <copyright holders>"), it shows one
crate's copyright line under another's name, and it lists procedural macros.

## Scenarios

`desktop/crates/e2e` (`overterm-e2e`) tries the app end to end, from inside it:
a scenario drives one fresh window of an isolated run through `Drive`, and
never the desktop's input, so it can't type into anything else on the screen.
What the Swift scenarios asked, and which of it a scenario here will ask, is
in `docs/scenarios/`, a file an area.

- **A scenario is a file in its area's folder**, `src/areas/<area>/<name>.rs`
  with `pub fn scenario() -> Scenario`, named once in that folder's `mod.rs` by
  `crate::scenarios![…]`. Its name is `area::name`. The areas are declared once,
  an issue each; adding a scenario changes no file another area uses. A Rust
  module has to be named by its parent anyway: that one line registers it too.
  A link-time registry (inventory, linkme) would save nothing, and a build
  script that found the files would hide them from rustfmt and the editor.
- **Most need no screen** (`Needs::Headless`: GPUI's test window, seconds); one
  that needs a picture, the system's drag or full screen says `.window()`, and
  one for a system's own things `.only(&[System::Mac])`.
- **A check** is `run.check(what, ok, || what was seen)`, said as the Swift ones
  were (`E2E PASS area::name: …`, `E2E FAIL … — why`, `E2E DONE <failures>`). A
  scenario that panics, checks nothing, or names a command `keybindings.json`
  doesn't have fails; the others still run. `runner::select` takes
  `area::name`, `area` or `*`, and a word that names nothing is an error.
- **A server it needs is a fake** (`overterm-fakes`), started before the app by
  the scenario's `.given(…)`: the runner makes the isolated run's folder first
  (`Given`), the scenario starts its fakes there (a socket in its runtime
  folder, else the loopback) and writes what the app finds at its start, then
  hands the app where they are by a name of `overterm_platform::HANDED`
  (`given.hand("OVERTERM_DOCKER_HOST", engine.host())`) and keeps them
  (`given.keep(engine)`); only then is the app opened in that folder with those.
  The steps read a kept fake back, `run.fake::<FakeEngine>()`, to see what it
  was asked. An isolated run is handed only those names: from the program's own
  environment when it is started isolated, or `Platform::isolated_handed` in a
  test; without them it reaches no engine. Nothing of the person's is reached.

**What the window has to give** (issue-tracker#160) is `Drive`, over GPUI's test
window and over a real one, the app one fresh isolated run a scenario:

- `view()`: the window as text, a tree of what is drawn (`View`): each node its
  role (`window`, `strip`, `tab`, `pane`, `button`, `field`, `row`…), the id the
  code gave it, stable across runs (`tab.1`), its states (`selected`,
  `focused`, `disabled`), the words it shows — never a secret's. Its text form,
  a line a node (`tab #tab.1 [selected] "zsh"`), is what the diagnostic mode
  can write too; `View::parse` reads it back.
- `perform(id)`: a command by its `keybindings.json` id, as its menu item or
  key would do it, or why it couldn't.
- `press(id)`: the node with that id pressed, as a click on it.
- `type_text(text)`: to what has the keyboard, through the app's own input.
- `key(name)`: one key by the keymap's name (`down`, `escape`, `secondary-k`,
  which is ⌘K on the Mac and Ctrl-K elsewhere), the same way.
- `settle(most)`: the app run until it has nothing left to do.
- `platform()`: the isolated run it is.

**Without a screen it is the app's own** (`desktop/crates/app/src/e2e.rs`): each
scenario gets a fresh `TestAppContext`, an isolated `Editing` and its first
window, bash where there is one (its integration says the folder). `cargo test
-p overterm-app e2e::` runs `default` (`overterm_e2e::areas::DEFAULT`: every area
whose window is the app's, the timed `docker::perf` left out); `OVERTERM_E2E=window::splits`
(or an area, `default`, or `*`) picks others. The window describes itself
(`Workspace::describe`, `overterm-window`'s `described.rs`): ids are the code's
numbers while the window lives (`tab.<n>`, `island.<n>`, `pane.<n>`), a panel's
by its id (`panel.<id>`, `icon.<id>` its icon in the rail, `aside.<id>`,
`page.<id>`), `menu.<label>` a line of the open menu, `answer.<n>` a button of
what the window asks inline, `card.<n>` one of what an agent asks over its pane,
and `prompt.<label>` a button of what the system asks (the test window's prompt).
What a panel, a page or an aside draws is its own to say (`Panel::nodes`, under its
node) and to press (`Panel::press`): the notes' tree is `note.<path>`, the Docker
page's engine line `docker.engine`, its sections `docker.section.<title>`, its rows
`docker.<kind>.<id>` (`docker.container.r1`). `tab.<n>.close`, `.menu` and `.mark` are its ×,
a right press and a ⌘-press. Every window is a root, the front one `[front]`:
the driver takes a new window as the front one, as the system does, and
advances the app's clock with the real one while it settles, so that what
waits a second (the session's write) waits one. The runner's stand-in
(`tests/runner.rs`) tries the runner alone.

**In a real window it is the app itself** (`desktop/crates/app/src/e2e_window.rs`,
the `e2e` feature, never in what ships): `cargo test -p overterm-app --features
e2e --test window` starts the app once a scenario, `OVERTERM_E2E_ONE=<area::name>`
naming it and `OVERTERM_E2E_ROOT` an empty folder of the test's, which it removes
once the app has gone. The app makes the scenario's ground in that folder (its
fakes in the app's process, beside the steps), starts as a person starts it
(`open`: its menus, its keys, its first window on the screen), and runs the
steps on a thread of their own once the window is there: everything they ask
goes to the app's thread and is waited for, a key is `Window::dispatch_keystroke`
outside the window's own update, and after each the driver reads the window
again until it stays the same a while (what the test window's
`run_until_parked` is). What the system would ask in a dialog is asked in the
window (`set_prompt_builder`) and answered as `prompt.<label>`. By default it
runs those that say `.window()` (`app::real`); `OVERTERM_E2E` picks others, the
ones without a screen too, which then run in a real window — `default` is what CI
runs. The test says each line as it comes (`E2E PASS area::name: …`), not held
back as a test's output is, so a log shows which ran. A scenario's folder is
given to the app as its real path: on Windows the temporary folder is a short
name (`C:\Users\RUNNER~1`) and a shell says its folder in long ones, so a panel
that follows the tab's folder saw it move once the shell was up (`Given::root`).

**Off the Mac.** On a Mac a real-window scenario opens its window on the
screen in front of you; run them on Linux or Windows, or let CI. Each system
runs the scenarios it can (`.only(…)` leaves the rest out, said by
`runner::listing`): on Linux and Windows everything in `default` but
`browser::pages` and `browser::live` (WebKit's, the Mac's) and `simulator` (the
stand-in `xcrun`; `simulator::absent` runs instead); Windows also leaves out
those that type into bash (`window::tabs`, `window::session`, `window_more::blocks`,
`window_more::spotlight`, `window_more::snippets`, `window_more::working_sets`): PowerShell says neither
its folder nor what it runs as bash's integration does.

- Linux: GPUI's Vulkan renderer needs a GPU or Mesa's software one, and a
  screen: `sudo apt-get install libfontconfig-dev libxkbcommon-x11-dev xvfb
  mesa-vulkan-drivers`, then `OVERTERM_E2E=default xvfb-run --auto-servernum
  cargo test -p overterm-app --features e2e --test window`. A desktop session
  of your own works without `xvfb-run`; Wayland's or X11's.
- Windows: `$env:OVERTERM_E2E = "default"; cargo test -p overterm-app --features
  e2e --test window`, in a signed-in session (a service's has no desktop). The
  shells are PowerShell's.
- One scenario: `OVERTERM_E2E=docker::engine` with the same command; or the app
  alone, `OVERTERM_E2E_ONE=docker::engine cargo run -p overterm-app --features
  e2e`, which says where its run's folder is and leaves it.
- CI (`rust.yml`, below) runs `default` in a real window on all three, after the
  tests; the job's log is the list of what ran there.

## CI

`.github/workflows/rust.yml` runs for pull requests into `rust` and pushes to
it: formatting, licences, their texts and advisories on Linux; clippy with warnings refused,
the tests (the scenarios without a screen among them), the scenarios in a real
window (`default`, as above; on Linux on a virtual screen) and
the app's build on macOS, Linux and Windows, DuckDB's pinned
library fetched first for its crate (Building, DuckDB). A push builds the
app in release. The Swift app's CI (`ci.yml`), its version rule with it, is for
`main` alone and doesn't run for `rust`.

Every push to `rust` gets a finished verdict for the branch: a run that has
started is never cancelled; one push's waiting run is replaced by the next
push's, whose run covers both (GitHub keeps one waiting run a group — a run for
every push would be all of them at once, and they kept the few macOS machines
from everyone). A pull request's run is cancelled by its next push. The test job
may take 90 minutes for a pull request, 120 for a push (the release build). When
GitHub finds no macOS machine for 15 minutes it cancels that job before any step
("not acquired by Runner", arm64's capacity), and no setting makes it wait
longer: `mac-again` then asks for a run of macOS alone (`workflow_dispatch`,
`only: macOS`, a group of its own), if the commit is still the branch's newest,
twice at most.

The version hook does run on commits (`make hooks`), and `VERSION` stays
`main`'s: `SKIP_VERSION_CHECK=1 git commit …` when a commit here touches
`Scripts/`, the `Makefile` or `mise.toml`.

## Build times and disk

On an M1 Max (10 cores), the crates already downloaded, the app an empty window
and GPUI's 600 crates under it (December 2026):

| | Time | `target` |
|---|---|---|
| Debug, from nothing, Ghostty's terminal core too | 81 s | 1.0 GB |
| Debug, nothing changed | 0.4 s | |
| Debug, a line in the app | 0.8 s | |
| Tests and clippy after that | 2 s, 16 s | 1.1 GB |
| Release, from nothing | 78 s | 0.8 GB more |
| Release, a line in the app | 15 s | |

The dependencies are built without debug info and our crates with line numbers
only: `[profile.dev]` in the root. For a debugger's variables, build once with
`CARGO_PROFILE_DEV_DEBUG=full`. A release is optimised across crates
(`lto = "thin"`), which is its 15 seconds. The program is 8 MB.

**Don't share a build folder between worktrees** (`CARGO_TARGET_DIR`,
`build.build-dir`). Tried, with two checkouts whose only difference was the
window's title: the second one's app wasn't compiled at all, and later the
first one's was the second's. Cargo names a workspace's own crates by their
place in the workspace, the same in every worktree, and trusts the files'
dates. `cargo clean` in one also emptied it for both.

What worktrees do share safely, with nothing to set: the crates' sources
(`~/.cargo/registry`), Ghostty's terminal core and the grammars.

To begin a new worktree without the first build and its GB:

```sh
make rust-seed FROM=../another-worktree
```

It copies that worktree's `target`, sharing its disk blocks where the file
system can (APFS does), and drops our own crates' builds from the copy, so that
only the dependencies', which are the same everywhere, are kept. Measured: 3
seconds for the copy, 4 for the first build, 70 MB of disk; and its own code in
its app in the case that failed above. Not while the other worktree is
building.
